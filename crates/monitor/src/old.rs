//! When every device answered and when not, as kuma-dash wrote it down. The reports by month go on from there.

use base::{
    Result, SECOND,
    old::{Count, Old},
    rusqlite::{Connection, OptionalExtension, params},
};
use std::collections::{HashMap, HashSet};

pub const KUMA: Old = Old { product: "kuma-dash", tables: &["events", "latency", "meta"], take };

/// The state of Uptime Kuma for "does not answer". 1 is "answers"; the others say that nothing was measured.
pub const DOWN: i64 = 0;

struct Change {
    monitor: String,
    name: String,
    status: i64,
    at: i64,
}

fn take(db: &Connection, old: &Connection, now: i64) -> Result<Vec<Count>> {
    let mut count = Count::of("changes of state", old, "events")?;
    let all: Vec<Change> = old
        .prepare("SELECT monitor_id,name,status,ts FROM events ORDER BY monitor_id,ts,id")?
        .query_map([], |r| Ok(Change { monitor: r.get(0)?, name: r.get(1)?, status: r.get(2)?, at: r.get::<_, i64>(3)? * SECOND }))?
        .collect::<base::rusqlite::Result<_>>()?;
    // After the last look of the old program nobody knows anything.
    let last: Option<i64> = old.query_row("SELECT v FROM meta WHERE k='last_poll'", [], |r| r.get(0)).optional()?;
    let last = last.map_or(0, |t| t * SECOND).min(now);
    let mut from: HashMap<i64, &str> = HashMap::new();
    for group in all.chunk_by(|a, b| a.monitor == b.monitor) {
        let newest = &group[group.len() - 1];
        let device: Vec<i64> = db
            .prepare_cached("SELECT id FROM base_asset WHERE removed IS NULL AND name=?1 COLLATE NOCASE LIMIT 2")?
            .query_map([newest.name.trim()], |r| r.get(0))?
            .collect::<base::rusqlite::Result<_>>()?;
        let [device] = device[..] else {
            count.leave(group.len() as i64, "the device is not here. Take over the devices from Uptime Kuma first, then run this again");
            continue;
        };
        if from.insert(device, &newest.monitor).is_some() {
            count.leave(group.len() as i64, "a second monitor of the same device");
            continue;
        }
        let known: HashSet<i64> = db
            .prepare_cached("SELECT began FROM monitor_past WHERE asset=?1")?
            .query_map([device], |r| r.get(0))?
            .collect::<base::rusqlite::Result<_>>()?;
        for (i, e) in group.iter().enumerate() {
            let end = group.get(i + 1).map_or(last, |n| n.at).max(e.at);
            // Two changes in one second: the later one counts. A state that lasted on is made longer.
            db.prepare_cached(
                "INSERT INTO monitor_past(asset,began,ended,status) VALUES(?1,?2,?3,?4)
                 ON CONFLICT(asset,began) DO UPDATE SET ended=MAX(ended,excluded.ended),status=excluded.status",
            )?
            .execute(params![device, e.at, end, e.status])?;
            if known.contains(&e.at) {
                count.known += 1;
            } else {
                count.taken += 1;
            }
        }
    }
    Ok(vec![count])
}

#[cfg(test)]
mod tests {
    use crate::{
        MODULE,
        figures::{Month, month},
    };
    use base::{HOUR, old, rusqlite::Connection};

    #[test]
    fn the_time_without_connection_is_the_one_the_old_program_reports() {
        let folder = std::env::temp_dir().join(format!("sr-ops-past-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("kuma.db");
        let c = Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE events(id INTEGER PRIMARY KEY, monitor_id TEXT NOT NULL, name TEXT NOT NULL, area TEXT NOT NULL, status INTEGER NOT NULL, ts INTEGER NOT NULL);
             CREATE TABLE incidents(id INTEGER PRIMARY KEY); CREATE TABLE samples(ts INTEGER); CREATE TABLE latency(id TEXT); CREATE TABLE audit(id INTEGER);
             CREATE TABLE settings(k TEXT PRIMARY KEY, v TEXT NOT NULL); CREATE TABLE meta(k TEXT PRIMARY KEY, v INTEGER NOT NULL);
             INSERT INTO meta VALUES('last_poll',36000);
             INSERT INTO events(monitor_id,name,area,status,ts) VALUES
               ('1','a','x',1,0),('1','a','x',0,3600),('1','a','x',1,5400),('1','a','x',255,7200),('1','a','x',1,10800),('1','a','x',3,18000),('1','a','x',1,21600),
               ('2','A','x',1,0),('3','gone','x',1,0),('4','b','x',1,0),('4','b','x',0,0),('4','b','x',1,3600);",
        )
        .unwrap();
        drop(c);
        let mut db = base::db::for_test(&[MODULE]);
        db.execute_batch(
            "INSERT INTO base_site(id,name) VALUES(1,'A'); INSERT INTO base_zone(id,site,name) VALUES(1,1,'x');
             INSERT INTO base_asset(id,zone,name,address,created) VALUES(1,1,'a','10.0.0.1',0),(2,1,'b','10.0.0.2',0),(3,1,'c','10.0.0.3',0);",
        )
        .unwrap();
        let line = |text: &str| {
            let l = text.lines().find(|l| l.starts_with("changes of state")).unwrap_or_else(|| panic!("{text}"));
            l["changes of state".len()..].split_whitespace().map(|n| n.parse().unwrap()).collect::<Vec<i64>>()
        };
        let mut go = |now| line(&old::take(&mut db, &[MODULE], &path, &folder, now, true).unwrap());
        assert_eq!(go(40 * HOUR), [12, 10, 0, 2]);
        assert_eq!(go(41 * HOUR), [12, 0, 10, 2], "again: nothing twice");
        let all = month(&db, 0, 10 * HOUR).unwrap();
        // By hand: up 1 h, down half an hour, up half an hour, unknown 1 h, up 2 h, maintenance 1 h, up until the last look at 10 h.
        assert_eq!(all[&1], Month { measured: 8 * HOUR, lost: HOUR / 2, losses: 1 });
        assert_eq!(all[&2], Month { measured: 10 * HOUR, lost: HOUR, losses: 1 });
        assert!(!all.contains_key(&3));
        // From the first own answer on, the own measurement counts and nothing is counted twice.
        db.execute_batch(
            "INSERT INTO monitor_state(asset,address,up,first_up) VALUES(1,'10.0.0.1',1,21600000); INSERT INTO monitor_run(began,ended) VALUES(21600000,36000000);
             INSERT INTO monitor_fault(id,began,place,devices) VALUES(1,25200000,'x',1); INSERT INTO monitor_loss(asset,fault,began,ended) VALUES(1,1,25200000,28800000);",
        )
        .unwrap();
        assert_eq!(month(&db, 0, 10 * HOUR).unwrap()[&1], Month { measured: 8 * HOUR, lost: HOUR + HOUR / 2, losses: 2 });
        assert_eq!(month(&db, 5 * HOUR, 10 * HOUR).unwrap()[&1], Month { measured: 4 * HOUR, lost: HOUR, losses: 1 });
        std::fs::remove_dir_all(folder).unwrap();
    }
}

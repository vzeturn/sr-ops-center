//! When every device answered and when not, as kuma-dash wrote it down. The reports by month go on from there.

use base::{
    Result, SECOND,
    old::{Count, Old},
    rusqlite::{Connection, OptionalExtension, params},
};
use std::{cmp::Reverse, collections::BTreeMap};

pub const KUMA: Old = Old { product: "kuma-dash", tables: &["events", "latency", "meta"], take };

/// The state of Uptime Kuma for "does not answer". 1 is "answers"; the others say that nothing was measured.
pub const DOWN: i64 = 0;
/// The state that kuma-dash wrote down when a monitor was no longer there.
const GONE: i64 = 255;

struct Change {
    monitor: String,
    name: String,
    status: i64,
    at: i64,
}

#[derive(Clone, Copy)]
struct Span {
    began: i64,
    ended: i64,
    status: i64,
}

/// Puts the time of one device in the place of what is there for the same time, so no moment ever counts twice.
/// Gives back how many of them were there already.
fn keep(db: &Connection, device: i64, mut new: Vec<Span>) -> Result<i64> {
    let Some((first, end)) = new.first().map(|s| s.began).zip(new.iter().map(|s| s.ended).max()) else { return Ok(0) };
    let old: Vec<Span> = db
        .prepare_cached("SELECT began,ended,status FROM monitor_past WHERE asset=?1 AND (ended>?2 OR began>=?2) AND began<=?3 ORDER BY began")?
        .query_map([device, first, end], |r| Ok(Span { began: r.get(0)?, ended: r.get(1)?, status: r.get(2)? }))?
        .collect::<base::rusqlite::Result<_>>()?;
    let known = new.iter().filter(|n| old.iter().any(|o| o.began == n.began)).count() as i64;
    db.prepare_cached("DELETE FROM monitor_past WHERE asset=?1 AND (ended>?2 OR began>=?2) AND began<=?3")?.execute([device, first, end])?;
    // What reaches out at either side stays: an older copy knows less about the end, a younger one less about the beginning.
    if let Some(o) = old.first().filter(|o| o.began < first) {
        new.push(Span { ended: first, ..*o });
    }
    if let Some(o) = old.last().filter(|o| o.ended > end) {
        match new.iter_mut().filter(|n| n.ended == end).max_by_key(|n| n.began).filter(|n| n.status == o.status) {
            Some(n) => n.ended = o.ended,
            None => new.push(Span { began: end, ..*o }),
        }
    }
    for s in new {
        // Two changes in one second: the later one counts.
        db.prepare_cached(
            "INSERT INTO monitor_past(asset,began,ended,status) VALUES(?1,?2,?3,?4) ON CONFLICT(asset,began) DO UPDATE SET ended=excluded.ended,status=excluded.status",
        )?
        .execute(params![device, s.began, s.ended, s.status])?;
    }
    Ok(known)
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
    // Uptime Kuma gives a device that was deleted and added again a new number, so one device may have several groups.
    let mut devices: BTreeMap<i64, Vec<&[Change]>> = BTreeMap::new();
    for group in all.chunk_by(|a, b| a.monitor == b.monitor) {
        let device: Vec<i64> = db
            .prepare_cached("SELECT id FROM base_asset WHERE removed IS NULL AND name=?1 COLLATE NOCASE LIMIT 2")?
            .query_map([group[group.len() - 1].name.trim()], |r| r.get(0))?
            .collect::<base::rusqlite::Result<_>>()?;
        match device[..] {
            [device] => devices.entry(device).or_default().push(group),
            _ => count.leave(group.len() as i64, "the device is not here. Take over the devices from Uptime Kuma first, then run this again"),
        }
    }
    for (device, mut groups) in devices {
        // The one that is still watched counts from its beginning on, before that the one before it.
        groups.sort_by_key(|g| Reverse((g[g.len() - 1].status != GONE, g[g.len() - 1].at)));
        let mut spans: Vec<Span> = Vec::new();
        let mut until = i64::MAX;
        for group in groups {
            let before = group.iter().take_while(|e| e.at < until).count();
            count.leave((group.len() - before) as i64, "another monitor of the same device was there at that time and counts");
            for (i, e) in group[..before].iter().enumerate() {
                let end = group.get(i + 1).map_or(last, |n| n.at).min(until).max(e.at);
                spans.push(Span { began: e.at, ended: end, status: e.status });
            }
            until = until.min(group[0].at);
        }
        spans.sort_by_key(|s| s.began);
        let there = spans.len();
        let known = keep(db, device, spans)?;
        count.known += known;
        count.taken += there as i64 - known;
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

    #[test]
    fn a_device_with_two_old_monitors_is_counted_once_at_every_moment() {
        let folder = std::env::temp_dir().join(format!("sr-ops-past-two-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let old_file = |name: &str, last: i64, events: &[(&str, i64, i64)]| {
            let path = folder.join(name);
            let c = Connection::open(&path).unwrap();
            c.execute_batch(
                "CREATE TABLE events(id INTEGER PRIMARY KEY, monitor_id TEXT NOT NULL, name TEXT NOT NULL, area TEXT NOT NULL, status INTEGER NOT NULL, ts INTEGER NOT NULL);
                 CREATE TABLE incidents(id INTEGER PRIMARY KEY); CREATE TABLE samples(ts INTEGER); CREATE TABLE latency(id TEXT); CREATE TABLE audit(id INTEGER);
                 CREATE TABLE settings(k TEXT PRIMARY KEY, v TEXT NOT NULL); CREATE TABLE meta(k TEXT PRIMARY KEY, v INTEGER NOT NULL);",
            )
            .unwrap();
            c.execute("INSERT INTO meta VALUES('last_poll',?1)", [last * 3600]).unwrap();
            for (monitor, status, hour) in events {
                c.execute("INSERT INTO events(monitor_id,name,area,status,ts) VALUES(?1,'a','x',?2,?3)", base::rusqlite::params![monitor, status, hour * 3600])
                    .unwrap();
            }
            path
        };
        let mut db = base::db::for_test(&[MODULE]);
        db.execute_batch(
            "INSERT INTO base_site(id,name) VALUES(1,'A'); INSERT INTO base_zone(id,site,name) VALUES(1,1,'x');
             INSERT INTO base_asset(id,zone,name,address,created) VALUES(1,1,'a','10.0.0.1',0);",
        )
        .unwrap();
        let mut now = 40 * HOUR;
        let mut go = |path: &std::path::Path| {
            now += 1000;
            let text = old::take(&mut db, &[MODULE], path, &folder, now, true).unwrap();
            let line = text.lines().find(|l| l.starts_with("changes of state")).unwrap().to_string();
            let numbers: Vec<i64> = line["changes of state".len()..].split_whitespace().map(|n| n.parse().unwrap()).collect();
            let m = month(&db, 0, 20 * HOUR).unwrap()[&1];
            (numbers, (m.measured / HOUR, m.lost / HOUR, m.losses))
        };
        // 10 was deleted at 5 h; 2 is the one that is still there, although nothing ever happened to it.
        let first = [("10", 1, 0), ("10", 0, 1), ("10", 1, 2), ("10", 255, 5), ("2", 1, 4)];
        let early = old_file("early.db", 10, &first);
        assert_eq!(go(&early), (vec![5, 4, 0, 1], (10, 1, 1)));
        let later: Vec<_> = first.into_iter().chain([("2", 0, 11)]).collect();
        assert_eq!(go(&old_file("later.db", 12, &later)), (vec![6, 1, 4, 1], (12, 2, 2)));
        assert_eq!(go(&early), (vec![5, 0, 4, 1], (12, 2, 2)), "an older copy takes nothing away");
        // A second kuma-dash that watched the same device in between: its time replaces the one that is there.
        let other = old_file("other.db", 10, &[("1", 1, 3), ("1", 0, 8), ("1", 1, 9)]);
        assert_eq!(go(&other), (vec![3, 3, 0, 0], (12, 3, 3)));
        assert_eq!(go(&other), (vec![3, 0, 3, 0], (12, 3, 3)));
        std::fs::remove_dir_all(folder).unwrap();
    }
}

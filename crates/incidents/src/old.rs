//! The incidents of kuma-dash. There every device had one of its own.

use crate::{HIGH, NORMAL, URGENT};
use base::{
    Result, SECOND,
    old::{Count, Old},
    rusqlite::{Connection, OptionalExtension, params},
};

pub const KUMA: Old = Old { product: "kuma-dash", tables: &["incidents", "snow"], take };

struct Was {
    id: i64,
    name: String,
    area: String,
    severity: String,
    began: i64,
    acked: Option<i64>,
    by: String,
    owner: String,
    ticket: String,
    note: String,
    ended: Option<i64>,
    guessed: bool,
}

fn take(db: &Connection, old: &Connection, now: i64) -> Result<Vec<Count>> {
    let mut cases = Count::of("incidents", old, "incidents")?;
    let mut tickets = Count::of("ServiceNow tickets", old, "snow")?;
    let all: Vec<Was> = old
        .prepare(
            "SELECT i.id,i.name,i.area,i.severity,i.started,i.acked,COALESCE(i.acked_by,''),i.owner,
               CASE WHEN TRIM(i.ticket)='' THEN COALESCE(s.number,'') ELSE i.ticket END,i.note,i.resolved,i.estimated
             FROM incidents i LEFT JOIN snow s ON s.incident_id=i.id ORDER BY i.id",
        )?
        .query_map([], |r| {
            Ok(Was {
                id: r.get(0)?,
                name: r.get(1)?,
                area: r.get(2)?,
                severity: r.get(3)?,
                began: r.get::<_, i64>(4)? * SECOND,
                acked: r.get::<_, Option<i64>>(5)?.map(|t| t * SECOND),
                by: r.get(6)?,
                owner: r.get(7)?,
                ticket: r.get(8)?,
                note: r.get(9)?,
                ended: r.get::<_, Option<i64>>(10)?.map(|t| t * SECOND),
                guessed: r.get(11)?,
            })
        })?
        .collect::<base::rusqlite::Result<_>>()?;
    let numbers: std::collections::HashSet<i64> =
        old.prepare("SELECT incident_id FROM snow")?.query_map([], |r| r.get(0))?.collect::<base::rusqlite::Result<_>>()?;
    for w in &all {
        let ticket = numbers.contains(&w.id) as i64;
        let severity = match w.severity.trim() {
            "P1" => URGENT,
            "P2" => HIGH,
            _ => NORMAL,
        };
        // Who took it; an old incident may name only the person it was given to.
        let (by, owner) = (w.by.trim(), w.owner.trim());
        let who = if by.is_empty() { owner } else { by };
        let added = db.execute(
            "INSERT OR IGNORE INTO incidents_case(ref,place,severity,began,taken,taken_by,ended,title,ticket,opened_by,ended_by)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,'kuma-dash',CASE WHEN ?7 IS NOT NULL THEN 'kuma-dash' END)",
            params![
                format!("kuma-dash:{}", w.id),
                w.area,
                severity,
                w.began,
                w.acked,
                w.acked.map(|_| if who.is_empty() { "?" } else { who }),
                w.ended.map(|t| t.max(w.began)),
                w.name,
                w.ticket.trim()
            ],
        )?;
        if added == 0 {
            cases.known += 1;
            tickets.known += ticket;
            continue;
        }
        cases.taken += 1;
        tickets.taken += ticket;
        let id = db.last_insert_rowid();
        let at = w.acked.unwrap_or(w.began);
        let write = |at: i64, text: &str| {
            db.execute(
                "INSERT INTO incidents_note(incident,at,who,kind,text) VALUES(?1,?2,?3,'note',?4)",
                params![id, at, if who.is_empty() { "kuma-dash" } else { who }, text],
            )
        };
        if !owner.is_empty() && owner != who {
            write(at, &format!("Người phụ trách / in charge: {owner}"))?;
        }
        if !w.note.trim().is_empty() {
            write(at, w.note.trim())?;
        }
        if let (true, Some(t)) = (w.guessed, w.ended) {
            write(t, "Giờ kết thúc là ước lượng / the end is an estimate")?;
        }
        let device: Vec<i64> = db
            .prepare_cached("SELECT id FROM base_asset WHERE removed IS NULL AND name=?1 COLLATE NOCASE LIMIT 2")?
            .query_map([&w.name], |r| r.get(0))?
            .collect::<base::rusqlite::Result<_>>()?;
        if let [one] = device[..] {
            db.execute("INSERT INTO incidents_device(incident,asset) VALUES(?1,?2)", [id, one])?;
        }
    }
    let lost = tickets.there - tickets.taken - tickets.known;
    tickets.leave(lost, "their incident is no longer in the old data");
    let open: Option<i64> =
        db.query_row("SELECT COUNT(*) FROM incidents_case WHERE ref LIKE 'kuma-dash:%' AND ended IS NULL AND began<=?1", [now], |r| r.get(0)).optional()?;
    let open = Count { what: "  of them still open", there: open.unwrap_or(0), known: open.unwrap_or(0), ..Count::default() };
    Ok(vec![cases, open, tickets])
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::{db, old};

    fn before(folder: &std::path::Path) -> std::path::PathBuf {
        let path = folder.join("kuma-dash.db");
        let c = Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE events(id INTEGER PRIMARY KEY, monitor_id TEXT NOT NULL, name TEXT NOT NULL, area TEXT NOT NULL, status INTEGER NOT NULL, ts INTEGER NOT NULL);
             CREATE TABLE incidents(id INTEGER PRIMARY KEY, monitor_id TEXT NOT NULL, name TEXT NOT NULL, area TEXT NOT NULL, severity TEXT NOT NULL, started INTEGER NOT NULL,
               acked INTEGER, acked_by TEXT, owner TEXT NOT NULL DEFAULT '', ticket TEXT NOT NULL DEFAULT '', note TEXT NOT NULL DEFAULT '', resolved INTEGER, estimated INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE audit(id INTEGER PRIMARY KEY, ts INTEGER NOT NULL, user TEXT NOT NULL, action TEXT NOT NULL, detail TEXT NOT NULL);
             CREATE TABLE snow(incident_id INTEGER PRIMARY KEY, sys_id TEXT NOT NULL, number TEXT NOT NULL, state TEXT NOT NULL DEFAULT '', assignee TEXT NOT NULL DEFAULT '', recovery_sent INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE samples(ts INTEGER NOT NULL, zone TEXT NOT NULL, down INTEGER NOT NULL, ping REAL);
             CREATE TABLE latency(id TEXT NOT NULL, b INTEGER NOT NULL, n INTEGER NOT NULL, total REAL NOT NULL, peak REAL NOT NULL, PRIMARY KEY(id,b));
             CREATE TABLE settings(k TEXT PRIMARY KEY, v TEXT NOT NULL);
             INSERT INTO events VALUES(1,'1','SW-1','A',0,1000);
             INSERT INTO incidents VALUES(1,'1','SW-1','A · Rack','P1',1000,1060,'an','binh','','Thay nguồn',1600,0);
             INSERT INTO incidents VALUES(2,'2','PC-1','A','P4',2000,NULL,NULL,'','',' ',1500,1);
             INSERT INTO incidents VALUES(3,'3','PC-2','A','P2',3000,NULL,NULL,'','TIC-9','',NULL,0);
             INSERT INTO snow(incident_id,sys_id,number) VALUES(1,'x','INC1'),(77,'y','INC2');
             INSERT INTO settings VALUES('TOPOLOGY','{\"PC-1\":\"SW-1\",\"PC-9\":\"SW-1\",\"SW-1\":\"\"}'),('LOGO','none');",
        )
        .unwrap();
        path
    }

    #[test]
    fn the_incidents_of_kuma_dash_are_taken_over_once() {
        let folder = std::env::temp_dir().join(format!("sr-ops-kuma-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = before(&folder);
        let same = std::fs::read(&path).unwrap();
        let modules = [crate::MODULE];
        let mut db = db::for_test(&modules);
        db.execute_batch(
            "INSERT INTO base_site(id,name) VALUES(1,'A'); INSERT INTO base_zone(id,site,name) VALUES(1,1,'Z');
             INSERT INTO base_asset(id,zone,name,address,created) VALUES(1,1,'SW-1','10.0.0.1',0),(2,1,'pc-1','10.0.0.2',0);",
        )
        .unwrap();
        let now = 9_000_000;
        let count = |db: &Connection| -> i64 { db.query_row("SELECT COUNT(*) FROM incidents_case", [], |r| r.get(0)).unwrap() };
        let text = old::take(&mut db, &modules, &path, &folder, now, false).unwrap();
        assert!(text.contains("nothing was changed") && count(&db) == 0, "{text}");
        assert_eq!(std::fs::read_dir(folder.join("old")).unwrap().count(), 0, "a look leaves no copy");

        let text = old::take(&mut db, &modules, &path, &folder, now, true).unwrap();
        let line = |text: &str, what: &str| -> Vec<i64> {
            let line = text.lines().find(|l| l.starts_with(what)).unwrap_or_else(|| panic!("{what}: {text}"));
            line[what.len()..].split_whitespace().map(|n| n.parse().unwrap()).collect()
        };
        assert_eq!(line(&text, "incidents"), [3, 3, 0, 0]);
        assert_eq!(line(&text, "ServiceNow tickets"), [2, 1, 0, 1]);
        assert_eq!(line(&text, "devices behind others"), [3, 1, 0, 2]);
        assert_eq!(line(&text, "  of them still open")[0], 1);
        let all: Vec<String> = db
            .prepare(
                "SELECT severity||'|'||began||'|'||COALESCE(taken,'-')||'|'||COALESCE(taken_by,'-')||'|'||COALESCE(ended,'-')||'|'||title||'|'||ticket||'|'
                   ||(SELECT COUNT(*) FROM incidents_device d WHERE d.incident=k.id)||'|'||(SELECT COUNT(*) FROM incidents_note n WHERE n.incident=k.id) FROM incidents_case k ORDER BY id",
            )
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(
            all,
            ["1|1000000|1060000|an|1600000|SW-1|INC1|1|2", "3|2000000|-|-|2000000|PC-1||1|1", "2|3000000|-|-|-|PC-2|TIC-9|0|0"],
            "an end before the beginning is the beginning"
        );
        let text = old::take(&mut db, &modules, &path, &folder, now + 1, true).unwrap();
        assert_eq!((line(&text, "incidents"), count(&db)), (vec![3, 0, 3, 0], 3), "again: nothing twice");
        assert_eq!(std::fs::read(&path).unwrap(), same, "the old file is not changed");
        assert!(old::take(&mut db, &modules, &folder.join("none.db"), &folder, now, true).is_err());
        std::fs::write(folder.join("text.db"), "not a database, only some text that is long enough to look at").unwrap();
        assert!(old::take(&mut db, &modules, &folder.join("text.db"), &folder, now, true).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }
}

//! The incidents of kuma-dash. There every device had one of its own.

use crate::{HIGH, NORMAL, URGENT};
use base::{
    Result, SECOND,
    old::{self, Count, Old, Seen},
    rusqlite::{Connection, OptionalExtension, params},
};

pub const KUMA: Old = Old { product: "kuma-dash", tables: &["incidents", "snow"], take };

const CHANGED: &str = "both programs have it, but they say different things, or it is of another old file. Compare them by hand";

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
        let low = w.severity.trim() == "P4";
        // Who took it; an old incident may name only the person it was given to.
        let (by, owner) = (w.by.trim(), w.owner.trim());
        let who = if by.is_empty() { owner } else { by };
        let (key, ended) = (w.id.to_string(), w.ended.map(|t| t.max(w.began)));
        let moment = |t: Option<i64>| t.map_or(String::new(), |t| t.to_string());
        let (began, taken, over) = (w.began.to_string(), moment(w.acked), moment(ended));
        let content = [&w.name, &w.area, &w.severity, &began, &taken, &w.by, &w.owner, &w.ticket, &w.note, &over].map(String::as_str);
        let person = if who.is_empty() { "?" } else { who };
        let id = match old::seen(db, KUMA.product, "incidents", &key, &content)? {
            Seen::Same(_) => {
                cases.known += 1;
                tickets.known += ticket;
                continue;
            }
            // It went on in the old program. What is still open here is filled in, nothing that was written here is replaced.
            Seen::Changed(id) => (db.execute(
                "UPDATE incidents_case SET ended=COALESCE(ended,?3),ended_by=CASE WHEN ended IS NULL AND ?3 IS NOT NULL THEN 'kuma-dash' ELSE ended_by END,
                   taken=COALESCE(taken,?4),taken_by=CASE WHEN taken IS NULL AND ?4 IS NOT NULL THEN ?5 ELSE taken_by END,ticket=CASE WHEN ticket='' THEN ?6 ELSE ticket END,
                   low=CASE WHEN level_by IS NULL THEN ?9 ELSE low END,guessed=?10
                 WHERE id=?1 AND began=?2 AND title=?7 AND (severity=?8 OR level_by IS NOT NULL) AND (ended IS NULL OR ended=?3) AND (ticket='' OR ?6='' OR ticket=?6)",
                params![id, w.began, ended, w.acked, person, w.ticket.trim(), w.name, severity, low, w.guessed],
            )? > 0)
                .then_some(id),
            Seen::New => {
                let added = db.execute(
                    "INSERT OR IGNORE INTO incidents_case(ref,place,severity,began,taken,taken_by,ended,title,ticket,opened_by,ended_by,low,guessed)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,'kuma-dash',CASE WHEN ?7 IS NOT NULL THEN 'kuma-dash' END,?10,?11)",
                    params![format!("kuma-dash:{key}"), w.area, severity, w.began, w.acked, w.acked.map(|_| person), ended, w.name, w.ticket.trim(), low, w.guessed],
                )?;
                (added > 0).then(|| db.last_insert_rowid())
            }
        };
        let Some(id) = id else {
            cases.leave_one(&format!("{} ({key})", w.name), CHANGED);
            tickets.leave(ticket, "their incident is not the same in both programs");
            continue;
        };
        old::note(db, KUMA.product, "incidents", &key, &content, id, now)?;
        cases.taken += 1;
        tickets.taken += ticket;
        let at = w.acked.unwrap_or(w.began);
        let write = |at: i64, text: &str| {
            db.execute(
                "INSERT INTO incidents_note(incident,at,who,kind,text) SELECT ?1,?2,?3,'note',?4 WHERE NOT EXISTS(SELECT 1 FROM incidents_note WHERE incident=?1 AND text=?4)",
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
            db.execute("INSERT OR IGNORE INTO incidents_device(incident,asset) VALUES(?1,?2)", [id, one])?;
        }
    }
    let lost = tickets.there - tickets.taken - tickets.known - tickets.left.iter().map(|l| l.n).sum::<i64>();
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
        assert!(!folder.join("old").exists(), "a look leaves nothing");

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
        let marks: String =
            db.query_row("SELECT group_concat(low||guessed,' ') FROM (SELECT low,guessed FROM incidents_case ORDER BY id)", [], |r| r.get(0)).unwrap();
        assert_eq!(marks, "00 11 00", "the fourth level and the guessed end come along");
        let text = old::take(&mut db, &modules, &path, &folder, now + 1, true).unwrap();
        assert_eq!((line(&text, "incidents"), count(&db)), (vec![3, 0, 3, 0], 3), "again: nothing twice");
        assert_eq!(std::fs::read(&path).unwrap(), same, "the old file is not changed");

        // The old program goes on: one incident ends there, one was ended here in another way, one number is of another file.
        let c = Connection::open(&path).unwrap();
        c.execute_batch(
            "UPDATE incidents SET resolved=5000,acked=4000,acked_by='chi',note='Thay dây' WHERE id=3; UPDATE incidents SET note='Thêm' WHERE id=1;
             UPDATE incidents SET name='PC-7',started=2500 WHERE id=2; INSERT INTO snow(incident_id,sys_id,number) VALUES(3,'z','INC3');",
        )
        .unwrap();
        db.execute("UPDATE incidents_case SET ended=1700000 WHERE title='SW-1'", []).unwrap();
        let text = old::take(&mut db, &modules, &path, &folder, now + 2, true).unwrap();
        assert_eq!(line(&text, "incidents"), [3, 1, 0, 2], "{text}");
        assert!(text.contains("SW-1 (1), PC-7 (2)"), "{text}");
        assert_eq!(line(&text, "  of them still open")[0], 0);
        let one: String = db
            .query_row("SELECT ended||'|'||ended_by||'|'||taken_by||'|'||ticket||'|'||(SELECT group_concat(text) FROM incidents_note WHERE incident=k.id) FROM incidents_case k WHERE title='PC-2'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(one, "5000000|kuma-dash|chi|TIC-9|Thay dây");
        assert_eq!(count(&db), 3);

        // The level and the kind of end follow the old program too.
        c.execute_batch("UPDATE incidents SET name='PC-1',started=2000,severity='P3',estimated=0 WHERE id=2").unwrap();
        old::take(&mut db, &modules, &path, &folder, now + 3, true).unwrap();
        let marks: String = db.query_row("SELECT low||guessed FROM incidents_case WHERE title='PC-1'", [], |r| r.get(0)).unwrap();
        assert_eq!(marks, "00");

        // A file without one of the tables says which part is missing.
        c.execute_batch("DROP TABLE snow").unwrap();
        drop(c);
        let text = old::take(&mut db, &modules, &path, &folder, now + 4, true).unwrap();
        assert!(text.contains("NOT READ: incidents, snow") && text.contains("no table snow"), "{text}");
        assert!(old::take(&mut db, &modules, &folder.join("none.db"), &folder, now, true).is_err());
        std::fs::write(folder.join("text.db"), "not a database, only some text that is long enough to look at").unwrap();
        assert!(old::take(&mut db, &modules, &folder.join("text.db"), &folder, now, true).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }
}

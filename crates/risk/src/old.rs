//! The register of grc-dashboard.

use crate::LEVELS;
use base::{
    Result, db,
    old::{self, Count, Old, Seen},
    rusqlite::{Connection, OptionalExtension, Row, params, types::ValueRef},
};
use std::collections::HashMap;

pub const GRC: Old = Old { product: "grc-dashboard", tables: &["risks", "actions", "controls", "users"], take };

/// In the order of the framework.
const CSF: [&str; 6] = ["Govern", "Identify", "Protect", "Detect", "Respond", "Recover"];

/// "" for a day that was not entered.
fn day(text: &str) -> Option<String> {
    let t = text.trim();
    (!t.is_empty()).then(|| t.to_string())
}

const CHANGED: &str = "changed in the old program since they were taken over, or of another old file. Compare them and change them here by hand";
const USED: &str = "something else has this number here. Add them by hand";
const ALONE: &str = "their risk was not taken over from this file";

/// The texts of one line, a number as a text.
fn line(r: &Row, columns: usize) -> base::rusqlite::Result<Vec<String>> {
    (0..columns)
        .map(|i| {
            Ok(match r.get_ref(i)? {
                ValueRef::Integer(n) => n.to_string(),
                _ => r.get(i)?,
            })
        })
        .collect()
}

/// Goes through one table. The first column is the number of the thing. `add` puts a new one in, or says why it stays.
/// Gives back which thing here each number stands for; one that changed since is not in it, nothing may hang on a guess.
fn each(
    db: &Connection,
    old: &Connection,
    now: i64,
    (what, table, columns): (&'static str, &str, &str),
    add: impl Fn(&[String]) -> Result<std::result::Result<i64, &'static str>>,
) -> Result<(Count, HashMap<String, i64>)> {
    let mut count = Count::of(what, old, what)?;
    let mut here = HashMap::new();
    let mut all = old.prepare(&format!("SELECT {columns} FROM {what} ORDER BY id"))?;
    let n = all.column_count();
    let mut all = all.query([])?;
    while let Some(r) = all.next()? {
        let cells = line(r, n)?;
        let content: Vec<&str> = cells.iter().map(String::as_str).collect();
        let code = cells[0].trim();
        let id = match old::seen(db, GRC.product, what, code, &content)? {
            Seen::Same(id) => {
                count.known += 1;
                id
            }
            Seen::Changed(_) => {
                count.leave_one(code, CHANGED);
                continue;
            }
            Seen::New => {
                let used = db.query_row(&format!("SELECT 1 FROM {table} WHERE code=?1"), [code], |_| Ok(())).optional()?.is_some();
                match if used { Err(USED) } else { add(&cells)? } {
                    Err(why) => {
                        count.leave_one(code, why);
                        continue;
                    }
                    Ok(id) => {
                        old::note(db, GRC.product, what, code, &content, id, now)?;
                        count.taken += 1;
                        id
                    }
                }
            }
        };
        here.insert(code.to_lowercase(), id);
    }
    Ok((count, here))
}

fn take(db: &Connection, old: &Connection, now: i64) -> Result<Vec<Count>> {
    let columns = "code,title,description,cause,consequence,domain,area,csf,owner,il,ii,rl,ri,treatment,status,identified,review,closed,ticket";
    let (risks, here) = each(db, old, now, ("risks", "risk_item", columns), |t| {
        let status = match t[14].as_str() {
            "Closed" => "closed",
            "In treatment" => "treatment",
            "Monitoring" => "watching",
            _ => "open",
        };
        db.execute(
            "INSERT INTO risk_item(code,title,description,cause,consequence,domain,area,csf,owner,il,ii,rl,ri,treatment,status,identified,review,closed,ticket)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)",
            params![
                t[0].trim(),
                t[1],
                t[2],
                t[3],
                t[4],
                t[5],
                t[6],
                CSF.iter().position(|c| *c == t[7]).map(|n| n as i64),
                t[8],
                t[9].parse::<i64>()?,
                t[10].parse::<i64>()?,
                t[11].parse::<i64>()?,
                t[12].parse::<i64>()?,
                t[13].to_lowercase(),
                status,
                t[15].trim(),
                day(&t[16]),
                day(&t[17]),
                t[18]
            ],
        )?;
        Ok(Ok(db.last_insert_rowid()))
    })?;
    // What belongs to a risk goes only to the very risk that came from the same file.
    let parent = |code: &str| here.get(&code.trim().to_lowercase()).copied();

    let (actions, _) = each(db, old, now, ("actions", "risk_action", "code,risk,title,assignee,due,progress,status,notes"), |t| {
        let Some(risk) = parent(&t[1]) else { return Ok(Err(ALONE)) };
        let status = match t[6].as_str() {
            "Done" => "done",
            "Cancelled" => "cancelled",
            "In progress" => "doing",
            _ => "open",
        };
        db.execute(
            "INSERT INTO risk_action(code,risk,title,assignee,due,progress,status,notes) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![t[0].trim(), risk, t[2], t[3], day(&t[4]), t[5].parse::<i64>()?.clamp(0, 100), status, t[7]],
        )?;
        Ok(Ok(db.last_insert_rowid()))
    })?;

    let (controls, _) = each(db, old, now, ("controls", "risk_control", "code,risk,title,kind,effectiveness,tested,evidence"), |t| {
        let Some(risk) = parent(&t[1]) else { return Ok(Err(ALONE)) };
        db.execute(
            "INSERT INTO risk_control(code,risk,title,kind,effectiveness,tested,evidence) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![t[0].trim(), risk, t[2], t[3].to_lowercase(), t[4].to_lowercase(), day(&t[5]), t[6]],
        )?;
        Ok(Ok(db.last_insert_rowid()))
    })?;

    let mut settings = Count::of("settings", old, "settings")?;
    let mut all = old.prepare("SELECT key,value FROM settings")?;
    let mut all = all.query([])?;
    while let Some(r) = all.next()? {
        let (key, value): (String, String) = (r.get(0)?, r.get(1)?);
        let level = LEVELS.iter().find(|(k, _)| k.strip_prefix("risk.") == Some(key.as_str())).filter(|_| value.trim().parse::<i64>().is_ok());
        match level {
            Some((k, _)) if db::setting(db, k)?.is_some_and(|v| v != value.trim()) => settings.leave_one(&key, "another value was entered here"),
            Some((k, _)) if db::setting(db, k)?.is_some() => settings.known += 1,
            Some((k, _)) => {
                db::set(db, k, value.trim())?;
                settings.taken += 1;
            }
            None => settings.leave(1, "the name of the site is given with the devices"),
        }
    }
    Ok(vec![
        risks,
        actions,
        controls,
        settings,
        Count::stay("accounts", old, "users", "people come in with their Windows account; give roles under \"Who may come in\"")?,
        Count::stay("audit log", old, "audit", "it stays complete in the kept copy")?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::{Ctx, Lang, old};

    /// The file of the old program, which is still open.
    fn before(folder: &std::path::Path) -> (std::path::PathBuf, Connection) {
        let path = folder.join("grc.db");
        let c = Connection::open(&path).unwrap();
        let end = "version INTEGER NOT NULL DEFAULT 1, updated TEXT NOT NULL) STRICT;";
        c.execute_batch(&format!(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE users(id INTEGER PRIMARY KEY, username TEXT NOT NULL) STRICT; CREATE TABLE audit(id INTEGER PRIMARY KEY, ts TEXT NOT NULL) STRICT;
             CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
             CREATE TABLE risks(id INTEGER PRIMARY KEY, code TEXT NOT NULL UNIQUE COLLATE NOCASE, title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '', cause TEXT NOT NULL DEFAULT '',
               consequence TEXT NOT NULL DEFAULT '', domain TEXT NOT NULL DEFAULT '', csf TEXT NOT NULL DEFAULT '', area TEXT NOT NULL DEFAULT '', owner TEXT NOT NULL DEFAULT '', il INTEGER NOT NULL,
               ii INTEGER NOT NULL, rl INTEGER NOT NULL, ri INTEGER NOT NULL, treatment TEXT NOT NULL DEFAULT '', status TEXT NOT NULL DEFAULT '', identified TEXT NOT NULL DEFAULT '',
               review TEXT NOT NULL DEFAULT '', closed TEXT NOT NULL DEFAULT '', ticket TEXT NOT NULL DEFAULT '', {end}
             CREATE TABLE actions(id INTEGER PRIMARY KEY, code TEXT NOT NULL, risk TEXT NOT NULL, title TEXT NOT NULL, assignee TEXT NOT NULL DEFAULT '', due TEXT NOT NULL DEFAULT '',
               progress INTEGER NOT NULL DEFAULT 0, status TEXT NOT NULL DEFAULT '', notes TEXT NOT NULL DEFAULT '', {end}
             CREATE TABLE controls(id INTEGER PRIMARY KEY, code TEXT NOT NULL, risk TEXT NOT NULL, title TEXT NOT NULL, kind TEXT NOT NULL DEFAULT '', effectiveness TEXT NOT NULL DEFAULT '',
               tested TEXT NOT NULL DEFAULT '', evidence TEXT NOT NULL DEFAULT '', {end}
             INSERT INTO users VALUES(1,'an'),(2,'binh'); INSERT INTO audit VALUES(1,'2026-01-01');
             INSERT INTO settings VALUES('site_name','A'),('medium_from','6'),('high_from','12'),('critical_from','20');
             INSERT INTO risks(code,title,csf,owner,il,ii,rl,ri,treatment,status,identified,review,closed,updated) VALUES
               ('R001','Mất điện','Recover','an',5,5,4,5,'Mitigate','In treatment','2026-01-02','2026-06-01','','x'),
               ('R002','Cũ','','an',3,3,1,1,'Accept','Closed','2025-01-02','','2026-02-01','x');
             INSERT INTO actions(code,risk,title,due,progress,status,updated) VALUES('A001','r001','UPS','2026-01-01',50,'In progress','x'),('A002','R001','Xong','2026-01-01',100,'Done','x'),('A003','R9','?','',0,'Open','x');
             INSERT INTO controls(code,risk,title,kind,effectiveness,tested,evidence,updated) VALUES('C001','R001','Máy phát','Corrective','Not tested','','biên bản','x');"
        ))
        .unwrap();
        (path, c)
    }

    fn line(text: &str, what: &str) -> Vec<i64> {
        let line = text.lines().find(|l| l.starts_with(what)).unwrap_or_else(|| panic!("{what}: {text}"));
        line[what.len()..].split_whitespace().map(|n| n.parse().unwrap()).collect()
    }

    #[test]
    fn the_register_of_grc_dashboard_is_taken_over_once() {
        let folder = std::env::temp_dir().join(format!("sr-ops-grc-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (path, c) = before(&folder);
        // The old program is still open: its last changes stand beside its file.
        assert!(folder.join("grc.db-wal").is_file());
        let modules = [crate::MODULE];
        let mut db = base::db::for_test(&modules);
        let now = base::now();
        for (n, want) in [[2, 2, 0, 0], [2, 0, 2, 0]].into_iter().enumerate() {
            let text = old::take(&mut db, &modules, &path, &folder, now + n as i64, true).unwrap();
            assert_eq!(line(&text, "risks"), want, "{text}");
            assert_eq!(line(&text, "actions")[3], 1);
            assert_eq!(line(&text, "accounts"), [2, 0, 0, 2]);
            assert_eq!(line(&text, "settings")[3], 1);
        }
        let r = crate::Register::load(&Ctx { db: &db, now, lang: Lang::Vi }).unwrap();
        assert_eq!((r.open().count(), r.high(|i| i.after), r.controls, r.proven), (1, 1, 1, 1));
        assert_eq!(r.level((2, 5)), crate::Level::Medium, "the levels came along");
        assert_eq!(r.overdue(crate::register::Due::Action), 1, "one that somebody is doing is still due, a finished one is not");
        let csf: i64 = db.query_row("SELECT csf FROM risk_item WHERE code='R001'", [], |r| r.get(0)).unwrap();
        assert_eq!(csf, 5);
        drop(c);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_number_that_is_used_here_never_joins_two_things() {
        let folder = std::env::temp_dir().join(format!("sr-ops-grc-same-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (path, c) = before(&folder);
        let modules = [crate::MODULE];
        let mut db = base::db::for_test(&modules);
        let mut now = base::now();
        let mut go = |db: &mut Connection| {
            now += 1;
            old::take(db, &modules, &path, &folder, now, true).unwrap()
        };
        let all = |db: &Connection, what: &str| -> Vec<String> {
            db.prepare(what).unwrap().query_map([], |r| r.get(0)).unwrap().collect::<base::rusqlite::Result<_>>().unwrap()
        };
        let actions = "SELECT r.title||': '||a.title FROM risk_action a JOIN risk_item r ON r.id=a.risk ORDER BY a.id";
        db.execute("INSERT INTO risk_item(code,title,il,ii,rl,ri,identified) VALUES('r001','Của phần mềm mới',1,1,1,1,'2026-03-01')", []).unwrap();
        let text = go(&mut db);
        assert_eq!(line(&text, "risks"), [2, 1, 0, 1], "{text}");
        assert!(text.contains(USED) && text.contains("      R001\n"), "{text}");
        assert_eq!((line(&text, "actions"), line(&text, "controls")), (vec![3, 0, 0, 3], vec![1, 0, 0, 1]), "{text}");
        assert!(all(&db, actions).is_empty(), "nothing hangs on the other risk");

        // The number becomes free, so everything comes; then both programs go on by themselves.
        db.execute("UPDATE risk_item SET code='R777' WHERE code='r001'", []).unwrap();
        assert_eq!(line(&go(&mut db), "risks"), [2, 1, 1, 0]);
        assert_eq!(all(&db, actions), ["Mất điện: UPS", "Mất điện: Xong"]);
        c.execute_batch(
            "UPDATE risks SET title='Mất điện lâu' WHERE code='R001'; UPDATE actions SET progress=80 WHERE code='A001';
             INSERT INTO actions(code,risk,title,updated) VALUES('A004','R001','Mới','x'),('A005','R002','Của rủi ro cũ','x');",
        )
        .unwrap();
        let text = go(&mut db);
        assert_eq!(line(&text, "risks"), [2, 0, 1, 1], "{text}");
        assert!(text.contains(CHANGED), "{text}");
        assert_eq!(line(&text, "actions"), [5, 1, 1, 3], "one changed, one stands alone, one waits for its risk: {text}");
        assert_eq!(all(&db, actions).last().unwrap(), "Cũ: Của rủi ro cũ");
        assert_eq!(all(&db, "SELECT title FROM risk_item WHERE code='R001'"), ["Mất điện"]);
        drop(c);
        std::fs::remove_dir_all(folder).unwrap();
    }
}

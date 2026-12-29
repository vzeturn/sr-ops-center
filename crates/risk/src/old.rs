//! The register of grc-dashboard.

use crate::LEVELS;
use base::{
    Result, db,
    old::{Count, Old},
    rusqlite::{Connection, OptionalExtension, params},
};

pub const GRC: Old = Old { product: "grc-dashboard", tables: &["risks", "actions", "controls", "users"], take };

/// In the order of the framework.
const CSF: [&str; 6] = ["Govern", "Identify", "Protect", "Detect", "Respond", "Recover"];

/// "" for a day that was not entered.
fn day(text: String) -> Option<String> {
    let t = text.trim();
    (!t.is_empty()).then(|| t.to_string())
}

fn take(db: &Connection, old: &Connection, _now: i64) -> Result<Vec<Count>> {
    let known = |table: &str, code: &str| -> Result<bool> {
        Ok(db.query_row(&format!("SELECT 1 FROM {table} WHERE code=?1"), [code], |_| Ok(())).optional()?.is_some())
    };
    let mut risks = Count::of("risks", old, "risks")?;
    let mut all = old.prepare(
        "SELECT code,title,description,cause,consequence,domain,area,csf,owner,il,ii,rl,ri,treatment,status,identified,review,closed,ticket FROM risks ORDER BY id",
    )?;
    let mut all = all.query([])?;
    while let Some(r) = all.next()? {
        let text = |i: usize| r.get::<_, String>(i);
        let score = |i: usize| r.get::<_, i64>(i);
        if known("risk_item", &text(0)?)? {
            risks.known += 1;
            continue;
        }
        let csf = text(7)?;
        let status = match text(14)?.as_str() {
            "Closed" => "closed",
            "In treatment" => "treatment",
            "Monitoring" => "watching",
            _ => "open",
        };
        db.execute(
            "INSERT INTO risk_item(code,title,description,cause,consequence,domain,area,csf,owner,il,ii,rl,ri,treatment,status,identified,review,closed,ticket)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)",
            params![
                text(0)?,
                text(1)?,
                text(2)?,
                text(3)?,
                text(4)?,
                text(5)?,
                text(6)?,
                CSF.iter().position(|c| *c == csf).map(|n| n as i64),
                text(8)?,
                score(9)?,
                score(10)?,
                score(11)?,
                score(12)?,
                text(13)?.to_lowercase(),
                status,
                text(15)?.trim(),
                day(text(16)?),
                day(text(17)?),
                text(18)?
            ],
        )?;
        risks.taken += 1;
    }

    let mut actions = Count::of("actions", old, "actions")?;
    let mut all = old.prepare("SELECT code,risk,title,assignee,due,progress,status,notes FROM actions ORDER BY id")?;
    let mut all = all.query([])?;
    while let Some(r) = all.next()? {
        let text = |i: usize| r.get::<_, String>(i);
        if known("risk_action", &text(0)?)? {
            actions.known += 1;
            continue;
        }
        let status = match text(6)?.as_str() {
            "Done" => "done",
            "Cancelled" => "cancelled",
            "In progress" => "doing",
            _ => "open",
        };
        db.execute(
            "INSERT INTO risk_action(code,risk,title,assignee,due,progress,status,notes) SELECT ?1,id,?3,?4,?5,?6,?7,?8 FROM risk_item WHERE code=?2",
            params![text(0)?, text(1)?, text(2)?, text(3)?, day(text(4)?), r.get::<_, i64>(5)?.clamp(0, 100), status, text(7)?],
        )
        .map(|n| if n == 1 { actions.taken += 1 } else { actions.leave(1, "their risk is not there") })?;
    }

    let mut controls = Count::of("controls", old, "controls")?;
    let mut all = old.prepare("SELECT code,risk,title,kind,effectiveness,tested,evidence FROM controls ORDER BY id")?;
    let mut all = all.query([])?;
    while let Some(r) = all.next()? {
        let text = |i: usize| r.get::<_, String>(i);
        if known("risk_control", &text(0)?)? {
            controls.known += 1;
            continue;
        }
        db.execute(
            "INSERT INTO risk_control(code,risk,title,kind,effectiveness,tested,evidence) SELECT ?1,id,?3,?4,?5,?6,?7 FROM risk_item WHERE code=?2",
            params![text(0)?, text(1)?, text(2)?, text(3)?.to_lowercase(), text(4)?.to_lowercase(), day(text(5)?), text(6)?],
        )
        .map(|n| if n == 1 { controls.taken += 1 } else { controls.leave(1, "their risk is not there") })?;
    }

    let mut settings = Count::of("settings", old, "settings")?;
    let mut all = old.prepare("SELECT key,value FROM settings")?;
    let mut all = all.query([])?;
    while let Some(r) = all.next()? {
        let (key, value): (String, String) = (r.get(0)?, r.get(1)?);
        let level = LEVELS.iter().find(|(k, _)| k.strip_prefix("risk.") == Some(key.as_str())).filter(|_| value.trim().parse::<i64>().is_ok());
        match level {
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

    #[test]
    fn the_register_of_grc_dashboard_is_taken_over_once() {
        let folder = std::env::temp_dir().join(format!("sr-ops-grc-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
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
        // The old program is still open: its last changes stand beside its file.
        assert!(folder.join("grc.db-wal").is_file());
        let modules = [crate::MODULE];
        let mut db = base::db::for_test(&modules);
        let now = base::now();
        let line = |text: &str, what: &str| -> Vec<i64> {
            let line = text.lines().find(|l| l.starts_with(what)).unwrap_or_else(|| panic!("{what}: {text}"));
            line[what.len()..].split_whitespace().map(|n| n.parse().unwrap()).collect()
        };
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
}

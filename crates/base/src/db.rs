//! One SQLite file, used by both programs at the same time.

use crate::{Module, Result, bail};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

const BASE: &[&str] = &["
CREATE TABLE base_setting(key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
CREATE TABLE base_site(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, pos INTEGER NOT NULL DEFAULT 0) STRICT;
CREATE TABLE base_zone(id INTEGER PRIMARY KEY, site INTEGER NOT NULL REFERENCES base_site(id), name TEXT NOT NULL, pos INTEGER NOT NULL DEFAULT 0, UNIQUE(site, name)) STRICT;
CREATE TABLE base_asset(
  id INTEGER PRIMARY KEY, zone INTEGER NOT NULL REFERENCES base_zone(id), name TEXT NOT NULL, address TEXT NOT NULL,
  kind TEXT NOT NULL DEFAULT 'device', behind INTEGER REFERENCES base_asset(id) ON DELETE SET NULL,
  critical INTEGER NOT NULL DEFAULT 0, maint_from INTEGER, maint_until INTEGER, created INTEGER NOT NULL,
  removed INTEGER) STRICT;
CREATE INDEX base_asset_zone ON base_asset(zone) WHERE removed IS NULL;
CREATE TABLE base_event(id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, kind TEXT NOT NULL, ref TEXT NOT NULL, data TEXT NOT NULL DEFAULT '{}') STRICT;
CREATE TABLE base_job(name TEXT PRIMARY KEY, cursor INTEGER NOT NULL DEFAULT 0, ran INTEGER, fault TEXT, tries INTEGER NOT NULL DEFAULT 0, next INTEGER NOT NULL DEFAULT 0) STRICT;
CREATE TABLE base_screen(
  id INTEGER PRIMARY KEY, name TEXT NOT NULL, secret BLOB NOT NULL UNIQUE, lang TEXT NOT NULL DEFAULT 'vi', pages TEXT NOT NULL,
  pin TEXT, seconds INTEGER NOT NULL DEFAULT 20, dim_from INTEGER NOT NULL DEFAULT 20, dim_until INTEGER NOT NULL DEFAULT 6,
  created INTEGER NOT NULL, created_by TEXT NOT NULL, withdrawn INTEGER, seen INTEGER) STRICT;
CREATE TABLE base_audit(id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, who TEXT NOT NULL, action TEXT NOT NULL, ref TEXT NOT NULL, detail TEXT NOT NULL DEFAULT '') STRICT;
CREATE TRIGGER base_audit_no_update BEFORE UPDATE ON base_audit BEGIN SELECT RAISE(ABORT, 'the audit log is append-only'); END;
CREATE TRIGGER base_audit_no_delete BEFORE DELETE ON base_audit BEGIN SELECT RAISE(ABORT, 'the audit log is append-only'); END;
", "
ALTER TABLE base_asset ADD COLUMN owner TEXT NOT NULL DEFAULT '';
ALTER TABLE base_asset ADD COLUMN note TEXT NOT NULL DEFAULT '';
ALTER TABLE base_asset ADD COLUMN version INTEGER NOT NULL DEFAULT 1;
CREATE INDEX base_audit_ref ON base_audit(ref);
CREATE TABLE base_grant(id INTEGER PRIMARY KEY, sid TEXT NOT NULL UNIQUE, name TEXT NOT NULL, is_group INTEGER NOT NULL, role INTEGER NOT NULL CHECK(role BETWEEN 1 AND 3), at INTEGER NOT NULL, by TEXT NOT NULL) STRICT;
CREATE TABLE base_key(kind TEXT PRIMARY KEY CHECK(kind IN ('setup','emergency')), digest BLOB NOT NULL, made INTEGER NOT NULL, proven INTEGER) STRICT;
CREATE TABLE base_session(digest BLOB PRIMARY KEY, kind TEXT NOT NULL, began INTEGER NOT NULL, last INTEGER NOT NULL) STRICT, WITHOUT ROWID;
", "
CREATE TABLE base_taken(product TEXT NOT NULL, kind TEXT NOT NULL, key TEXT NOT NULL COLLATE NOCASE, item INTEGER NOT NULL, content BLOB NOT NULL, at INTEGER NOT NULL, PRIMARY KEY(product, kind, key)) STRICT, WITHOUT ROWID;
", "
CREATE TABLE base_key_next(id INTEGER PRIMARY KEY CHECK(id=1), digest BLOB NOT NULL, made INTEGER NOT NULL) STRICT;
", "
ALTER TABLE base_asset ADD COLUMN paused INTEGER;
ALTER TABLE base_asset ADD COLUMN every INTEGER;
ALTER TABLE base_asset ADD COLUMN misses INTEGER;
ALTER TABLE base_asset ADD COLUMN hand INTEGER;
UPDATE base_asset SET hand=maint_until WHERE maint_until IS NOT NULL;
CREATE TABLE base_work(id INTEGER PRIMARY KEY, title TEXT NOT NULL, began INTEGER NOT NULL, until INTEGER NOT NULL, by TEXT NOT NULL, made INTEGER NOT NULL, state INTEGER NOT NULL DEFAULT 0) STRICT;
CREATE INDEX base_work_until ON base_work(until);
CREATE TABLE base_work_asset(work INTEGER NOT NULL REFERENCES base_work(id) ON DELETE CASCADE, asset INTEGER NOT NULL, over INTEGER, PRIMARY KEY(work, asset)) STRICT, WITHOUT ROWID;
"];

/// Opens the file, or creates it, without changing its structure.
pub fn open(path: &Path) -> Result<Connection> {
    let db = Connection::open(path)?;
    prepare(&db)?;
    Ok(db)
}

/// How long a program waits for another one that is writing.
pub const PATIENCE: std::time::Duration = std::time::Duration::from_secs(10);

fn prepare(db: &Connection) -> Result<()> {
    db.busy_timeout(PATIENCE)?;
    db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA temp_store=MEMORY;")?;
    Ok(())
}

/// Brings the structure of the base and of every module up to date, each step in one piece.
pub fn migrate(db: &mut Connection, modules: &[Module]) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS base_step(module TEXT PRIMARY KEY, step INTEGER NOT NULL) STRICT;")?;
    steps(db, "base", BASE)?;
    for m in modules {
        steps(db, m.id, m.migrations)?;
    }
    Ok(())
}

/// How far this program knows the structure of the base and of every module.
pub fn known(modules: &[Module]) -> Vec<(&str, i64)> {
    std::iter::once(("base", BASE.len() as i64)).chain(modules.iter().map(|m| (m.id, m.migrations.len() as i64))).collect()
}

fn steps(db: &mut Connection, module: &str, all: &[&str]) -> Result<()> {
    // Both programs may start together: the write lock is taken before the step is read.
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let done: usize = tx.query_row("SELECT step FROM base_step WHERE module=?1", [module], |r| r.get::<_, i64>(0)).optional()?.unwrap_or(0) as usize;
    if done > all.len() {
        bail!("the data of \"{module}\" comes from a newer version of this program");
    }
    for sql in &all[done..] {
        tx.execute_batch(sql)?;
    }
    tx.execute("INSERT INTO base_step VALUES(?1,?2) ON CONFLICT(module) DO UPDATE SET step=excluded.step", params![module, all.len() as i64])?;
    tx.commit()?;
    Ok(())
}

pub fn setting(db: &Connection, key: &str) -> Result<Option<String>> {
    Ok(db.query_row("SELECT value FROM base_setting WHERE key=?1", [key], |r| r.get(0)).optional()?)
}

pub fn setting_or<T: std::str::FromStr>(db: &Connection, key: &str, otherwise: T) -> Result<T> {
    Ok(setting(db, key)?.and_then(|v| v.parse().ok()).unwrap_or(otherwise))
}

pub fn set(db: &Connection, key: &str, value: &str) -> Result<()> {
    db.execute("INSERT INTO base_setting VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [key, value])?;
    Ok(())
}

pub fn module_on(db: &Connection, id: &str) -> Result<bool> {
    Ok(setting(db, &format!("module.{id}"))?.as_deref() != Some("off"))
}

pub fn audit(db: &Connection, now: i64, who: &str, action: &str, reference: &str, detail: &str) -> Result<()> {
    db.execute("INSERT INTO base_audit(at,who,action,ref,detail) VALUES(?1,?2,?3,?4,?5)", params![now, who, action, reference, detail])?;
    Ok(())
}

/// What the log says about one thing, the newest first: when, who, what was done, and the detail.
pub fn story(db: &Connection, reference: &str, most: i64) -> Result<Vec<(i64, String, String, String)>> {
    Ok(db
        .prepare_cached("SELECT at,who,action,detail FROM base_audit WHERE ref=?1 ORDER BY id DESC LIMIT ?2")?
        .query_map(params![reference, most], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

/// Tells the other modules what happened. They read it with a job of their own and need not know who wrote it.
pub fn event(db: &Connection, now: i64, kind: &str, reference: &str, data: &crate::Value) -> Result<()> {
    db.execute("INSERT INTO base_event(at,kind,ref,data) VALUES(?1,?2,?3,?4)", params![now, kind, reference, data.to_string()])?;
    Ok(())
}

/// A database in memory with everything in place, for tests.
pub fn for_test(modules: &[Module]) -> Connection {
    let mut db = Connection::open_in_memory().expect("memory");
    prepare(&db).expect("pragmas");
    migrate(&mut db, modules).expect("migrations");
    db
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A released step stays as it is, or a database that has it never gets the change.
    #[test]
    fn data_of_the_first_version_is_brought_up_to_date() {
        let mut db = Connection::open_in_memory().unwrap();
        prepare(&db).unwrap();
        db.execute_batch("CREATE TABLE base_step(module TEXT PRIMARY KEY, step INTEGER NOT NULL) STRICT;").unwrap();
        steps(&mut db, "base", &BASE[..1]).unwrap();
        db.execute_batch(
            "INSERT INTO base_site(id,name) VALUES(1,'A'); INSERT INTO base_zone(id,site,name) VALUES(1,1,'Z');
             INSERT INTO base_asset(id,zone,name,address,created) VALUES(7,1,'old','10.0.0.1',5);
             INSERT INTO base_audit(at,who,action,ref) VALUES(5,'t','a','r');",
        )
        .unwrap();
        for _ in 0..2 {
            migrate(&mut db, &[]).unwrap();
            let kept: (String, String, i64) =
                db.query_row("SELECT name,owner||note,version FROM base_asset WHERE id=7", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
            assert_eq!(kept, ("old".into(), String::new(), 1));
        }
        assert!(db.execute("DELETE FROM base_audit", []).is_err(), "the log is still append-only");
        let shape = |db: &Connection| -> Vec<(String, String)> {
            db.prepare("SELECT m.name,group_concat(c.name||c.type||c.\"notnull\"||coalesce(c.dflt_value,''),';') FROM sqlite_schema m JOIN pragma_table_info(m.name) c WHERE m.type='table' GROUP BY m.name ORDER BY m.name")
                .unwrap()
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .map(Result::unwrap)
                .collect()
        };
        assert_eq!(shape(&db), shape(&for_test(&[])), "the same as a new one");
    }
}

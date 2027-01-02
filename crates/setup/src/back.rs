//! The way back: the page only writes down the wish; a short job of the service puts the copy in place.

use base::{
    MINUTE, Module, Result, db,
    rusqlite::{Connection, OptionalExtension, params},
};
use std::path::Path;

/// A wish that the service could not serve in this time is void: too much may have been written since.
pub(crate) const VOID: i64 = 10 * MINUTE;

/// A way back that was asked for and is neither done nor given up.
pub(crate) fn waiting(db: &Connection, now: i64) -> Result<bool> {
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM setup_back WHERE done IS NULL AND fault IS NULL AND at>?1)", [now - VOID], |r| r.get(0))?)
}

pub(crate) fn ask(db: &Connection, now: i64, who: &str, copy: &str) -> Result<()> {
    db.execute("INSERT OR REPLACE INTO setup_back(id,copy,at,who,done,fault) VALUES(1,?1,?2,?3,NULL,NULL)", params![copy, now, who])?;
    db::audit(db, now, who, "setup.back", "setup", copy)
}

/// Somebody asked for the way back: only then do the other jobs have to stand still.
pub(crate) fn due(db: &Connection, _now: i64) -> Result<bool> {
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM setup_back WHERE done IS NULL AND fault IS NULL)", [], |r| r.get(0))?)
}

pub(crate) fn tick(db: &mut Connection, modules: &[Module], now: i64) -> Result<()> {
    let wish: Option<(String, i64, String)> =
        db.query_row("SELECT copy,at,who FROM setup_back WHERE done IS NULL AND fault IS NULL", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
    let Some((copy, at, who)) = wish else { return Ok(()) };
    if now - at > VOID || at - now > VOID {
        db.execute("UPDATE setup_back SET fault='void' WHERE id=1", [])?;
        return db::audit(db, now, "service", "setup.back.void", "setup", &copy);
    }
    // Written into the copy before it is put in place, so that the page knows of it whatever happens after.
    let last = |db: &Connection, kept: &Path| -> Result<()> {
        db.execute("INSERT OR REPLACE INTO setup_back(id,copy,at,who,done,fault) VALUES(1,?1,?2,?3,?4,NULL)", params![copy, at, who, now])?;
        db::audit(db, now, &who, "setup.back.done", "setup", &kept.display().to_string())
    };
    if let Err(e) = base::back::back(db, modules, Path::new(&copy), &who, now, &last) {
        db.execute("UPDATE setup_back SET fault=?1 WHERE id=1", [e.to_string()])?;
        db::audit(db, now, "service", "setup.back.failed", "setup", &e.to_string())?;
    }
    Ok(())
}

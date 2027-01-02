//! The plan of the buildings: where everything stands, with versions, and the live state the map draws.

mod cables;
mod desk;
mod devices;
mod doc;
mod live;
mod store;
#[cfg(test)]
mod tests;
mod types;
mod wall;

pub use desk::current;
pub use devices::{Device, all, device, save, specs};
pub use doc::{Building, Doc, Floor, Place, Room, Spec, check};
pub use store::publish;

use base::{
    HOUR, Module,
    job::{Job, Work},
};

pub const MODULE: Module = Module {
    id: "plan",
    name: ("Sơ đồ", "Map"),
    migrations: &[TABLES],
    wall: Some(wall::PART),
    jobs: &[Job { name: "plan.tidy", every: HOUR, work: Work::Short(tidy) }],
    desk: Some(desk::DESK),
    old: &[],
    carry: None,
};

fn tidy(db: &mut base::rusqlite::Connection, now: i64) -> base::Result<()> {
    store::tidy(db, now)
}

const TABLES: &str = "
CREATE TABLE plan_version(id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, who TEXT NOT NULL, note TEXT NOT NULL, doc TEXT NOT NULL) STRICT;
CREATE TABLE plan_draft(who TEXT PRIMARY KEY, at INTEGER NOT NULL, base INTEGER NOT NULL, rev INTEGER NOT NULL, tab TEXT NOT NULL, doc TEXT NOT NULL) STRICT;
CREATE TABLE plan_gear(
  id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, type TEXT NOT NULL, maker TEXT NOT NULL DEFAULT '', model TEXT NOT NULL DEFAULT '',
  serial TEXT NOT NULL DEFAULT '', height INTEGER NOT NULL DEFAULT 0, units INTEGER NOT NULL DEFAULT 0, host TEXT NOT NULL DEFAULT '',
  virt TEXT NOT NULL DEFAULT '', parent_port TEXT NOT NULL DEFAULT '', owner TEXT NOT NULL DEFAULT '', note TEXT NOT NULL DEFAULT '',
  created INTEGER NOT NULL, removed INTEGER) STRICT;
CREATE UNIQUE INDEX plan_gear_name ON plan_gear(name) WHERE removed IS NULL;
CREATE TABLE plan_more(
  asset INTEGER PRIMARY KEY, type TEXT NOT NULL DEFAULT '', maker TEXT NOT NULL DEFAULT '', model TEXT NOT NULL DEFAULT '',
  serial TEXT NOT NULL DEFAULT '', height INTEGER NOT NULL DEFAULT 0, units INTEGER NOT NULL DEFAULT 0, host TEXT NOT NULL DEFAULT '',
  virt TEXT NOT NULL DEFAULT '', parent_port TEXT NOT NULL DEFAULT '') STRICT;
CREATE TABLE plan_picture(id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, who TEXT NOT NULL, kind TEXT NOT NULL, bytes BLOB NOT NULL) STRICT;
";

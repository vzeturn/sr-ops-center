//! Two lists a person takes in from outside: who holds high rights, reviewed every quarter, and which machines lack
//! patches. The software asks neither the directory nor a machine itself.

pub mod demo;
mod desk;
mod due;
mod patch_page;
mod patches;
mod rights;
mod rights_page;
mod script;
mod sheet;
#[cfg(test)]
mod tests;

use base::{Module, SECOND, job};

pub const MODULE: Module = Module {
    id: "review",
    name: ("Rà soát quyền và bản vá", "Review of rights and patches"),
    migrations: &[TABLES],
    wall: None,
    jobs: &[job::Job { name: "review.due", every: 60 * SECOND, work: job::Work::Short(due::tick) }],
    desk: Some(desk::DESK),
    old: &[],
    carry: None,
};

/// Lists are never changed and never removed: a closed review points at the one it was made on. A member with an empty
/// account says that the group is empty. `key` is group and account in small letters.
const TABLES: &str = "
CREATE TABLE review_list(id INTEGER PRIMARY KEY, at INTEGER NOT NULL, who TEXT NOT NULL) STRICT;
CREATE TABLE review_member(
  list INTEGER NOT NULL REFERENCES review_list(id), key TEXT NOT NULL, grp TEXT NOT NULL, account TEXT NOT NULL,
  name TEXT NOT NULL, enabled INTEGER, seen TEXT NOT NULL, UNIQUE(list,key)) STRICT;
CREATE TABLE review_run(
  id INTEGER PRIMARY KEY, quarter TEXT NOT NULL, opened INTEGER NOT NULL, opened_by TEXT NOT NULL,
  closed INTEGER, closed_by TEXT, list INTEGER REFERENCES review_list(id), control TEXT NOT NULL DEFAULT '') STRICT;
CREATE TABLE review_mark(
  run INTEGER NOT NULL REFERENCES review_run(id), key TEXT NOT NULL, grp TEXT NOT NULL, account TEXT NOT NULL,
  keep INTEGER NOT NULL, reason TEXT NOT NULL, who TEXT NOT NULL, at INTEGER NOT NULL, UNIQUE(run,key)) STRICT;
CREATE TABLE review_task(
  id INTEGER PRIMARY KEY, key TEXT NOT NULL, grp TEXT NOT NULL, account TEXT NOT NULL, reason TEXT NOT NULL,
  run INTEGER NOT NULL REFERENCES review_run(id), opened INTEGER NOT NULL, done INTEGER) STRICT;
CREATE TABLE review_alarm(fault TEXT PRIMARY KEY, kind TEXT NOT NULL, about TEXT NOT NULL) STRICT;
CREATE TABLE review_machine(
  asset INTEGER PRIMARY KEY, machine TEXT NOT NULL, patched TEXT, missing INTEGER, cves TEXT NOT NULL,
  looked TEXT NOT NULL, silent TEXT, at INTEGER NOT NULL) STRICT;
CREATE TABLE review_stranger(
  machine TEXT PRIMARY KEY, missing INTEGER, looked TEXT NOT NULL, at INTEGER NOT NULL) STRICT;
";

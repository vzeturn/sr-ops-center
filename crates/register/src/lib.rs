//! The infrastructure register: what the product has no other place for, the deadlines in it, and the proofs that a
//! backup can be restored.

mod choices;
mod demo;
mod desk;
mod devices;
mod due;
mod form;
mod kinds;
mod restore;
mod share;
mod store;
mod value;

#[cfg(test)]
mod tests;

use base::{Module, SECOND, job};

pub use demo::pretend;
pub use kinds::{Field, KINDS, Kind, Type, kind};
pub use store::{Loose, Many, Put, loose, put};

pub const MODULE: Module = Module {
    id: "register",
    name: ("Sổ hạ tầng", "Infrastructure register"),
    migrations: &[TABLES],
    wall: None,
    jobs: &[job::Job { name: "register.due", every: 60 * SECOND, work: job::Work::Short(due::tick) }],
    desk: Some(desk::DESK),
    old: &[],
    carry: None,
};

/// `key` is the code in small letters. A removed row keeps its place. `register_alarm` holds what was told about a
/// deadline; `register_proof` is never changed and never emptied.
const TABLES: &str = "
CREATE TABLE register_row(
  id INTEGER PRIMARY KEY, kind TEXT NOT NULL, key TEXT NOT NULL, code TEXT NOT NULL, data TEXT NOT NULL,
  device INTEGER, created INTEGER NOT NULL, changed INTEGER NOT NULL, removed INTEGER,
  UNIQUE(kind,key)) STRICT;
CREATE TABLE register_alarm(
  row INTEGER NOT NULL REFERENCES register_row(id), what TEXT NOT NULL, due TEXT NOT NULL, fault TEXT,
  aside INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(row,what)) STRICT;
CREATE TABLE register_proof(
  id INTEGER PRIMARY KEY, backup INTEGER NOT NULL REFERENCES register_row(id), day TEXT NOT NULL, tester TEXT NOT NULL,
  result TEXT NOT NULL, restored TEXT NOT NULL, note TEXT NOT NULL, control TEXT NOT NULL, login TEXT NOT NULL,
  at INTEGER NOT NULL) STRICT;
CREATE INDEX register_proof_backup ON register_proof(backup,day);
";

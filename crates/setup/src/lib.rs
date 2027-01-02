//! Set up from Excel: one workbook fills the buildings, the devices, the register and what watches them.
//! Nothing is written by this module into a table of another one; it calls what their pages call.

mod back;
mod book;
mod desk;
mod devices;
mod known;
mod places;
mod plans;
mod run;
mod watching;

#[cfg(test)]
mod tests;

use base::{Module, SECOND, job};

pub const MODULE: Module = Module {
    id: "setup",
    name: ("Nhập hạ tầng", "Set up from Excel"),
    migrations: &[TABLES],
    wall: None,
    jobs: &[job::Job { name: "setup.back", every: 2 * SECOND, work: job::Work::Alone { due: back::due, work: back::tick } }],
    desk: Some(desk::DESK),
    old: &[],
    carry: Some(back::carry),
};

/// `setup_code` says what a code of the workbook became here. `setup_run` is one import with the copy made
/// before it; `setup_back` holds the one request to go back from an import, and what came of the last one.
const TABLES: &str = "
CREATE TABLE setup_code(sheet TEXT NOT NULL, code TEXT NOT NULL, value TEXT NOT NULL, PRIMARY KEY(sheet,code)) STRICT;
CREATE TABLE setup_run(id INTEGER PRIMARY KEY, at INTEGER NOT NULL, who TEXT NOT NULL, copy TEXT NOT NULL) STRICT;
CREATE TABLE setup_back(id INTEGER PRIMARY KEY, run INTEGER NOT NULL, run_at INTEGER NOT NULL, copy TEXT NOT NULL, at INTEGER NOT NULL, who TEXT NOT NULL,
  done INTEGER, fault TEXT) STRICT;
";

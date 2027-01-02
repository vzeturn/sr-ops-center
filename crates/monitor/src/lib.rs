//! Monitoring with ping alone: which device answers, how fast, and which silent devices are one fault.

mod ask;
mod check;
mod desk;
mod engine;
mod fault;
mod figures;
mod find;
mod find_desk;
mod live;
mod map;
mod old;
mod pages;
mod ping;
mod signals;
mod track;
mod trend;

pub use engine::Pretend;
pub use figures::Mark;
pub use find::{Present, guess, kind_in_list, range, sweep};
pub use live::{Live, Silent, live};
pub use signals::{Hour, Signals, signals};
pub use track::{Answered, answers};

use base::{
    HOUR, MINUTE, Module,
    job::{Job, Work},
    wall::{Page, Part},
};

pub const MODULE: Module = Module {
    id: "monitor",
    name: ("Giám sát", "Monitoring"),
    migrations: &[TABLES, PAST, OF_FAULT, WHY, REST, FINDS, LISTS],
    wall: Some(Part {
        pages: &[
            Page { id: "infra", name: pages::INFRA, usual: true, build: pages::infra },
            Page { id: "links", name: pages::LINKS, usual: true, build: pages::links },
            Page { id: "stable", name: pages::STABLE, usual: true, build: pages::stable },
        ],
        script: include_str!("../static/wall.js"),
        style: include_str!("../static/wall.css"),
        today: Some(pages::today),
        alarm: Some(pages::alarm),
        steps: None,
        seen: Some(pages::seen),
    }),
    jobs: &[
        Job { name: "monitor.ping", every: 0, work: Work::Always(|path, stop| Box::pin(engine::run(path, stop))) },
        Job { name: "monitor.usual", every: 10 * MINUTE, work: Work::Short(figures::learn_usual) },
        // A task of its own: a look waits long for the network and must not hold up the questions to the devices.
        Job { name: "monitor.find", every: 0, work: Work::Always(|path, stop| Box::pin(find::run(path, stop))) },
        Job { name: "monitor.tidy", every: HOUR, work: Work::Short(figures::tidy) },
    ],
    desk: Some(desk::DESK),
    old: &[old::KUMA],
};

/// Settings of this module, with the value when nothing was entered.
pub const EVERY: (&str, i64) = ("monitor.every_seconds", 10);
pub const TARGET: (&str, f64) = ("monitor.target_percent", 99.5);

/// All losses of one fault, without reading every loss there ever was.
const OF_FAULT: &str = "CREATE INDEX monitor_loss_fault ON monitor_loss(fault);";

/// What the program before this one measured. Its reports go on here.
const PAST: &str = "
CREATE TABLE monitor_past(asset INTEGER NOT NULL, began INTEGER NOT NULL, ended INTEGER NOT NULL, status INTEGER NOT NULL, PRIMARY KEY(asset, began)) STRICT, WITHOUT ROWID;
";

/// Why the last look brought no answer, in one word.
const WHY: &str = "ALTER TABLE monitor_state ADD COLUMN why TEXT NOT NULL DEFAULT '';";

/// Time in which a device was not measured because somebody said so: maintenance or a pause.
const REST: &str = "
CREATE TABLE monitor_rest(asset INTEGER NOT NULL, began INTEGER NOT NULL, ended INTEGER, PRIMARY KEY(asset, began)) STRICT, WITHOUT ROWID;
CREATE INDEX monitor_rest_ended ON monitor_rest(ended);
";

/// Looks through a range of addresses and what answered. `asset` is the device of the list it was known as or became.
const FINDS: &str = "
CREATE TABLE monitor_find(
  id INTEGER PRIMARY KEY AUTOINCREMENT, began_by TEXT NOT NULL, range TEXT NOT NULL, asked_at INTEGER NOT NULL, began INTEGER, ended INTEGER,
  total INTEGER NOT NULL, done INTEGER NOT NULL DEFAULT 0, fault TEXT NOT NULL DEFAULT '') STRICT;
CREATE TABLE monitor_found(
  find INTEGER NOT NULL REFERENCES monitor_find(id) ON DELETE CASCADE, ip TEXT NOT NULL, name TEXT NOT NULL, ms REAL, ports TEXT NOT NULL,
  kind TEXT NOT NULL, asset INTEGER, PRIMARY KEY(find, ip)) STRICT, WITHOUT ROWID;
";

/// The addresses of a look that asks a list, with their ports and names.
const LISTS: &str = "ALTER TABLE monitor_find ADD COLUMN targets TEXT NOT NULL DEFAULT '';";

const TABLES: &str = "
CREATE TABLE monitor_state(
  asset INTEGER PRIMARY KEY, address TEXT NOT NULL, up INTEGER, since INTEGER, last_at INTEGER, last_ms REAL,
  first_up INTEGER, usual_ms REAL, slow_since INTEGER) STRICT;
CREATE TABLE monitor_minute(minute INTEGER NOT NULL, asset INTEGER NOT NULL, sent INTEGER NOT NULL, lost INTEGER NOT NULL, avg_ms REAL, max_ms REAL, PRIMARY KEY(minute, asset)) STRICT, WITHOUT ROWID;
CREATE TABLE monitor_hour(hour INTEGER NOT NULL, asset INTEGER NOT NULL, sent INTEGER NOT NULL, lost INTEGER NOT NULL, avg_ms REAL, max_ms REAL, PRIMARY KEY(hour, asset)) STRICT, WITHOUT ROWID;
CREATE TABLE monitor_fault(id INTEGER PRIMARY KEY, began INTEGER NOT NULL, ended INTEGER, front INTEGER, major INTEGER NOT NULL DEFAULT 0, place TEXT NOT NULL, devices INTEGER NOT NULL) STRICT;
CREATE INDEX monitor_fault_began ON monitor_fault(began);
CREATE TABLE monitor_fault_zone(fault INTEGER NOT NULL REFERENCES monitor_fault(id) ON DELETE CASCADE, zone INTEGER NOT NULL, PRIMARY KEY(fault, zone)) STRICT, WITHOUT ROWID;
CREATE TABLE monitor_loss(id INTEGER PRIMARY KEY, asset INTEGER NOT NULL, fault INTEGER NOT NULL REFERENCES monitor_fault(id), began INTEGER NOT NULL, ended INTEGER) STRICT;
CREATE INDEX monitor_loss_open ON monitor_loss(asset) WHERE ended IS NULL;
CREATE INDEX monitor_loss_began ON monitor_loss(began);
CREATE TABLE monitor_run(id INTEGER PRIMARY KEY, began INTEGER NOT NULL, ended INTEGER NOT NULL) STRICT;
";

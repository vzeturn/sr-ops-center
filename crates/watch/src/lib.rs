//! What network devices say (syslog) and what Windows writes in its event log, and the few of it that is worth an
//! incident.

mod demo;
mod desk;
mod eventlog;
mod parse;
mod receive;
mod rules;
mod store;
mod winevent;
#[cfg(windows)]
mod winlog;

#[cfg(test)]
mod tests;

pub use demo::pretend;

use base::{Module, SECOND, job::Job, job::Work};

const TABLES: &str = "
CREATE TABLE watch_msg(id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, ip TEXT NOT NULL, asset INTEGER NOT NULL,
  severity INTEGER, app TEXT NOT NULL, text TEXT NOT NULL) STRICT;
CREATE INDEX watch_msg_at ON watch_msg(at);
CREATE INDEX watch_msg_asset ON watch_msg(asset, id);
CREATE TABLE watch_hit(rule TEXT NOT NULL, asset INTEGER NOT NULL, who TEXT NOT NULL, at INTEGER NOT NULL) STRICT;
CREATE INDEX watch_hit_of ON watch_hit(rule, asset, who, at);
CREATE TABLE watch_open(id INTEGER PRIMARY KEY AUTOINCREMENT, rule TEXT NOT NULL, asset INTEGER NOT NULL, began INTEGER NOT NULL,
  last INTEGER NOT NULL, fault TEXT, UNIQUE(rule, asset)) STRICT;
CREATE TABLE watch_rule(id TEXT PRIMARY KEY, active INTEGER NOT NULL, threshold INTEGER NOT NULL) STRICT;
CREATE TABLE watch_sender(ip TEXT PRIMARY KEY, n INTEGER NOT NULL, first INTEGER NOT NULL, last INTEGER NOT NULL) STRICT;
CREATE TABLE watch_count(key TEXT PRIMARY KEY, n INTEGER NOT NULL) STRICT;
";

const CHANNELS: &str = "
CREATE TABLE watch_channel(name TEXT PRIMARY KEY, bookmark TEXT, since INTEGER NOT NULL, problem TEXT NOT NULL,
  checked INTEGER NOT NULL) STRICT;
";

pub const MODULE: Module = Module {
    id: "watch",
    name: ("Nghe ngóng mạng", "Network watch"),
    migrations: &[TABLES, CHANNELS],
    wall: None,
    jobs: &[
        Job { name: "watch.syslog", every: 5 * SECOND, work: Work::Always(|path, stop| Box::pin(receive::run(path, stop))) },
        Job { name: "watch.tidy", every: 10 * SECOND, work: Work::Short(store::tick) },
        Job { name: "watch.eventlog", every: 10 * SECOND, work: Work::Short(eventlog::job) },
    ],
    desk: Some(desk::DESK),
    old: &[],
    carry: None,
};

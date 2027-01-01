//! What network devices say (syslog), the few messages that are worth an incident, and devices that nobody entered.

mod demo;
mod desk;
mod parse;
mod receive;
mod rules;
mod seen;
mod store;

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
CREATE TABLE watch_new(ip TEXT PRIMARY KEY, name TEXT NOT NULL, ports TEXT NOT NULL, kind TEXT NOT NULL, first INTEGER NOT NULL,
  last INTEGER NOT NULL, state INTEGER NOT NULL DEFAULT 0, by TEXT, fault TEXT) STRICT;
";

pub const MODULE: Module = Module {
    id: "watch",
    name: ("Nghe ngóng mạng", "Network watch"),
    migrations: &[TABLES],
    wall: None,
    jobs: &[
        Job { name: "watch.syslog", every: 5 * SECOND, work: Work::Always(|path, stop| Box::pin(receive::run(path, stop))) },
        Job { name: "watch.tidy", every: 10 * SECOND, work: Work::Short(store::tick) },
        Job { name: "watch.unknown", every: 60 * SECOND, work: Work::Always(|path, stop| Box::pin(seen::run(path, stop))) },
    ],
    desk: Some(desk::DESK),
    old: &[],
};

//! Risks, the actions and controls that belong to them, and proposals to change a level.

mod book;
mod desk;
mod old;
mod pages;
mod proof;
mod register;

use base::{
    Module, SECOND, job,
    wall::{Page, Part},
};
pub use book::{By, Fault, Outcome, import_sheets};
pub use register::{Level, Register};

pub const MODULE: Module = Module {
    id: "risk",
    name: ("Rủi ro", "Risks"),
    migrations: &[TABLES, WAS],
    wall: Some(Part {
        pages: &[
            Page { id: "risk", name: pages::RISK, usual: true, build: pages::risk },
            Page { id: "nist", name: pages::NIST, usual: false, build: pages::nist },
            Page { id: "before", name: pages::BEFORE, usual: false, build: pages::before },
        ],
        script: include_str!("../static/wall.js"),
        style: include_str!("../static/wall.css"),
        today: Some(pages::today),
        alarm: None,
        steps: None,
        seen: None,
    }),
    jobs: &[job::Job { name: "risk.proof", every: 60 * SECOND, work: job::Work::Short(proof::tick) }],
    desk: Some(desk::DESK),
    old: &[old::GRC],
    carry: None,
};

/// The product of likelihood and impact from which a risk is medium, high or critical.
pub const LEVELS: [(&str, i64); 3] = [("risk.medium_from", 5), ("risk.high_from", 10), ("risk.critical_from", 20)];

/// Days are texts like "2026-12-28". Likelihood and impact before (i) and after (r) controls.
const TABLES: &str = "
CREATE TABLE risk_item(
  id INTEGER PRIMARY KEY, code TEXT NOT NULL UNIQUE COLLATE NOCASE, title TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '', cause TEXT NOT NULL DEFAULT '', consequence TEXT NOT NULL DEFAULT '', domain TEXT NOT NULL DEFAULT '', area TEXT NOT NULL DEFAULT '',
  csf INTEGER CHECK(csf BETWEEN 0 AND 5), owner TEXT NOT NULL DEFAULT '',
  il INTEGER NOT NULL CHECK(il BETWEEN 1 AND 5), ii INTEGER NOT NULL CHECK(ii BETWEEN 1 AND 5),
  rl INTEGER NOT NULL CHECK(rl BETWEEN 1 AND 5), ri INTEGER NOT NULL CHECK(ri BETWEEN 1 AND 5),
  treatment TEXT NOT NULL DEFAULT '', status TEXT NOT NULL DEFAULT 'open', identified TEXT NOT NULL, review TEXT, closed TEXT, ticket TEXT NOT NULL DEFAULT '') STRICT;
CREATE TABLE risk_action(
  id INTEGER PRIMARY KEY, code TEXT NOT NULL UNIQUE COLLATE NOCASE, risk INTEGER NOT NULL REFERENCES risk_item(id), title TEXT NOT NULL,
  assignee TEXT NOT NULL DEFAULT '', due TEXT, progress INTEGER NOT NULL DEFAULT 0 CHECK(progress BETWEEN 0 AND 100), status TEXT NOT NULL DEFAULT 'open', notes TEXT NOT NULL DEFAULT '') STRICT;
CREATE INDEX risk_action_risk ON risk_action(risk);
CREATE TABLE risk_control(
  id INTEGER PRIMARY KEY, code TEXT NOT NULL UNIQUE COLLATE NOCASE, risk INTEGER NOT NULL REFERENCES risk_item(id), title TEXT NOT NULL,
  kind TEXT NOT NULL DEFAULT '', effectiveness TEXT NOT NULL DEFAULT '', tested TEXT, evidence TEXT NOT NULL DEFAULT '') STRICT;
CREATE INDEX risk_control_risk ON risk_control(risk);
CREATE TABLE risk_proposal(
  id INTEGER PRIMARY KEY, risk INTEGER NOT NULL REFERENCES risk_item(id), rl INTEGER NOT NULL CHECK(rl BETWEEN 1 AND 5), ri INTEGER NOT NULL CHECK(ri BETWEEN 1 AND 5),
  reason TEXT NOT NULL, at INTEGER NOT NULL, by TEXT NOT NULL, decided INTEGER, accepted INTEGER, decided_by TEXT) STRICT;
CREATE INDEX risk_proposal_risk ON risk_proposal(risk) WHERE decided IS NULL;
";

/// The level that the person who proposes another one had before their eyes.
const WAS: &str = "
ALTER TABLE risk_proposal ADD COLUMN was_rl INTEGER;
ALTER TABLE risk_proposal ADD COLUMN was_ri INTEGER;
";

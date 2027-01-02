//! The base every module stands on. It holds a list of descriptions and knows no module by name.

mod arrange;
pub mod asset;
mod auditor;
pub mod back;
mod brand;
pub mod copy;
pub mod db;
pub mod demo;
pub mod desk;
mod door;
pub mod html;
pub mod job;
pub mod net;
pub mod old;
mod pages;
pub mod park;
pub mod place;
pub mod screen;
pub mod secret;
pub mod text;
mod traffic;
pub mod user;
pub mod wall;
pub mod web;
pub mod work;

pub use anyhow::{Error, Result, anyhow, bail};
pub use desk::refuse;
pub use rusqlite;
pub use serde_json::{self, Value, json};
pub use text::Lang;

use rusqlite::Connection;

/// Name of the product; the working name stands in this one place.
pub const PRODUCT: &str = "SR Ops Center";

/// What a module hands to the base. A field that a module does not need stays `None` or empty.
pub struct Module {
    /// Short name; the tables of the module start with it.
    pub id: &'static str,
    /// Vietnamese and English.
    pub name: (&'static str, &'static str),
    /// One SQL text per step. A step that was released is never changed.
    pub migrations: &'static [&'static str],
    pub wall: Option<wall::Part>,
    pub jobs: &'static [job::Job],
    /// Its pages in the working part; `None` if it has none.
    pub desk: Option<desk::Part>,
    /// What it takes over from products this one replaces.
    pub old: &'static [old::Old],
    /// What stays as it is now when somebody goes back to a copy: what was removed or switched off, and the keys. The tables of the
    /// copy are in `main`, those of now in `present`. Called in one transaction, with the time.
    pub carry: Option<fn(&Connection, i64) -> Result<()>>,
}

/// What a page or a job is called with: one moment and one state of the data for everything it asks.
pub struct Ctx<'a> {
    pub db: &'a Connection,
    pub now: i64,
    pub lang: Lang,
}

/// Milliseconds since 1970.
pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

pub const SECOND: i64 = 1000;
pub const MINUTE: i64 = 60 * SECOND;
pub const HOUR: i64 = 60 * MINUTE;
pub const DAY: i64 = 24 * HOUR;

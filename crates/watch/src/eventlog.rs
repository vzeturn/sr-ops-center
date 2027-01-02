//! Windows Event Log: which channels, from where on, and what becomes of the events. The reading itself is in `winlog`,
//! only on Windows; a turn takes it as a function, so the rules of a turn are tried on every system.

use crate::{
    store::{self, Heard},
    winevent,
};
use base::{
    HOUR, Result, db, park,
    rusqlite::{Connection, TransactionBehavior, params},
};

pub const ON: &str = "watch.events";
pub const CHANNELS: &str = "watch.channels";
pub const USUAL_CHANNELS: &str = "ForwardedEvents, Security, Application";
/// So many events are read in one turn, over all channels.
pub const MOST: usize = 500;
const MOST_CHANNELS: usize = 10;

/// Puts the account of the service into "Event Log Readers". A person runs it; the software changes no rights.
pub const GRANT: &str = r"Add-LocalGroupMember -SID 'S-1-5-32-573' -Member 'NT SERVICE\SROpsCenter'";

#[cfg_attr(not(windows), allow(dead_code))]
pub struct Batch {
    /// Each event as XML.
    pub events: Vec<String>,
    /// Where to go on next time; none if nothing was read.
    pub bookmark: Option<String>,
}

#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, PartialEq)]
pub enum Fail {
    Denied,
    Missing,
    Other(u32),
}

#[cfg(windows)]
use crate::winlog::read;

#[cfg(not(windows))]
fn read(_: &str, _: Option<&str>, _: i64, _: usize) -> std::result::Result<Batch, Fail> {
    Err(Fail::Other(0))
}

/// The names in the setting, or nothing if one of them is no name of a channel.
pub fn channels(text: &str) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for name in text.split([',', ';']).map(str::trim).filter(|n| !n.is_empty()) {
        if name.len() > 200 || !name.chars().all(|c| c.is_ascii_alphanumeric() || " -_/.".contains(c)) {
            return None;
        }
        if !out.iter().any(|o| o.eq_ignore_ascii_case(name)) {
            out.push(name.to_string());
        }
    }
    (1..=MOST_CHANNELS).contains(&out.len()).then_some(out)
}

/// The device that a computer name means: by name, then by address, whole and then without the domain. Two of one name
/// mean nobody.
fn device(all: &[(i64, String, String)], computer: &str) -> Option<i64> {
    let full = computer.to_lowercase();
    let short = full.split('.').next().unwrap_or("").to_string();
    for want in [&full, &short] {
        for by_name in [true, false] {
            let mut found = all.iter().filter(|a| {
                if by_name { a.1 == *want } else { a.2 == *want || a.2.parse::<std::net::IpAddr>().is_err() && a.2.split('.').next() == Some(want) }
            });
            match (found.next(), found.next()) {
                (Some(one), None) => return Some(one.0),
                (Some(_), Some(_)) => return None,
                _ => {}
            }
        }
    }
    None
}

/// The events of one channel are written together with the place to go on from: all of it or nothing.
fn keep(db: &mut Connection, now: i64, channel: &str, batch: &Batch) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let devices: Vec<(i64, String, String)> = tx
        .prepare("SELECT id,name,address FROM base_asset WHERE removed IS NULL")?
        .query_map([], |r| Ok((r.get(0)?, r.get::<_, String>(1)?.to_lowercase(), park::host(&r.get::<_, String>(2)?))))?
        .collect::<std::result::Result<_, _>>()?;
    let mut strange: Vec<(String, u64)> = Vec::new();
    for event in batch.events.iter().filter_map(|xml| winevent::tell(xml, now)) {
        let Some(asset) = device(&devices, &event.computer) else {
            match strange.iter_mut().find(|s| s.0 == event.computer) {
                Some(s) => s.1 += 1,
                None => strange.push((event.computer, 1)),
            }
            continue;
        };
        store::hear(&tx, &Heard { at: event.at, ip: event.computer, asset, message: event.message, event: Some((event.told, now)) })?;
    }
    store::strangers(&tx, now, &strange)?;
    tx.execute("UPDATE watch_channel SET bookmark=COALESCE(?2,bookmark), problem='', checked=?3 WHERE name=?1", params![channel, batch.bookmark, now])?;
    Ok(tx.commit()?)
}

/// One turn over all channels. `read` is given the channel, the bookmark, the oldest time wanted while there is no
/// bookmark, and how many events at most.
pub fn turn(db: &mut Connection, now: i64, read: impl Fn(&str, Option<&str>, i64, usize) -> std::result::Result<Batch, Fail>) -> Result<()> {
    // Switched off, nothing is read and no place is remembered: switched on again, it starts with the last hour.
    if db::setting(db, ON)?.as_deref() != Some("on") {
        db.execute("DELETE FROM watch_channel", [])?;
        return Ok(());
    }
    let names = db::setting(db, CHANNELS)?.and_then(|t| channels(&t)).or_else(|| channels(USUAL_CHANNELS)).unwrap_or_default();
    let kept: Vec<String> = db.prepare("SELECT name FROM watch_channel")?.query_map([], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
    for old in kept.iter().filter(|k| !names.contains(k)) {
        db.execute("DELETE FROM watch_channel WHERE name=?1", [old])?;
    }
    let mut left = MOST;
    for (i, name) in names.iter().enumerate() {
        db.execute("INSERT OR IGNORE INTO watch_channel(name,since,problem,checked) VALUES(?1,?2,'',?3)", params![name, now - HOUR, now])?;
        let (bookmark, since): (Option<String>, i64) =
            db.query_row("SELECT bookmark,since FROM watch_channel WHERE name=?1", [name], |r| Ok((r.get(0)?, r.get(1)?)))?;
        // What one channel does not use is there for the next ones.
        let share = left / (names.len() - i);
        match read(name, bookmark.as_deref(), since, share) {
            Ok(batch) => {
                left -= batch.events.len().min(share);
                keep(db, now, name, &batch)?;
            }
            // One channel that cannot be read does not stop the others.
            Err(fail) => {
                let problem = match fail {
                    Fail::Denied => "denied".to_string(),
                    Fail::Missing => "missing".to_string(),
                    Fail::Other(code) => code.to_string(),
                };
                db.execute("UPDATE watch_channel SET problem=?2, checked=?3 WHERE name=?1", params![name, problem, now])?;
            }
        }
    }
    Ok(())
}

pub fn job(db: &mut Connection, now: i64) -> Result<()> {
    if cfg!(windows) { turn(db, now, read) } else { Ok(()) }
}

//! When every device answered and when not, as kuma-dash wrote it down. The reports by month go on from there.

use base::{
    Result, SECOND,
    old::{Count, Old},
    rusqlite::{Connection, OptionalExtension, params},
};
use std::{cmp::Reverse, collections::BTreeMap};

pub const KUMA: Old = Old { product: "kuma-dash", tables: &["events", "latency", "meta"], take };

/// The state of Uptime Kuma for "does not answer". 1 is "answers"; the others say that nothing was measured.
pub const DOWN: i64 = 0;
/// The state that kuma-dash wrote down when a monitor was no longer there.
const GONE: i64 = 255;

struct Change {
    monitor: String,
    name: String,
    status: i64,
    at: i64,
}

#[derive(Clone, Copy)]
struct Span {
    began: i64,
    ended: i64,
    status: i64,
}

/// Puts the time of one device in the place of what is there for the same time, so no moment ever counts twice.
/// Gives back how many of them were there already.
fn keep(db: &Connection, device: i64, mut new: Vec<Span>) -> Result<i64> {
    let Some((first, end)) = new.first().map(|s| s.began).zip(new.iter().map(|s| s.ended).max()) else { return Ok(0) };
    let old: Vec<Span> = db
        .prepare_cached("SELECT began,ended,status FROM monitor_past WHERE asset=?1 AND (ended>?2 OR began>=?2) AND began<=?3 ORDER BY began")?
        .query_map([device, first, end], |r| Ok(Span { began: r.get(0)?, ended: r.get(1)?, status: r.get(2)? }))?
        .collect::<base::rusqlite::Result<_>>()?;
    let known = new.iter().filter(|n| old.iter().any(|o| o.began == n.began)).count() as i64;
    db.prepare_cached("DELETE FROM monitor_past WHERE asset=?1 AND (ended>?2 OR began>=?2) AND began<=?3")?.execute([device, first, end])?;
    // What reaches out at either side stays: an older copy knows less about the end, a younger one less about the beginning.
    if let Some(o) = old.first().filter(|o| o.began < first) {
        new.push(Span { ended: first, ..*o });
    }
    if let Some(o) = old.last().filter(|o| o.ended > end) {
        match new.iter_mut().filter(|n| n.ended == end).max_by_key(|n| n.began).filter(|n| n.status == o.status) {
            Some(n) => n.ended = o.ended,
            None => new.push(Span { began: end, ..*o }),
        }
    }
    for s in new {
        // Two changes in one second: the later one counts.
        db.prepare_cached(
            "INSERT INTO monitor_past(asset,began,ended,status) VALUES(?1,?2,?3,?4) ON CONFLICT(asset,began) DO UPDATE SET ended=excluded.ended,status=excluded.status",
        )?
        .execute(params![device, s.began, s.ended, s.status])?;
    }
    Ok(known)
}

fn take(db: &Connection, old: &Connection, now: i64) -> Result<Vec<Count>> {
    let mut count = Count::of("changes of state", old, "events")?;
    let all: Vec<Change> = old
        .prepare("SELECT monitor_id,name,status,ts FROM events ORDER BY monitor_id,ts,id")?
        .query_map([], |r| Ok(Change { monitor: r.get(0)?, name: r.get(1)?, status: r.get(2)?, at: r.get::<_, i64>(3)? * SECOND }))?
        .collect::<base::rusqlite::Result<_>>()?;
    // After the last look of the old program nobody knows anything.
    let last: Option<i64> = old.query_row("SELECT v FROM meta WHERE k='last_poll'", [], |r| r.get(0)).optional()?;
    let last = last.map_or(0, |t| t * SECOND).min(now);
    // Uptime Kuma gives a device that was deleted and added again a new number, so one device may have several groups.
    let mut devices: BTreeMap<i64, Vec<&[Change]>> = BTreeMap::new();
    for group in all.chunk_by(|a, b| a.monitor == b.monitor) {
        let device: Vec<i64> = db
            .prepare_cached("SELECT id FROM base_asset WHERE removed IS NULL AND name=?1 COLLATE NOCASE LIMIT 2")?
            .query_map([group[group.len() - 1].name.trim()], |r| r.get(0))?
            .collect::<base::rusqlite::Result<_>>()?;
        match device[..] {
            [device] => devices.entry(device).or_default().push(group),
            _ => count.leave(group.len() as i64, "the device is not here. Take over the devices from Uptime Kuma first, then run this again"),
        }
    }
    for (device, mut groups) in devices {
        // The one that is still watched counts from its beginning on, before that the one before it.
        groups.sort_by_key(|g| Reverse((g[g.len() - 1].status != GONE, g[g.len() - 1].at)));
        let mut spans: Vec<Span> = Vec::new();
        let mut until = i64::MAX;
        for group in groups {
            let before = group.iter().take_while(|e| e.at < until).count();
            count.leave((group.len() - before) as i64, "another monitor of the same device was there at that time and counts");
            for (i, e) in group[..before].iter().enumerate() {
                let end = group.get(i + 1).map_or(last, |n| n.at).min(until).max(e.at);
                spans.push(Span { began: e.at, ended: end, status: e.status });
            }
            until = until.min(group[0].at);
        }
        spans.sort_by_key(|s| s.began);
        let there = spans.len();
        let known = keep(db, device, spans)?;
        count.known += known;
        count.taken += there as i64 - known;
    }
    Ok(vec![count])
}

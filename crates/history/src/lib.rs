//! How each reading of a device went: one row an hour for two weeks and one a day for three years, and from the days the
//! date on which something runs out. It asks no device: it keeps what `connect` and `monitor` have read.

mod demo;
mod desk;
mod forecast;
#[cfg(test)]
mod tests;

pub use demo::pretend;
pub use forecast::{Forecast, Outcome, forecast};

use base::{
    DAY, HOUR, MINUTE, Module, Result, asset,
    job::{Job, Work},
    rusqlite::{Connection, OptionalExtension, params},
};
use connect::Figure;
use std::collections::HashMap;

pub const MODULE: Module = Module {
    id: "history",
    name: ("Lịch sử và dự báo", "History and forecast"),
    migrations: &[TABLES],
    wall: None,
    jobs: &[Job { name: "history.keep", every: 5 * MINUTE, work: Work::Short(keep) }],
    desk: Some(desk::DESK),
    old: &[],
    carry: None,
};

/// A device is known by its connection and key: its row in `connect` may be used again by another one.
const TABLES: &str = "
CREATE TABLE history_part(
  id INTEGER PRIMARY KEY AUTOINCREMENT, link INTEGER NOT NULL, key TEXT NOT NULL, measure TEXT NOT NULL, part TEXT NOT NULL,
  thing INTEGER NOT NULL, device TEXT NOT NULL, unit TEXT NOT NULL, at INTEGER NOT NULL, value REAL NOT NULL, UNIQUE(link,key,measure,part)) STRICT;
CREATE TABLE history_hour(
  part INTEGER NOT NULL REFERENCES history_part(id) ON DELETE CASCADE, at INTEGER NOT NULL, n INTEGER NOT NULL,
  least REAL NOT NULL, mean REAL NOT NULL, most REAL NOT NULL, last REAL NOT NULL, PRIMARY KEY(part,at)) STRICT, WITHOUT ROWID;
CREATE INDEX history_hour_at ON history_hour(at);
CREATE TABLE history_day(
  part INTEGER NOT NULL REFERENCES history_part(id) ON DELETE CASCADE, at INTEGER NOT NULL, n INTEGER NOT NULL,
  least REAL NOT NULL, mean REAL NOT NULL, most REAL NOT NULL, last REAL NOT NULL, PRIMARY KEY(part,at)) STRICT, WITHOUT ROWID;
CREATE INDEX history_day_at ON history_day(at);
";

const HOURS_KEPT: i64 = 14 * DAY;
const DAYS_KEPT: i64 = 3 * 365 * DAY;
/// How far back answer times are looked for; longer than the time between two runs.
const ANSWERS: i64 = 15 * MINUTE;

/// Keeps one reading. One that is not newer than the last of its part is the same one again.
fn store(db: &Connection, f: &Figure) -> Result<()> {
    let had: Option<(i64, i64)> = db
        .prepare_cached("SELECT id,at FROM history_part WHERE link=?1 AND key=?2 AND measure=?3 AND part=?4")?
        .query_row(params![f.link, f.key, f.measure, f.part], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let id = match had {
        Some((_, at)) if at >= f.at => return Ok(()),
        Some((id, _)) => {
            db.prepare_cached("UPDATE history_part SET thing=?2,device=?3,at=?4,value=?5 WHERE id=?1")?
                .execute(params![id, f.thing, f.device, f.at, f.value])?;
            id
        }
        None => {
            db.prepare_cached("INSERT INTO history_part(link,key,measure,part,thing,device,unit,at,value) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)")?
                .execute(params![f.link, f.key, f.measure, f.part, f.thing, f.device, f.unit, f.at, f.value])?;
            db.last_insert_rowid()
        }
    };
    for (table, long) in [("history_hour", HOUR), ("history_day", DAY)] {
        add(db, table, id, f.at - f.at.rem_euclid(long), f.value)?;
    }
    Ok(())
}

/// One more value in the row of an hour or a day.
fn add(db: &Connection, table: &str, part: i64, at: i64, value: f64) -> Result<()> {
    db.prepare_cached(&format!(
        "INSERT INTO {table}(part,at,n,least,mean,most,last) VALUES(?1,?2,1,?3,?3,?3,?3)
         ON CONFLICT(part,at) DO UPDATE SET mean=(mean*n+excluded.mean)/(n+1),n=n+1,least=MIN(least,excluded.least),most=MAX(most,excluded.most),last=excluded.last"
    ))?
    .execute(params![part, at, value])?;
    Ok(())
}

fn host(address: &str) -> Option<&str> {
    match asset::way(address)? {
        asset::Way::Ping(h) | asset::Way::Port { host: h, .. } | asset::Way::Web { host: h, .. } => Some(h),
    }
}

/// The job: writes down what is new and lets go of what is old.
fn keep(db: &mut Connection, now: i64) -> Result<()> {
    let tx = db.transaction_with_behavior(base::rusqlite::TransactionBehavior::Immediate)?;
    let all = connect::figures(&tx, now)?;
    for f in &all {
        store(&tx, f)?;
    }
    // Answer times belong to the device that has the same address.
    let things: HashMap<&str, &Figure> = all.iter().filter(|f| !f.address.is_empty()).map(|f| (f.address.as_str(), f)).collect();
    for a in monitor::answers(&tx, now - ANSWERS, now)? {
        let Some(of) = host(&a.address).and_then(|h| things.get(h)) else { continue };
        for (measure, value, unit) in [("ping", a.ms, "ms"), ("loss", a.loss, "%")] {
            store(&tx, &Figure { measure, part: String::new(), value, unit, at: a.minute, ..(*of).clone() })?;
        }
    }
    tidy(&tx, now)?;
    Ok(tx.commit()?)
}

fn tidy(db: &Connection, now: i64) -> Result<()> {
    db.execute("DELETE FROM history_hour WHERE at<?1", [now - HOURS_KEPT])?;
    db.execute("DELETE FROM history_day WHERE at<?1", [now - DAYS_KEPT])?;
    db.execute("DELETE FROM history_part WHERE at<?1", [now - DAYS_KEPT])?;
    Ok(())
}

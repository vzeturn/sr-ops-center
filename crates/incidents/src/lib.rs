//! Incidents and response: opens an incident for every fault that is reported, and keeps who did what and when.

mod pages;

use base::{
    Ctx, MINUTE, Module, Result, SECOND, db,
    job::{self, Event, Job, Work},
    rusqlite::{Connection, OptionalExtension, params},
    wall::{Page, Part},
};

pub const MODULE: Module = Module {
    id: "incidents",
    name: ("Sự cố", "Incidents"),
    migrations: &[TABLES],
    wall: Some(Part {
        pages: &[Page { id: "response", name: pages::NAME, usual: true, build: pages::response }],
        script: include_str!("../static/wall.js"),
        style: include_str!("../static/wall.css"),
        today: Some(pages::today),
        alarm: None,
        steps: Some(pages::steps),
        seen: None,
    }),
    jobs: &[Job { name: "incidents.read", every: 2 * SECOND, work: Work::Short(read) }],
    desk: None,
};

/// Minutes until somebody has taken an incident and until it is over, from the most urgent to the least.
pub const LIMITS: (&str, &str) = ("incidents.limits", "15:240,30:480,240:1440");

const TABLES: &str = "
CREATE TABLE incidents_case(
  id INTEGER PRIMARY KEY, ref TEXT UNIQUE, place TEXT NOT NULL, severity INTEGER NOT NULL CHECK(severity BETWEEN 1 AND 3), began INTEGER NOT NULL,
  taken INTEGER, taken_by TEXT, told INTEGER, told_by TEXT, ended INTEGER, joined TEXT) STRICT;
CREATE INDEX incidents_case_began ON incidents_case(began);
CREATE INDEX incidents_case_open ON incidents_case(id) WHERE ended IS NULL;
";

pub const URGENT: i64 = 1;
pub const HIGH: i64 = 2;
pub const NORMAL: i64 = 3;

fn read(db: &mut Connection, _now: i64) -> Result<()> {
    job::events(db, "incidents.read", on_event)
}

/// An incident follows the fault it stands for. An event of a fault that began before this module was there changes nothing.
fn on_event(db: &Connection, e: &Event) -> Result<()> {
    let number = |key: &str| e.data[key].as_i64().unwrap_or(e.at);
    let severity = match (e.data["everything"].as_bool(), e.data["major"].as_bool()) {
        (Some(true), _) => URGENT,
        (_, Some(true)) => HIGH,
        _ => NORMAL,
    };
    let place = e.data["place"].as_str().unwrap_or("");
    match e.kind.as_str() {
        "fault.began" => {
            db.execute(
                "INSERT OR IGNORE INTO incidents_case(ref,place,severity,began) VALUES(?1,?2,?3,?4)",
                params![e.reference, place, severity, number("began")],
            )?;
        }
        "fault.major" => {
            db.execute("UPDATE incidents_case SET severity=MIN(severity,?2),place=?3 WHERE ref=?1", params![e.reference, severity.min(HIGH), place])?;
        }
        "fault.joined" => {
            let into = e.data["into"].as_str().unwrap_or("");
            // What people did for one of them was done for both.
            db.execute(
                "UPDATE incidents_case AS a SET began=MIN(a.began,b.began), severity=MIN(a.severity,b.severity),
                   taken_by=CASE WHEN a.taken IS NULL THEN b.taken_by ELSE a.taken_by END, taken=COALESCE(a.taken,b.taken),
                   told_by=CASE WHEN a.told IS NULL THEN b.told_by ELSE a.told_by END, told=COALESCE(a.told,b.told)
                 FROM incidents_case AS b WHERE a.ref=?1 AND b.ref=?2",
                params![into, e.reference],
            )?;
            db.execute("UPDATE incidents_case SET ended=COALESCE(ended,?2),joined=?3 WHERE ref=?1", params![e.reference, e.at, into])?;
        }
        "fault.ended" => {
            db.execute("UPDATE incidents_case SET ended=MAX(began,?2) WHERE ref=?1 AND ended IS NULL", params![e.reference, number("ended")])?;
        }
        _ => {}
    }
    Ok(())
}

/// Somebody works on it. The first name stays; says whether it was this one.
pub fn take(db: &Connection, now: i64, who: &str, id: i64) -> Result<bool> {
    let done =
        db.execute("UPDATE incidents_case SET taken=MAX(began,?2),taken_by=?3 WHERE id=?1 AND taken IS NULL AND joined IS NULL", params![id, now, who])? == 1;
    if done {
        db::audit(db, now, who, "incident.take", &format!("incident:{id}"), "")?;
    }
    Ok(done)
}

/// The next level of support was told.
pub fn tell(db: &Connection, now: i64, who: &str, id: i64) -> Result<bool> {
    let done =
        db.execute("UPDATE incidents_case SET told=MAX(began,?2),told_by=?3 WHERE id=?1 AND told IS NULL AND joined IS NULL", params![id, now, who])? == 1;
    if done {
        db::audit(db, now, who, "incident.tell", &format!("incident:{id}"), "")?;
    }
    Ok(done)
}

#[derive(Clone, Debug)]
pub struct Case {
    pub severity: i64,
    pub began: i64,
    pub taken: Option<i64>,
    pub told: Option<i64>,
    pub ended: Option<i64>,
    /// When it should be over.
    pub due: i64,
}

impl Case {
    /// Past its limit: still open, or ended too late.
    pub fn late(&self, now: i64) -> bool {
        self.ended.unwrap_or(now) > self.due
    }
}

const FIELDS: &str = "severity,began,taken,told,ended";

/// Milliseconds until an incident of each severity should be over.
fn limits(db: &Connection) -> Result<[i64; 3]> {
    let parse = |text: &str| -> Option<[i64; 3]> {
        let all: Vec<i64> = text.split(',').map(|one| one.split(':').nth(1)?.trim().parse::<i64>().ok().filter(|m| *m > 0)).collect::<Option<_>>()?;
        Some([all.first()? * MINUTE, all.get(1)? * MINUTE, all.get(2)? * MINUTE])
    };
    let entered = db::setting(db, LIMITS.0)?;
    Ok(entered.as_deref().and_then(parse).or_else(|| parse(LIMITS.1)).expect("limits"))
}

fn cases(c: &Ctx, which: &str, values: impl base::rusqlite::Params) -> Result<Vec<Case>> {
    let limits = limits(c.db)?;
    let mut all = c.db.prepare_cached(&format!("SELECT {FIELDS} FROM incidents_case WHERE {which}"))?;
    let rows = all.query_map(values, |r| {
        let (severity, began): (i64, i64) = (r.get(0)?, r.get(1)?);
        Ok(Case { severity, began, taken: r.get(2)?, told: r.get(3)?, ended: r.get(4)?, due: began + limits[(severity - 1).clamp(0, 2) as usize] })
    })?;
    Ok(rows.collect::<base::rusqlite::Result<_>>()?)
}

fn of_reference(c: &Ctx, reference: &str) -> Result<Option<Case>> {
    let known = c.db.query_row("SELECT 1 FROM incidents_case WHERE ref=?1", [reference], |_| Ok(())).optional()?;
    Ok(if known.is_some() { cases(c, "ref=?1", [reference])?.pop() } else { None })
}

#[cfg(test)]
mod tests;

//! Incidents and response: opens an incident for every fault that is reported, and keeps who did what and when.

mod card;
mod desk;
mod guide;
mod old;
mod pages;

pub use card::{Card, card, last_end, open};
pub use guide::{Guide, best, pretend, save_guide};
pub use pages::steps;

use base::{
    Ctx, MINUTE, Module, Result, SECOND, db,
    job::{self, Event, Job, Work},
    json,
    rusqlite::{Connection, OptionalExtension, params},
    text::fold,
    wall::{Page, Part},
};

pub const MODULE: Module = Module {
    id: "incidents",
    name: ("Sự cố", "Incidents"),
    migrations: &[TABLES, STORY, TICKET, LOW, SAID, guide::TABLES],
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
    desk: Some(desk::DESK),
    old: &[old::KUMA],
    carry: None,
};

/// Minutes until somebody has taken an incident and until it is over, from the most urgent to the least.
pub const LIMITS: (&str, &str) = ("incidents.limits", "15:240,30:480,240:1440,480:4320");
/// Kinds of device, with commas, whose loss alone is an incident of the lowest level.
pub const LOW_KINDS: &str = "incidents.low_kinds";

const TABLES: &str = "
CREATE TABLE incidents_case(
  id INTEGER PRIMARY KEY, ref TEXT UNIQUE, place TEXT NOT NULL, severity INTEGER NOT NULL CHECK(severity BETWEEN 1 AND 3), began INTEGER NOT NULL,
  taken INTEGER, taken_by TEXT, told INTEGER, told_by TEXT, ended INTEGER, joined TEXT) STRICT;
CREATE INDEX incidents_case_began ON incidents_case(began);
CREATE INDEX incidents_case_open ON incidents_case(id) WHERE ended IS NULL;
";

/// What people write and do about an incident, and which devices it is about.
const STORY: &str = "
ALTER TABLE incidents_case ADD COLUMN title TEXT NOT NULL DEFAULT '';
ALTER TABLE incidents_case ADD COLUMN ticket TEXT NOT NULL DEFAULT '';
ALTER TABLE incidents_case ADD COLUMN solution TEXT NOT NULL DEFAULT '';
ALTER TABLE incidents_case ADD COLUMN opened_by TEXT;
ALTER TABLE incidents_case ADD COLUMN ended_by TEXT;
ALTER TABLE incidents_case ADD COLUMN level_by TEXT;
CREATE TABLE incidents_device(incident INTEGER NOT NULL REFERENCES incidents_case(id) ON DELETE CASCADE, asset INTEGER NOT NULL, PRIMARY KEY(incident, asset)) STRICT, WITHOUT ROWID;
CREATE INDEX incidents_device_asset ON incidents_device(asset);
CREATE TABLE incidents_note(id INTEGER PRIMARY KEY, incident INTEGER NOT NULL REFERENCES incidents_case(id) ON DELETE CASCADE, at INTEGER NOT NULL, who TEXT NOT NULL, kind TEXT NOT NULL, text TEXT NOT NULL) STRICT;
CREATE INDEX incidents_note_incident ON incidents_note(incident);
";

/// How the ticket is in the program that keeps it. With a link it came from there, without one a person typed the number in.
const TICKET: &str = "
ALTER TABLE incidents_case ADD COLUMN ticket_link TEXT NOT NULL DEFAULT '';
ALTER TABLE incidents_case ADD COLUMN ticket_state TEXT NOT NULL DEFAULT '';
ALTER TABLE incidents_case ADD COLUMN ticket_who TEXT NOT NULL DEFAULT '';
ALTER TABLE incidents_case ADD COLUMN ticket_asked INTEGER;
ALTER TABLE incidents_case ADD COLUMN ticket_closed INTEGER NOT NULL DEFAULT 0;
";

/// The fourth level is a mark beside the third, so that the table does not have to be built again.
/// `guessed`: the program it came from did not run when it ended.
const LOW: &str = "
ALTER TABLE incidents_case ADD COLUMN low INTEGER NOT NULL DEFAULT 0;
ALTER TABLE incidents_case ADD COLUMN guessed INTEGER NOT NULL DEFAULT 0;
";

/// A fault that is not about devices that fell silent brings its own words: what happened and what to do first,
/// each in both languages, as `{"what": [vi, en], "first": [vi, en]}`.
const SAID: &str = "ALTER TABLE incidents_case ADD COLUMN said TEXT NOT NULL DEFAULT '';";

/// What an incident without a fault is called in events.
const BY_HAND: &str = "incident:";

pub const URGENT: i64 = 1;
pub const HIGH: i64 = 2;
pub const NORMAL: i64 = 3;
pub const LOWEST: i64 = 4;

/// How a level stands in the table: the severity and the mark.
fn stored(level: i64) -> (i64, bool) {
    (level.min(NORMAL), level == LOWEST)
}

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
                "INSERT OR IGNORE INTO incidents_case(ref,place,severity,began,said) VALUES(?1,?2,?3,?4,?5)",
                params![e.reference, place, severity, number("began"), own(e).unwrap_or_default()],
            )?;
            devices(db, e)?;
            weigh(db, &e.reference)?;
            // The part that tells it may say that it is of little weight, as long as no person chose a level.
            if e.data["low"].as_bool() == Some(true) {
                db.execute("UPDATE incidents_case SET low=1 WHERE ref=?1 AND level_by IS NULL", [&e.reference])?;
            }
        }
        "fault.more" => {
            news(db, e)?;
            devices(db, e)?;
            weigh(db, &e.reference)?;
        }
        "fault.major" => {
            // A level that a person chose stays.
            db.execute(
                "UPDATE incidents_case SET severity=CASE WHEN level_by IS NULL THEN MIN(severity,?2) ELSE severity END,low=CASE WHEN level_by IS NULL THEN 0 ELSE low END,place=?3 WHERE ref=?1",
                params![e.reference, severity.min(HIGH), place],
            )?;
            news(db, e)?;
        }
        "fault.joined" => {
            let into = e.data["into"].as_str().unwrap_or("");
            // What people did for one of them was done for both.
            db.execute(
                "UPDATE incidents_case AS a SET began=MIN(a.began,b.began), severity=MIN(a.severity,b.severity), low=MIN(a.low,b.low),
                   taken_by=CASE WHEN a.taken IS NULL THEN b.taken_by ELSE a.taken_by END, taken=COALESCE(a.taken,b.taken),
                   told_by=CASE WHEN a.told IS NULL THEN b.told_by ELSE a.told_by END, told=COALESCE(a.told,b.told)
                 FROM incidents_case AS b WHERE a.ref=?1 AND b.ref=?2",
                params![into, e.reference],
            )?;
            let both = "(SELECT id FROM incidents_case WHERE ref=?1),";
            let of = "FROM incidents_case k WHERE k.ref=?2 AND EXISTS(SELECT 1 FROM incidents_case WHERE ref=?1)";
            for (table, rest) in [("incidents_device(incident,asset)", "asset"), ("incidents_note(incident,at,who,kind,text)", "at,who,kind,text")] {
                let source = table.split('(').next().unwrap_or_default();
                let of = of.replace("incidents_case k WHERE", &format!("incidents_case k JOIN {source} s ON s.incident=k.id WHERE"));
                db.execute(&format!("INSERT OR IGNORE INTO {table} SELECT {both}{rest} {of}"), params![into, e.reference])?;
            }
            db.execute(
                "UPDATE incidents_case AS a SET ticket=CASE WHEN a.ticket='' THEN b.ticket ELSE a.ticket END,
                   ticket_link=CASE WHEN a.ticket='' THEN b.ticket_link ELSE a.ticket_link END,
                   ticket_state=CASE WHEN a.ticket='' THEN b.ticket_state ELSE a.ticket_state END,
                   ticket_who=CASE WHEN a.ticket='' THEN b.ticket_who ELSE a.ticket_who END,
                   ticket_closed=CASE WHEN a.ticket='' THEN b.ticket_closed ELSE a.ticket_closed END, ticket_asked=COALESCE(a.ticket_asked,b.ticket_asked),
                   solution=CASE WHEN a.solution='' THEN b.solution ELSE a.solution END, level_by=COALESCE(a.level_by,b.level_by)
                 FROM incidents_case AS b WHERE a.ref=?1 AND b.ref=?2",
                params![into, e.reference],
            )?;
            db.execute("UPDATE incidents_case SET ended=COALESCE(ended,?2),joined=?3 WHERE ref=?1", params![e.reference, e.at, into])?;
        }
        // The program that keeps the ticket is not connected any more: the number stays, as if a person had typed it in.
        "ticket.gone" => {
            db.execute(
                "UPDATE incidents_case SET ticket_link='',ticket_state='',ticket_who='',ticket_closed=0,ticket_asked=NULL
                 WHERE (ref=?1 OR id=?2 AND ref IS NULL) AND (ticket='' OR ticket_link<>'')",
                params![e.reference, by_hand(&e.reference)],
            )?;
        }
        // Nobody knows whether the ticket was made: the page asks to look first, as after the button.
        "ticket.unsure" => {
            db.execute(
                "UPDATE incidents_case SET ticket_asked=?3 WHERE (ref=?1 OR id=?2 AND ref IS NULL) AND ticket=''",
                params![e.reference, by_hand(&e.reference), e.at],
            )?;
        }
        "ticket.seen" => {
            let part = |key: &str| e.data[key].as_str().unwrap_or("");
            // A number that a person typed in stays.
            db.execute(
                "UPDATE incidents_case SET ticket=?3,ticket_link=?4,ticket_state=?5,ticket_who=?6,ticket_closed=?7
                 WHERE (ref=?1 OR id=?2 AND ref IS NULL) AND (ticket='' OR ticket_link<>'')",
                params![e.reference, by_hand(&e.reference), part("number"), part("link"), part("state"), part("who"), e.data["closed"].as_bool() == Some(true)],
            )?;
        }
        "fault.ended" => {
            let ended = db.execute("UPDATE incidents_case SET ended=MAX(began,?2) WHERE ref=?1 AND ended IS NULL", params![e.reference, number("ended")])?;
            // Some did not answer again: people paused them, took them out or put them into maintenance.
            if let (1, n @ 1..) = (ended, e.data["aside"].as_i64().unwrap_or(0)) {
                db.execute(
                    "INSERT INTO incidents_note(incident,at,who,kind,text) SELECT id,ended,'','aside',?2 FROM incidents_case WHERE ref=?1",
                    params![e.reference, n.to_string()],
                )?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// The own words that a fault brings.
fn own(e: &Event) -> Option<String> {
    let what = &e.data["what"];
    what.is_array().then(|| json!({"what": what, "first": e.data["first"]}).to_string())
}

/// An open fault has new words of its own.
fn news(db: &Connection, e: &Event) -> Result<()> {
    if let Some(said) = own(e) {
        db.execute("UPDATE incidents_case SET said=?2 WHERE ref=?1", params![e.reference, said])?;
    }
    Ok(())
}

/// The number of an incident that a person opened.
fn by_hand(reference: &str) -> Option<i64> {
    reference.strip_prefix(BY_HAND)?.parse().ok()
}

/// The devices that the event names belong to its incident.
fn devices(db: &Connection, e: &Event) -> Result<()> {
    for asset in e.data["assets"].as_array().into_iter().flatten().filter_map(base::Value::as_i64) {
        db.execute("INSERT OR IGNORE INTO incidents_device SELECT id,?2 FROM incidents_case WHERE ref=?1", params![e.reference, asset])?;
    }
    Ok(())
}

/// A normal incident of nothing but devices of the kinds of [`LOW_KINDS`] is of the lowest level, unless a person chose one.
fn weigh(db: &Connection, reference: &str) -> Result<()> {
    let low: Vec<String> = db::setting(db, LOW_KINDS)?.unwrap_or_default().split([',', ';']).map(fold).filter(|k| !k.is_empty()).collect();
    let kinds: Vec<String> = if low.is_empty() {
        vec![]
    } else {
        db.prepare_cached(
            "SELECT DISTINCT a.kind FROM incidents_device d JOIN incidents_case k ON k.id=d.incident JOIN base_asset a ON a.id=d.asset WHERE k.ref=?1",
        )?
        .query_map([reference], |r| r.get(0))?
        .collect::<base::rusqlite::Result<_>>()?
    };
    let is_low = !kinds.is_empty() && kinds.iter().all(|k| low.contains(&fold(k)));
    db.execute("UPDATE incidents_case SET low=(?2 AND severity=?3) WHERE ref=?1 AND level_by IS NULL", params![reference, is_low, NORMAL])?;
    Ok(())
}

/// Somebody works on it. The first name stays; says whether it was this one.
pub fn take(db: &Connection, now: i64, who: &str, id: i64) -> Result<bool> {
    let done =
        db.execute("UPDATE incidents_case SET taken=MAX(began,?2),taken_by=?3 WHERE id=?1 AND taken IS NULL AND joined IS NULL", params![id, now, who])? == 1;
    if done {
        db::audit(db, now, who, "incident.take", &format!("incident:{id}"), "")?;
        has_owner(db, now, id)?;
    }
    Ok(done)
}

/// Nobody has to be reminded of it any more.
pub(crate) fn has_owner(db: &Connection, now: i64, id: i64) -> Result<()> {
    let fault: Option<String> = db.query_row("SELECT ref FROM incidents_case WHERE id=?1", [id], |r| r.get(0))?;
    if let Some(fault) = fault {
        db::event(db, now, "incident.taken", &fault, &base::json!({}))?;
    }
    Ok(())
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

/// The incident of a fault, for a page of another module.
pub struct OfFault {
    pub id: i64,
    /// "" when nobody wrote one.
    pub title: String,
    pub taken_by: Option<String>,
    /// 1 is the worst, 4 the least.
    pub level: i64,
}

pub fn of_fault(db: &Connection, reference: &str) -> Result<Option<OfFault>> {
    let found = db.query_row(
        "SELECT id,title,taken_by,MIN(severity+low,4) FROM incidents_case WHERE ref=COALESCE((SELECT joined FROM incidents_case WHERE ref=?1),?1)",
        [reference],
        |r| Ok(OfFault { id: r.get(0)?, title: r.get(1)?, taken_by: r.get(2)?, level: r.get(3)? }),
    );
    Ok(found.optional()?)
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

const FIELDS: &str = "MIN(severity+low,4),began,taken,told,ended";

/// Milliseconds until an incident of each severity should be taken, and until it should be over.
type Limits = ([i64; 4], [i64; 4]);

fn parse_limits(text: &str) -> Option<Limits> {
    let all: Vec<[i64; 2]> = text
        .split(',')
        .map(|one| {
            let (take, end) = one.split_once(':')?;
            let minutes = |t: &str| t.trim().parse::<i64>().ok().filter(|m| (1..=525_600).contains(m)).map(|m| m * MINUTE);
            Some([minutes(take)?, minutes(end)?])
        })
        .collect::<Option<_>>()?;
    // Before there was a fourth level, three were entered; the last one goes for both.
    let (a, b, c, d) = match all[..] {
        [a, b, c] => (a, b, c, c),
        [a, b, c, d] => (a, b, c, d),
        _ => return None,
    };
    Some(([a[0], b[0], c[0], d[0]], [a[1], b[1], c[1], d[1]]))
}

fn limits(db: &Connection) -> Result<Limits> {
    let entered = db::setting(db, LIMITS.0)?;
    Ok(entered.as_deref().and_then(parse_limits).or_else(|| parse_limits(LIMITS.1)).expect("limits"))
}

fn cases(c: &Ctx, which: &str, values: impl base::rusqlite::Params) -> Result<Vec<Case>> {
    let (_, limits) = limits(c.db)?;
    let mut all = c.db.prepare_cached(&format!("SELECT {FIELDS} FROM incidents_case WHERE {which}"))?;
    let rows = all.query_map(values, |r| {
        let (severity, began): (i64, i64) = (r.get(0)?, r.get(1)?);
        Ok(Case { severity, began, taken: r.get(2)?, told: r.get(3)?, ended: r.get(4)?, due: began + limits[(severity - 1).clamp(0, 3) as usize] })
    })?;
    Ok(rows.collect::<base::rusqlite::Result<_>>()?)
}

fn of_reference(c: &Ctx, reference: &str) -> Result<Option<Case>> {
    let known = c.db.query_row("SELECT 1 FROM incidents_case WHERE ref=?1", [reference], |_| Ok(())).optional()?;
    Ok(if known.is_some() { cases(c, "ref=?1", [reference])?.pop() } else { None })
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::db::for_test;

    #[test]
    fn a_fault_that_says_something_new_changes_its_incident_and_a_chosen_level_stays() {
        let mut db = for_test(&[MODULE]);
        let words = |vi: &str| json!({"place": "UPS-1", "major": vi == "b", "everything": false, "assets": [], "what": [vi, vi], "first": ["", ""]});
        for key in ["device:1:1", "device:2:1"] {
            db::event(&db, 1, "fault.began", key, &words("a")).unwrap();
        }
        read(&mut db, 2).unwrap();
        db.execute("UPDATE incidents_case SET level_by='x' WHERE ref='device:2:1'", []).unwrap();
        for key in ["device:1:1", "device:2:1"] {
            db::event(&db, 3, "fault.major", key, &words("b")).unwrap();
        }
        read(&mut db, 4).unwrap();
        let mut all = db.prepare("SELECT severity,json_extract(said,'$.what[0]') FROM incidents_case ORDER BY ref").unwrap();
        let all: Vec<(i64, String)> = all.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect();
        assert_eq!(all, [(HIGH, "b".into()), (NORMAL, "b".into())]);
    }
}

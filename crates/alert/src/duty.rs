//! Who is on duty: people, rotations and exceptions, by the clock of the server.
//! A way of alerting that belongs to a person is used while that person is on duty, and never so that nobody hears.

use base::{
    DAY, MINUTE, Result, db, json, refuse,
    rusqlite::{Connection, OptionalExtension, params},
    serde_json, text,
};
use std::collections::{BTreeSet, HashMap};

/// `first`, `last`: days as "2027-01-04". `hour`, `begin`, `finish`: minutes of the day. `days`: a bit per weekday,
/// Monday first. `begin` equal to `finish` means the whole day.
pub(crate) const TABLES: &str = "
CREATE TABLE alert_person(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, user TEXT NOT NULL DEFAULT '', note TEXT NOT NULL DEFAULT '') STRICT;
ALTER TABLE alert_way ADD COLUMN person INTEGER REFERENCES alert_person(id);
CREATE TABLE alert_rota(
  id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, people TEXT NOT NULL, every INTEGER NOT NULL, weeks INTEGER NOT NULL,
  hour INTEGER NOT NULL, first TEXT NOT NULL, last TEXT NOT NULL DEFAULT '', days INTEGER NOT NULL, begin INTEGER NOT NULL,
  finish INTEGER NOT NULL) STRICT;
CREATE TABLE alert_swap(
  id INTEGER PRIMARY KEY, began INTEGER NOT NULL, until INTEGER NOT NULL, person INTEGER NOT NULL REFERENCES alert_person(id),
  instead INTEGER NOT NULL REFERENCES alert_person(id), note TEXT NOT NULL DEFAULT '') STRICT;
";

pub const EVERY_DAY: u8 = 127;
const MINUTES: i64 = 24 * 60;
/// Places for people in the form of a rotation, and the most that a rotation has.
pub const MOST: usize = 12;

/// People who take turns.
#[derive(Clone, Debug, PartialEq)]
pub struct Rota {
    pub name: String,
    /// In the order of their turns.
    pub people: Vec<i64>,
    /// The turn passes on after this many days, or weeks.
    pub every: i64,
    pub weeks: bool,
    /// Minute of the day at which the turn passes on.
    pub hour: i64,
    /// First day of the first turn.
    pub first: String,
    /// Last day of the rotation; empty: no end.
    pub last: String,
    /// On which weekdays it counts: bit 0 is Monday.
    pub days: u8,
    /// From and to which minute of the day it counts; both the same: the whole day. It may pass midnight.
    pub begin: i64,
    pub finish: i64,
}

impl Default for Rota {
    fn default() -> Rota {
        Rota {
            name: String::new(),
            people: Vec::new(),
            every: 1,
            weeks: true,
            hour: 8 * 60,
            first: String::new(),
            last: String::new(),
            days: EVERY_DAY,
            begin: 0,
            finish: 0,
        }
    }
}

/// `person` takes the turn of `instead` for a time.
#[derive(Clone, Debug, PartialEq)]
pub struct Swap {
    pub id: i64,
    pub from: i64,
    pub until: i64,
    pub person: i64,
    pub instead: i64,
    pub note: String,
}

#[derive(Default)]
pub struct Roster {
    pub rotas: Vec<(i64, Rota)>,
    pub swaps: Vec<Swap>,
}

/// The time as the clock on the wall shows it, counted like a time.
fn wall(at: i64) -> i64 {
    at + i64::from(text::offset_minutes(at)) * MINUTE
}

/// The time at which the clock on the wall shows this.
fn from_wall(wall: i64) -> i64 {
    let near = wall - i64::from(text::offset_minutes(wall)) * MINUTE;
    wall - i64::from(text::offset_minutes(near)) * MINUTE
}

fn day_number(day: &str) -> Option<i64> {
    Some(wall(text::parse_local(&format!("{day}T12:00"))?).div_euclid(DAY))
}

impl Rota {
    fn on(&self, today: i64, minute: i64) -> Option<i64> {
        let mut counted = today;
        if self.begin != self.finish {
            let inside = if self.begin < self.finish { minute >= self.begin && minute < self.finish } else { minute >= self.begin || minute < self.finish };
            if !inside {
                return None;
            }
            // The night belongs to the day on which it began.
            if self.begin > self.finish && minute < self.finish {
                counted -= 1;
            }
        }
        if self.days & (1 << (counted + 3).rem_euclid(7)) == 0 || day_number(&self.last).is_some_and(|last| counted > last) {
            return None;
        }
        let turn_day = if minute < self.hour { today - 1 } else { today };
        let passed = turn_day - day_number(&self.first)?;
        if passed < 0 || self.people.is_empty() {
            return None;
        }
        let long = self.every.max(1) * if self.weeks { 7 } else { 1 };
        Some(self.people[(passed / long) as usize % self.people.len()])
    }
}

/// Who is on duty at a time: one from each rotation that counts then, after the exceptions. Nobody: empty.
pub fn who(roster: &Roster, at: i64) -> Vec<i64> {
    let now = wall(at);
    let (today, minute) = (now.div_euclid(DAY), now.rem_euclid(DAY) / MINUTE);
    let mut on = Vec::new();
    for (_, rota) in &roster.rotas {
        if let Some(p) = rota.on(today, minute)
            && !on.contains(&p)
        {
            on.push(p);
        }
    }
    let swaps: HashMap<i64, i64> = roster.swaps.iter().filter(|s| s.from <= at && at < s.until).map(|s| (s.instead, s.person)).collect();
    let mut instead = Vec::new();
    for first in on {
        // Who stands in may be replaced too. Two who change with each other do not come back to where they began.
        let mut passed = vec![first];
        while let Some(next) = passed.last().and_then(|p| swaps.get(p)).filter(|p| !passed.contains(p)) {
            passed.push(*next);
        }
        let last = passed[passed.len() - 1];
        if !instead.contains(&last) {
            instead.push(last);
        }
    }
    instead
}

/// The time between `from` and `until` in pieces in which the same people are on duty.
pub fn spans(roster: &Roster, from: i64, until: i64) -> Vec<(i64, i64, Vec<i64>)> {
    let mut cuts = BTreeSet::from([from]);
    for day in wall(from).div_euclid(DAY)..=wall(until).div_euclid(DAY) {
        cuts.insert(from_wall(day * DAY));
        for (_, r) in &roster.rotas {
            cuts.extend([r.hour, r.begin, r.finish].map(|m| from_wall(day * DAY + m * MINUTE)));
        }
    }
    cuts.extend(roster.swaps.iter().flat_map(|s| [s.from, s.until]));
    let mut out: Vec<(i64, i64, Vec<i64>)> = Vec::new();
    for at in cuts.into_iter().filter(|c| *c >= from && *c < until) {
        let on = who(roster, at);
        match out.last_mut() {
            Some(last) if last.2 == on => {}
            last => {
                if let Some(last) = last {
                    last.1 = at;
                }
                out.push((at, until, on));
            }
        }
    }
    out
}

/// Whose own ways are used for a fault. `reach`: the people one of whose ways says something about this fault.
/// Only those on duty, as long as each of them can be reached; else all of the roster; else anybody who has a way.
pub fn told(on: &[i64], roster: &[i64], reach: &[i64]) -> Vec<i64> {
    if !on.is_empty() && on.iter().all(|p| reach.contains(p)) {
        return on.to_vec();
    }
    let all: Vec<i64> = roster.iter().chain(on).copied().filter(|p| reach.contains(p)).collect();
    if all.is_empty() { reach.to_vec() } else { all }
}

impl Roster {
    /// Everybody who has a place in it.
    pub fn people(&self) -> Vec<i64> {
        let all: BTreeSet<i64> = self.rotas.iter().flat_map(|r| r.1.people.iter().copied()).chain(self.swaps.iter().map(|s| s.person)).collect();
        all.into_iter().collect()
    }

    pub fn load(db: &Connection) -> Result<Roster> {
        let rotas = db
            .prepare_cached("SELECT id,name,people,every,weeks,hour,first,last,days,begin,finish FROM alert_rota ORDER BY name,id")?
            .query_map([], |r| {
                let people: String = r.get(2)?;
                Ok((
                    r.get(0)?,
                    Rota {
                        name: r.get(1)?,
                        people: serde_json::from_str(&people).unwrap_or_default(),
                        every: r.get(3)?,
                        weeks: r.get(4)?,
                        hour: r.get(5)?,
                        first: r.get(6)?,
                        last: r.get(7)?,
                        days: r.get(8)?,
                        begin: r.get(9)?,
                        finish: r.get(10)?,
                    },
                ))
            })?
            .collect::<Result<_, _>>()?;
        let swaps = db
            .prepare_cached("SELECT id,began,until,person,instead,note FROM alert_swap ORDER BY id")?
            .query_map([], |r| Ok(Swap { id: r.get(0)?, from: r.get(1)?, until: r.get(2)?, person: r.get(3)?, instead: r.get(4)?, note: r.get(5)? }))?
            .collect::<Result<_, _>>()?;
        Ok(Roster { rotas, swaps })
    }
}

/// Weekdays as the workbook writes them: "2-6", "7,CN". 2 is Monday, CN is Sunday. Empty: every day.
pub fn days(text: &str) -> Option<u8> {
    let day = |s: &str| match s.trim() {
        s if s.eq_ignore_ascii_case("cn") => Some(6),
        s => s.parse::<u8>().ok().filter(|d| (2..=7).contains(d)).map(|d| d - 2),
    };
    if text.trim().is_empty() {
        return Some(EVERY_DAY);
    }
    let mut mask = 0;
    for part in text.split(',') {
        let (a, b) = part.split_once('-').unwrap_or((part, part));
        let (a, b) = (day(a)?, day(b)?);
        if a > b {
            return None;
        }
        (a..=b).for_each(|d| mask |= 1 << d);
    }
    Some(mask)
}

/// The same the other way round; empty for every day.
pub fn days_text(mask: u8) -> String {
    if mask == EVERY_DAY {
        return String::new();
    }
    let name = |d: u8| if d == 6 { "CN".to_string() } else { (d + 2).to_string() };
    (0..7).filter(|d| mask & (1 << d) != 0).map(name).collect::<Vec<_>>().join(",")
}

#[derive(Clone, Debug)]
pub struct Person {
    pub id: i64,
    pub name: String,
    pub user: String,
    pub note: String,
}

pub fn people(db: &Connection) -> Result<Vec<Person>> {
    Ok(db
        .prepare_cached("SELECT id,name,user,note FROM alert_person ORDER BY name")?
        .query_map([], |r| Ok(Person { id: r.get(0)?, name: r.get(1)?, user: r.get(2)?, note: r.get(3)? }))?
        .collect::<Result<_, _>>()?)
}

fn known(db: &Connection, person: i64) -> Result<bool> {
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM alert_person WHERE id=?1)", [person], |r| r.get(0))?)
}

fn short(text: &str, most: usize) -> Result<&str> {
    let text = text.trim();
    if text.chars().count() > most {
        return Err(refuse("Chữ quá dài.", "The text is too long."));
    }
    Ok(text)
}

fn named(name: &str) -> Result<&str> {
    let name = short(name, 80)?;
    if name.is_empty() {
        return Err(refuse("Hãy ghi tên.", "Write a name."));
    }
    Ok(name)
}

/// Adds a person, or changes the one with this id, or the one of this name when there is no id.
pub fn save_person(db: &Connection, now: i64, who: &str, id: Option<i64>, name: &str, user: &str, note: &str) -> Result<i64> {
    let (name, user, note) = (named(name)?, short(user, 80)?, short(note, 500)?);
    let same: Option<i64> = db.query_row("SELECT id FROM alert_person WHERE name=?1", [name], |r| r.get(0)).optional()?;
    if id.is_some() && same.is_some() && same != id {
        return Err(refuse("Tên này đã có.", "There is a person of this name already."));
    }
    let id = match id.or(same) {
        Some(id) => {
            if db.execute("UPDATE alert_person SET name=?2,user=?3,note=?4 WHERE id=?1", params![id, name, user, note])? == 0 {
                return Err(refuse("Không còn người này.", "This person is gone."));
            }
            id
        }
        None => {
            db.execute("INSERT INTO alert_person(name,user,note) VALUES(?1,?2,?3)", params![name, user, note])?;
            db.last_insert_rowid()
        }
    };
    db::audit(db, now, who, "duty.person", &id.to_string(), name)?;
    Ok(id)
}

/// Refused while the person has a turn or a way of alerting, so that nothing goes silent unnoticed.
pub fn remove_person(db: &Connection, now: i64, who: &str, id: i64) -> Result<()> {
    let busy: bool = Roster::load(db)?.rotas.iter().any(|r| r.1.people.contains(&id))
        || db.query_row("SELECT EXISTS(SELECT 1 FROM alert_way WHERE person=?1)", [id], |r| r.get(0))?;
    if busy {
        return Err(refuse(
            "Người này còn trong một vòng trực hoặc còn kênh cảnh báo. Hãy gỡ ra trước.",
            "This person is still in a rotation or has a way of alerting. Take them out first.",
        ));
    }
    db.execute("DELETE FROM alert_swap WHERE person=?1 OR instead=?1", [id])?;
    let name: Option<String> = db.query_row("DELETE FROM alert_person WHERE id=?1 RETURNING name", [id], |r| r.get(0)).optional()?;
    if let Some(name) = name {
        db::audit(db, now, who, "duty.person.remove", &id.to_string(), &name)?;
    }
    Ok(())
}

/// Adds a rotation, or changes the one with this id, or the one of its name when there is no id.
pub fn save_rota(db: &Connection, now: i64, who: &str, id: Option<i64>, rota: &Rota) -> Result<i64> {
    let name = named(&rota.name)?;
    if rota.people.is_empty() || rota.people.len() > MOST {
        return Err(refuse("Một vòng trực có từ 1 đến 12 người.", "A rotation has from 1 to 12 people."));
    }
    for p in &rota.people {
        if !known(db, *p)? {
            return Err(refuse("Không còn người này.", "This person is gone."));
        }
    }
    if !(1..=60).contains(&rota.every) || [rota.hour, rota.begin, rota.finish].iter().any(|m| !(0..MINUTES).contains(m)) {
        return Err(refuse("Số ngày, số tuần hoặc giờ không đúng.", "The number of days or weeks, or a time, is not right."));
    }
    if rota.days & EVERY_DAY == 0 {
        return Err(refuse("Hãy chọn ít nhất một thứ.", "Choose at least one weekday."));
    }
    let day = |d: &str| day_number(d).and_then(|_| text::parse_local(&format!("{d}T12:00"))).map(text::day);
    let Some(first) = day(rota.first.trim()) else { return Err(refuse("Hãy ghi ngày bắt đầu.", "Write the first day.")) };
    let last = match rota.last.trim() {
        "" => String::new(),
        d => day(d).filter(|d| *d >= first).ok_or_else(|| refuse("Ngày cuối không đúng.", "The last day is not right."))?,
    };
    let same: Option<i64> = db.query_row("SELECT id FROM alert_rota WHERE name=?1", [name], |r| r.get(0)).optional()?;
    if id.is_some() && same.is_some() && same != id {
        return Err(refuse("Tên này đã có.", "There is a rotation of this name already."));
    }
    let values = params![
        id.or(same),
        name,
        json!(rota.people).to_string(),
        rota.every,
        rota.weeks,
        rota.hour,
        first,
        last,
        rota.days & EVERY_DAY,
        rota.begin,
        rota.finish
    ];
    if id.is_some() && db.query_row("SELECT id FROM alert_rota WHERE id=?1", [id], |r| r.get::<_, i64>(0)).optional()?.is_none() {
        return Err(refuse("Không còn vòng trực này.", "This rotation is gone."));
    }
    db.execute(
        "INSERT INTO alert_rota(id,name,people,every,weeks,hour,first,last,days,begin,finish) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)
         ON CONFLICT(id) DO UPDATE SET name=?2,people=?3,every=?4,weeks=?5,hour=?6,first=?7,last=?8,days=?9,begin=?10,finish=?11",
        values,
    )?;
    let id = id.or(same).unwrap_or_else(|| db.last_insert_rowid());
    db::audit(db, now, who, "duty.rota", &id.to_string(), name)?;
    Ok(id)
}

pub fn remove_rota(db: &Connection, now: i64, who: &str, id: i64) -> Result<()> {
    let name: Option<String> = db.query_row("DELETE FROM alert_rota WHERE id=?1 RETURNING name", [id], |r| r.get(0)).optional()?;
    if let Some(name) = name {
        db::audit(db, now, who, "duty.rota.remove", &id.to_string(), &name)?;
    }
    Ok(())
}

/// Lets `person` stand in for `instead`. The same two times for the same `instead` are changed, not doubled.
#[allow(clippy::too_many_arguments)]
pub fn save_swap(db: &Connection, now: i64, who: &str, person: i64, instead: i64, from: i64, until: i64, note: &str) -> Result<i64> {
    let note = short(note, 500)?;
    if !known(db, person)? || !known(db, instead)? {
        return Err(refuse("Không còn người này.", "This person is gone."));
    }
    if person == instead {
        return Err(refuse("Hãy chọn hai người khác nhau.", "Choose two different people."));
    }
    if until <= from || until <= now {
        return Err(refuse("Giờ kết thúc phải sau giờ bắt đầu và sau bây giờ.", "The end must be after the start and after now."));
    }
    let same: Option<i64> =
        db.query_row("SELECT id FROM alert_swap WHERE instead=?1 AND began=?2 AND until=?3", params![instead, from, until], |r| r.get(0)).optional()?;
    let id = match same {
        Some(id) => {
            db.execute("UPDATE alert_swap SET person=?2,note=?3 WHERE id=?1", params![id, person, note])?;
            id
        }
        None => {
            db.execute("INSERT INTO alert_swap(began,until,person,instead,note) VALUES(?1,?2,?3,?4,?5)", params![from, until, person, instead, note])?;
            db.last_insert_rowid()
        }
    };
    db::audit(db, now, who, "duty.swap", &id.to_string(), &format!("{person} for {instead}, {} to {}", text::local(from), text::local(until)))?;
    Ok(id)
}

pub fn remove_swap(db: &Connection, now: i64, who: &str, id: i64) -> Result<()> {
    if db.execute("DELETE FROM alert_swap WHERE id=?1", [id])? > 0 {
        db::audit(db, now, who, "duty.swap.remove", &id.to_string(), "")?;
    }
    Ok(())
}

/// Gives the way of alerting of this name to a person, or to nobody.
pub fn give_way(db: &Connection, now: i64, who: &str, way: &str, person: Option<i64>) -> Result<()> {
    if let Some(p) = person
        && !known(db, p)?
    {
        return Err(refuse("Không còn người này.", "This person is gone."));
    }
    let changed = db.execute("UPDATE alert_way SET person=?2 WHERE name=?1 AND (?2 IS NULL OR kind<>?3)", params![way, person, crate::SNOW])?;
    if changed == 0 {
        return Err(refuse("Không gán được kênh này cho người.", "This way cannot be given to a person."));
    }
    db::audit(db, now, who, "duty.way", way, &person.map_or(String::new(), |p| p.to_string()))?;
    Ok(())
}

/// How it is with the duty at a time.
pub struct State {
    pub roster: Roster,
    pub people: Vec<Person>,
    /// Who is on duty.
    pub on: Vec<i64>,
    /// People who have a way of alerting that can tell them by itself.
    pub reachable: Vec<i64>,
    /// Those of them who hear of every fault, not only of grave ones or of some buildings.
    pub hears_all: Vec<i64>,
    /// Whether anything depends on the duty: a rotation, or a way that belongs to a person.
    pub used: bool,
}

impl State {
    pub fn load(db: &Connection, now: i64) -> Result<State> {
        let roster = Roster::load(db)?;
        let ways: Vec<(i64, bool)> = db
            .prepare_cached(
                "SELECT person,MAX(only_major=?2 AND sites='[]') FROM alert_way WHERE person IS NOT NULL AND active AND only_major<>?1 GROUP BY person",
            )?
            .query_map([crate::NEVER, crate::EVERY], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        let reachable = ways.iter().map(|w| w.0).collect();
        let hears_all = ways.iter().filter(|w| w.1).map(|w| w.0).collect();
        let owned: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM alert_way WHERE person IS NOT NULL)", [], |r| r.get(0))?;
        Ok(State { on: who(&roster, now), used: owned || !roster.rotas.is_empty(), people: people(db)?, roster, reachable, hears_all })
    }

    pub fn name(&self, id: i64) -> &str {
        self.people.iter().find(|p| p.id == id).map_or("?", |p| &p.name)
    }

    pub fn names(&self, ids: &[i64]) -> String {
        ids.iter().map(|id| self.name(*id)).collect::<Vec<_>>().join(", ")
    }

    /// Who is on duty now and hears only of some faults, in plain words.
    pub fn partly(&self) -> Option<(String, String)> {
        let some: Vec<i64> = self.on.iter().copied().filter(|p| self.reachable.contains(p) && !self.hears_all.contains(p)).collect();
        let names = self.names(&some);
        (!some.is_empty()).then(|| {
            (
                format!("Kênh của {names} chỉ nhận một phần sự cố. Sự cố khác được báo cho mọi người trong lịch trực."),
                format!("The ways of {names} tell only some faults. The others go to everybody on the roster."),
            )
        })
    }

    /// What is wrong with the duty now, in plain words.
    pub fn trouble(&self) -> Option<(String, String)> {
        if !self.used {
            return None;
        }
        let missing: Vec<i64> = self.on.iter().copied().filter(|p| !self.reachable.contains(p)).collect();
        let (vi, en) = if self.on.is_empty() {
            ("Lúc này không có ai trực.".to_string(), "Nobody is on duty now.".to_string())
        } else if !missing.is_empty() {
            let names = self.names(&missing);
            (format!("Người đang trực chưa có kênh cảnh báo: {names}."), format!("On duty without a way of alerting: {names}."))
        } else {
            return None;
        };
        let (more_vi, more_en) = if self.reachable.is_empty() {
            (" Không người nào có kênh cảnh báo riêng.", " Nobody has a way of their own.")
        } else {
            (" Cảnh báo được gửi cho mọi người trong lịch trực.", " Alerts go to everybody on the roster.")
        };
        Some((vi + more_vi, en + more_en))
    }
}

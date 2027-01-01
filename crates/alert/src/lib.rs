//! Tells people outside of the pages that something is wrong: by mail, Teams, Telegram or a webhook.
//! First what has to be said is written down, then it is sent, so that nothing is lost while a server does not answer.

mod desk;
mod send;
mod snow;

use base::{
    DAY, Lang, MINUTE, Module, Result, SECOND, db,
    job::{self, Event, Job, Work},
    json,
    rusqlite::{Connection, OptionalExtension, params},
    secret, serde_json, text,
};
use send::{Config, Text};
use std::collections::{BTreeMap, HashMap};

pub const MODULE: Module = Module {
    id: "alert",
    name: ("Cảnh báo", "Alerts"),
    migrations: &[TABLES, TICKETS, OWN, SAID],
    wall: None,
    jobs: &[
        Job { name: "alert.read", every: 5 * SECOND, work: Work::Short(read) },
        Job { name: "alert.send", every: 5 * SECOND, work: Work::Short(|db, now| deliver(db, now, send::send)) },
        // On its own, so that no mail waits for a slow ServiceNow.
        Job { name: "alert.make", every: 20 * SECOND, work: Work::Short(|db, now| tickets(db, now, send::send)) },
        Job { name: "alert.tickets", every: 2 * MINUTE, work: Work::Short(|db, now| look(db, now, send::tickets)) },
    ],
    desk: Some(desk::DESK),
    old: &[],
};

const TABLES: &str = "
CREATE TABLE alert_way(
  id INTEGER PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL UNIQUE, lang TEXT NOT NULL, shown TEXT NOT NULL, config BLOB NOT NULL,
  only_major INTEGER NOT NULL, names INTEGER NOT NULL, active INTEGER NOT NULL DEFAULT 1, since INTEGER NOT NULL) STRICT;
CREATE TABLE alert_fault(
  ref TEXT PRIMARY KEY, began INTEGER NOT NULL, grew INTEGER NOT NULL DEFAULT 0, place TEXT NOT NULL, major INTEGER NOT NULL, everything INTEGER NOT NULL, assets TEXT NOT NULL,
  ended INTEGER) STRICT, WITHOUT ROWID;
CREATE TABLE alert_told(
  way INTEGER NOT NULL REFERENCES alert_way(id) ON DELETE CASCADE, ref TEXT NOT NULL REFERENCES alert_fault(ref) ON DELETE CASCADE, stage INTEGER NOT NULL,
  PRIMARY KEY(way, ref)) STRICT, WITHOUT ROWID;
CREATE INDEX alert_told_ref ON alert_told(ref);
CREATE TABLE alert_message(
  id INTEGER PRIMARY KEY, way INTEGER NOT NULL REFERENCES alert_way(id) ON DELETE CASCADE, made INTEGER NOT NULL, kind TEXT NOT NULL,
  subject TEXT NOT NULL, body TEXT NOT NULL, next INTEGER NOT NULL, tries INTEGER NOT NULL DEFAULT 0, sent INTEGER, given_up INTEGER, why TEXT, only TEXT) STRICT;
CREATE INDEX alert_message_way ON alert_message(way, id);
CREATE INDEX alert_message_waits ON alert_message(way, id) WHERE sent IS NULL AND given_up IS NULL;
";

/// A ticket belongs to the fault or the incident `ref`. It is made with its mark, which never changes, and found again by it until
/// its id is known. `asked`: when ServiceNow was last asked to make it, while nobody knows whether it did. `kept`: whether it
/// carries its mark.
const TICKETS: &str = "
ALTER TABLE alert_message ADD COLUMN mark TEXT;
ALTER TABLE alert_message ADD COLUMN level INTEGER NOT NULL DEFAULT 3;
ALTER TABLE alert_way ADD COLUMN unread TEXT;
ALTER TABLE alert_way ADD COLUMN tries INTEGER NOT NULL DEFAULT 0;
ALTER TABLE alert_way ADD COLUMN next INTEGER NOT NULL DEFAULT 0;
CREATE TABLE alert_ticket(
  mark TEXT PRIMARY KEY, way INTEGER NOT NULL REFERENCES alert_way(id) ON DELETE CASCADE, ref TEXT UNIQUE, made INTEGER NOT NULL,
  number TEXT NOT NULL DEFAULT '', link TEXT NOT NULL DEFAULT '', state TEXT NOT NULL DEFAULT '', who TEXT NOT NULL DEFAULT '',
  closed INTEGER NOT NULL DEFAULT 0, id TEXT NOT NULL DEFAULT '', kept INTEGER NOT NULL DEFAULT 1, asked INTEGER) STRICT, WITHOUT ROWID;
CREATE INDEX alert_ticket_way ON alert_ticket(way);
";

/// `aside`: devices of an ended fault that did not answer again but were paused, taken out or put into maintenance.
/// `wait`: minutes of this way instead of those of all. `sites`: the buildings it is for; none named means all.
const OWN: &str = "
ALTER TABLE alert_way ADD COLUMN wait INTEGER;
ALTER TABLE alert_way ADD COLUMN sites TEXT NOT NULL DEFAULT '[]';
ALTER TABLE alert_fault ADD COLUMN aside INTEGER NOT NULL DEFAULT 0;
ALTER TABLE alert_fault ADD COLUMN back INTEGER NOT NULL DEFAULT 0;
";

/// The own words of a fault that is not about devices that fell silent, as `{"what": [vi, en], "first": [vi, en]}`.
const SAID: &str = "ALTER TABLE alert_fault ADD COLUMN said TEXT NOT NULL DEFAULT '';";

/// Minutes that a fault has to last before anybody is told.
const WAIT: (&str, i64) = ("alert.wait", 1);
/// Address of the product, for the message.
const SITE: &str = "alert.site";
const PROXY: &str = "alert.proxy";
/// Whether tickets can be made. Other modules look at it before they offer a button.
const ON: &str = "ticket.on";
const SNOW: &str = "servicenow";

/// Which faults a way tells about by itself.
const EVERY: i64 = 0;
const ONLY_MAJOR: i64 = 1;
const NEVER: i64 = 2;
const ONLY_ALL: i64 = 3;

/// What a way was told about a fault.
const BEGAN: i64 = 1;
const MAJOR: i64 = 2;

fn read(db: &mut Connection, now: i64) -> Result<()> {
    job::events(db, "alert.events", on_event)?;
    let tx = db.transaction_with_behavior(base::rusqlite::TransactionBehavior::Immediate)?;
    decide(&tx, now)?;
    Ok(tx.commit()?)
}

fn numbers(v: &base::Value) -> Vec<i64> {
    v.as_array().into_iter().flatten().filter_map(base::Value::as_i64).collect()
}

/// The devices of a fault together with more of them, each once.
fn with(known: &str, more: Vec<i64>) -> Result<String> {
    let mut all: Vec<i64> = serde_json::from_str(known)?;
    all.extend(more);
    all.sort_unstable();
    all.dedup();
    Ok(serde_json::to_string(&all)?)
}

/// Keeps the faults that are open. An event about one that this module never heard of changes nothing.
fn on_event(db: &Connection, e: &Event) -> Result<()> {
    let known = |r: &str| -> Result<Option<String>> { Ok(db.query_row("SELECT assets FROM alert_fault WHERE ref=?1", [r], |r| r.get(0)).optional()?) };
    let grow = |r: &str, more: Vec<i64>| -> Result<()> {
        if let Some(had) = known(r)? {
            db.execute("UPDATE alert_fault SET assets=?2,grew=?3 WHERE ref=?1", params![r, with(&had, more)?, e.at])?;
        }
        Ok(())
    };
    let (yes, place) = (|key: &str| e.data[key].as_bool() == Some(true), e.data["place"].as_str().unwrap_or(""));
    match e.kind.as_str() {
        "fault.began" => {
            let said = match &e.data["what"] {
                what if what.is_array() => base::json!({"what": what, "first": e.data["first"]}).to_string(),
                _ => String::new(),
            };
            db.execute(
                "INSERT OR IGNORE INTO alert_fault(ref,began,place,major,everything,assets,said) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                params![
                    e.reference,
                    e.data["began"].as_i64().unwrap_or(e.at),
                    place,
                    yes("major"),
                    yes("everything"),
                    with("[]", numbers(&e.data["assets"]))?,
                    said
                ],
            )?;
        }
        "fault.more" => grow(&e.reference, numbers(&e.data["assets"]))?,
        "fault.major" => {
            db.execute(
                "UPDATE alert_fault SET major=1,everything=MAX(everything,?2),place=?3,grew=?4 WHERE ref=?1",
                params![e.reference, yes("everything"), place, e.at],
            )?;
        }
        "fault.joined" => {
            let into = e.data["into"].as_str().unwrap_or("");
            one_ticket(db, e.at, &e.reference, into)?;
            let Some(assets) = known(&e.reference)? else { return Ok(()) };
            // The other one may be older than this module: then it goes on with what is known of this one.
            db.execute(
                "INSERT INTO alert_fault(ref,began,place,major,everything,assets) SELECT ?1,began,place,major,everything,assets FROM alert_fault WHERE ref=?2
                 ON CONFLICT(ref) DO UPDATE SET began=MIN(began,excluded.began), major=MAX(major,excluded.major), everything=MAX(everything,excluded.everything)",
                params![into, e.reference],
            )?;
            grow(into, serde_json::from_str(&assets)?)?;
            // Who was told about one of them is not told again about both.
            db.execute(
                "INSERT INTO alert_told(way,ref,stage) SELECT way,?1,stage FROM alert_told WHERE ref=?2
                 ON CONFLICT(way,ref) DO UPDATE SET stage=MAX(stage,excluded.stage)",
                params![into, e.reference],
            )?;
            db.execute("DELETE FROM alert_fault WHERE ref=?1", [&e.reference])?;
        }
        "fault.ended" => {
            db.execute(
                "UPDATE alert_fault SET ended=MAX(began,?2),aside=?3,back=?4 WHERE ref=?1",
                params![e.reference, e.data["ended"].as_i64().unwrap_or(e.at), e.data["aside"].as_i64().unwrap_or(0), e.data["back"].as_i64().unwrap_or(0)],
            )?;
        }
        "incident.ticket" => ask(db, e)?,
        kind @ ("incident.note" | "incident.resolve") => {
            if let Some((way, lang, mark, number)) = ticket(db, &e.reference)? {
                let words = |key: &str| e.data[key].as_str().unwrap_or("");
                let subject = lang.pick((&format!("Ghi vào phiếu {number}"), &format!("Written into ticket {number}"))).trim_end().to_string();
                let body = format!("{}\n{}", words("text"), words("who"));
                let kind = if kind == "incident.note" { "note" } else { "resolve" }.to_string();
                queue(db, way, &Text { kind, subject, body, at: e.at, mark: Some(mark), level: 3, ..Text::default() })?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// The ticket of a fault or an incident: the way, its language, the mark and the number. What is said while the way is off waits for it.
fn ticket(db: &Connection, reference: &str) -> Result<Option<(i64, Lang, String, String)>> {
    let mut ask = db.prepare_cached("SELECT w.id,w.lang,t.mark,t.number FROM alert_ticket t JOIN alert_way w ON w.id=t.way WHERE t.ref=?1")?;
    Ok(ask.query_row([reference], |r| Ok((r.get(0)?, Lang::parse(&r.get::<_, String>(1)?), r.get(2)?, r.get(3)?))).optional()?)
}

/// The mark of the ticket of a fault or an incident. It stays also when the beginning is put right later.
fn mark(db: &Connection, now: i64, way: i64, reference: &str, began: i64) -> Result<String> {
    if let Some(mark) = db.query_row("SELECT mark FROM alert_ticket WHERE ref=?1", [reference], |r| r.get(0)).optional()? {
        return Ok(mark);
    }
    // ServiceNow keeps 100 characters, and a comma or ^ would end the question for it.
    let short: String = reference.chars().map(|c| if c.is_ascii_alphanumeric() || ":._-".contains(c) { c } else { '-' }).take(60).collect();
    let mark = format!("sr-ops-center:{short}:{began}");
    db.execute("INSERT OR REPLACE INTO alert_ticket(mark,way,ref,made) VALUES(?1,?2,?3,?4)", params![mark, way, reference, now])?;
    Ok(mark)
}

/// Of two faults that become one, one ticket goes on. The other one says where.
fn one_ticket(db: &Connection, now: i64, from: &str, into: &str) -> Result<()> {
    let Some(mark) = db.query_row("SELECT mark FROM alert_ticket WHERE ref=?1", [from], |r| r.get::<_, String>(0)).optional()? else { return Ok(()) };
    if db.execute("UPDATE OR IGNORE alert_ticket SET ref=?2 WHERE mark=?1", [mark.as_str(), into])? > 0 {
        // Its number may have been told to the one that is not shown any more.
        return tell_number(db, now, &mark);
    }
    if let (Some((way, lang, mark, _)), Some((_, _, _, other))) = (ticket(db, from)?, ticket(db, into)?) {
        let (subject, body) = match lang {
            Lang::Vi => ("Thuộc về một sự cố khác".to_string(), format!("Đây là một phần của cùng một sự cố lớn hơn. Theo dõi tiếp ở phiếu kia. {other}")),
            _ => ("Part of another incident".to_string(), format!("This is part of one larger incident. It goes on in the other ticket. {other}")),
        };
        queue(db, way, &Text { kind: "joined".into(), subject, body: body.trim_end().into(), at: now, mark: Some(mark), level: 3, ..Text::default() })?;
    }
    db.execute("UPDATE alert_ticket SET ref=NULL WHERE mark=?1", [mark])?;
    Ok(())
}

/// A person wants a ticket for an incident. Asking again while there is one changes nothing.
fn ask(db: &Connection, e: &Event) -> Result<()> {
    let way = db
        .query_row("SELECT id,lang,names FROM alert_way WHERE kind=?1 AND active", [SNOW], |r| {
            Ok(Way {
                id: r.get(0)?,
                lang: Lang::parse(&r.get::<_, String>(1)?),
                names: r.get(2)?,
                least: NEVER,
                since: 0,
                tickets: true,
                off: false,
                wait: None,
                sites: Vec::new(),
            })
        })
        .optional()?;
    let Some(w) = way else { return Ok(()) };
    let there: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM alert_ticket t WHERE t.ref=?1 AND (t.number<>''
           OR EXISTS(SELECT 1 FROM alert_message m WHERE m.way=t.way AND m.mark=t.mark AND m.sent IS NULL AND m.given_up IS NULL)))",
        [&e.reference],
        |r| r.get(0),
    )?;
    if there {
        return Ok(());
    }
    // Somebody looked: it may be made again.
    db.execute("UPDATE alert_ticket SET asked=NULL WHERE ref=?1 AND number='' AND asked<=?2", params![e.reference, e.at - MAY_COME])?;
    let words_of = |key: &str| e.data[key].as_str().unwrap_or("");
    let fault = faults(db, Some(&e.reference))?.pop();
    let (began, stage) = (fault.as_ref().map_or(e.data["began"].as_i64().unwrap_or(e.at), |f| f.began), fault.as_ref().map(Fault::stage));
    let (subject, body) = match &fault {
        Some(f) => words(db, &w, f, if f.major { "major" } else { "began" })?,
        None => {
            let (place, at) = (words_of("place"), clock(began));
            let began = w.lang.pick((&format!("Bắt đầu lúc {at}."), &format!("It began at {at}."))).to_string();
            (
                words_of("what").to_string(),
                [place, &began, &db::setting(db, SITE)?.unwrap_or_default()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n"),
            )
        }
    };
    let mark = mark(db, e.at, w.id, &e.reference, began)?;
    let level = e.data["severity"].as_i64().unwrap_or(3);
    queue(db, w.id, &Text { kind: "ticket".into(), subject, body, at: e.at, mark: Some(mark), level, ..Text::default() })?;
    if let Some(stage) = stage {
        told(db, w.id, &e.reference, stage)?;
    }
    Ok(())
}

fn told(db: &Connection, way: i64, reference: &str, stage: i64) -> Result<()> {
    db.execute(
        "INSERT INTO alert_told(way,ref,stage) VALUES(?1,?2,?3) ON CONFLICT(way,ref) DO UPDATE SET stage=excluded.stage",
        params![way, reference, stage],
    )?;
    Ok(())
}

struct Fault {
    key: String,
    began: i64,
    /// When more devices joined or it became major: whoever is asked since then has not heard of that.
    grew: i64,
    place: String,
    major: bool,
    everything: bool,
    assets: Vec<i64>,
    ended: Option<i64>,
    /// Devices that did not answer again although it ended.
    aside: i64,
    /// Devices that answered again when it ended.
    back: i64,
    /// What happened and what to do first, for a fault that brings its own words.
    said: Option<Said>,
}

struct Said {
    what: [String; 2],
    first: [String; 2],
}

impl Said {
    fn read(text: &str) -> Option<Said> {
        let all: base::Value = base::serde_json::from_str(text).ok()?;
        let both = |key: &str| Some([all[key][0].as_str()?.to_owned(), all[key][1].as_str()?.to_owned()]);
        Some(Said { what: both("what")?, first: both("first").unwrap_or_default() })
    }

    /// Subject and text of a message about it.
    fn words(&self, lang: Lang, f: &Fault, kind: &str, place: &str) -> (String, String) {
        let (vi, i, began) = (lang == Lang::Vi, usize::from(lang != Lang::Vi), clock(f.began));
        match (kind, f.ended) {
            ("ended", Some(ended)) => {
                let (until, took) = (clock(ended), lang.span(ended - f.began));
                if vi {
                    (format!("Dịch vụ đã chạy lại: {place}"), format!("Không được từ {began} đến {until}, tổng cộng {took}."))
                } else {
                    (format!("The service works again: {place}"), format!("It failed from {began} until {until}, {took} in total."))
                }
            }
            ("aside", _) if vi => (format!("Ngừng theo dõi: {place}"), format!("Kiểm tra này đã được đổi, tắt hoặc xóa. Không được từ {began}.")),
            ("aside", _) => (format!("No longer watched: {place}"), format!("The check was changed, switched off or removed. It failed since {began}.")),
            _ => {
                let since = if vi { format!("Bắt đầu lúc {began}.") } else { format!("It began at {began}.") };
                (self.what[i].clone(), format!("{since} {}", self.first[i]))
            }
        }
    }
}

impl Fault {
    /// How its end is told. One that people put aside is not solved, so a ticket stays open.
    fn end(&self) -> &'static str {
        if self.aside > 0 { "aside" } else { "ended" }
    }

    fn stage(&self) -> i64 {
        if self.major { MAJOR } else { BEGAN }
    }

    fn level(&self) -> i64 {
        match (self.everything, self.major) {
            (true, _) => 1,
            (_, true) => 2,
            _ => 3,
        }
    }
}

struct Way {
    id: i64,
    lang: Lang,
    least: i64,
    names: bool,
    since: i64,
    /// It makes tickets, and each message is about one of them.
    tickets: bool,
    /// Switched off. Its tickets still get to know the end once it is on again.
    off: bool,
    /// Minutes, if it has its own.
    wait: Option<i64>,
    /// The buildings it is for. Empty: all.
    sites: Vec<i64>,
}

impl Way {
    /// Whether it says anything about this fault by itself.
    fn hears(&self, f: &Fault, place: &HashMap<i64, i64>) -> bool {
        let grave = match self.least {
            EVERY => true,
            ONLY_MAJOR => f.major || f.everything,
            ONLY_ALL => f.everything,
            _ => false,
        };
        // A device that is no longer known belongs to nobody, so everybody hears of it.
        // The same for a fault with words of its own that is linked to no device.
        let nobodys = f.said.is_some() && f.assets.is_empty();
        grave && (self.sites.is_empty() || f.everything || nobodys || f.assets.iter().any(|a| place.get(a).is_none_or(|s| self.sites.contains(s))))
    }
}

/// All faults that are known, or one.
fn faults(db: &Connection, one: Option<&str>) -> Result<Vec<Fault>> {
    Ok(db
        .prepare_cached(
            "SELECT ref,began,place,major,everything,assets,ended,grew,aside,back,said FROM alert_fault WHERE ?1 IS NULL OR ref=?1 ORDER BY began,ref",
        )?
        .query_map([one], |r| {
            let assets: String = r.get(5)?;
            Ok(Fault {
                key: r.get(0)?,
                began: r.get(1)?,
                place: r.get(2)?,
                major: r.get(3)?,
                everything: r.get(4)?,
                assets: serde_json::from_str(&assets).unwrap_or_default(),
                ended: r.get(6)?,
                grew: r.get(7)?,
                aside: r.get(8)?,
                back: r.get(9)?,
                said: Said::read(&r.get::<_, String>(10)?),
            })
        })?
        .collect::<Result<_, _>>()?)
}

/// Writes down what each way has to say now.
fn decide(db: &Connection, now: i64) -> Result<()> {
    // The clock may have been ahead: nothing begins in the future.
    db.execute("UPDATE alert_way SET since=?1 WHERE since>?1", [now])?;
    db.execute("UPDATE alert_fault SET began=MIN(began,?1),grew=MIN(grew,?1) WHERE MAX(began,grew)>?1", [now])?;
    let faults = faults(db, None)?;
    if faults.is_empty() {
        return Ok(());
    }
    let wait = db::setting_or(db, WAIT.0, WAIT.1)?;
    let known: Vec<i64> = db.prepare_cached("SELECT id FROM base_site")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    let ways: Vec<Way> = db
        .prepare_cached("SELECT id,lang,only_major,names,since,kind=?1,NOT active,wait,sites FROM alert_way WHERE active OR kind=?1 ORDER BY id")?
        .query_map([SNOW], |r| {
            let sites: String = r.get(8)?;
            let mut sites: Vec<i64> = serde_json::from_str(&sites).unwrap_or_default();
            // With all its buildings gone it hears about everything rather than about nothing.
            sites.retain(|s| known.contains(s));
            Ok(Way {
                id: r.get(0)?,
                lang: Lang::parse(&r.get::<_, String>(1)?),
                least: r.get(2)?,
                names: r.get(3)?,
                since: r.get(4)?,
                tickets: r.get(5)?,
                off: r.get(6)?,
                wait: r.get(7)?,
                sites,
            })
        })?
        .collect::<Result<_, _>>()?;
    let place: HashMap<i64, i64> = if ways.iter().all(|w| w.sites.is_empty()) {
        HashMap::new()
    } else {
        db.prepare_cached("SELECT a.id,z.site FROM base_asset a JOIN base_zone z ON z.id=a.zone")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?
    };
    for w in &ways {
        let wait = w.wait.unwrap_or(wait) * MINUTE;
        for f in &faults {
            let had: i64 = db
                .prepare_cached("SELECT stage FROM alert_told WHERE way=?1 AND ref=?2")?
                .query_row(params![w.id, f.key], |r| r.get(0))
                .optional()?
                .unwrap_or(0);
            let (stage, spared) = (f.stage(), !w.hears(f, &place));
            let kind = match f.ended {
                Some(_) if had > 0 && !w.off => f.end(),
                Some(_) if had > 0 && ticket(db, &f.key)?.is_some_and(|t| t.0 == w.id) => f.end(),
                Some(_) => continue,
                // Nothing but the end is said by a way that is off, and only into a ticket.
                None if w.off => continue,
                None if had >= stage || (had == 0 && (spared || f.began.max(f.grew) < w.since || now - f.began < wait)) => continue,
                None if f.major => "major",
                None => "began",
            };
            let (subject, body) = words(db, w, f, kind)?;
            let mark = if w.tickets { Some(mark(db, now, w.id, &f.key, f.began)?) } else { None };
            queue(db, w.id, &Text { kind: kind.into(), subject, body, at: now, mark, level: f.level(), ..Text::default() })?;
            if f.ended.is_none() {
                told(db, w.id, &f.key, stage)?;
            }
        }
    }
    db.execute("DELETE FROM alert_fault WHERE ended IS NOT NULL", [])?;
    Ok(())
}

fn queue(db: &Connection, way: i64, t: &Text) -> Result<()> {
    db.execute(
        "INSERT INTO alert_message(way,made,kind,subject,body,next,mark,level) VALUES(?1,?2,?3,?4,?5,?2,?6,?7)",
        params![way, t.at, t.kind, t.subject, t.body, t.mark, t.level],
    )?;
    Ok(())
}

fn clock(at: i64) -> String {
    text::local(at).format("%H:%M %d/%m/%Y").to_string()
}

/// So many devices are named at most.
const NAMED: usize = 10;

fn words(db: &Connection, w: &Way, f: &Fault, kind: &str) -> Result<(String, String)> {
    let vi = w.lang == Lang::Vi;
    let place = match (f.everything, vi) {
        (true, true) => "toàn bộ mạng",
        (true, false) => "the whole network",
        _ => &f.place,
    };
    let devices = w.lang.count(f.assets.len() as i64, ("thiết bị", "device"));
    let began = clock(f.began);
    let (subject, mut body) = match &f.said {
        Some(said) => said.words(w.lang, f, kind, place),
        None => match (kind, f.ended) {
            ("ended", Some(ended)) => {
                let (until, took) = (clock(ended), w.lang.span(ended - f.began));
                if vi {
                    (format!("Đã có lại kết nối: {place}"), format!("Mất kết nối từ {began} đến {until}, tổng cộng {took}."))
                } else {
                    (format!("Connection is back: {place}"), format!("It was lost from {began} until {until}, {took} in total."))
                }
            }
            ("aside", _) => {
                let (n, back) = (w.lang.count(f.aside, ("thiết bị", "device")), w.lang.count(f.back, ("thiết bị", "device")));
                match (vi, f.back == 0) {
                    (true, true) => (
                        format!("Ngừng theo dõi: {place}"),
                        format!("{n} chưa trả lời lại (đã tạm dừng, gỡ, đổi địa chỉ hoặc đang bảo trì). Mất kết nối từ {began}."),
                    ),
                    (true, false) => (
                        format!("Đã có lại một phần kết nối: {place}"),
                        format!("{back} đã trả lời lại, {n} chưa (đã tạm dừng, gỡ, đổi địa chỉ hoặc đang bảo trì). Mất kết nối từ {began}."),
                    ),
                    (false, true) => (
                        format!("No longer watched: {place}"),
                        format!("{n} did not answer again (paused, taken out, given another address or in maintenance). The loss began at {began}."),
                    ),
                    (false, false) => (
                        format!("Connection is partly back: {place}"),
                        format!(
                            "Answering again: {back}. Not yet: {n} (paused, taken out, given another address or in maintenance). The loss began at {began}."
                        ),
                    ),
                }
            }
            ("major", _) if vi => (format!("Sự cố lớn: {place}"), format!("{devices} không trả lời. Bắt đầu lúc {began}.")),
            ("major", _) => (format!("Major fault: {place}"), format!("No answer from {devices}. It began at {began}.")),
            _ if vi => (format!("Mất kết nối: {place}"), format!("{devices} không trả lời. Bắt đầu lúc {began}.")),
            _ => (format!("Connection lost: {place}"), format!("No answer from {devices}. It began at {began}.")),
        },
    };
    if w.names && !matches!(kind, "ended" | "aside") && !f.assets.is_empty() {
        let mut ask = db.prepare_cached("SELECT name FROM base_asset WHERE id=?1")?;
        let named = f
            .assets
            .iter()
            .take(NAMED)
            .filter_map(|id| ask.query_row([id], |r| r.get::<_, String>(0)).optional().transpose())
            .collect::<Result<Vec<_>, _>>()?;
        body += &format!("\n{}", named.join(", "));
        if let more @ 1.. = f.assets.len().saturating_sub(NAMED) {
            body += &if vi { format!(" và {more} thiết bị khác") } else { format!(" and {more} more") };
        }
    }
    if let Some(site) = db::setting(db, SITE)?.filter(|s| !s.is_empty()) {
        body += &format!("\n{site}");
    }
    Ok((subject, body))
}

/// With more than this many waiting for one way, one message says it all.
const APART: usize = 3;
const LINES: usize = 30;
/// Tickets are made one by one. A round begins no further one after this time.
const TICKETS_AT_ONCE: usize = 5;
const ROUND: i64 = 20 * SECOND;
/// ServiceNow may still be making a ticket after it was given up here. Within this time it is only looked for: ServiceNow itself
/// ends a request after a minute.
const MAY_COME: i64 = 3 * MINUTE;
const LOOK_AGAIN: i64 = 30 * SECOND;
const GIVE_UP: i64 = DAY;
const LONGEST: i64 = 15 * MINUTE;
const KEEP: i64 = 90 * DAY;
const KEEP_TICKET: i64 = 400 * DAY;

/// How a message went out that at least one address took.
#[derive(Debug, Default, PartialEq)]
struct Sent {
    /// What a person should know nevertheless.
    note: Option<String>,
    /// Addresses that may take it later.
    left: Vec<String>,
    /// The ticket that the message was about.
    ticket: Option<snow::Ticket>,
}

type Send = fn(&str, &Config, &str, &Text) -> Result<Sent>;

struct Round {
    way: i64,
    /// An address that did not take a message the others have. It waits on its own and holds up nobody.
    only: Option<String>,
    kind: String,
    config: Vec<u8>,
    /// Each text with the messages that it stands for.
    texts: Vec<(Vec<i64>, Text)>,
}

/// Counts a try and says when the next one is. Nothing of this way, or for this one address, goes out before that.
fn later(db: &Connection, now: i64, way: i64, only: Option<&str>, message: i64) -> Result<()> {
    let tries: i64 = db.query_row("UPDATE alert_message SET tries=tries+1 WHERE id=?1 RETURNING tries", [message], |r| r.get(0)).optional()?.unwrap_or(1);
    db.execute("UPDATE alert_message SET next=?2 WHERE way=?1 AND only IS ?3 AND sent IS NULL AND given_up IS NULL", params![way, now + pause(tries), only])?;
    Ok(())
}

fn pause(tries: i64) -> i64 {
    ((5 * SECOND) << tries.min(10)).min(LONGEST)
}

/// A time that is too far away is from a clock that was ahead.
fn waits_for(next: i64, now: i64) -> bool {
    next > now && next <= now + LONGEST
}

/// Gives up what is too old, and forgets what is much older.
fn tidy(db: &Connection, now: i64) -> Result<()> {
    // One that was never tried gets its turn first: the clock may have jumped, or the service stood still. What has to be written
    // into a ticket waits as long as the way is off.
    db.execute(
        "UPDATE alert_message SET given_up=?1 WHERE sent IS NULL AND given_up IS NULL AND made<?2
           AND (CASE WHEN way IN (SELECT id FROM alert_way WHERE active) THEN tries>0 ELSE NOT (mark IS NOT NULL AND kind IN ('ended','aside','joined','note','resolve','found')) END)",
        [now, now - GIVE_UP],
    )?;
    db.execute("DELETE FROM alert_message WHERE made<?1", [now - KEEP])?;
    db.execute("DELETE FROM alert_ticket WHERE made<?1", [now - KEEP_TICKET])?;
    Ok(())
}

/// Sends what is due, without the tickets. Every way on its own, the oldest message first; nothing is locked meanwhile.
fn deliver(db: &mut Connection, now: i64, send: Send) -> Result<()> {
    tidy(db, now)?;
    let proxy = db::setting(db, PROXY)?.unwrap_or_default();
    let ways: Vec<(i64, String, String, Vec<u8>)> = db
        .prepare_cached("SELECT id,kind,lang,config FROM alert_way WHERE active AND kind<>?1")?
        .query_map([SNOW], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;
    let mut rounds = Vec::new();
    for (way, kind, lang, config) in ways {
        let mut waits: BTreeMap<Option<String>, Vec<(i64, i64, Text)>> = BTreeMap::new();
        let mut ask =
            db.prepare_cached("SELECT id,next,kind,subject,body,made,only FROM alert_message WHERE way=?1 AND sent IS NULL AND given_up IS NULL ORDER BY id")?;
        let mut rows = ask.query([way])?;
        while let Some(r) = rows.next()? {
            let text = Text { kind: r.get(2)?, subject: r.get(3)?, body: r.get(4)?, at: r.get(5)?, level: 3, ..Text::default() };
            waits.entry(r.get(6)?).or_default().push((r.get(0)?, r.get(1)?, text));
        }
        for (only, waits) in waits {
            // A newer message does not overtake one that could not be sent.
            if waits.first().is_none_or(|(_, next, _)| waits_for(*next, now)) {
                continue;
            }
            let texts =
                if waits.len() > APART { vec![together(Lang::parse(&lang), waits)] } else { waits.into_iter().map(|(id, _, t)| (vec![id], t)).collect() };
            rounds.push(Round { way, only, kind: kind.clone(), config: config.clone(), texts });
        }
    }
    // Written down before anything goes out: a message whose sending cannot be written down would go out again and again.
    let tx = db.transaction_with_behavior(base::rusqlite::TransactionBehavior::Immediate)?;
    for r in &rounds {
        later(&tx, now, r.way, r.only.as_deref(), r.texts[0].0[0])?;
    }
    tx.commit()?;
    let db = &*db;
    std::thread::scope(|all| {
        let (say, hear) = std::sync::mpsc::channel();
        for r in &rounds {
            let (say, proxy) = (say.clone(), &proxy);
            all.spawn(move || {
                let config = open(&r.config).map(|mut c| {
                    if let Some(one) = &r.only {
                        c.insert("to".into(), one.clone());
                    }
                    c
                });
                for (n, (ids, t)) in r.texts.iter().enumerate() {
                    let sent = config.as_ref().map_err(|e| base::anyhow!("{e:#}")).and_then(|c| send(&r.kind, c, proxy, t));
                    let failed = sent.is_err();
                    let _ = say.send((r, n, ids, t, sent));
                    if failed {
                        break;
                    }
                }
            });
        }
        drop(say);
        // Written down as soon as it is known, so that a stop in between repeats as little as possible.
        for (r, n, ids, t, sent) in hear {
            match sent {
                Ok(Sent { note, left, .. }) => {
                    let tx = db.unchecked_transaction()?;
                    for id in ids {
                        tx.execute("UPDATE alert_message SET sent=?2,why=?3 WHERE id=?1", params![*id, now, note])?;
                    }
                    for one in left {
                        tx.execute(
                            "INSERT INTO alert_message(way,made,kind,subject,body,next,tries,why,only) VALUES(?1,?2,?3,?4,?5,?6,1,?7,?8)",
                            params![r.way, t.at, t.kind, t.subject, t.body, now + 10 * SECOND, note, one],
                        )?;
                    }
                    tx.commit()?;
                }
                Err(e) => {
                    db.execute("UPDATE alert_message SET why=?2 WHERE id=?1", params![ids[0], format!("{e:#}")])?;
                    if n > 0 {
                        later(db, now, r.way, r.only.as_deref(), ids[0])?;
                    }
                }
            }
        }
        Ok(())
    })
}

/// Does what is due with tickets. Each of them waits on its own; all wait only while ServiceNow does not answer or not take the
/// account.
fn tickets(db: &mut Connection, now: i64, send: Send) -> Result<()> {
    tidy(db, now)?;
    let begun = std::time::Instant::now();
    let clock = || now + i64::try_from(begun.elapsed().as_millis()).unwrap_or(0);
    type Snow = (i64, Vec<u8>, i64, i64);
    let way: Option<Snow> = db
        .query_row("SELECT id,config,tries,next FROM alert_way WHERE kind=?1 AND active", [SNOW], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .optional()?;
    let Some((way, config, tries, _)) = way.filter(|w| !waits_for(w.3, now)) else { return Ok(()) };
    // What each ticket waits for, in its order. Those come first that were tried least.
    type Waits = Vec<(i64, i64, i64, Text)>;
    let mut waits: BTreeMap<Option<String>, Waits> = BTreeMap::new();
    let mut ask = db.prepare_cached(
        "SELECT id,tries,next,kind,subject,body,made,mark,level FROM alert_message WHERE way=?1 AND sent IS NULL AND given_up IS NULL ORDER BY id",
    )?;
    let mut rows = ask.query([way])?;
    while let Some(r) = rows.next()? {
        let text = Text { kind: r.get(3)?, subject: r.get(4)?, body: r.get(5)?, at: r.get(6)?, mark: r.get(7)?, level: r.get(8)?, ..Text::default() };
        waits.entry(text.mark.clone()).or_default().push((r.get(0)?, r.get(1)?, r.get(2)?, text));
    }
    drop(rows);
    drop(ask);
    let mut due: Vec<_> = waits.into_values().filter(|all| !waits_for(all[0].2, now)).collect();
    if due.is_empty() {
        return Ok(());
    }
    due.sort_by_key(|all| (all[0].1, all[0].0));
    // Written down before anything goes out, as with the other ways.
    let hold = |db: &Connection, tries: i64, next: i64| db.execute("UPDATE alert_way SET tries=?2,next=?3 WHERE id=?1", params![way, tries, next]);
    hold(db, tries + 1, now + pause(tries + 1))?;
    let proxy = db::setting(db, PROXY)?.unwrap_or_default();
    let config = open(&config);
    let mut held = None;
    for (message, tries, _, mut t) in due.into_iter().flatten().take(TICKETS_AT_ONCE) {
        if clock() - now > ROUND {
            break;
        }
        if held.is_some() && held == t.mark {
            continue;
        }
        t.known = db.query_row("SELECT id FROM alert_ticket WHERE mark=?1 AND id<>''", [&t.mark], |r| r.get(0)).optional()?;
        match (&t.mark, &t.known, t.kind.as_str()) {
            (Some(mark), None, "began" | "major" | "ticket") => t.make = may_make(db, way, mark, clock())?,
            (Some(mark), None, "found") => t.make = must_have_come(db, mark, clock())?,
            _ => {}
        }
        let sent = config.as_ref().map_err(|e| base::anyhow!("{e:#}")).and_then(|c| send(SNOW, c, &proxy, &t));
        let at = clock();
        let tx = db.unchecked_transaction()?;
        let stuck = sent.as_ref().err().map(|e| e.downcast_ref::<snow::Stuck>().map(|s| s.unsure));
        if t.make && t.kind != "found" {
            // Without an answer the time counts from now on: it may have been asked just before.
            tx.execute("UPDATE alert_ticket SET asked=?2 WHERE mark=?1", params![t.mark, (stuck == Some(Some(true))).then_some(at)])?;
        }
        match sent {
            Ok(Sent { note, ticket, .. }) => {
                if let (Some(mark), Some(ticket)) = (&t.mark, ticket) {
                    seen(&tx, now, mark, &ticket)?;
                }
                tx.execute("UPDATE alert_message SET sent=?2,why=?3 WHERE id=?1", params![message, now, note])?;
            }
            Err(e) => {
                let unsure = stuck == Some(Some(true));
                let next = if stuck == Some(None) { now } else { at + if unsure { LOOK_AGAIN } else { pause(tries + 1) } };
                // Not found, and without a mark that proves nothing: a person has to look.
                let nobody_knows =
                    unsure && t.mark.as_deref().map_or(Ok(false), |mark| Ok::<_, base::Error>(must_have_come(&tx, mark, at)? && !kept(&tx, mark)?))?;
                let why = if nobody_knows { snow::NOT_KNOWN.to_string() } else { format!("{e:#}") };
                tx.execute(
                    "UPDATE alert_message SET tries=tries+1,why=?2,next=?3,given_up=?4 WHERE id=?1",
                    params![message, why, next, nobody_knows.then_some(now)],
                )?;
                if nobody_knows
                    && let Some(reference) = tx.query_row("SELECT ref FROM alert_ticket WHERE mark=?1", [&t.mark], |r| r.get::<_, Option<String>>(0))?
                {
                    db::event(&tx, now, "ticket.unsure", &reference, &json!({}))?;
                }
            }
        }
        if stuck != Some(None) {
            hold(&tx, 0, 0)?;
        }
        tx.commit()?;
        match stuck {
            None => {}
            Some(None) => break,
            Some(Some(_)) => held = t.mark,
        }
    }
    Ok(())
}

/// Whether the newest ticket came back with its mark, if there is one.
fn newest_kept(db: &Connection, way: i64) -> Result<Option<bool>> {
    let newest = "SELECT kept FROM alert_ticket WHERE way=?1 AND number<>'' ORDER BY made DESC,mark LIMIT 1";
    Ok(db.query_row(newest, [way], |r| r.get(0)).optional()?)
}

/// Switches a way on or off. Nobody hears later about what happened while it was off, only the end is written into the tickets
/// that are there.
fn turn(db: &Connection, now: i64, way: i64, on: bool) -> Result<()> {
    db.execute("UPDATE alert_way SET active=?2,tries=0,next=0,since=CASE WHEN ?2 THEN ?3 ELSE since END WHERE id=?1", params![way, on, now])?;
    // One that ServiceNow may have made without saying so is still looked for, but not made any more.
    db.execute(
        "UPDATE alert_message SET kind='found' WHERE way=?1 AND sent IS NULL AND given_up IS NULL AND kind IN ('began','major','ticket')
           AND mark IN (SELECT mark FROM alert_ticket WHERE asked IS NOT NULL AND number='')",
        [way],
    )?;
    db.execute(
        "DELETE FROM alert_message WHERE way=?1 AND sent IS NULL AND given_up IS NULL AND NOT (mark IS NOT NULL AND kind IN ('ended','aside','joined','note','resolve','found'))",
        [way],
    )?;
    db.execute("UPDATE alert_message SET tries=0,next=?2 WHERE way=?1 AND sent IS NULL AND given_up IS NULL", params![way, now])?;
    db.execute(
        "DELETE FROM alert_told WHERE way=?1 AND NOT EXISTS(SELECT 1 FROM alert_ticket t WHERE t.way=?1 AND t.ref=alert_told.ref AND (t.number<>'' OR t.asked IS NOT NULL))",
        [way],
    )?;
    Ok(())
}

/// The tickets of a way that is removed stay in ServiceNow, and nothing is written into them any more.
fn forget_tickets(db: &Connection, now: i64, way: i64) -> Result<()> {
    let all = db
        .prepare_cached("SELECT ref FROM alert_ticket WHERE way=?1 AND ref IS NOT NULL")?
        .query_map([way], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    for reference in all {
        db::event(db, now, "ticket.gone", &reference, &json!({}))?;
    }
    Ok(())
}

/// Whether a ticket that was asked for without an answer must be in ServiceNow by now, if it was made.
fn must_have_come(db: &Connection, mark: &str, at: i64) -> Result<bool> {
    let asked: Option<i64> = db.query_row("SELECT asked FROM alert_ticket WHERE mark=?1", [mark], |r| r.get(0)).optional()?.flatten();
    Ok(asked.is_none_or(|asked| asked <= at - MAY_COME))
}

/// Whether this ticket carries its mark, or would if it was made.
fn kept(db: &Connection, mark: &str) -> Result<bool> {
    Ok(db.query_row("SELECT kept FROM alert_ticket WHERE mark=?1", [mark], |r| r.get(0)).optional()?.unwrap_or(false))
}

/// Whether the ticket may be made now if it is not found, and writes down that it is asked for: a stop in between tells nobody
/// how it ended. After such an end it may only be made again when the first one must have come by now and would have been found:
/// that is only known when the ticket before it came back with its mark.
fn may_make(db: &Connection, way: i64, mark: &str, at: i64) -> Result<bool> {
    // The clock may have been ahead.
    db.execute("UPDATE alert_ticket SET asked=?2 WHERE mark=?1 AND asked>?2", params![mark, at])?;
    let proven = newest_kept(db, way)? == Some(true);
    Ok(db.execute(
        "UPDATE alert_ticket SET asked=?2,kept=?4 WHERE mark=?1 AND (asked IS NULL OR asked<=?3 AND kept)",
        params![mark, at, at - MAY_COME, proven],
    )? > 0)
}

/// Writes down how a ticket is. Others hear of it only when something changed.
fn seen(db: &Connection, now: i64, mark: &str, t: &snow::Ticket) -> Result<()> {
    db.execute("UPDATE alert_ticket SET id=?2,kept=?3 WHERE mark=?1", params![mark, t.id, t.mark == mark])?;
    let changed = db.execute(
        "UPDATE alert_ticket SET number=?2,link=?3,state=?4,who=?5,closed=?6 WHERE mark=?1 AND (number,link,state,who,closed)<>(?2,?3,?4,?5,?6)",
        params![mark, t.number, t.link, t.state, t.who, t.closed],
    )?;
    if changed > 0 { tell_number(db, now, mark) } else { Ok(()) }
}

/// Says to the other modules how the ticket is, once it has a number.
fn tell_number(db: &Connection, now: i64, mark: &str) -> Result<()> {
    let known = db
        .query_row("SELECT ref,number,link,state,who,closed FROM alert_ticket WHERE mark=?1 AND ref IS NOT NULL AND number<>''", [mark], |r| {
            let part = |n| r.get::<_, String>(n);
            Ok((part(0)?, json!({"number": part(1)?, "link": part(2)?, "state": part(3)?, "who": part(4)?, "closed": r.get::<_, bool>(5)?})))
        })
        .optional()?;
    if let Some((reference, how)) = known {
        db::event(db, now, "ticket.seen", &reference, &how)?;
    }
    Ok(())
}

type Read = fn(&Config, &str, &[String]) -> Result<Vec<snow::Ticket>>;

/// Asks how the tickets are that are not closed yet.
fn look(db: &mut Connection, now: i64, read: Read) -> Result<()> {
    let way: Option<(i64, Vec<u8>, i64, i64)> = db
        .query_row("SELECT id,config,tries,next FROM alert_way WHERE kind=?1 AND active", [SNOW], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .optional()?;
    // Asking about tickets waits as well while nothing goes through: ServiceNow locks an account that tries again and again.
    let Some((way, config, tries, next)) = way.filter(|w| !waits_for(w.3, now)) else { return Ok(()) };
    let open_ones: Vec<(String, String)> = db
        .prepare_cached(
            "SELECT id,mark FROM alert_ticket WHERE way=?1 AND ref IS NOT NULL AND number<>'' AND NOT closed AND made>?2 ORDER BY made DESC LIMIT 200",
        )?
        .query_map([way, now - KEEP], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    if open_ones.is_empty() {
        return Ok(());
    }
    let ids: Vec<String> = open_ones.iter().map(|(id, _)| id.clone()).collect();
    let proxy = db::setting(db, PROXY)?.unwrap_or_default();
    let all = open(&config).and_then(|c| read(&c, &proxy, &ids));
    let tx = db.transaction_with_behavior(base::rusqlite::TransactionBehavior::Immediate)?;
    let why = match all {
        Ok(all) => {
            for t in &all {
                for (_, mark) in open_ones.iter().filter(|(id, _)| *id == t.id) {
                    seen(&tx, now, mark, t)?;
                }
            }
            None
        }
        Err(e) => Some(format!("{e:#}")),
    };
    let hold = match &why {
        None => Some((0, 0)),
        Some(why) => snow::leave_it_alone(why).then(|| (tries + 1, now + pause(tries + 1))),
    };
    if let Some((more, until)) = hold {
        // Not when somebody put it right meanwhile.
        tx.execute("UPDATE alert_way SET tries=?4,next=?5 WHERE id=?1 AND tries=?2 AND next=?3", params![way, tries, next, more, until])?;
    }
    tx.execute("UPDATE alert_way SET unread=?2 WHERE id=?1 AND unread IS NOT ?2", params![way, why])?;
    Ok(tx.commit()?)
}

/// What was typed in for a way, or that this server cannot read it.
fn open(config: &[u8]) -> Result<Config> {
    let read = || -> Result<Config> { Ok(serde_json::from_str(&secret::open(config)?)?) };
    read().map_err(|_| base::anyhow!("this server cannot read what was typed in: type it in again"))
}

/// Many messages as one.
fn together(lang: Lang, all: Vec<(i64, i64, Text)>) -> (Vec<i64>, Text) {
    let n = all.len();
    let subject = lang.pick((&format!("{n} tin cảnh báo"), &format!("{n} alerts"))).to_string();
    let mut body: Vec<String> = all.iter().take(LINES).map(|(_, _, t)| format!("{}. {}", t.subject, t.body.lines().next().unwrap_or(""))).collect();
    if let more @ 1.. = n.saturating_sub(LINES) {
        body.push(lang.pick((&format!("và {more} tin khác"), &format!("and {more} more"))).to_string());
    }
    let at = all.last().map_or(0, |(_, _, t)| t.at);
    (all.iter().map(|(id, _, _)| *id).collect(), Text { kind: "several".into(), subject, body: body.join("\n"), at, level: 3, ..Text::default() })
}

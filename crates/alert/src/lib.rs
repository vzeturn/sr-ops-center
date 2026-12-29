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
use std::collections::BTreeMap;

pub const MODULE: Module = Module {
    id: "alert",
    name: ("Cảnh báo", "Alerts"),
    migrations: &[TABLES, TICKETS],
    wall: None,
    jobs: &[
        Job { name: "alert.read", every: 5 * SECOND, work: Work::Short(read) },
        Job { name: "alert.send", every: 5 * SECOND, work: Work::Short(|db, now| deliver(db, now, send::send)) },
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

/// A ticket belongs to the fault or the incident `ref`. It is made and found again by its mark, which never changes.
const TICKETS: &str = "
ALTER TABLE alert_message ADD COLUMN mark TEXT;
ALTER TABLE alert_message ADD COLUMN level INTEGER NOT NULL DEFAULT 3;
ALTER TABLE alert_way ADD COLUMN unread TEXT;
CREATE TABLE alert_ticket(
  mark TEXT PRIMARY KEY, way INTEGER NOT NULL REFERENCES alert_way(id) ON DELETE CASCADE, ref TEXT UNIQUE, made INTEGER NOT NULL,
  number TEXT NOT NULL DEFAULT '', link TEXT NOT NULL DEFAULT '', state TEXT NOT NULL DEFAULT '', who TEXT NOT NULL DEFAULT '',
  closed INTEGER NOT NULL DEFAULT 0) STRICT, WITHOUT ROWID;
CREATE INDEX alert_ticket_way ON alert_ticket(way);
";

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
            db.execute(
                "INSERT OR IGNORE INTO alert_fault(ref,began,place,major,everything,assets) VALUES(?1,?2,?3,?4,?5,?6)",
                params![e.reference, e.data["began"].as_i64().unwrap_or(e.at), place, yes("major"), yes("everything"), with("[]", numbers(&e.data["assets"]))?],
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
            db.execute("UPDATE alert_fault SET ended=MAX(began,?2) WHERE ref=?1", params![e.reference, e.data["ended"].as_i64().unwrap_or(e.at)])?;
        }
        "incident.ticket" => ask(db, e)?,
        kind @ ("incident.note" | "incident.resolve") => {
            if let Some((way, lang, mark, number)) = ticket(db, &e.reference)? {
                let words = |key: &str| e.data[key].as_str().unwrap_or("");
                let subject = lang.pick((&format!("Ghi vào phiếu {number}"), &format!("Written into ticket {number}"))).trim_end().to_string();
                let body = format!("{}\n{}", words("text"), words("who"));
                let kind = if kind == "incident.note" { "note" } else { "resolve" }.to_string();
                queue(db, way, &Text { kind, subject, body, at: e.at, mark: Some(mark), level: 3 })?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// The ticket of a fault or an incident, if its way is switched on: the way, its language, the mark and the number.
fn ticket(db: &Connection, reference: &str) -> Result<Option<(i64, Lang, String, String)>> {
    let mut ask = db.prepare_cached("SELECT w.id,w.lang,t.mark,t.number FROM alert_ticket t JOIN alert_way w ON w.id=t.way WHERE t.ref=?1 AND w.active")?;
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
        return Ok(());
    }
    if let (Some((way, lang, mark, _)), Some((_, _, _, other))) = (ticket(db, from)?, ticket(db, into)?) {
        let (subject, body) = match lang {
            Lang::Vi => ("Thuộc về một sự cố khác".to_string(), format!("Đây là một phần của cùng một sự cố lớn hơn. Theo dõi tiếp ở phiếu kia. {other}")),
            _ => ("Part of another incident".to_string(), format!("This is part of one larger incident. It goes on in the other ticket. {other}")),
        };
        queue(db, way, &Text { kind: "joined".into(), subject, body: body.trim_end().into(), at: now, mark: Some(mark), level: 3 })?;
    }
    db.execute("UPDATE alert_ticket SET ref=NULL WHERE mark=?1", [mark])?;
    Ok(())
}

/// A person wants a ticket for an incident. Asking again while there is one changes nothing.
fn ask(db: &Connection, e: &Event) -> Result<()> {
    let way = db
        .query_row("SELECT id,lang,only_major,names,since FROM alert_way WHERE kind=?1 AND active", [SNOW], |r| {
            Ok(Way { id: r.get(0)?, lang: Lang::parse(&r.get::<_, String>(1)?), least: r.get(2)?, names: r.get(3)?, since: r.get(4)?, tickets: true })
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
    queue(db, w.id, &Text { kind: "ticket".into(), subject, body, at: e.at, mark: Some(mark), level: e.data["severity"].as_i64().unwrap_or(3) })?;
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
}

impl Fault {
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
}

/// All faults that are known, or one.
fn faults(db: &Connection, one: Option<&str>) -> Result<Vec<Fault>> {
    Ok(db
        .prepare_cached("SELECT ref,began,place,major,everything,assets,ended,grew FROM alert_fault WHERE ?1 IS NULL OR ref=?1 ORDER BY began,ref")?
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
    let wait = db::setting_or(db, WAIT.0, WAIT.1)? * MINUTE;
    let ways: Vec<Way> = db
        .prepare_cached("SELECT id,lang,only_major,names,since,kind=?1 FROM alert_way WHERE active ORDER BY id")?
        .query_map([SNOW], |r| {
            Ok(Way { id: r.get(0)?, lang: Lang::parse(&r.get::<_, String>(1)?), least: r.get(2)?, names: r.get(3)?, since: r.get(4)?, tickets: r.get(5)? })
        })?
        .collect::<Result<_, _>>()?;
    for w in &ways {
        for f in &faults {
            let had: i64 = db
                .prepare_cached("SELECT stage FROM alert_told WHERE way=?1 AND ref=?2")?
                .query_row(params![w.id, f.key], |r| r.get(0))
                .optional()?
                .unwrap_or(0);
            let (stage, spared) = (f.stage(), w.least == NEVER || w.least == ONLY_MAJOR && !f.major);
            let kind = match f.ended {
                Some(_) if had > 0 => "ended",
                Some(_) => continue,
                None if had >= stage || (had == 0 && (spared || f.began.max(f.grew) < w.since || now - f.began < wait)) => continue,
                None if f.major => "major",
                None => "began",
            };
            let (subject, body) = words(db, w, f, kind)?;
            let mark = if w.tickets { Some(mark(db, now, w.id, &f.key, f.began)?) } else { None };
            queue(db, w.id, &Text { kind: kind.into(), subject, body, at: now, mark, level: f.level() })?;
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
    let (subject, mut body) = match (kind, f.ended) {
        ("ended", Some(ended)) => {
            let (until, took) = (clock(ended), w.lang.span(ended - f.began));
            if vi {
                (format!("Đã có lại kết nối: {place}"), format!("Mất kết nối từ {began} đến {until}, tổng cộng {took}."))
            } else {
                (format!("Connection is back: {place}"), format!("It was lost from {began} until {until}, {took} in total."))
            }
        }
        ("major", _) if vi => (format!("Sự cố lớn: {place}"), format!("{devices} không trả lời. Bắt đầu lúc {began}.")),
        ("major", _) => (format!("Major fault: {place}"), format!("No answer from {devices}. It began at {began}.")),
        _ if vi => (format!("Mất kết nối: {place}"), format!("{devices} không trả lời. Bắt đầu lúc {began}.")),
        _ => (format!("Connection lost: {place}"), format!("No answer from {devices}. It began at {began}.")),
    };
    if w.names && kind != "ended" {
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
/// Tickets are made one by one, and other ways wait until a round is over.
const TICKETS_AT_ONCE: usize = 5;
const GIVE_UP: i64 = DAY;
const LONGEST: i64 = 15 * MINUTE;
const KEEP: i64 = 90 * DAY;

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
    let pause = ((5 * SECOND) << tries.min(10)).min(LONGEST);
    db.execute("UPDATE alert_message SET next=?2 WHERE way=?1 AND only IS ?3 AND sent IS NULL AND given_up IS NULL", params![way, now + pause, only])?;
    Ok(())
}

/// Sends what is due. Every way on its own, the oldest message first; nothing is locked meanwhile.
fn deliver(db: &mut Connection, now: i64, send: Send) -> Result<()> {
    // One that was never tried gets its turn first: the clock may have jumped, or the service stood still.
    db.execute(
        "UPDATE alert_message SET given_up=?1 WHERE sent IS NULL AND given_up IS NULL AND made<?2 AND (tries>0 OR way IN (SELECT id FROM alert_way WHERE NOT active))",
        [now, now - GIVE_UP],
    )?;
    db.execute("DELETE FROM alert_message WHERE made<?1", [now - KEEP])?;
    let proxy = db::setting(db, PROXY)?.unwrap_or_default();
    let ways: Vec<(i64, String, String, Vec<u8>)> = db
        .prepare_cached("SELECT id,kind,lang,config FROM alert_way WHERE active")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;
    let mut rounds = Vec::new();
    for (way, kind, lang, config) in ways {
        let mut waits: BTreeMap<Option<String>, Vec<(i64, i64, Text)>> = BTreeMap::new();
        let mut ask = db.prepare_cached(
            "SELECT id,next,kind,subject,body,made,only,mark,level FROM alert_message WHERE way=?1 AND sent IS NULL AND given_up IS NULL ORDER BY id",
        )?;
        let mut rows = ask.query([way])?;
        while let Some(r) = rows.next()? {
            let text = Text { kind: r.get(2)?, subject: r.get(3)?, body: r.get(4)?, at: r.get(5)?, mark: r.get(7)?, level: r.get(8)? };
            waits.entry(r.get(6)?).or_default().push((r.get(0)?, r.get(1)?, text));
        }
        for (only, waits) in waits {
            // A newer message does not overtake one that could not be sent. A time that is too far away is from a clock that was ahead.
            if waits.first().is_none_or(|(_, next, _)| *next > now && *next <= now + LONGEST) {
                continue;
            }
            let apart = |all: Vec<(i64, i64, Text)>, most| all.into_iter().take(most).map(|(id, _, t)| (vec![id], t)).collect();
            let texts = match kind.as_str() {
                SNOW => apart(waits, TICKETS_AT_ONCE),
                _ if waits.len() > APART => vec![together(Lang::parse(&lang), waits)],
                _ => apart(waits, APART),
            };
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
                Ok(Sent { note, left, ticket }) => {
                    let tx = db.unchecked_transaction()?;
                    if let (Some(mark), Some(ticket)) = (&t.mark, ticket) {
                        seen(&tx, now, mark, &ticket)?;
                    }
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

/// Writes down how a ticket is. Others hear of it only when something changed.
fn seen(db: &Connection, now: i64, mark: &str, t: &snow::Ticket) -> Result<()> {
    let changed = db
        .query_row(
            "UPDATE alert_ticket SET number=?2,link=?3,state=?4,who=?5,closed=?6
             WHERE mark=?1 AND (number,link,state,who,closed)<>(?2,?3,?4,?5,?6) RETURNING ref",
            params![mark, t.number, t.link, t.state, t.who, t.closed],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?;
    if let Some(Some(reference)) = changed {
        db::event(db, now, "ticket.seen", &reference, &json!({"number": t.number, "link": t.link, "state": t.state, "who": t.who}))?;
    }
    Ok(())
}

type Read = fn(&Config, &str, &[String]) -> Result<Vec<(String, snow::Ticket)>>;

/// Asks how the tickets are that are not closed yet.
fn look(db: &mut Connection, now: i64, read: Read) -> Result<()> {
    let way: Option<(i64, Vec<u8>)> =
        db.query_row("SELECT id,config FROM alert_way WHERE kind=?1 AND active", [SNOW], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let Some((way, config)) = way else { return Ok(()) };
    let marks: Vec<String> = db
        .prepare_cached(
            "SELECT mark FROM alert_ticket WHERE way=?1 AND ref IS NOT NULL AND number<>'' AND NOT closed AND made>?2 ORDER BY made DESC LIMIT 200",
        )?
        .query_map([way, now - KEEP], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    if marks.is_empty() {
        return Ok(());
    }
    let proxy = db::setting(db, PROXY)?.unwrap_or_default();
    let all = open(&config).and_then(|c| read(&c, &proxy, &marks));
    let tx = db.transaction_with_behavior(base::rusqlite::TransactionBehavior::Immediate)?;
    let why = match all {
        Ok(all) => {
            for (mark, t) in &all {
                seen(&tx, now, mark, t)?;
            }
            None
        }
        Err(e) => Some(format!("{e:#}")),
    };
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
    (all.iter().map(|(id, _, _)| *id).collect(), Text { kind: "several".into(), subject, body: body.join("\n"), at, mark: None, level: 3 })
}

#[cfg(test)]
mod snow_tests;
#[cfg(test)]
mod tests;

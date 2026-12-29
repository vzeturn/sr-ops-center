//! Tells people outside of the pages that something is wrong: by mail, Teams, Telegram or a webhook.
//! First what has to be said is written down, then it is sent, so that nothing is lost while a server does not answer.

mod desk;
mod send;

use base::{
    DAY, Lang, MINUTE, Module, Result, SECOND, db,
    job::{self, Event, Job, Work},
    rusqlite::{Connection, OptionalExtension, params},
    secret, serde_json, text,
};
use send::{Config, Text};
use std::collections::BTreeMap;

pub const MODULE: Module = Module {
    id: "alert",
    name: ("Cảnh báo", "Alerts"),
    migrations: &[TABLES],
    wall: None,
    jobs: &[
        Job { name: "alert.read", every: 5 * SECOND, work: Work::Short(read) },
        Job { name: "alert.send", every: 5 * SECOND, work: Work::Short(|db, now| deliver(db, now, send::send)) },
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

/// Minutes that a fault has to last before anybody is told.
const WAIT: (&str, i64) = ("alert.wait", 1);
/// Address of the product, for the message.
const SITE: &str = "alert.site";
const PROXY: &str = "alert.proxy";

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
        _ => {}
    }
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

struct Way {
    id: i64,
    lang: Lang,
    only_major: bool,
    names: bool,
    since: i64,
}

/// Writes down what each way has to say now.
fn decide(db: &Connection, now: i64) -> Result<()> {
    // The clock may have been ahead: nothing begins in the future.
    db.execute("UPDATE alert_way SET since=?1 WHERE since>?1", [now])?;
    db.execute("UPDATE alert_fault SET began=MIN(began,?1),grew=MIN(grew,?1) WHERE MAX(began,grew)>?1", [now])?;
    let faults: Vec<Fault> = db
        .prepare_cached("SELECT ref,began,place,major,everything,assets,ended,grew FROM alert_fault ORDER BY began,ref")?
        .query_map([], |r| {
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
        .collect::<Result<_, _>>()?;
    if faults.is_empty() {
        return Ok(());
    }
    let wait = db::setting_or(db, WAIT.0, WAIT.1)? * MINUTE;
    let ways: Vec<Way> = db
        .prepare_cached("SELECT id,lang,only_major,names,since FROM alert_way WHERE active ORDER BY id")?
        .query_map([], |r| Ok(Way { id: r.get(0)?, lang: Lang::parse(&r.get::<_, String>(1)?), only_major: r.get(2)?, names: r.get(3)?, since: r.get(4)? }))?
        .collect::<Result<_, _>>()?;
    for w in &ways {
        for f in &faults {
            let told: i64 = db
                .prepare_cached("SELECT stage FROM alert_told WHERE way=?1 AND ref=?2")?
                .query_row(params![w.id, f.key], |r| r.get(0))
                .optional()?
                .unwrap_or(0);
            let stage = if f.major { MAJOR } else { BEGAN };
            let kind = match f.ended {
                Some(_) if told > 0 => "ended",
                Some(_) => continue,
                None if told >= stage || (told == 0 && (w.only_major && !f.major || f.began.max(f.grew) < w.since || now - f.began < wait)) => continue,
                None if f.major => "major",
                None => "began",
            };
            let (subject, body) = words(db, w, f, kind)?;
            queue(db, now, w.id, kind, &subject, &body)?;
            if f.ended.is_none() {
                db.execute(
                    "INSERT INTO alert_told(way,ref,stage) VALUES(?1,?2,?3) ON CONFLICT(way,ref) DO UPDATE SET stage=excluded.stage",
                    params![w.id, f.key, stage],
                )?;
            }
        }
    }
    db.execute("DELETE FROM alert_fault WHERE ended IS NOT NULL", [])?;
    Ok(())
}

fn queue(db: &Connection, now: i64, way: i64, kind: &str, subject: &str, body: &str) -> Result<()> {
    db.execute("INSERT INTO alert_message(way,made,kind,subject,body,next) VALUES(?1,?2,?3,?4,?5,?2)", params![way, now, kind, subject, body])?;
    Ok(())
}

/// So many devices are named at most.
const NAMED: usize = 10;

fn words(db: &Connection, w: &Way, f: &Fault, kind: &str) -> Result<(String, String)> {
    let (vi, clock) = (w.lang == Lang::Vi, |at: i64| text::local(at).format("%H:%M %d/%m/%Y").to_string());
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
        let mut ask =
            db.prepare_cached("SELECT id,next,kind,subject,body,made,only FROM alert_message WHERE way=?1 AND sent IS NULL AND given_up IS NULL ORDER BY id")?;
        let mut rows = ask.query([way])?;
        while let Some(r) = rows.next()? {
            let text = Text { kind: r.get(2)?, subject: r.get(3)?, body: r.get(4)?, at: r.get(5)? };
            waits.entry(r.get(6)?).or_default().push((r.get(0)?, r.get(1)?, text));
        }
        for (only, waits) in waits {
            // A newer message does not overtake one that could not be sent. A time that is too far away is from a clock that was ahead.
            if waits.first().is_none_or(|(_, next, _)| *next > now && *next <= now + LONGEST) {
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
                Ok(Sent { note, left }) => {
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
    (all.iter().map(|(id, _, _)| *id).collect(), Text { kind: "several".into(), subject, body: body.join("\n"), at })
}

#[cfg(test)]
mod tests;

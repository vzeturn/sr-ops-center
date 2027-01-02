//! What was heard is written here, in one transaction for many messages, and the rules are asked about each one. A fault is
//! one for a rule and a device, and ends when nothing of its kind came for a while.

use crate::{
    parse::Message,
    rules::{FAILED, FAILED_ACCOUNT, How, RULES, Rule, from_of, rule},
    winevent::Told,
};
use base::{
    DAY, HOUR, Result, db, json,
    rusqlite::{Connection, OptionalExtension, TransactionBehavior, params},
};

pub const KEEP: i64 = 30 * DAY;
/// With the longest text in each this is about 2 GB.
pub const MOST_ROWS: i64 = 1_000_000;
/// So many old rows go at once, so that the file is not locked for long.
const AT_ONCE: i64 = 5000;
/// So many matches are kept for the thresholds, whatever floods in.
const MOST_HITS: i64 = 50_000;
/// So many strange senders are remembered.
const MOST_SENDERS: i64 = 1000;

pub struct Heard {
    pub at: i64,
    pub ip: String,
    pub asset: i64,
    pub message: Message,
    /// Set for a Windows event, and when it was read here. `at` is when it happened, which may be long before.
    pub event: Option<(Told, i64)>,
}

pub fn write(db: &mut Connection, all: &[Heard]) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for h in all {
        hear(&tx, h)?;
    }
    Ok(tx.commit()?)
}

/// One message, inside a transaction of the caller.
pub fn hear(db: &Connection, h: &Heard) -> Result<()> {
    db.prepare_cached("INSERT INTO watch_msg(at,ip,asset,severity,app,text) VALUES(?1,?2,?3,?4,?5,?6)")?.execute(params![
        h.at,
        h.ip,
        h.asset,
        h.message.severity,
        h.message.app,
        h.message.text
    ])?;
    judge(db, h)
}

fn judge(db: &Connection, h: &Heard) -> Result<()> {
    let text = h.message.text.to_lowercase();
    let told = h.event.as_ref().map(|e| &e.0);
    // A fault of events read late stays open from when they were read, so that a long backlog makes one fault.
    let last = h.event.as_ref().map_or(h.at, |e| e.1);
    let mut found = None;
    for r in RULES.iter().filter(|r| match told {
        Some(told) => r.events.contains(&told.code.as_str()),
        None => r.matches(&text),
    }) {
        // Whose matches are counted together: the address, or for one rule the account.
        let who: &str = match told {
            Some(told) if r.id == FAILED_ACCOUNT => &told.account,
            Some(told) => &told.from,
            None => found.get_or_insert_with(|| from_of(&text)),
        };
        // An event without an address or an account says nothing about "one address" or "one account".
        if told.is_some() && r.how == How::Count && who.is_empty() {
            continue;
        }
        let (on, threshold) = r.set(db)?;
        // Failed sign-ins are counted even when their own rule is off: another rule asks for them.
        if r.id == FAILED || on && r.how != How::After {
            db.prepare_cached("INSERT INTO watch_hit(rule,asset,who,at) VALUES(?1,?2,?3,?4)")?.execute(params![r.id, h.asset, who, h.at])?;
        }
        if !on {
            continue;
        }
        // What goes on keeps its fault open.
        if db.prepare_cached("UPDATE watch_open SET last=max(last,?3) WHERE rule=?1 AND asset=?2")?.execute(params![r.id, h.asset, last])? > 0 {
            continue;
        }
        let since = h.at - r.window;
        let enough = match r.how {
            How::Each => count(db, r.id, h.asset, None, since)? >= threshold,
            How::Count => count(db, r.id, h.asset, Some(who), since)? >= threshold,
            How::After => !who.is_empty() && count(db, FAILED, h.asset, Some(who), since)? >= threshold,
        };
        if enough {
            // The name of an account stays out of the words of a fault.
            begin(db, h.at, last, r, h.asset, if r.id == FAILED_ACCOUNT { "" } else { who })?;
        }
    }
    Ok(())
}

fn count(db: &Connection, rule: &str, asset: i64, who: Option<&str>, since: i64) -> Result<i64> {
    Ok(db
        .prepare_cached("SELECT count(*) FROM watch_hit WHERE rule=?1 AND asset=?2 AND (?3 IS NULL OR who=?3) AND at>?4")?
        .query_row(params![rule, asset, who, since], |r| r.get(0))?)
}

fn begin(db: &Connection, now: i64, last: i64, r: &Rule, asset: i64, from: &str) -> Result<()> {
    let found: Option<(String, Option<i64>, Option<i64>)> = db
        .prepare_cached("SELECT name,maint_from,maint_until FROM base_asset WHERE id=?1 AND removed IS NULL")?
        .query_row([asset], |a| Ok((a.get(0)?, a.get(1)?, a.get(2)?)))
        .optional()?;
    let Some((name, start, until)) = found else { return Ok(()) };
    // Whoever works on a device changes it and makes it complain.
    if until.is_some_and(|u| now < u && start.is_none_or(|s| s <= now)) {
        return Ok(());
    }
    db.execute("INSERT INTO watch_open(rule,asset,began,last) VALUES(?1,?2,?3,?4)", params![r.id, asset, now, last])?;
    let id = db.last_insert_rowid();
    let reference = format!("watch:{id}:{now}");
    let what = [0, 1].map(|i| {
        let other = match (from, i) {
            ("", _) => String::new(),
            (_, 0) => format!(" (từ {from})"),
            _ => format!(" (from {from})"),
        };
        format!("{name}: {}{other}", r.name[i])
    });
    let data = json!({"began": now, "place": name, "major": r.major, "everything": false, "devices": 1, "assets": [asset], "what": what, "first": r.first});
    db::event(db, now, "fault.began", &reference, &data)?;
    db.execute("UPDATE watch_open SET fault=?2 WHERE id=?1", params![id, reference])?;
    Ok(())
}

pub(crate) fn end_fault(db: &Connection, now: i64, fault: &str, back: bool) -> Result<()> {
    db::event(db, now, "fault.ended", fault, &json!({"ended": now, "back": i64::from(back), "aside": i64::from(!back)}))
}

/// Ends what is quiet, and throws away what is old. Called every few seconds.
pub fn tick(db: &mut Connection, now: i64) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let open: Vec<(i64, String, i64, Option<String>, bool)> = tx
        .prepare_cached("SELECT o.id,o.rule,o.last,o.fault,EXISTS(SELECT 1 FROM base_asset a WHERE a.id=o.asset AND a.removed IS NULL) FROM watch_open o")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .collect::<std::result::Result<_, _>>()?;
    for (id, kind, last, fault, there) in open {
        let off = match rule(&kind) {
            Some(r) => !r.set(&tx)?.0,
            None => true,
        };
        let quiet = rule(&kind).is_none_or(|r| now - last >= r.quiet);
        if quiet || off || !there {
            if let Some(fault) = fault {
                end_fault(&tx, now, &fault, !off && there)?;
            }
            tx.execute("DELETE FROM watch_open WHERE id=?1", [id])?;
        }
    }
    tx.execute("DELETE FROM watch_hit WHERE at<?1", [now - HOUR])?;
    tx.execute("DELETE FROM watch_hit WHERE rowid<=(SELECT max(rowid) FROM watch_hit)-?1", [MOST_HITS])?;
    tx.commit()?;
    prune(db, now, MOST_ROWS)
}

/// The oldest go first: by age, and by number. A part each time.
pub(crate) fn prune(db: &Connection, now: i64, most: i64) -> Result<()> {
    // Two questions, so that each one finds its rows by an index.
    db.execute("DELETE FROM watch_msg WHERE id IN (SELECT id FROM watch_msg WHERE at<?1 ORDER BY at LIMIT ?2)", [now - KEEP, AT_ONCE])?;
    db.execute(
        "DELETE FROM watch_msg WHERE id IN (SELECT id FROM watch_msg WHERE id<=(SELECT max(id) FROM watch_msg)-?1 ORDER BY id LIMIT ?2)",
        [most, AT_ONCE],
    )?;
    Ok(())
}

/// Senders or computers that are not in the list: counted, not kept.
pub fn strangers(db: &Connection, now: i64, strange: &[(String, u64)]) -> Result<()> {
    for (ip, n) in strange {
        db.execute(
            "INSERT INTO watch_sender(ip,n,first,last) VALUES(?1,?2,?3,?3) ON CONFLICT(ip) DO UPDATE SET n=n+excluded.n,last=excluded.last",
            params![ip, *n as i64, now],
        )?;
    }
    db.execute("DELETE FROM watch_sender WHERE ip NOT IN (SELECT ip FROM watch_sender ORDER BY last DESC LIMIT ?1)", [MOST_SENDERS])?;
    Ok(())
}

/// What was not kept: strange senders by address, and how much was dropped.
pub fn counted(db: &mut Connection, now: i64, strange: &[(String, u64)], dropped: &[(&str, u64)]) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    strangers(&tx, now, strange)?;
    for (key, n) in dropped.iter().filter(|d| d.1 > 0) {
        tx.execute("INSERT INTO watch_count(key,n) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET n=n+excluded.n", params![key, *n as i64])?;
    }
    Ok(tx.commit()?)
}

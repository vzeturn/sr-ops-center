//! Tickets in ServiceNow: made once, found again by their mark, and asked how they are.

use super::*;

/// Does what is due with tickets. Each of them waits on its own; all wait only while ServiceNow does not answer or not take the
/// account.
pub(super) fn tickets(db: &mut Connection, now: i64, send: Send) -> Result<()> {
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
            (Some(mark), None, "began" | "major" | "more" | "ticket") => t.make = may_make(db, way, mark, clock())?,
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
pub(super) fn newest_kept(db: &Connection, way: i64) -> Result<Option<bool>> {
    let newest = "SELECT kept FROM alert_ticket WHERE way=?1 AND number<>'' ORDER BY made DESC,mark LIMIT 1";
    Ok(db.query_row(newest, [way], |r| r.get(0)).optional()?)
}

/// Switches a way on or off. Nobody hears later about what happened while it was off, only the end is written into the tickets
/// that are there.
pub(super) fn turn(db: &Connection, now: i64, way: i64, on: bool) -> Result<()> {
    db.execute("UPDATE alert_way SET active=?2,tries=0,next=0,since=CASE WHEN ?2 THEN ?3 ELSE since END WHERE id=?1", params![way, on, now])?;
    // One that ServiceNow may have made without saying so is still looked for, but not made any more.
    db.execute(
        "UPDATE alert_message SET kind='found' WHERE way=?1 AND sent IS NULL AND given_up IS NULL AND kind IN ('began','major','more','ticket')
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
pub(super) fn forget_tickets(db: &Connection, now: i64, way: i64) -> Result<()> {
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
pub(super) fn must_have_come(db: &Connection, mark: &str, at: i64) -> Result<bool> {
    let asked: Option<i64> = db.query_row("SELECT asked FROM alert_ticket WHERE mark=?1", [mark], |r| r.get(0)).optional()?.flatten();
    Ok(asked.is_none_or(|asked| asked <= at - MAY_COME))
}

/// Whether this ticket carries its mark, or would if it was made.
pub(super) fn kept(db: &Connection, mark: &str) -> Result<bool> {
    Ok(db.query_row("SELECT kept FROM alert_ticket WHERE mark=?1", [mark], |r| r.get(0)).optional()?.unwrap_or(false))
}

/// Whether the ticket may be made now if it is not found, and writes down that it is asked for: a stop in between tells nobody
/// how it ended. After such an end it may only be made again when the first one must have come by now and would have been found:
/// that is only known when the ticket before it came back with its mark.
pub(super) fn may_make(db: &Connection, way: i64, mark: &str, at: i64) -> Result<bool> {
    // The clock may have been ahead.
    db.execute("UPDATE alert_ticket SET asked=?2 WHERE mark=?1 AND asked>?2", params![mark, at])?;
    let proven = newest_kept(db, way)? == Some(true);
    Ok(db.execute(
        "UPDATE alert_ticket SET asked=?2,kept=?4 WHERE mark=?1 AND (asked IS NULL OR asked<=?3 AND kept)",
        params![mark, at, at - MAY_COME, proven],
    )? > 0)
}

/// Writes down how a ticket is. Others hear of it only when something changed.
pub(super) fn seen(db: &Connection, now: i64, mark: &str, t: &snow::Ticket) -> Result<()> {
    db.execute("UPDATE alert_ticket SET id=?2,kept=?3 WHERE mark=?1", params![mark, t.id, t.mark == mark])?;
    let changed = db.execute(
        "UPDATE alert_ticket SET number=?2,link=?3,state=?4,who=?5,closed=?6 WHERE mark=?1 AND (number,link,state,who,closed)<>(?2,?3,?4,?5,?6)",
        params![mark, t.number, t.link, t.state, t.who, t.closed],
    )?;
    if changed > 0 { tell_number(db, now, mark) } else { Ok(()) }
}

/// Says to the other modules how the ticket is, once it has a number.
pub(super) fn tell_number(db: &Connection, now: i64, mark: &str) -> Result<()> {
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

pub(super) type Read = fn(&Config, &str, &[String]) -> Result<Vec<snow::Ticket>>;

/// Asks how the tickets are that are not closed yet.
pub(super) fn look(db: &mut Connection, now: i64, read: Read) -> Result<()> {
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

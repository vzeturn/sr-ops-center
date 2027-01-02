//! Maintenance that is planned ahead: a title, a beginning, an end and the devices it is about.
//!
//! The plan stands here until shortly before it begins. Then the service writes its time to each device, so whoever asks a device
//! whether it is in maintenance has one place to look. Only an approved plan gets that far, see [`plan`].

use crate::{
    DAY, MINUTE, Result, SECOND, db,
    desk::*,
    html,
    html::Html,
    job, refuse, say,
    text::{self, fold},
    user::{Role, Way, Who},
};
use chrono::Datelike;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::collections::{BTreeSet, HashSet};

pub const JOB: job::Job = job::Job { name: "base.work", every: 20 * SECOND, work: job::Work::Short(begin) };

/// So long before the beginning the devices get to know the time. More than two rounds of the job, so that it is never late.
const AHEAD: i64 = MINUTE;
const LONGEST: i64 = 60 * DAY;
const EVERY: [&str; 4] = ["", "day", "week", "month"];

const PLANNED: i64 = 0;
const BEGUN: i64 = 1;
const CALLED_OFF: i64 = 2;

mod calendar;
mod plan;

pub use calendar::calendar;
use plan::{APPROVED, ASKED, REFUSED, not_you};
pub use plan::{Plan, SECOND_PERSON, approve, edit, reject, save, second_person, write};

#[derive(Clone)]
struct Work {
    id: i64,
    title: String,
    began: i64,
    until: i64,
    by: String,
    state: i64,
    devices: i64,
    /// "" once, or "day", "week", "month".
    every: String,
    why: String,
    doer: String,
    risk: String,
    back: String,
    /// Asked, approved or refused; only approved ones hold back alarms.
    ok: i64,
    made: i64,
    /// Who wrote it last.
    changed_by: String,
    answered_by: Option<String>,
    answered_at: Option<i64>,
    /// Goes up with every change, so that nobody approves what they have not read.
    rev: i64,
}

fn load(db: &Connection, which: &str, values: impl rusqlite::Params) -> Result<Vec<Work>> {
    Ok(db
        .prepare_cached(&format!(
            "SELECT w.id,w.title,w.began,w.until,w.by,w.state,(SELECT COUNT(*) FROM base_work_asset x JOIN base_asset a ON a.id=x.asset AND a.removed IS NULL WHERE x.work=w.id),w.every,
               w.why,w.doer,w.risk,w.back,w.ok,w.made,w.changed_by,w.answered_by,w.answered_at,w.rev
             FROM base_work w WHERE {which}"
        ))?
        .query_map(values, |r| {
            Ok(Work {
                id: r.get(0)?,
                title: r.get(1)?,
                began: r.get(2)?,
                until: r.get(3)?,
                by: r.get(4)?,
                state: r.get(5)?,
                devices: r.get(6)?,
                every: r.get(7)?,
                why: r.get(8)?,
                doer: r.get(9)?,
                risk: r.get(10)?,
                back: r.get(11)?,
                ok: r.get(12)?,
                made: r.get(13)?,
                changed_by: r.get(14)?,
                answered_by: r.get(15)?,
                answered_at: r.get(16)?,
                rev: r.get(17)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

/// Writes the time of every plan that begins now to its devices. One that is in maintenance already stays so without a gap.
pub fn begin(db: &mut Connection, now: i64) -> Result<()> {
    let waiting = "w.state=0 AND (w.ok=1 AND w.began<=?1 OR w.ok=0 AND w.every<>'' AND w.until<=?2) LIMIT 1";
    if load(db, waiting, [now + AHEAD, now])?.is_empty() {
        return Ok(());
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    give(&tx, now)?;
    tx.commit()?;
    Ok(())
}

fn give(db: &Connection, now: i64) -> Result<()> {
    for w in load(db, "w.state=0 AND w.ok=1 AND w.began<=?1 ORDER BY w.began,w.id", [now + AHEAD])? {
        // A late approval never hides what happened before it.
        let from = w.began.max(w.answered_at.unwrap_or(w.began));
        // The service did not run while it was on: there was no measuring either.
        if w.until > now {
            db.execute(
                "UPDATE base_asset SET
                   maint_from=CASE WHEN maint_from IS NOT NULL AND COALESCE(maint_until,?4)>?1 THEN MIN(maint_from,?2) ELSE ?2 END,
                   maint_until=CASE WHEN maint_from IS NOT NULL AND maint_until IS NULL THEN NULL WHEN maint_until>?1 THEN MAX(maint_until,?3) ELSE ?3 END
                 WHERE id IN (SELECT asset FROM base_work_asset WHERE work=?5)",
                params![now, from, w.until, i64::MAX, w.id],
            )?;
        }
        db.execute("UPDATE base_work SET state=?2 WHERE id=?1", [w.id, BEGUN])?;
        follow(db, &w, now)?;
    }
    // A repeating plan that nobody answered in time asks for its next time.
    for w in load(db, "w.state=0 AND w.ok=0 AND w.every<>'' AND w.until<=?1", [now])? {
        if let Some((from, until)) = next_time(&w, now) {
            db.execute("UPDATE base_work SET began=?2,until=?3,rev=rev+1 WHERE id=?1", params![w.id, from, until])?;
        }
    }
    Ok(())
}

/// The same hour by the clock of the server, one day, week or month later.
pub fn later(at: i64, every: &str) -> Option<i64> {
    let at = text::local(at).naive_local();
    let then = match every {
        "day" => at.checked_add_days(chrono::Days::new(1)),
        "week" => at.checked_add_days(chrono::Days::new(7)),
        "month" => at.checked_add_months(chrono::Months::new(1)),
        _ => None,
    }?;
    text::parse_local(&then.format("%Y-%m-%dT%H:%M:%S").to_string())
}

/// The first later time of a repeating plan that is not over.
fn next_time(w: &Work, now: i64) -> Option<(i64, i64)> {
    let (mut from, mut until) = (w.began, w.until);
    while until == w.until || until <= now {
        (from, until) = (later(from, &w.every)?, later(until, &w.every)?);
    }
    Some((from, until))
}

/// Plans the next time of maintenance that comes again, approved as this one is. Times that went by while nothing ran are left out.
fn follow(db: &Connection, w: &Work, now: i64) -> Result<()> {
    if w.ok == REFUSED {
        return Ok(());
    }
    let Some((from, until)) = next_time(w, now) else { return Ok(()) };
    db.execute(
        "INSERT INTO base_work(title,began,until,by,made,every,why,doer,risk,back,ok,changed_by,answered_by,answered_at)
         SELECT title,?2,?3,by,made,every,why,doer,risk,back,ok,changed_by,answered_by,answered_at FROM base_work WHERE id=?1",
        params![w.id, from, until],
    )?;
    let next = db.last_insert_rowid();
    db.execute(
        "INSERT INTO base_work_asset(work,asset) SELECT ?2,x.asset FROM base_work_asset x JOIN base_asset a ON a.id=x.asset AND a.removed IS NULL WHERE x.work=?1",
        [w.id, next],
    )?;
    if db.changes() == 0 {
        db.execute("DELETE FROM base_work WHERE id=?1", [next])?;
    }
    Ok(())
}

fn rhythm(v: &Visit, every: &str) -> String {
    match every {
        "day" => say!(v, "Mỗi ngày", "Every day"),
        "week" => say!(v, "Mỗi tuần", "Every week"),
        "month" => say!(v, "Mỗi tháng", "Every month"),
        _ => say!(v, "Một lần", "Once"),
    }
}

/// The latest end of the plans that are on for the device of the row, the plan ?3 left out.
const OTHERS: &str = "(SELECT MAX(w.until) FROM base_work w JOIN base_work_asset l ON l.work=w.id WHERE l.asset=base_asset.id AND l.over IS NULL AND w.state=1 AND w.until>?1 AND w.id<>?3)";

/// Somebody announces a maintenance at the device itself. It never shortens a plan that is on.
pub fn rest(db: &Connection, asset: i64, now: i64, until: i64) -> Result<()> {
    db.execute(
        &format!(
            "UPDATE base_asset SET hand=?4,version=version+1,
               maint_from=CASE WHEN maint_from IS NOT NULL AND COALESCE(maint_until,?5)>?1 THEN MIN(maint_from,?1) ELSE ?1 END,
               maint_until=CASE WHEN maint_from IS NOT NULL AND COALESCE(maint_until,?5)>?1 THEN MAX(?4,COALESCE({OTHERS},0)) ELSE ?4 END
             WHERE id=?2"
        ),
        params![now, asset, 0, until, i64::MAX],
    )?;
    Ok(())
}

/// Somebody ends the maintenance at the device: the plans that are on are over for it too.
pub fn rest_end(db: &Connection, asset: i64, now: i64) -> Result<()> {
    db.execute("UPDATE base_asset SET maint_until=?2,hand=?2,version=version+1 WHERE id=?1", [asset, now])?;
    db.execute(
        "UPDATE base_work_asset SET over=?2 WHERE asset=?1 AND over IS NULL AND work IN (SELECT id FROM base_work WHERE state=1 AND until>?2)",
        [asset, now],
    )?;
    Ok(())
}

/// Takes back the time that a plan gave. Another plan that is on, or a time announced at the device, stays.
fn take_back(db: &Connection, w: &Work, now: i64) -> Result<()> {
    db.execute(
        &format!(
            "UPDATE base_asset SET maint_until=n.until,maint_from=CASE WHEN n.until IS NULL THEN NULL ELSE maint_from END
             FROM (SELECT base_asset.id AS id,CASE
                 WHEN MAX(COALESCE({OTHERS},0),COALESCE(hand,0))>?1 THEN MAX(COALESCE({OTHERS},0),COALESCE(hand,0))
                 WHEN maint_from>?1 THEN NULL ELSE ?1 END AS until
               FROM base_asset WHERE maint_until=?2 AND id IN (SELECT asset FROM base_work_asset WHERE work=?3)) AS n
             WHERE base_asset.id=n.id"
        ),
        [now, w.until, w.id],
    )?;
    Ok(())
}

/// Plans for one device that have not begun, for its page.
pub fn ahead(v: &Visit, asset: i64) -> Result<Vec<(i64, String)>> {
    let which = "w.state=0 AND w.ok<>2 AND w.until>?1 AND w.id IN (SELECT work FROM base_work_asset WHERE asset=?2) ORDER BY w.began";
    Ok(load(v.db, which, [v.now, asset])?
        .into_iter()
        .map(|w| {
            let waits = if w.ok == APPROVED { String::new() } else { say!(v, " (chờ duyệt)", " (waiting for approval)") };
            let (title, from, until) = (w.title, moment(v, w.began), moment(v, w.until));
            (w.id, say!(v, "{title}: từ {from} đến {until}{waits}", "{title}: from {from} until {until}{waits}"))
        })
        .collect())
}

fn state(v: &Visit, w: &Work) -> Mark {
    if w.state == CALLED_OFF {
        Mark(Look::Quiet, say!(v, "Đã hủy", "Called off"))
    } else if w.ok == REFUSED {
        Mark(Look::Bad, say!(v, "Bị từ chối", "Refused"))
    } else if w.ok != APPROVED {
        if w.until <= v.now {
            Mark(Look::Quiet, say!(v, "Không được duyệt kịp", "Not approved in time"))
        } else {
            Mark(Look::Warn, say!(v, "Chờ duyệt", "Waiting for approval"))
        }
    } else if w.until <= v.now {
        Mark(Look::Good, say!(v, "Đã xong", "Over"))
    } else if w.began <= v.now {
        Mark(Look::Info, say!(v, "Đang bảo trì", "On now"))
    } else if w.answered_by.is_some() {
        Mark(Look::Info, say!(v, "Đã duyệt", "Approved"))
    } else {
        Mark(Look::Info, say!(v, "Sắp tới", "To come"))
    }
}

pub fn page(v: &Visit) -> Result<Answer> {
    if let Some(id) = v.id {
        return one(v, id);
    }
    let mut all = load(v.db, "w.until>?1 ORDER BY w.began,w.id", [v.now])?;
    let over = load(v.db, "w.until<=?1 ORDER BY w.began DESC,w.id DESC LIMIT 50", [v.now])?;
    let open = all.iter().filter(|w| w.state != CALLED_OFF && w.ok == APPROVED).count();
    all.extend(over);
    let rows = all
        .iter()
        .map(|w| {
            let n = w.devices;
            row(&[
                state(v, w).html(),
                two(
                    link(&format!("/base/work/{}", w.id), &w.title),
                    &[
                        say!(v, "{n} thiết bị", "{n} devices"),
                        if w.every.is_empty() { String::new() } else { format!(", {}", rhythm(v, &w.every).to_lowercase()) },
                    ]
                    .concat(),
                ),
                plain(&moment(v, w.began)),
                plain(&moment(v, w.until)),
                two(plain(&w.by), &w.answered_by.as_ref().filter(|_| w.ok == APPROVED).map(|by| say!(v, "{by} duyệt", "approved by {by}")).unwrap_or_default()),
            ])
        })
        .collect();
    let heads = [say!(v, "Tình trạng", "State"), say!(v, "Việc", "What"), say!(v, "Từ", "From"), say!(v, "Đến", "Until"), say!(v, "Người lập", "Planned by")];
    Ok(Answer::Page(Page {
        title: say!(v, "Bảo trì", "Maintenance"),
        sub: plain(&say!(
            v,
            "{open} việc đang làm hoặc sắp tới. Trong thời gian đó thiết bị không báo sự cố và không tính vào tỷ lệ có kết nối.",
            "{open} on now or to come. During that time the devices raise no fault and do not count in the availability."
        )),
        right: html!(
            "{}{}",
            link_button("/base/calendar", &say!(v, "Xem theo lịch", "Calendar")),
            if v.may(Role::Operator) {
                html!("<a class=\"btn main\" href=\"/base/work-edit\">{}</a>", say!(v, "Lập kế hoạch", "Plan maintenance"))
            } else {
                Html::new()
            }
        ),
        body: html!(
            "<section class=\"card\">{}</section>",
            table(&heads.each_ref().map(String::as_str), rows, &say!(v, "Chưa có kế hoạch bảo trì nào.", "No maintenance is planned."))
        ),
        ..Page::default()
    }))
}

fn devices_of(db: &Connection, work: i64) -> Result<Vec<(i64, String)>> {
    Ok(db
        .prepare_cached("SELECT a.id,a.name FROM base_work_asset x JOIN base_asset a ON a.id=x.asset AND a.removed IS NULL WHERE x.work=?1 ORDER BY a.name")?
        .query_map([work], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

fn one(v: &Visit, id: i64) -> Result<Answer> {
    let Some(w) = load(v.db, "w.id=?1", [id])?.pop() else { return Ok(Answer::Missing) };
    let (from, until, by, n, rhythm) = (moment(v, w.began), moment(v, w.until), &w.by, w.devices, rhythm(v, &w.every));
    let list: Html = devices_of(v.db, id)?.iter().map(|(id, name)| html!("<li>{}</li>", link(&format!("/base/device/{id}"), name))).collect();
    let mut right = Html::new();
    if v.may(Role::Operator) && w.state == PLANNED && w.ok == ASKED && w.until > v.now {
        match not_you(v.who, &w) {
            Some((vi, en)) => right.push(html!("<p class=\"hint\">{}</p>", say!(v, "{vi}", "{en}"))),
            None => {
                for (act, text, main) in [("base/work-approve", say!(v, "Duyệt", "Approve"), true), ("base/work-refuse", say!(v, "Từ chối", "Refuse"), false)]
                {
                    right.push(form(act, html!("{}{}{}", hidden("id", id), hidden("rev", w.rev), button(&text, main))));
                }
            }
        }
    }
    if v.may(Role::Operator) && w.state != CALLED_OFF && w.ok != REFUSED && w.until > v.now {
        let on = w.began <= v.now;
        let ask = if on {
            say!(v, "Kết thúc bảo trì ngay bây giờ?", "End the maintenance now?")
        } else {
            say!(v, "Hủy kế hoạch bảo trì này?", "Call this maintenance off?")
        };
        let again = !on && w.state == PLANNED && !w.every.is_empty();
        let text = if on {
            say!(v, "Kết thúc ngay", "End it now")
        } else if again {
            say!(v, "Bỏ lần này", "Skip this time")
        } else {
            say!(v, "Hủy kế hoạch", "Call it off")
        };
        right.push(html!("<form method=\"post\" action=\"/base/work-end\" data-ask=\"{}\">{}{}</form>", ask, hidden("id", id), button(&text, false)));
        if again {
            let ask = say!(v, "Hủy lần này và mọi lần sau?", "Call off this time and all that follow?");
            let text = say!(v, "Hủy tất cả", "Stop repeating");
            right.push(html!(
                "<form method=\"post\" action=\"/base/work-end\" data-ask=\"{}\">{}{}{}</form>",
                ask,
                hidden("id", id),
                hidden("all", 1),
                button(&text, false)
            ));
        }
    }
    if v.may(Role::Operator) && w.state == PLANNED && w.until > v.now {
        right.push(link_button(&format!("/base/work-edit/{id}"), &say!(v, "Sửa", "Change")));
    }
    let mut facts = Vec::new();
    let answered = w.answered_by.as_ref().map(|by| format!("{by}, {}", w.answered_at.map(|t| moment(v, t)).unwrap_or_default()));
    // The approval was given to another text.
    let later: bool =
        v.db.prepare_cached("SELECT EXISTS(SELECT 1 FROM base_audit WHERE ref=?1 AND action='work.plan' AND at>?2)")?
            .query_row(rusqlite::params![format!("work:{id}"), w.answered_at], |r| r.get(0))?;
    let answered = answered
        .map(|a| if later && w.ok == APPROVED { a + &say!(v, " (nội dung được sửa sau khi duyệt)", " (the text was changed after that)") } else { a });
    let changed = if w.changed_by != w.by { w.changed_by.clone() } else { String::new() };
    for (name, value) in [
        (say!(v, "Vì sao", "Why"), w.why.clone()),
        (say!(v, "Ai làm", "Who does it"), w.doer.clone()),
        (say!(v, "Rủi ro", "Risk"), w.risk.clone()),
        (say!(v, "Cách quay lại", "How to go back"), w.back.clone()),
        (say!(v, "Người lập", "Asked by"), format!("{}, {}", w.by, moment(v, w.made))),
        (say!(v, "Sửa lần cuối", "Last changed by"), changed),
        (if w.ok == REFUSED { say!(v, "Người từ chối", "Refused by") } else { say!(v, "Người duyệt", "Approved by") }, answered.unwrap_or_default()),
    ] {
        if !value.is_empty() {
            facts.push(html!("<dt>{}</dt><dd>{}</dd>", name, value));
        }
    }
    let beside: Html = calendar::beside(v.db, &w)?.iter().map(|(id, title)| html!("<li>{}</li>", link(&format!("/base/work/{id}"), title))).collect();
    let mut body = card(&say!(v, "Về việc này", "About this change"), html!("<dl>{}</dl>", facts.into_iter().collect::<Html>()));
    if !beside.is_empty() {
        body.push(card(&say!(v, "Trùng thiết bị và giờ với", "Same devices at the same time"), html!("<ul class=\"side\">{}</ul>", beside)));
    }
    body.push(card(&say!(v, "{n} thiết bị", "{n} devices"), html!("<ul class=\"side\">{}</ul>", list)));
    Ok(Answer::Page(Page {
        mark: state(v, &w).html(),
        sub: plain(&say!(v, "{rhythm}, từ {from} đến {until}, do {by} lập", "{rhythm}, from {from} until {until}, planned by {by}")),
        title: w.title,
        right,
        body,
        ..Page::default()
    }))
}

/// Next full hour, as the start of a new plan.
fn next_hour(now: i64) -> i64 {
    now - now.rem_euclid(crate::HOUR) + crate::HOUR
}

/// Calls a plan off, or ends one that is on.
pub fn end(v: &Visit) -> Result<Done> {
    let id = v.number("id")?;
    let w = load(v.db, "w.id=?1 AND w.state<>2 AND w.until>?2", [id, v.now])?.pop();
    let Some(w) = w else { return Err(refuse("Bảo trì này đã xong hoặc đã hủy.", "This maintenance is over or was called off.")) };
    if w.state == BEGUN {
        take_back(v.db, &w, v.now)?;
    }
    // One that was never approved has not been on: it is called off, not over.
    if w.began < v.now && (w.state == BEGUN || w.ok == APPROVED) {
        v.db.execute("UPDATE base_work SET until=?2,state=1 WHERE id=?1", [id, v.now])?;
    } else {
        v.db.execute("UPDATE base_work SET state=?2 WHERE id=?1", [id, CALLED_OFF])?;
        if w.state == PLANNED && v.sent.get("all").is_empty() {
            follow(v.db, &w, v.now)?;
        }
    }
    let all = if v.sent.get("all").is_empty() { "" } else { ", all" };
    db::audit(v.db, v.now, &v.who.name, "work.end", &format!("work:{id}"), &format!("{}{all}", w.title))?;
    Ok(Done::Go(format!("/base/work/{id}")))
}

/// What is on now or begins within a day, for the first page.
pub fn todo(v: &Visit) -> Result<Vec<Todo>> {
    let mut all = load(v.db, "w.state<>2 AND w.ok=1 AND w.until>?1 AND w.began<?1+?2 ORDER BY w.began", [v.now, DAY])?;
    if v.may(Role::Operator) {
        all.extend(load(v.db, "w.state=0 AND w.ok=0 AND w.until>?1 ORDER BY w.began", [v.now])?);
    }
    Ok(all
        .into_iter()
        .map(|w| {
            let (n, from, until) = (w.devices, moment(v, w.began), moment(v, w.until));
            Todo {
                mark: state(v, &w),
                what: w.title,
                sub: say!(v, "{n} thiết bị, từ {from} đến {until}", "{n} devices, from {from} until {until}"),
                link: format!("/base/work/{}", w.id),
                due: Some(w.until),
                due_text: until,
                who: w.by,
            }
        })
        .collect())
}

/// A device is taken out of the service for a while, without an end that is known today.
pub fn pause(v: &Visit) -> Result<Done> {
    let id = v.number("id")?;
    let on = v.sent.get("on") == "1";
    let name: Option<String> = v.db.query_row("SELECT name FROM base_asset WHERE id=?1 AND removed IS NULL", [id], |r| r.get(0)).optional()?;
    let Some(name) = name else { return Err(refuse("Không còn thiết bị này.", "This device does not exist any more.")) };
    let done = if on {
        v.db.execute("UPDATE base_asset SET paused=?2,version=version+1 WHERE id=?1 AND paused IS NULL", [id, v.now])?
    } else {
        v.db.execute("UPDATE base_asset SET paused=NULL,version=version+1 WHERE id=?1 AND paused IS NOT NULL", [id])?
    };
    if done == 1 {
        db::audit(v.db, v.now, &v.who.name, if on { "device.pause" } else { "device.resume" }, &format!("device:{id}"), &name)?;
    }
    Ok(Done::Go(format!("/base/device/{id}")))
}

#[cfg(test)]
mod tests;

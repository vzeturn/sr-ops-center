//! Maintenance that is planned ahead: a title, a beginning, an end and the devices it is about.
//!
//! The plan stands here until shortly before it begins. Then the service writes its time to each device, so whoever asks a device
//! whether it is in maintenance has one place to look.

use crate::{
    DAY, MINUTE, Result, SECOND, db,
    desk::*,
    html,
    html::Html,
    job, refuse, say,
    text::{self, fold},
    user::Role,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::collections::{BTreeSet, HashSet};

pub const JOB: job::Job = job::Job { name: "base.work", every: 20 * SECOND, work: job::Work::Short(begin) };

/// So long before the beginning the devices get to know the time. More than two rounds of the job, so that it is never late.
const AHEAD: i64 = MINUTE;
const LONGEST: i64 = 60 * DAY;

const PLANNED: i64 = 0;
const BEGUN: i64 = 1;
const CALLED_OFF: i64 = 2;

struct Work {
    id: i64,
    title: String,
    began: i64,
    until: i64,
    by: String,
    state: i64,
    devices: i64,
}

fn load(db: &Connection, which: &str, values: impl rusqlite::Params) -> Result<Vec<Work>> {
    Ok(db
        .prepare_cached(&format!(
            "SELECT w.id,w.title,w.began,w.until,w.by,w.state,(SELECT COUNT(*) FROM base_work_asset x JOIN base_asset a ON a.id=x.asset AND a.removed IS NULL WHERE x.work=w.id)
             FROM base_work w WHERE {which}"
        ))?
        .query_map(values, |r| {
            Ok(Work { id: r.get(0)?, title: r.get(1)?, began: r.get(2)?, until: r.get(3)?, by: r.get(4)?, state: r.get(5)?, devices: r.get(6)? })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

/// Writes the time of every plan that begins now to its devices. One that is in maintenance already stays so without a gap.
pub fn begin(db: &mut Connection, now: i64) -> Result<()> {
    if load(db, "w.state=0 AND w.began<=?1 LIMIT 1", [now + AHEAD])?.is_empty() {
        return Ok(());
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    give(&tx, now)?;
    tx.commit()?;
    Ok(())
}

fn give(db: &Connection, now: i64) -> Result<()> {
    for w in load(db, "w.state=0 AND w.began<=?1 ORDER BY w.began,w.id", [now + AHEAD])? {
        // The service did not run while it was on: there was no measuring either.
        if w.until > now {
            db.execute(
                "UPDATE base_asset SET
                   maint_from=CASE WHEN maint_from IS NOT NULL AND COALESCE(maint_until,?4)>?1 THEN MIN(maint_from,?2) ELSE ?2 END,
                   maint_until=CASE WHEN maint_from IS NOT NULL AND maint_until IS NULL THEN NULL WHEN maint_until>?1 THEN MAX(maint_until,?3) ELSE ?3 END
                 WHERE id IN (SELECT asset FROM base_work_asset WHERE work=?5)",
                params![now, w.began, w.until, i64::MAX, w.id],
            )?;
        }
        db.execute("UPDATE base_work SET state=?2 WHERE id=?1", [w.id, BEGUN])?;
    }
    Ok(())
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
    Ok(load(v.db, "w.state=0 AND w.until>?1 AND w.id IN (SELECT work FROM base_work_asset WHERE asset=?2) ORDER BY w.began", [v.now, asset])?
        .into_iter()
        .map(|w| {
            let (title, from, until) = (w.title, moment(v, w.began), moment(v, w.until));
            (w.id, say!(v, "{title}: từ {from} đến {until}", "{title}: from {from} until {until}"))
        })
        .collect())
}

fn state(v: &Visit, w: &Work) -> Mark {
    if w.state == CALLED_OFF {
        Mark(Look::Quiet, say!(v, "Đã hủy", "Called off"))
    } else if w.until <= v.now {
        Mark(Look::Good, say!(v, "Đã xong", "Over"))
    } else if w.began <= v.now {
        Mark(Look::Info, say!(v, "Đang bảo trì", "On now"))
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
    let open = all.iter().filter(|w| w.state != CALLED_OFF).count();
    all.extend(over);
    let rows = all
        .iter()
        .map(|w| {
            let n = w.devices;
            row(&[
                state(v, w).html(),
                two(link(&format!("/base/work/{}", w.id), &w.title), &say!(v, "{n} thiết bị", "{n} devices")),
                plain(&moment(v, w.began)),
                plain(&moment(v, w.until)),
                plain(&w.by),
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
        right: if v.may(Role::Operator) {
            html!("<a class=\"btn main\" href=\"/base/work-edit\">{}</a>", say!(v, "Lập kế hoạch", "Plan maintenance"))
        } else {
            Html::new()
        },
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
    let (from, until, by, n) = (moment(v, w.began), moment(v, w.until), &w.by, w.devices);
    let list: Html = devices_of(v.db, id)?.iter().map(|(id, name)| html!("<li>{}</li>", link(&format!("/base/device/{id}"), name))).collect();
    let mut right = Html::new();
    if v.may(Role::Operator) && w.state != CALLED_OFF && w.until > v.now {
        let on = w.began <= v.now;
        let ask = if on {
            say!(v, "Kết thúc bảo trì ngay bây giờ?", "End the maintenance now?")
        } else {
            say!(v, "Hủy kế hoạch bảo trì này?", "Call this maintenance off?")
        };
        let text = if on { say!(v, "Kết thúc ngay", "End it now") } else { say!(v, "Hủy kế hoạch", "Call it off") };
        right = html!("<form method=\"post\" action=\"/base/work-end\" data-ask=\"{}\">{}{}</form>", ask, hidden("id", id), button(&text, false));
        if w.state == PLANNED {
            right.push(link_button(&format!("/base/work-edit/{id}"), &say!(v, "Sửa", "Change")));
        }
    }
    Ok(Answer::Page(Page {
        mark: state(v, &w).html(),
        sub: plain(&say!(v, "Từ {from} đến {until}, do {by} lập", "From {from} until {until}, planned by {by}")),
        title: w.title,
        right,
        body: card(&say!(v, "{n} thiết bị", "{n} devices"), html!("<ul class=\"side\">{}</ul>", list)),
    }))
}

/// Next full hour, as the start of a new plan.
fn next_hour(now: i64) -> i64 {
    now - now.rem_euclid(crate::HOUR) + crate::HOUR
}

pub fn edit(v: &Visit) -> Result<Answer> {
    let old = match v.id {
        Some(id) => match load(v.db, "w.id=?1 AND w.state=0", [id])?.pop() {
            Some(w) => Some(w),
            None => return Ok(Answer::Missing),
        },
        None => None,
    };
    let mut ticked: HashSet<i64> = match &old {
        Some(w) => devices_of(v.db, w.id)?.into_iter().map(|d| d.0).collect(),
        None => HashSet::new(),
    };
    // From the page of a device.
    ticked.extend(v.sent.get("device").parse::<i64>().ok());
    type Line = (i64, String, String, i64, String);
    let all: Vec<Line> =
        v.db.prepare_cached(
            "SELECT z.id,s.name,z.name,a.id,a.name FROM base_asset a JOIN base_zone z ON z.id=a.zone JOIN base_site s ON s.id=z.site
             WHERE a.removed IS NULL ORDER BY s.pos,s.name,z.pos,z.name,z.id,a.name",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let tick = |name: &str, value: i64, on: bool, text: &str| {
        html!(
            "<label class=\"check\"><input type=\"checkbox\" name=\"{}\" value=\"{}\"{}> {}</label>",
            name,
            value,
            if on { html!(" checked") } else { Html::new() },
            text
        )
    };
    let areas: Html = all
        .chunk_by(|a, b| a.0 == b.0)
        .map(|zone| {
            let (id, site, name, ..) = &zone[0];
            let (n, on) = (zone.len(), zone.iter().filter(|d| ticked.contains(&d.3)).count());
            let count = if on > 0 { say!(v, "{on} trong {n} thiết bị", "{on} of {n} devices") } else { say!(v, "{n} thiết bị", "{n} devices") };
            html!(
                "<details{}><summary><b>{}, {}</b> <span class=\"sub\">{}</span></summary>{}<div class=\"ticks\">{}</div></details>",
                if on > 0 { html!(" open") } else { Html::new() },
                name,
                site,
                count,
                tick("zone", *id, false, &say!(v, "Cả khu vực này", "All of this area")),
                zone.iter().map(|d| tick("asset", d.3, ticked.contains(&d.3), &d.4)).collect::<Html>()
            )
        })
        .collect();
    let (from, until) = old.as_ref().map_or_else(|| (next_hour(v.now), next_hour(v.now) + 2 * crate::HOUR), |w| (w.began, w.until));
    let time = |name: &str, label: String, at: i64| {
        let at = text::local(at).format("%Y-%m-%dT%H:%M").to_string();
        html!("<div><label for=\"{}\">{}</label><input type=\"datetime-local\" id=\"{}\" name=\"{}\" value=\"{}\" required></div>", name, label, name, name, at)
    };
    let fields = html!(
        "{}{}<div class=\"inline\">{}{}</div><h3>{}</h3>{}<div class=\"row\">{}{}</div>",
        old.as_ref().map(|w| hidden("id", w.id)),
        field(
            "title",
            &say!(v, "Làm việc gì", "What is done"),
            old.as_ref().map_or("", |w| &w.title),
            &say!(v, "Ví dụ: Nâng cấp bộ chuyển mạch tầng 2", "For example: Upgrade of the switches on floor 2")
        ),
        time("from", say!(v, "Từ", "From"), from),
        time("until", say!(v, "Đến", "Until"), until),
        say!(v, "Thiết bị nào", "Which devices"),
        if areas.is_empty() { html!("<p class=\"sub\">{}</p>", say!(v, "Chưa có thiết bị nào.", "No device yet.")) } else { areas },
        link_button(&old.as_ref().map_or("/base/work".into(), |w| format!("/base/work/{}", w.id)), &say!(v, "Bỏ qua", "Cancel")),
        button(&say!(v, "Lưu", "Save"), true)
    );
    Ok(Answer::Page(Page {
        title: if old.is_some() {
            say!(v, "Sửa kế hoạch bảo trì", "Change the maintenance")
        } else {
            say!(v, "Lập kế hoạch bảo trì", "Plan maintenance")
        },
        body: html!("<section class=\"card\">{}</section>", form("base/work-save", fields)),
        ..Page::default()
    }))
}

pub fn save(v: &Visit) -> Result<Done> {
    let title = v.sent.get("title");
    if fold(title).is_empty() || title.chars().count() > 120 || title.chars().any(char::is_control) {
        return Err(refuse("Hãy ghi làm việc gì, dài nhất 120 ký tự.", "Say what is done, in at most 120 letters."));
    }
    let (Some(from), Some(until)) = (text::parse_local(v.sent.get("from")), text::parse_local(v.sent.get("until"))) else {
        return Err(refuse("Hãy chọn ngày giờ bắt đầu và kết thúc.", "Choose the day and time of the beginning and the end."));
    };
    if until <= from || until <= v.now {
        return Err(refuse("Giờ kết thúc phải sau giờ bắt đầu và sau lúc này.", "The end must be after the beginning and after now."));
    }
    if until - from > LONGEST {
        return Err(refuse(
            "Bảo trì dài nhất 60 ngày. Lâu hơn thì hãy tạm dừng theo dõi thiết bị.",
            "Maintenance lasts at most 60 days. For longer, pause the devices.",
        ));
    }
    let mut chosen: BTreeSet<i64> = BTreeSet::new();
    for (name, sql) in
        [("asset", "SELECT id FROM base_asset WHERE id=?1 AND removed IS NULL"), ("zone", "SELECT id FROM base_asset WHERE zone=?1 AND removed IS NULL")]
    {
        let mut ask = v.db.prepare_cached(sql)?;
        for id in v.sent.all(name).filter_map(|t| t.parse::<i64>().ok()) {
            chosen.extend(ask.query_map([id], |r| r.get::<_, i64>(0))?.collect::<rusqlite::Result<Vec<_>>>()?);
        }
    }
    if chosen.is_empty() {
        return Err(refuse("Hãy chọn ít nhất một thiết bị.", "Choose at least one device."));
    }
    let id = if v.sent.get("id").is_empty() {
        v.db.execute("INSERT INTO base_work(title,began,until,by,made) VALUES(?1,?2,?3,?4,?5)", params![title, from, until, v.who.name, v.now])?;
        v.db.last_insert_rowid()
    } else {
        let id = v.number("id")?;
        if v.db.execute("UPDATE base_work SET title=?2,began=?3,until=?4 WHERE id=?1 AND state=0", params![id, title, from, until])? == 0 {
            return Err(refuse(
                "Bảo trì này đã bắt đầu hoặc đã hủy nên không sửa được nữa.",
                "This maintenance has begun or was called off; it cannot be changed any more.",
            ));
        }
        v.db.execute("DELETE FROM base_work_asset WHERE work=?1", [id])?;
        id
    };
    let mut add = v.db.prepare_cached("INSERT INTO base_work_asset(work,asset) VALUES(?1,?2)")?;
    for asset in &chosen {
        add.execute([id, *asset])?;
    }
    // One that begins now does not wait for the service.
    give(v.db, v.now)?;
    let time = |t: i64| text::local(t).format("%d/%m/%Y %H:%M").to_string();
    let detail = format!("{title}: {} → {}, {}", time(from), time(until), chosen.len());
    db::audit(v.db, v.now, &v.who.name, "work.plan", &format!("work:{id}"), &detail)?;
    Ok(Done::Go(format!("/base/work/{id}")))
}

/// Calls a plan off, or ends one that is on.
pub fn end(v: &Visit) -> Result<Done> {
    let id = v.number("id")?;
    let w = load(v.db, "w.id=?1 AND w.state<>2 AND w.until>?2", [id, v.now])?.pop();
    let Some(w) = w else { return Err(refuse("Bảo trì này đã xong hoặc đã hủy.", "This maintenance is over or was called off.")) };
    if w.state == BEGUN {
        take_back(v.db, &w, v.now)?;
    }
    if w.began < v.now {
        v.db.execute("UPDATE base_work SET until=?2,state=1 WHERE id=?1", [id, v.now])?;
    } else {
        v.db.execute("UPDATE base_work SET state=?2 WHERE id=?1", [id, CALLED_OFF])?;
    }
    db::audit(v.db, v.now, &v.who.name, "work.end", &format!("work:{id}"), &w.title)?;
    Ok(Done::Go(format!("/base/work/{id}")))
}

/// What is on now or begins within a day, for the first page.
pub fn todo(v: &Visit) -> Result<Vec<Todo>> {
    Ok(load(v.db, "w.state<>2 AND w.until>?1 AND w.began<?1+?2 ORDER BY w.began", [v.now, DAY])?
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
mod tests {
    use super::*;
    use crate::{HOUR, asset};

    const T: i64 = 1_700_000_000_000;

    fn world() -> (Connection, Vec<i64>) {
        let db = db::for_test(&[]);
        let zone = asset::zone(&db, asset::site(&db, "A").unwrap(), "x").unwrap();
        let ids = (1..=3).map(|n| asset::add(&db, 0, zone, &format!("d{n}"), &format!("10.0.0.{n}")).unwrap()).collect();
        (db, ids)
    }

    fn plan(db: &Connection, from: i64, until: i64, devices: &[i64]) -> i64 {
        db.execute("INSERT INTO base_work(title,began,until,by,made) VALUES('x',?1,?2,'an',0)", [from, until]).unwrap();
        let id = db.last_insert_rowid();
        devices.iter().for_each(|d| {
            db.execute("INSERT INTO base_work_asset(work,asset) VALUES(?1,?2)", [id, *d]).unwrap();
        });
        id
    }

    fn times(db: &Connection, id: i64) -> (Option<i64>, Option<i64>) {
        db.query_row("SELECT maint_from,maint_until FROM base_asset WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
    }

    #[test]
    fn a_plan_reaches_its_devices_just_before_it_begins() {
        let (mut db, d) = world();
        plan(&db, T + HOUR, T + 2 * HOUR, &d[..2]);
        begin(&mut db, T).unwrap();
        assert_eq!(times(&db, d[0]), (None, None), "too early");
        begin(&mut db, T + HOUR - AHEAD).unwrap();
        assert_eq!(
            (times(&db, d[0]), times(&db, d[1]), times(&db, d[2])),
            ((Some(T + HOUR), Some(T + 2 * HOUR)), (Some(T + HOUR), Some(T + 2 * HOUR)), (None, None))
        );
        // Ended by hand at the device: the plan does not come again.
        db.execute("UPDATE base_asset SET maint_until=?2 WHERE id=?1", [d[0], T + HOUR + 1]).unwrap();
        begin(&mut db, T + HOUR + MINUTE).unwrap();
        assert_eq!(times(&db, d[0]).1, Some(T + HOUR + 1));
    }

    fn over(db: &Connection, id: i64, now: i64) {
        let w = load(db, "w.id=?1 AND w.until>?2", [id, now]).unwrap().pop().unwrap();
        take_back(db, &w, now).unwrap();
        db.execute("UPDATE base_work SET until=?2 WHERE id=?1", [id, now]).unwrap();
    }

    #[test]
    fn a_plan_that_ends_early_leaves_the_others_on() {
        let (mut db, d) = world();
        let a = plan(&db, T, T + 4 * HOUR, &d[..2]);
        let b = plan(&db, T, T + 6 * HOUR, &d);
        begin(&mut db, T).unwrap();
        over(&db, b, T + HOUR);
        let short = (Some(T), Some(T + 4 * HOUR));
        assert_eq!((times(&db, d[0]), times(&db, d[1]), times(&db, d[2])), (short, short, (Some(T), Some(T + HOUR))));
        over(&db, a, T + 2 * HOUR);
        assert_eq!(times(&db, d[0]), (Some(T), Some(T + 2 * HOUR)));
        // Two with the same end: the first to end changes nothing.
        let (c, e) = (plan(&db, T + 3 * HOUR, T + 9 * HOUR, &d[..1]), plan(&db, T + 3 * HOUR, T + 9 * HOUR, &d[..1]));
        begin(&mut db, T + 3 * HOUR).unwrap();
        over(&db, c, T + 4 * HOUR);
        assert_eq!(times(&db, d[0]), (Some(T + 3 * HOUR), Some(T + 9 * HOUR)));
        over(&db, e, T + 5 * HOUR);
        assert_eq!(times(&db, d[0]), (Some(T + 3 * HOUR), Some(T + 5 * HOUR)));
        // Called off in the minute before it begins.
        let f = plan(&db, T + 8 * HOUR, T + 9 * HOUR, &d[2..]);
        begin(&mut db, T + 8 * HOUR - AHEAD).unwrap();
        over(&db, f, T + 8 * HOUR - AHEAD);
        assert_eq!(times(&db, d[2]), (None, None));
    }

    #[test]
    fn a_plan_and_a_time_announced_at_the_device_live_side_by_side() {
        let (mut db, d) = world();
        let p = plan(&db, T, T + 6 * HOUR, &d);
        rest(&db, d[0], T - HOUR, T + 2 * HOUR).unwrap();
        begin(&mut db, T).unwrap();
        rest(&db, d[1], T + HOUR, T + 2 * HOUR).unwrap();
        rest(&db, d[2], T + HOUR, T + 9 * HOUR).unwrap();
        assert_eq!(times(&db, d[0]), (Some(T - HOUR), Some(T + 6 * HOUR)));
        assert_eq!(times(&db, d[1]), (Some(T), Some(T + 6 * HOUR)), "an hour more never shortens the plan");
        assert_eq!(times(&db, d[2]), (Some(T), Some(T + 9 * HOUR)));
        over(&db, p, T + HOUR + MINUTE);
        assert_eq!(times(&db, d[0]).1, Some(T + 2 * HOUR), "what was announced at the device stays");
        assert_eq!(times(&db, d[1]).1, Some(T + 2 * HOUR));
        assert_eq!(times(&db, d[2]).1, Some(T + 9 * HOUR));
        // Without a plan the last word counts, also a shorter one.
        rest(&db, d[2], T + 2 * HOUR, T + 3 * HOUR).unwrap();
        assert_eq!(times(&db, d[2]), (Some(T), Some(T + 3 * HOUR)));
        // Ended at the device: a plan that is still on does not come back with the end of another one.
        plan(&db, T, T + 8 * HOUR, &d[..1]);
        begin(&mut db, T + 3 * HOUR).unwrap();
        assert_eq!(times(&db, d[0]).1, Some(T + 8 * HOUR));
        rest_end(&db, d[0], T + 3 * HOUR).unwrap();
        let q = plan(&db, T + 4 * HOUR, T + 5 * HOUR, &d[..1]);
        begin(&mut db, T + 4 * HOUR).unwrap();
        over(&db, q, T + 4 * HOUR + MINUTE);
        assert_eq!(times(&db, d[0]), (Some(T + 4 * HOUR), Some(T + 4 * HOUR + MINUTE)));
        // After it ended the next one begins anew.
        rest(&db, d[2], T + 5 * HOUR, T + 7 * HOUR).unwrap();
        assert_eq!(times(&db, d[2]), (Some(T + 5 * HOUR), Some(T + 7 * HOUR)));
    }

    #[test]
    fn a_plan_never_shortens_a_maintenance_that_is_on() {
        let (mut db, d) = world();
        let set = |id: i64, from: i64, until: Option<i64>| {
            db.execute("UPDATE base_asset SET maint_from=?2,maint_until=?3 WHERE id=?1", params![id, from, until]).unwrap()
        };
        set(d[0], T - HOUR, Some(T + 5 * HOUR));
        set(d[1], T - HOUR, None);
        set(d[2], T - 3 * HOUR, Some(T - 2 * HOUR));
        plan(&db, T, T + HOUR, &d);
        // One that nobody served, because the program was off all the time.
        let missed = plan(&db, T - 9 * HOUR, T - 8 * HOUR, &d);
        begin(&mut db, T).unwrap();
        assert_eq!(times(&db, d[0]), (Some(T - HOUR), Some(T + 5 * HOUR)));
        assert_eq!(times(&db, d[1]), (Some(T - HOUR), None));
        assert_eq!(times(&db, d[2]), (Some(T), Some(T + HOUR)));
        assert_eq!(db.query_row("SELECT state FROM base_work WHERE id=?1", [missed], |r| r.get::<_, i64>(0)).unwrap(), BEGUN);
    }
}

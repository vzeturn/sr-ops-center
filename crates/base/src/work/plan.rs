//! Writing a planned change, and the second person who has to approve it.
//!
//! "Another person" is decided in [`not_you`], and only there.

use super::*;

/// "on": a planned change holds back alarms only after another person approved it.
pub const SECOND_PERSON: &str = "base.work-second";

pub(super) const ASKED: i64 = 0;
pub(super) const APPROVED: i64 = 1;
pub(super) const REFUSED: i64 = 2;

/// Only a plain "off" (or nothing at all) switches the second person off.
pub fn second_person(db: &Connection) -> Result<bool> {
    Ok(db::setting(db, SECOND_PERSON)?.is_some_and(|s| !matches!(s.as_str(), "" | "off")))
}

/// A planned change as it is written, by the form or by code.
#[derive(Clone, Default)]
pub struct Plan {
    /// A plan that is there and has not begun; none for a new one.
    pub id: Option<i64>,
    pub title: String,
    pub why: String,
    /// Who does it.
    pub doer: String,
    pub risk: String,
    /// How to go back.
    pub back: String,
    pub from: i64,
    pub until: i64,
    /// "" once, or "day", "week", "month".
    pub every: String,
    pub devices: BTreeSet<i64>,
}

fn check(db: &Connection, now: i64, plan: &Plan) -> Result<()> {
    let Plan { title, from, until, every, devices, .. } = plan;
    let (from, until, every) = (*from, *until, every.as_str());
    if fold(title).is_empty() || title.chars().count() > 120 || title.chars().any(char::is_control) {
        return Err(refuse("Hãy ghi làm việc gì, dài nhất 120 ký tự.", "Say what is done, in at most 120 letters."));
    }
    let long = [&plan.why, &plan.doer, &plan.risk, &plan.back];
    if long.iter().any(|t| t.chars().count() > 2000 || t.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))) {
        return Err(refuse("Mỗi ô ghi chú dài nhất 2000 ký tự.", "Each text box takes at most 2000 letters."));
    }
    if until <= from || until <= now {
        return Err(refuse("Giờ kết thúc phải sau giờ bắt đầu và sau lúc này.", "The end must be after the beginning and after now."));
    }
    if until - from > LONGEST {
        return Err(refuse(
            "Bảo trì dài nhất 60 ngày. Lâu hơn thì hãy tạm dừng theo dõi thiết bị.",
            "Maintenance lasts at most 60 days. For longer, pause the devices.",
        ));
    }
    if !EVERY.contains(&every) {
        return Err(refuse("Không có cách lặp lại này.", "There is no such repetition."));
    }
    if later(from, every).is_some_and(|next| next < until) {
        return Err(refuse(
            "Lần sau bắt đầu trước khi lần này xong. Hãy rút ngắn hoặc lặp lại thưa hơn.",
            "The next time would begin before this one is over. Make it shorter or repeat it less often.",
        ));
    }
    if every == "month" && text::local(from).day() > 28 {
        return Err(refuse(
            "Lặp lại mỗi tháng thì chọn ngày từ 1 đến 28, vì không phải tháng nào cũng có ngày sau đó.",
            "For every month choose a day from 1 to 28: not every month has the days after it.",
        ));
    }
    if devices.is_empty() {
        return Err(refuse("Hãy chọn ít nhất một thiết bị.", "Choose at least one device."));
    }
    let mut there = db.prepare_cached("SELECT 1 FROM base_asset WHERE id=?1 AND removed IS NULL")?;
    for id in devices {
        if !there.exists([id])? {
            return Err(refuse("Không còn thiết bị này.", "This device does not exist any more."));
        }
    }
    Ok(())
}

/// Saves a plan in the name of `who`, for the form and for code that takes plans over. With the second person asked for, a new
/// plan waits for approval, and so does one whose time, repetition or devices changed. The caller holds the transaction.
pub fn write(db: &Connection, now: i64, who: &str, plan: &Plan) -> Result<i64> {
    if who.trim().is_empty() {
        return Err(refuse("Không biết ai đang lập kế hoạch.", "It is not known who plans this."));
    }
    check(db, now, plan)?;
    let Plan { title, why, doer, risk, back, from, until, every, devices, .. } = plan;
    let second = second_person(db)?;
    let fresh = if second { ASKED } else { APPROVED };
    let (id, ok) = match plan.id {
        None => {
            db.execute(
                "INSERT INTO base_work(title,began,until,by,made,every,why,doer,risk,back,ok,changed_by) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?4)",
                params![title, from, until, who, now, every, why, doer, risk, back, fresh],
            )?;
            (db.last_insert_rowid(), fresh)
        }
        Some(id) => {
            let Some(old) = load(db, "w.id=?1 AND w.state=0", [id])?.pop() else {
                return Err(refuse(
                    "Bảo trì này đã bắt đầu hoặc đã hủy nên không sửa được nữa.",
                    "This maintenance has begun or was called off; it cannot be changed any more.",
                ));
            };
            let moved = (old.began, old.until, &old.every) != (*from, *until, every)
                || devices_of(db, id)?.into_iter().map(|d| d.0).collect::<BTreeSet<_>>() != *devices;
            // An answer stays with a plan that did not move; a refused one is asked again.
            let keep = !moved && old.ok != REFUSED && (second || old.ok == APPROVED);
            let (ok, by, at) = if keep { (old.ok, old.answered_by, old.answered_at) } else { (fresh, None, None) };
            db.execute(
                "UPDATE base_work SET title=?2,began=?3,until=?4,every=?5,why=?6,doer=?7,risk=?8,back=?9,ok=?10,answered_by=?11,answered_at=?12,
                   changed_by=?13,rev=rev+1 WHERE id=?1",
                params![id, title, from, until, every, why, doer, risk, back, ok, by, at, who],
            )?;
            db.execute("DELETE FROM base_work_asset WHERE work=?1", [id])?;
            (id, ok)
        }
    };
    let mut add = db.prepare_cached("INSERT INTO base_work_asset(work,asset) VALUES(?1,?2)")?;
    for asset in devices {
        add.execute([id, *asset])?;
    }
    // One that begins now does not wait for the service.
    give(db, now)?;
    let time = |t: i64| text::local(t).format("%d/%m/%Y %H:%M").to_string();
    let repeats = if every.is_empty() { String::new() } else { format!(", every {every}") };
    let waits = if ok == ASKED { ", waits for approval" } else { "" };
    let detail = format!("{title}: {} → {}, {}{repeats}{waits}", time(*from), time(*until), devices.len());
    db::audit(db, now, who, "work.plan", &format!("work:{id}"), &detail)?;
    Ok(id)
}

pub fn save(v: &Visit) -> Result<Done> {
    // A key is no person: whoever holds it could otherwise approve their own plan with their account.
    if v.who.way != Way::Windows && second_person(v.db)? {
        return Err(refuse(
            "Khi cần người thứ hai duyệt, hãy đăng nhập bằng tài khoản Windows để lập hoặc sửa kế hoạch.",
            "While a second person has to approve, sign in with a Windows account to plan or change.",
        ));
    }
    let (Some(from), Some(until)) = (text::parse_local(v.sent.get("from")), text::parse_local(v.sent.get("until"))) else {
        return Err(refuse("Hãy chọn ngày giờ bắt đầu và kết thúc.", "Choose the day and time of the beginning and the end."));
    };
    let mut devices: BTreeSet<i64> = BTreeSet::new();
    for (name, sql) in
        [("asset", "SELECT id FROM base_asset WHERE id=?1 AND removed IS NULL"), ("zone", "SELECT id FROM base_asset WHERE zone=?1 AND removed IS NULL")]
    {
        let mut ask = v.db.prepare_cached(sql)?;
        for id in v.sent.all(name).filter_map(|t| t.parse::<i64>().ok()) {
            devices.extend(ask.query_map([id], |r| r.get::<_, i64>(0))?.collect::<rusqlite::Result<Vec<_>>>()?);
        }
    }
    let text = |name: &str| v.sent.get(name).trim().to_string();
    let plan = Plan {
        id: if v.sent.get("id").is_empty() { None } else { Some(v.number("id")?) },
        title: v.sent.get("title").to_string(),
        why: text("why"),
        doer: text("doer"),
        risk: text("risk"),
        back: text("back"),
        from,
        until,
        every: v.sent.get("every").to_string(),
        devices,
    };
    let id = write(v.db, v.now, &v.who.name, &plan)?;
    Ok(Done::Go(format!("/base/work/{id}")))
}

/// Why this person may not answer for this plan, in both languages; none when they may.
pub(super) fn not_you(who: &Who, w: &Work) -> Option<(&'static str, &'static str)> {
    if who.way != Way::Windows {
        return Some(("Chỉ người đăng nhập bằng tài khoản Windows mới duyệt được.", "Only a person signed in with a Windows account can approve."));
    }
    let me = who.name.trim().to_lowercase();
    let wrote = [&w.by, &w.changed_by].map(|n| n.trim().to_lowercase());
    if me.is_empty() || wrote.iter().any(|n| n.is_empty() || *n == me) {
        return Some((
            "Người lập hoặc sửa kế hoạch không được tự duyệt. Hãy nhờ người khác.",
            "Whoever planned or changed it cannot approve it. Ask another person.",
        ));
    }
    None
}

fn answer(v: &Visit, ok: i64) -> Result<Done> {
    let id = v.number("id")?;
    let Some(w) = load(v.db, "w.id=?1 AND w.state=0 AND w.ok=0", [id])?.pop() else {
        return Err(refuse("Kế hoạch này không còn chờ duyệt.", "This plan does not wait for approval."));
    };
    if v.sent.get("rev") != w.rev.to_string() {
        return Err(refuse("Kế hoạch đã đổi sau khi bạn mở trang. Hãy đọc lại.", "The plan changed after you opened the page. Read it again."));
    }
    if let Some((vi, en)) = not_you(v.who, &w) {
        return Err(refuse(vi, en));
    }
    if ok == APPROVED && w.until <= v.now {
        return Err(refuse("Giờ của kế hoạch đã qua.", "The time of this plan is over."));
    }
    v.db.execute("UPDATE base_work SET ok=?2,answered_by=?3,answered_at=?4,rev=rev+1 WHERE id=?1", params![id, ok, v.who.name, v.now])?;
    give(v.db, v.now)?;
    let act = if ok == APPROVED { "work.approve" } else { "work.refuse" };
    db::audit(v.db, v.now, &v.who.name, act, &format!("work:{id}"), &w.title)?;
    Ok(Done::Go(format!("/base/work/{id}")))
}

pub fn approve(v: &Visit) -> Result<Done> {
    answer(v, APPROVED)
}

pub fn reject(v: &Visit) -> Result<Done> {
    answer(v, REFUSED)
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
    let said = |pick: fn(&Work) -> &str| old.as_ref().map_or("", pick);
    let again = if second_person(v.db)? {
        html!(
            "<p class=\"hint\">{}</p>",
            say!(
                v,
                "Người khác phải duyệt thì thiết bị mới không báo sự cố. Đổi giờ hoặc thiết bị thì phải duyệt lại.",
                "Another person has to approve before the devices stay quiet. A new time or other devices need approval again."
            )
        )
    } else {
        Html::new()
    };
    let fields = html!(
        "{}{}{}{}{}{}<div class=\"inline\">{}{}<div>{}</div></div><h3>{}</h3>{}{}<div class=\"row\">{}{}</div>",
        old.as_ref().map(|w| hidden("id", w.id)),
        field(
            "title",
            &say!(v, "Làm việc gì", "What is done"),
            said(|w| &w.title),
            &say!(v, "Ví dụ: Nâng cấp bộ chuyển mạch tầng 2", "For example: Upgrade of the switches on floor 2")
        ),
        area("why", &say!(v, "Vì sao làm", "Why"), said(|w| &w.why)),
        field("doer", &say!(v, "Ai làm", "Who does it"), said(|w| &w.doer), ""),
        area("risk", &say!(v, "Rủi ro, ai bị ảnh hưởng", "The risk, who is affected"), said(|w| &w.risk)),
        area("back", &say!(v, "Nếu hỏng thì quay lại thế nào", "How to go back if it fails"), said(|w| &w.back)),
        time("from", say!(v, "Từ", "From"), from),
        time("until", say!(v, "Đến", "Until"), until),
        choice(
            "every",
            &say!(v, "Lặp lại", "Repeats"),
            said(|w| &w.every),
            EVERY.map(|e| (e.to_string(), rhythm(v, e))).iter().map(|(e, t)| (e.clone(), t.as_str()))
        ),
        say!(v, "Thiết bị nào", "Which devices"),
        if areas.is_empty() { html!("<p class=\"sub\">{}</p>", say!(v, "Chưa có thiết bị nào.", "No device yet.")) } else { areas },
        again,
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

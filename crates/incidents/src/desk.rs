//! The working pages: the list, one incident with its story, and what a person does about it.

use crate::{BY_HAND, HIGH, LIMITS, LOW_KINDS, LOWEST, NORMAL, URGENT, guide, has_owner, limits, parse_limits, stored, take, tell};
use base::{
    DAY, HOUR, Result, db,
    desk::*,
    html,
    html::Html,
    refuse,
    rusqlite::{self, OptionalExtension, params},
    say,
    text::{self, fold},
    user::Role,
};

pub const DESK: Part = Part {
    group: ("Vận hành", "Operations"),
    views: &[
        View { path: "list", menu: Some(("Sự cố", "Incidents")), need: Role::Reader, build: list },
        View { path: "case", menu: None, need: Role::Reader, build: case },
        View { path: "new", menu: None, need: Role::Operator, build: new },
        View { path: "months", menu: None, need: Role::Reader, build: months },
        View { path: "export", menu: None, need: Role::Reader, build: export },
        View { path: "guides", menu: Some(("Hướng dẫn", "Instructions")), need: Role::Reader, build: guide::list },
        View { path: "guide", menu: None, need: Role::Admin, build: guide::edit },
    ],
    acts: &[
        Act { path: "take", need: Role::Operator, run: take_it },
        Act { path: "give", need: Role::Operator, run: give },
        Act { path: "tell", need: Role::Operator, run: tell_it },
        Act { path: "ticket", need: Role::Operator, run: ticket },
        Act { path: "note", need: Role::Operator, run: note },
        Act { path: "level", need: Role::Operator, run: level },
        Act { path: "open", need: Role::Operator, run: open },
        Act { path: "close", need: Role::Operator, run: close },
        Act { path: "solution", need: Role::Operator, run: solution },
        Act { path: "guide-save", need: Role::Admin, run: guide::save },
        Act { path: "guide-remove", need: Role::Admin, run: guide::remove },
    ],
    todo: Some(todo),
    figures: Some(figures),
    about: Some(about),
    search: Some(search),
    settings: &[
        Setting {
            key: LIMITS.0,
            name: ("Thời hạn xử lý sự cố, phút", "Limits of incidents, minutes"),
            help: (
                "Bốn mức khẩn, cao, thường, thấp, cách nhau bằng dấu phẩy. Mỗi mức gồm hạn có người nhận và hạn khắc phục, ví dụ 15:240,30:480,240:1440,480:4320.",
                "The levels urgent, high, normal and low with commas between them. Each has the time until taken and until over, for example 15:240,30:480,240:1440,480:4320.",
            ),
            usual: LIMITS.1,
            valid: |t| parse_limits(t).is_some(),
        },
        Setting {
            key: LOW_KINDS,
            name: ("Loại thiết bị ít ảnh hưởng", "Kinds of device that matter less"),
            help: (
                "Cách nhau bằng dấu phẩy, ví dụ: máy in, camera. Sự cố chỉ gồm thiết bị thuộc các loại này có mức thấp.",
                "With commas between them, for example: printer, camera. An incident of nothing but such devices is of the level low.",
            ),
            usual: "",
            valid: |t| t.chars().count() <= 200 && !t.chars().any(char::is_control),
        },
    ],
    ..Part::EMPTY
};

const LONGEST: usize = 2000;
/// Rows on one page; the export has them all.
const ROWS: usize = 200;
/// Months back that can be chosen one by one.
const LONG_AGO: u32 = 24;

#[derive(Clone)]
struct Said {
    what: (String, String),
    first: (String, String),
}

impl Said {
    fn read(text: &str) -> Option<Said> {
        let all: base::Value = base::serde_json::from_str(text).ok()?;
        let both = |key: &str| Some((all[key][0].as_str()?.to_owned(), all[key][1].as_str()?.to_owned()));
        Some(Said { what: both("what")?, first: both("first").unwrap_or_default() })
    }
}

struct Full {
    id: i64,
    reference: Option<String>,
    place: String,
    title: String,
    severity: i64,
    began: i64,
    taken: Option<(i64, String)>,
    told: Option<(i64, String)>,
    ended: Option<i64>,
    ended_by: Option<String>,
    opened_by: Option<String>,
    ticket: String,
    /// Its page, state and assignee, when it came from the program that keeps the tickets.
    ticket_link: String,
    ticket_state: String,
    ticket_who: String,
    ticket_asked: bool,
    /// Nothing can be written into it any more.
    ticket_closed: bool,
    solution: String,
    devices: i64,
    guessed: bool,
    /// The words of a fault that is not about silent devices.
    said: Option<Said>,
    due: i64,
    take_by: i64,
}

impl Full {
    fn code(&self) -> String {
        format!("SC-{}", self.id)
    }
    fn link(&self) -> String {
        format!("/incidents/case/{}", self.id)
    }
    /// What it is called in events.
    fn key(&self) -> String {
        self.reference.clone().unwrap_or_else(|| format!("{BY_HAND}{}", self.id))
    }
    fn late(&self, now: i64) -> bool {
        self.ended.unwrap_or(now) > self.due
    }
    fn what(&self, v: &Visit) -> String {
        if !self.title.is_empty() {
            return self.title.clone();
        }
        if let Some(said) = &self.said {
            return v.lang.pick((&said.what.0, &said.what.1)).into();
        }
        let place = &self.place;
        match self.devices {
            0 => say!(v, "{place}: mất kết nối", "{place}: no connection"),
            n => {
                let n = v.lang.count(n, ("thiết bị", "device"));
                say!(v, "{place}: {n} mất kết nối", "{place}: {n} without connection")
            }
        }
    }
    fn mark(&self, v: &Visit) -> Mark {
        level_mark(v, self.severity)
    }
    fn who(&self) -> &str {
        self.taken.as_ref().map_or("", |t| &t.1)
    }
}

fn level_name(v: &Visit, severity: i64) -> &'static str {
    v.lang.pick(match severity {
        URGENT => ("Khẩn", "Urgent"),
        HIGH => ("Cao", "High"),
        LOWEST => ("Thấp", "Low"),
        _ => ("Thường", "Normal"),
    })
}

fn level_mark(v: &Visit, severity: i64) -> Mark {
    let look = match severity {
        URGENT => Look::Bad,
        HIGH => Look::Warn,
        LOWEST => Look::Quiet,
        _ => Look::Info,
    };
    Mark(look, level_name(v, severity).into())
}

fn load(v: &Visit, which: &str, values: impl rusqlite::Params) -> Result<Vec<Full>> {
    let (take_in, end_in) = limits(v.db)?;
    let both = |at: Option<i64>, who: Option<String>| at.map(|t| (t, who.unwrap_or_default()));
    let all =
        v.db.prepare_cached(&format!(
            "SELECT id,ref,place,title,MIN(severity+low,4),began,taken,taken_by,told,told_by,ended,ended_by,opened_by,ticket,solution,
               (SELECT COUNT(*) FROM incidents_device d WHERE d.incident=k.id),ticket_link,ticket_state,ticket_who,ticket_asked IS NOT NULL,ticket_closed,guessed,said
             FROM incidents_case k WHERE joined IS NULL AND {which}"
        ))?
        .query_map(values, |r| {
            let (severity, began): (i64, i64) = (r.get(4)?, r.get(5)?);
            let n = (severity - 1).clamp(0, 3) as usize;
            Ok(Full {
                id: r.get(0)?,
                reference: r.get(1)?,
                place: r.get(2)?,
                title: r.get(3)?,
                severity,
                began,
                taken: both(r.get(6)?, r.get(7)?),
                told: both(r.get(8)?, r.get(9)?),
                ended: r.get(10)?,
                ended_by: r.get(11)?,
                opened_by: r.get(12)?,
                ticket: r.get(13)?,
                solution: r.get(14)?,
                devices: r.get(15)?,
                ticket_link: r.get(16)?,
                ticket_state: r.get(17)?,
                ticket_who: r.get(18)?,
                ticket_asked: r.get(19)?,
                ticket_closed: r.get(20)?,
                guessed: r.get(21)?,
                said: Said::read(&r.get::<_, String>(22)?),
                due: began + end_in[n],
                take_by: began + take_in[n],
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(all)
}

fn one(v: &Visit, id: i64) -> Result<Option<Full>> {
    Ok(load(v, "id=?1", [id])?.pop())
}

fn wanted(v: &Visit) -> Result<Full> {
    one(v, v.number("id")?)?.ok_or_else(|| refuse("Không còn sự cố này.", "This incident does not exist any more."))
}

/// "còn 12 phút", "quá hạn 5 phút", or how it ended.
fn due_text(v: &Visit, k: &Full) -> String {
    let span = v.lang.span((k.due - k.ended.unwrap_or(v.now)).abs());
    match (k.ended.is_some(), k.late(v.now)) {
        (false, false) => say!(v, "Còn {span}", "{span} left"),
        (false, true) => say!(v, "Quá hạn {span}", "{span} late"),
        (true, false) => say!(v, "Đúng hạn", "In time"),
        (true, true) => say!(v, "Trễ {span}", "{span} late"),
    }
}

/// The filter of the list and of the export.
fn chosen(v: &Visit) -> Result<Vec<Full>> {
    let words = fold(v.sent.get("q"));
    let level = v.sent.get("level").parse::<i64>().ok();
    let fits = |k: &Full| found(v, k, &words) && level.is_none_or(|l| k.severity == l);
    if let Some(back) = (0..=LONG_AGO).find(|back| month_key(v, *back) == v.sent.get("days")) {
        // One month as a whole: what began in it, whatever became of it.
        let until = if back == 0 { i64::MAX } else { text::month_start(v.now, back - 1) };
        let which = match v.sent.get("state") {
            "open" => "ended IS NULL AND",
            "ended" => "ended IS NOT NULL AND",
            _ => "",
        };
        let mut all = load(v, &format!("{which} began>=?1 AND began<?2 ORDER BY began DESC, id DESC"), [text::month_start(v.now, back), until])?;
        all.retain(fits);
        return Ok(all);
    }
    let days: i64 = v.sent.get("days").parse().unwrap_or(30);
    let since = if days == 0 { 0 } else { v.now - days.clamp(1, 3660) * DAY };
    let which = match v.sent.get("state") {
        "open" => "ended IS NULL AND began>=?1",
        "ended" => "ended IS NOT NULL AND began>=?1",
        // What is still open is never hidden by the length of time.
        _ => "(ended IS NULL OR began>=?1)",
    };
    let mut all = load(v, &format!("{which} ORDER BY ended IS NOT NULL, began DESC, id DESC"), [since])?;
    all.retain(fits);
    Ok(all)
}

/// How a month is written in an address: "2026-12".
fn month_key(v: &Visit, back: u32) -> String {
    text::local(text::month_start(v.now, back)).format("%Y-%m").to_string()
}

fn levels<'a>(v: &Visit) -> [(String, &'a str); 4] {
    [URGENT, HIGH, NORMAL, LOWEST].map(|n| (n.to_string(), level_name(v, n)))
}

fn found(v: &Visit, k: &Full, words: &str) -> bool {
    words.is_empty() || {
        let text = fold(&format!("{} {} {} {} {} {}", k.code(), k.what(v), k.place, k.who(), k.ticket, k.solution));
        words.split(' ').all(|w| text.contains(w))
    }
}

fn list(v: &Visit) -> Result<Answer> {
    let all = chosen(v)?;
    let (n, open) = (all.len(), all.iter().filter(|k| k.ended.is_none()).count());
    let rows = all
        .iter()
        .take(ROWS)
        .map(|k| {
            row(&[
                k.mark(v).html(),
                two(link(&k.link(), &k.what(v)), &format!("{} · {}", k.code(), k.place)),
                plain(&moment(v, k.began)),
                match k.ended {
                    Some(t) => plain(&v.lang.span(t - k.began)),
                    None => Mark(Look::Bad, say!(v, "Đang mở", "Open")).html(),
                },
                plain(&due_text(v, k)),
                if k.taken.is_none() && k.ended.is_none() { plain(&say!(v, "Chưa có người nhận", "Not taken yet")) } else { plain(k.who()) },
            ])
        })
        .collect();
    let heads = [
        say!(v, "Mức", "Level"),
        say!(v, "Sự cố", "Incident"),
        say!(v, "Bắt đầu", "Began"),
        say!(v, "Kéo dài", "Lasted"),
        say!(v, "Thời hạn", "Limit"),
        say!(v, "Người nhận", "Taken by"),
    ];
    let states = [("", say!(v, "Tất cả", "All")), ("open", say!(v, "Đang mở", "Open")), ("ended", say!(v, "Đã kết thúc", "Ended"))];
    let mut lengths: Vec<(String, String)> = [
        ("7", say!(v, "7 ngày", "7 days")),
        ("30", say!(v, "30 ngày", "30 days")),
        ("90", say!(v, "90 ngày", "90 days")),
        ("365", say!(v, "1 năm", "1 year")),
        ("0", say!(v, "Từ trước đến nay", "Everything")),
    ]
    .map(|(k, t)| (k.to_string(), t))
    .into();
    lengths.extend((0..=LONG_AGO).map(|back| {
        let month = text::local(text::month_start(v.now, back)).format("%m/%Y").to_string();
        (month_key(v, back), say!(v, "Tháng {month}", "Month {month}"))
    }));
    let every = say!(v, "Tất cả", "All");
    let days = if v.sent.get("days").is_empty() { "30" } else { v.sent.get("days") };
    let find = html!(
        "<form method=\"get\" class=\"inline\"><div>{}</div><div>{}</div><div>{}</div><div>{}</div>{}</form>",
        field("q", &say!(v, "Tìm", "Find"), v.sent.get("q"), ""),
        choice("level", &say!(v, "Mức", "Level"), v.sent.get("level"), std::iter::once((String::new(), every.as_str())).chain(levels(v))),
        choice("state", &say!(v, "Trạng thái", "State"), v.sent.get("state"), states.iter().map(|(k, t)| (k.to_string(), t.as_str()))),
        choice("days", &say!(v, "Thời gian", "Time"), days, lengths.iter().map(|(k, t)| (k.clone(), t.as_str()))),
        button(&say!(v, "Lọc", "Filter"), false)
    );
    let again = query(&[("q", v.sent.get("q")), ("level", v.sent.get("level")), ("state", v.sent.get("state")), ("days", days)]);
    let mut right = link_button("/incidents/months", &say!(v, "Theo tháng", "By month"));
    right.push(link_button(&format!("/incidents/export?{again}"), &say!(v, "Xuất danh sách", "Export the list")));
    if v.may(Role::Operator) {
        right.push(link_button("/incidents/new", &say!(v, "Mở sự cố", "Open an incident")));
    }
    let mut sub = say!(v, "{n} sự cố, {open} đang mở", "{n} incidents, {open} open");
    if n > ROWS {
        sub += &say!(v, ". Trang này hiện {ROWS} sự cố đầu, bản xuất có đủ", ". This page shows the first {ROWS}, the export has them all");
    }
    let nothing = say!(v, "Không có sự cố nào trong khoảng này.", "No incident in this time.");
    Ok(Answer::Page(Page {
        title: say!(v, "Sự cố", "Incidents"),
        sub: plain(&sub),
        right,
        body: html!(
            "<section class=\"card\">{}</section><section class=\"card\">{}</section>",
            find,
            table(&heads.each_ref().map(String::as_str), rows, &nothing)
        ),
        ..Page::default()
    }))
}

/// How quickly incidents were taken and ended, month by month.
fn months(v: &Visit) -> Result<Answer> {
    let mut all = load(v, "began>=?1", [text::month_start(v.now, 11)])?;
    let level = v.sent.get("level");
    all.retain(|k| level.parse::<i64>().map_or(true, |l| k.severity == l));
    let average = |of: Vec<i64>| if of.is_empty() { "–".into() } else { v.lang.span(of.iter().sum::<i64>() / of.len() as i64) };
    let by: Vec<Vec<&Full>> = (0..12)
        .map(|back| {
            let (from, until) = (text::month_start(v.now, back), if back == 0 { i64::MAX } else { text::month_start(v.now, back - 1) });
            all.iter().filter(|k| from <= k.began && k.began < until).collect()
        })
        .collect();
    let most = by.iter().map(Vec::len).max().unwrap_or(0).max(1) as f64;
    let rows = by
        .iter()
        .enumerate()
        .filter(|_| !all.is_empty())
        .map(|(back, of)| {
            let (n, urgent) = (of.len(), of.iter().filter(|k| k.severity == URGENT).count());
            // One that is still open and within its limit is neither in time nor late.
            let judged: Vec<bool> = of.iter().filter(|k| k.ended.is_some() || k.late(v.now)).map(|k| !k.late(v.now)).collect();
            let met = judged.iter().filter(|m| **m).count();
            let wide = |n: usize| n as f64 / most * 1000.0;
            let bars = [(0.0, wide(urgent), "much"), (wide(urgent), wide(n - urgent), "low")];
            row(&[
                link(
                    &format!("/incidents/list?{}", query(&[("days", &month_key(v, back as u32)), ("level", level)])),
                    &text::local(text::month_start(v.now, back as u32)).format("%m/%Y").to_string(),
                ),
                plain(&n.to_string()),
                strip(&say!(v, "{n} sự cố, {urgent} khẩn", "{n} incidents, {urgent} urgent"), bars.into_iter()),
                plain(&average(of.iter().filter_map(|k| k.taken.as_ref().map(|t| t.0 - k.began)).collect())),
                plain(&average(of.iter().filter_map(|k| k.ended.map(|t| t - k.began)).collect())),
                plain(&if judged.is_empty() { "–".into() } else { v.lang.percent(met as f64 / judged.len() as f64) }),
            ])
        })
        .collect();
    let heads = [
        say!(v, "Tháng", "Month"),
        say!(v, "Sự cố", "Incidents"),
        say!(v, "Trong đó khẩn", "Urgent among them"),
        say!(v, "Trung bình đến khi có người nhận", "Average until taken"),
        say!(v, "Trung bình đến khi kết thúc", "Average until ended"),
        say!(v, "Đúng hạn", "In time"),
    ];
    let every = say!(v, "Tất cả", "All");
    let mut body = table(&heads.each_ref().map(String::as_str), rows, &say!(v, "Không có sự cố nào trong 12 tháng qua.", "No incident in the last 12 months."));
    body.push(html!(
        "<p class=\"keys\"><span class=\"much\">{}</span> <span class=\"low\">{}</span></p>",
        say!(v, "Khẩn", "Urgent"),
        say!(v, "Mức khác", "Other levels")
    ));
    Ok(Answer::Page(Page {
        title: say!(v, "Sự cố theo tháng", "Incidents by month"),
        sub: plain(&say!(v, "12 tháng gần nhất, tính theo tháng bắt đầu", "The last 12 months, by the month in which they began")),
        right: link_button("/incidents/list", &say!(v, "Danh sách sự cố", "List of incidents")),
        body: html!(
            "<section class=\"card\"><form method=\"get\" class=\"inline\"><div>{}</div>{}</form></section><section class=\"card\">{}</section>",
            choice("level", &say!(v, "Mức", "Level"), level, std::iter::once((String::new(), every.as_str())).chain(levels(v))),
            button(&say!(v, "Xem", "Show"), false),
            body
        ),
        ..Page::default()
    }))
}

fn export(v: &Visit) -> Result<Answer> {
    let at = |t: Option<i64>| t.map(|t| text::local(t).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default();
    let mut out = String::from("\u{feff}");
    out += &text::csv_line(
        &v.lang
            .pick((
                "Mã|Mức|Sự cố|Nơi|Số thiết bị|Bắt đầu|Nhận lúc|Người nhận|Báo tuyến trên lúc|Phiếu tuyến trên|Kết thúc|Số phút|Đúng hạn|Cách khắc phục|Nhận đúng hạn|Tên thiết bị|Ghi chú|Giờ kết thúc ước tính",
                "Code|Level|Incident|Place|Devices|Began|Taken at|Taken by|Escalated at|Ticket of the next level|Ended|Minutes|In time|Solution|Taken in time|Names of the devices|Notes|End estimated",
            ))
            .split('|')
            .collect::<Vec<_>>(),
    );
    let yes = |b: bool| v.lang.pick(if b { ("có", "yes") } else { ("không", "no") });
    let mut names = v.db.prepare_cached("SELECT a.name FROM incidents_device d JOIN base_asset a ON a.id=d.asset WHERE d.incident=?1 ORDER BY a.name")?;
    let mut notes = v.db.prepare_cached("SELECT at,who,text FROM incidents_note WHERE incident=?1 AND kind='note' ORDER BY at,id")?;
    for k in chosen(v)? {
        let names = names.query_map([k.id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?.join(", ");
        let notes: Vec<String> = notes
            .query_map([k.id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
            .map(|n| n.map(|(t, who, text)| format!("{} {who}: {text}", at(Some(t)))))
            .collect::<rusqlite::Result<_>>()?;
        // Nobody has taken it, and there is still time: neither yes nor no.
        let taken_in_time = match (&k.taken, k.ended.unwrap_or(v.now) > k.take_by) {
            (Some((t, _)), _) => yes(*t <= k.take_by),
            (None, true) => yes(false),
            (None, false) => "",
        };
        let minutes = k.ended.map(|t| ((t - k.began) as f64 / 60_000.0).round().to_string()).unwrap_or_default();
        out += &text::csv_line(&[
            &k.code(),
            level_name(v, k.severity),
            &k.what(v),
            &k.place,
            &k.devices.to_string(),
            &at(Some(k.began)),
            &at(k.taken.as_ref().map(|t| t.0)),
            k.who(),
            &at(k.told.as_ref().map(|t| t.0)),
            &k.ticket,
            &at(k.ended),
            &minutes,
            yes(!k.late(v.now)),
            &k.solution,
            taken_in_time,
            &names,
            &notes.join("\n"),
            if k.guessed { yes(true) } else { "" },
        ]);
    }
    Ok(Answer::File { name: format!("{}-{}.csv", say!(v, "su-co", "incidents"), text::day(v.now)), kind: "text/csv; charset=utf-8", bytes: out.into_bytes() })
}

/// What happened, oldest first: the marks of the incident itself and what people wrote.
fn story(v: &Visit, k: &Full) -> Result<Html> {
    let mut all: Vec<(i64, i64, Html)> = Vec::new();
    all.push((
        k.began,
        0,
        match &k.opened_by {
            Some(who) => html!("<b>{}</b> {}", who, say!(v, "mở sự cố.", "opened the incident.")),
            None => match &k.said {
                Some(said) => {
                    let first = v.lang.pick((&said.first.0, &said.first.1));
                    plain(&say!(v, "Phần mềm thấy lỗi và mở sự cố. {first}", "The software found a fault and opened the incident. {first}"))
                }
                None => plain(&say!(v, "Phần mềm thấy thiết bị không phản hồi và mở sự cố.", "The devices did not answer; the software opened the incident.")),
            },
        },
    ));
    if let Some((t, who)) = &k.taken {
        all.push((*t, 1, html!("<b>{}</b> {}", who, say!(v, "nhận xử lý.", "took it."))));
    }
    if let Some((t, who)) = &k.told {
        let ticket = if k.ticket.is_empty() { String::new() } else { format!(" ({})", k.ticket) };
        all.push((*t, 2, html!("<b>{}</b> {}{}.", who, say!(v, "báo tuyến trên", "escalated it"), ticket)));
    }
    let mut notes = v.db.prepare_cached("SELECT id,at,who,kind,text FROM incidents_note WHERE incident=?1")?;
    let notes = notes
        .query_map([k.id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut aside = String::new();
    for (id, at, who, kind, words) in notes {
        if kind == "aside" {
            aside = v.lang.count(words.parse().unwrap_or(1), ("thiết bị", "device"));
            continue;
        }
        let did = match kind.as_str() {
            "level" => say!(v, "đổi mức:", "changed the level:"),
            "over" => say!(v, "nhận thay.", "took it over."),
            "give" => say!(v, "giao cho", "gave it to"),
            _ => ":".into(),
        };
        let gap = if did == ":" { "" } else { " " };
        all.push((at, 10 + id, html!("<b>{}</b>{}{} <span class=\"said\">{}</span>", who, gap, did, words)));
    }
    if let Some(t) = k.ended {
        let how = match &k.ended_by {
            Some(who) => html!("<b>{}</b> {}", who, say!(v, "kết thúc sự cố.", "closed the incident.")),
            None if k.said.is_some() && !aside.is_empty() => plain(&say!(
                v,
                "Sự cố kết thúc vì kiểm tra này đã được đổi, tắt hoặc xóa.",
                "The incident is over: the check was changed, switched off or removed."
            )),
            None if k.said.is_some() => plain(&say!(v, "Lỗi đã hết, sự cố kết thúc.", "The fault is gone; the incident is over.")),
            None if !aside.is_empty() => plain(&say!(
                v,
                "Sự cố kết thúc. {aside} chưa phản hồi lại (đã tạm dừng, gỡ, đổi địa chỉ hoặc đang bảo trì).",
                "The incident is over. {aside} did not answer again (paused, taken out, given another address or in maintenance)."
            )),
            None => plain(&say!(v, "Mọi thiết bị đã phản hồi lại, sự cố kết thúc.", "All devices answer again; the incident is over.")),
        };
        all.push((t, i64::MAX, how));
    }
    all.sort_by_key(|(at, order, _)| (*at, *order));
    Ok(all.into_iter().map(|(at, _, what)| html!("<li><time>{}</time>{}</li>", moment(v, at), what)).collect())
}

fn case(v: &Visit) -> Result<Answer> {
    let Some(id) = v.id else { return Ok(Answer::Missing) };
    let Some(k) = one(v, id)? else {
        // It was joined with another one: that is where its story goes on.
        let into: Option<i64> =
            v.db.query_row("SELECT b.id FROM incidents_case a JOIN incidents_case b ON b.ref=a.joined WHERE a.id=?1", [id], |r| r.get(0)).optional()?;
        return Ok(into.map_or(Answer::Missing, |i| Answer::Go(format!("/incidents/case/{i}"))));
    };
    let mut facts = Html::new();
    let mut fact = |name: String, value: Html| facts.push(html!("<dt>{}</dt><dd>{}</dd>", name, value));
    fact(say!(v, "Mức", "Level"), k.mark(v).html());
    if !k.place.is_empty() {
        fact(say!(v, "Nơi", "Place"), plain(&k.place));
    }
    fact(say!(v, "Bắt đầu", "Began"), plain(&moment(v, k.began)));
    match k.ended {
        Some(t) => fact(say!(v, "Kết thúc", "Ended"), plain(&format!("{} ({})", moment(v, t), v.lang.span(t - k.began)))),
        None => fact(say!(v, "Khắc phục trước", "To be over by"), plain(&format!("{} · {}", moment(v, k.due), due_text(v, &k)))),
    }
    let taken = match &k.taken {
        Some((_, who)) => plain(who),
        None if k.ended.is_some() => plain(&say!(v, "Không ai nhận", "Nobody")),
        None => {
            let by = moment(v, k.take_by);
            plain(&say!(v, "Chưa có, cần nhận trước {by}", "Nobody yet, due by {by}"))
        }
    };
    fact(say!(v, "Người nhận", "Taken by"), taken);
    if let Some(on) = v.on_duty() {
        fact(say!(v, "Đang trực", "On duty now"), on);
    }
    if !k.ticket.is_empty() {
        fact(say!(v, "Phiếu của tuyến trên", "Ticket of the next level"), ticket_html(v, &k));
    } else if k.ticket_asked && tickets(v)? {
        fact(say!(v, "Phiếu của tuyến trên", "Ticket of the next level"), plain(&say!(v, "Đang được tạo", "Being made")));
    }

    let mut left = card(&say!(v, "Diễn biến", "Story"), html!("<ul class=\"log\">{}</ul>", story(v, &k)?));
    left = html!("{}{}", guide::fitting(v, k.id, &k.key())?, left);
    if !k.solution.is_empty() {
        left.push(card(&say!(v, "Cách khắc phục", "Solution"), html!("<p class=\"said\">{}</p>", k.solution)));
    }
    if v.may(Role::Operator) {
        left.push(card(
            &say!(v, "Ghi thêm", "Add a note"),
            form(
                "incidents/note",
                html!(
                    "{}{}{}{}",
                    hidden("id", k.id),
                    area("text", &say!(v, "Đã thấy hoặc đã làm gì", "What was seen or done"), ""),
                    if linked(v, &k)? { too(true, say!(v, "Ghi cả vào phiếu", "Write it into the ticket too")) } else { Html::new() },
                    button(&say!(v, "Ghi", "Write"), false)
                ),
            ),
        ));
    }
    let mut right = card(&say!(v, "Thông tin", "Facts"), html!("<dl>{}</dl>", facts));
    right.push(devices_card(v, &k)?);
    if v.may(Role::Operator) {
        right.push(work(v, &k)?);
    }
    let mut buttons = Html::new();
    if v.may(Role::Operator) && k.ended.is_none() && k.who() != v.who.name {
        let name = if k.taken.is_none() { say!(v, "Nhận xử lý", "Take it") } else { say!(v, "Nhận thay", "Take it over") };
        buttons = form("incidents/take", html!("{}{}", hidden("id", k.id), button(&name, k.taken.is_none())));
    }
    Ok(Answer::Page(Page {
        title: k.what(v),
        sub: plain(&k.code()),
        mark: match k.ended {
            None => Mark(Look::Bad, say!(v, "Đang mở", "Open")).html(),
            Some(_) => Mark(Look::Good, say!(v, "Đã kết thúc", "Ended")).html(),
        },
        right: buttons,
        body: html!("<div class=\"grid g3\"><div>{}</div><div>{}</div></div>", left, right),
        ..Page::default()
    }))
}

/// The ticket with its state, and a link to it when it is known where it is.
fn ticket_html(v: &Visit, k: &Full) -> Html {
    let number =
        if k.ticket_link.starts_with("https://") { html!("<a href=\"{}\" rel=\"noreferrer\">{}</a>", k.ticket_link, k.ticket) } else { plain(&k.ticket) };
    let who = &k.ticket_who;
    let who = if who.is_empty() && !k.ticket_link.is_empty() { say!(v, "chưa ai nhận", "nobody assigned") } else { who.clone() };
    two(number, &[k.ticket_state.as_str(), &who].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", "))
}

/// Whether another module makes tickets now.
fn tickets(v: &Visit) -> Result<bool> {
    Ok(db::setting(v.db, "ticket.on")?.as_deref() == Some("1") && db::module_on(v.db, "alert")?)
}

/// Whether something can be written into the ticket.
fn linked(v: &Visit, k: &Full) -> Result<bool> {
    Ok(!k.ticket_link.is_empty() && !k.ticket_closed && tickets(v)?)
}

fn too(on: bool, text: String) -> Html {
    let on = if on { html!(" checked") } else { Html::new() };
    html!("<label class=\"tick\"><input type=\"checkbox\" name=\"too\" value=\"1\"{}>{}</label>", on, text)
}

/// Tells the ticket what a person wrote, if the person wants that.
fn into_ticket(v: &Visit, k: &Full, kind: &str, text: &str) -> Result<()> {
    if v.sent.get("too") == "1" && linked(v, k)? {
        db::event(v.db, v.now, kind, &k.key(), &base::json!({"text": text, "who": v.who.name}))?;
    }
    Ok(())
}

fn devices_card(v: &Visit, k: &Full) -> Result<Html> {
    let mut all = v.db.prepare_cached(
        "SELECT a.id,a.name,z.name||', '||s.name FROM incidents_device d JOIN base_asset a ON a.id=d.asset
         JOIN base_zone z ON z.id=a.zone JOIN base_site s ON s.id=z.site WHERE d.incident=?1 ORDER BY s.pos,z.pos,a.name",
    )?;
    let rows: Vec<Html> = all
        .query_map([k.id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .map(|(id, name, place)| html!("<li>{}</li>", two(link(&format!("/base/device/{id}"), &name), &place)))
        .collect();
    if rows.is_empty() {
        return Ok(Html::new());
    }
    let n = rows.len();
    Ok(card(&say!(v, "Thiết bị ({n})", "Devices ({n})"), html!("<ul class=\"log\">{}</ul>", rows.into_iter().collect::<Html>())))
}

/// What can still be done, in the order in which it is usually done.
fn work(v: &Visit, k: &Full) -> Result<Html> {
    let id = || hidden("id", k.id);
    let mut out = Html::new();
    if k.ticket.is_empty() && k.ended.is_none() && tickets(v)? {
        let (text, name) = if k.ticket_asked {
            (
                say!(
                    v,
                    "Phiếu đang được tạo. Nếu lâu chưa thấy, hãy xem trang Cảnh báo trước rồi mới bấm lại.",
                    "The ticket is being made. If it takes long, look at the page Alerts first and then press again."
                ),
                say!(v, "Thử lại", "Try again"),
            )
        } else {
            (
                say!(v, "Phiếu mang tên, nơi, giờ và mức của sự cố này.", "The ticket has the name, place, time and level of this incident."),
                say!(v, "Tạo phiếu", "Make a ticket"),
            )
        };
        out.push(card(
            &say!(v, "Phiếu ServiceNow", "ServiceNow ticket"),
            html!("<p class=\"hint\">{}</p>{}", text, form("incidents/ticket", html!("{}{}", id(), button(&name, false)))),
        ));
    }
    if k.told.is_none() || k.ticket.is_empty() {
        let name = if k.told.is_none() { say!(v, "Đã báo tuyến trên", "Escalated") } else { say!(v, "Lưu số phiếu", "Save the ticket") };
        out.push(card(
            &say!(v, "Báo tuyến trên", "Escalate"),
            form(
                "incidents/tell",
                html!(
                    "{}{}{}",
                    id(),
                    field(
                        "ticket",
                        &say!(v, "Số phiếu", "Ticket number"),
                        "",
                        &say!(v, "Có thể để trống và điền sau.", "May stay empty and be filled in later.")
                    ),
                    button(&name, false)
                ),
            ),
        ));
    }
    if k.ended.is_none() {
        out.push(card(
            &say!(v, "Giao cho người khác", "Give it to somebody"),
            form(
                "incidents/give",
                html!(
                    "{}<label for=\"who\">{}</label><input id=\"who\" name=\"who\" list=\"people\" autocomplete=\"off\"><datalist id=\"people\">{}</datalist>{}",
                    id(),
                    say!(v, "Tên người xử lý", "Name of the person"),
                    people(v)?.iter().map(|n| html!("<option value=\"{}\"></option>", n)).collect::<Html>(),
                    button(&say!(v, "Giao", "Give"), false)
                ),
            ),
        ));
        out.push(card(
            &say!(v, "Đổi mức", "Change the level"),
            form(
                "incidents/level",
                html!(
                    "{}{}{}{}",
                    id(),
                    choice("severity", &say!(v, "Mức", "Level"), &k.severity.to_string(), levels(v)),
                    field("why", &say!(v, "Lý do", "Reason"), "", ""),
                    button(&say!(v, "Đổi mức", "Change"), false)
                ),
            ),
        ));
    }
    let fixed = area("solution", &say!(v, "Cách khắc phục", "Solution"), &k.solution);
    // While the devices are still silent, a solution is only what somebody thinks.
    let fixed = if linked(v, k)? {
        html!(
            "{}{}",
            fixed,
            too(
                k.ended.is_some() || k.reference.is_none(),
                say!(v, "Chuyển phiếu sang đã khắc phục với nội dung này", "Set the ticket to resolved with this text")
            )
        )
    } else {
        fixed
    };
    if k.ended.is_none() && k.reference.is_none() {
        out.push(card(
            &say!(v, "Kết thúc", "Close"),
            form("incidents/close", html!("{}{}{}", id(), fixed, button(&say!(v, "Kết thúc sự cố", "Close the incident"), true))),
        ));
    } else {
        let hint = if k.ended.is_none() {
            html!(
                "<p class=\"hint\">{}</p>",
                say!(v, "Sự cố tự kết thúc khi mọi thiết bị phản hồi lại.", "The incident ends by itself when all devices answer again.")
            )
        } else {
            Html::new()
        };
        out.push(card(
            &say!(v, "Cách khắc phục", "Solution"),
            html!("{}{}", hint, form("incidents/solution", html!("{}{}{}", id(), fixed, button(&say!(v, "Lưu", "Save"), false)))),
        ));
    }
    Ok(out)
}

fn new(v: &Visit) -> Result<Answer> {
    let begun = [
        (0, say!(v, "Bây giờ", "Now")),
        (15, say!(v, "15 phút trước", "15 min ago")),
        (60, say!(v, "1 giờ trước", "1 hour ago")),
        (240, say!(v, "4 giờ trước", "4 hours ago")),
        (1440, say!(v, "1 ngày trước", "1 day ago")),
    ];
    let severity = NORMAL.to_string();
    let fields = html!(
        "{}{}{}{}{}{}",
        field(
            "title",
            &say!(v, "Chuyện gì xảy ra", "What happened"),
            "",
            &say!(v, "Ví dụ: Máy in tòa A in mờ.", "For example: the printer in building A prints faintly.")
        ),
        choice("severity", &say!(v, "Mức", "Level"), &severity, levels(v)),
        choice("ago", &say!(v, "Bắt đầu", "Began"), "0", begun.iter().map(|(m, t)| (m.to_string(), t.as_str()))),
        field("device", &say!(v, "Tên thiết bị", "Name of the device"), v.sent.get("device"), &say!(v, "Có thể để trống.", "May stay empty.")),
        field("place", &say!(v, "Nơi", "Place"), "", &say!(v, "Để trống thì lấy khu vực của thiết bị.", "When empty, the area of the device is taken.")),
        button(&say!(v, "Mở sự cố", "Open the incident"), true)
    );
    Ok(Answer::Page(Page {
        title: say!(v, "Mở sự cố", "Open an incident"),
        sub: plain(&say!(
            v,
            "Dành cho việc phần mềm không tự thấy. Mất kết nối thì phần mềm tự mở.",
            "For what the software cannot see. It opens an incident by itself when a connection is lost."
        )),
        body: html!("<section class=\"card\">{}</section>", form("incidents/open", fields)),
        ..Page::default()
    }))
}

// ---- what a person does

fn back(k: &Full) -> Result<Done> {
    Ok(Done::Go(k.link()))
}

/// A text of a form, not too long. `need` says that it must not be empty.
fn words<'a>(v: &'a Visit, name: &str, need: bool) -> Result<&'a str> {
    let text = v.sent.get(name);
    if need && text.is_empty() {
        return Err(refuse("Hãy điền nội dung.", "Please fill in the text."));
    }
    if text.chars().count() > LONGEST {
        return Err(refuse(format!("Nội dung dài quá {LONGEST} ký tự."), format!("The text is longer than {LONGEST} characters.")));
    }
    Ok(text)
}

fn write(v: &Visit, k: &Full, kind: &str, text: &str, action: &str) -> Result<()> {
    v.db.execute("INSERT INTO incidents_note(incident,at,who,kind,text) VALUES(?1,?2,?3,?4,?5)", params![k.id, v.now, v.who.name, kind, text])?;
    log(v, k, action, "")
}

fn log(v: &Visit, k: &Full, action: &str, detail: &str) -> Result<()> {
    db::audit(v.db, v.now, &v.who.name, action, &format!("incident:{}", k.id), detail)
}

fn severity(v: &Visit) -> Result<i64> {
    let n = v.number("severity")?;
    if (URGENT..=LOWEST).contains(&n) { Ok(n) } else { Err(refuse("Mức này không có.", "There is no such level.")) }
}

fn still_open(k: &Full) -> Result<()> {
    if k.ended.is_some() { Err(refuse("Sự cố đã kết thúc.", "The incident is over.")) } else { Ok(()) }
}

fn take_it(v: &Visit) -> Result<Done> {
    let k = wanted(v)?;
    still_open(&k)?;
    if !take(v.db, v.now, &v.who.name, k.id)? && k.who() != v.who.name {
        v.db.execute("UPDATE incidents_case SET taken_by=?2 WHERE id=?1", params![k.id, v.who.name])?;
        write(v, &k, "over", "", "incident.over")?;
    }
    back(&k)
}

/// Who has worked on incidents before, the latest first.
fn people(v: &Visit) -> Result<Vec<String>> {
    Ok(v.db
        .prepare_cached(
            "SELECT taken_by FROM incidents_case WHERE taken_by IS NOT NULL AND taken_by NOT IN ('','?') GROUP BY taken_by ORDER BY MAX(taken) DESC LIMIT 100",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// Whoever is named works on it from now on. The time at which it was first taken stays.
fn give(v: &Visit) -> Result<Done> {
    let k = wanted(v)?;
    still_open(&k)?;
    let who = v.sent.get("who");
    if who.is_empty() || who.chars().count() > 120 || who.chars().any(char::is_control) {
        return Err(refuse("Hãy ghi tên người xử lý, tối đa 120 ký tự.", "Enter the name of the person, at most 120 characters."));
    }
    if who != k.who() {
        v.db.execute("UPDATE incidents_case SET taken=COALESCE(taken,MAX(began,?2)),taken_by=?3 WHERE id=?1", params![k.id, v.now, who])?;
        v.db.execute("INSERT INTO incidents_note(incident,at,who,kind,text) VALUES(?1,?2,?3,'give',?4)", params![k.id, v.now, v.who.name, who])?;
        log(v, &k, "incident.give", who)?;
        has_owner(v.db, v.now, k.id)?;
    }
    back(&k)
}

fn tell_it(v: &Visit) -> Result<Done> {
    let k = wanted(v)?;
    let ticket = v.sent.get("ticket");
    if ticket.chars().count() > 60 {
        return Err(refuse("Số phiếu dài quá 60 ký tự.", "The ticket number is longer than 60 characters."));
    }
    let first = tell(v.db, v.now, &v.who.name, k.id)?;
    if !ticket.is_empty() && ticket != k.ticket {
        v.db.execute("UPDATE incidents_case SET ticket=?2 WHERE id=?1", params![k.id, ticket])?;
        if !first {
            log(v, &k, "incident.tell", ticket)?;
        }
    }
    back(&k)
}

/// Asks for a ticket. Whoever makes it answers with its number.
fn ticket(v: &Visit) -> Result<Done> {
    let k = wanted(v)?;
    still_open(&k)?;
    if !tickets(v)? {
        return Err(refuse("Chưa nối với ServiceNow.", "ServiceNow is not connected."));
    }
    if k.ticket.is_empty() {
        tell(v.db, v.now, &v.who.name, k.id)?;
        v.db.execute("UPDATE incidents_case SET ticket_asked=?2 WHERE id=?1", params![k.id, v.now])?;
        let what = base::json!({"what": k.what(v), "place": k.place, "severity": k.severity, "began": k.began});
        db::event(v.db, v.now, "incident.ticket", &k.key(), &what)?;
        log(v, &k, "incident.ticket", "")?;
    }
    back(&k)
}

fn note(v: &Visit) -> Result<Done> {
    let k = wanted(v)?;
    let text = words(v, "text", true)?;
    write(v, &k, "note", text, "incident.note")?;
    into_ticket(v, &k, "incident.note", text)?;
    back(&k)
}

fn level(v: &Visit) -> Result<Done> {
    let k = wanted(v)?;
    still_open(&k)?;
    let (to, why) = (severity(v)?, words(v, "why", true)?);
    if to != k.severity {
        v.db.execute("UPDATE incidents_case SET severity=?2,low=?4,level_by=?3 WHERE id=?1", params![k.id, stored(to).0, v.who.name, stored(to).1])?;
        write(v, &k, "level", &format!("{} → {}. {why}", level_name(v, k.severity), level_name(v, to)), "incident.level")?;
    }
    back(&k)
}

fn open(v: &Visit) -> Result<Done> {
    let (title, name) = (v.sent.get("title"), v.sent.get("device"));
    if title.is_empty() || title.chars().count() > 200 {
        return Err(refuse("Hãy ghi chuyện gì xảy ra, tối đa 200 ký tự.", "Say what happened, in at most 200 characters."));
    }
    let device = if name.is_empty() {
        None
    } else {
        let mut all = v.db.prepare("SELECT id,zone,name FROM base_asset WHERE removed IS NULL")?;
        let all = all.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let found = all.into_iter().find(|(_, _, n)| fold(n) == fold(name)).map(|(id, zone, _)| (id, zone));
        Some(found.ok_or_else(|| refuse(format!("Không có thiết bị tên {name}."), format!("There is no device called {name}.")))?)
    };
    let mut place = v.sent.get("place").chars().take(120).collect::<String>();
    if let (true, Some((_, zone))) = (place.is_empty(), device) {
        place = v.db.query_row("SELECT z.name||', '||s.name FROM base_zone z JOIN base_site s ON s.id=z.site WHERE z.id=?1", [zone], |r| r.get(0))?;
    }
    let began = v.now - v.number("ago")?.clamp(0, 7 * 1440) * base::MINUTE;
    v.db.execute(
        "INSERT INTO incidents_case(place,title,severity,began,opened_by,low) VALUES(?1,?2,?3,?4,?5,?6)",
        params![place, title, stored(severity(v)?).0, began, v.who.name, stored(severity(v)?).1],
    )?;
    let id = v.db.last_insert_rowid();
    if let Some((asset, _)) = device {
        v.db.execute("INSERT INTO incidents_device VALUES(?1,?2)", [id, asset])?;
    }
    db::audit(v.db, v.now, &v.who.name, "incident.open", &format!("incident:{id}"), title)?;
    Ok(Done::Go(format!("/incidents/case/{id}")))
}

fn close(v: &Visit) -> Result<Done> {
    let k = wanted(v)?;
    still_open(&k)?;
    if k.reference.is_some() {
        return Err(refuse(
            "Thiết bị vẫn chưa phản hồi. Sự cố tự kết thúc khi thiết bị phản hồi lại.",
            "The devices still do not answer. The incident ends by itself when they do.",
        ));
    }
    v.db.execute(
        "UPDATE incidents_case SET ended=MAX(began,?2),ended_by=?3,solution=?4 WHERE id=?1",
        params![k.id, v.now, v.who.name, words(v, "solution", true)?],
    )?;
    log(v, &k, "incident.close", "")?;
    into_ticket(v, &k, "incident.resolve", v.sent.get("solution"))?;
    back(&k)
}

fn solution(v: &Visit) -> Result<Done> {
    let k = wanted(v)?;
    v.db.execute("UPDATE incidents_case SET solution=?2 WHERE id=?1", params![k.id, words(v, "solution", true)?])?;
    log(v, &k, "incident.solution", "")?;
    into_ticket(v, &k, "incident.resolve", v.sent.get("solution"))?;
    back(&k)
}

// ---- shares of other pages

fn todo(v: &Visit) -> Result<Vec<Todo>> {
    Ok(load(v, "ended IS NULL", [])?
        .into_iter()
        .map(|k| {
            let (code, since) = (k.code(), moment(v, k.began));
            Todo {
                mark: k.mark(v),
                what: k.what(v),
                sub: say!(v, "Sự cố {code} từ {since}", "Incident {code} since {since}"),
                link: k.link(),
                due: Some(k.due),
                due_text: due_text(v, &k),
                who: if k.taken.is_none() { say!(v, "Chưa có người nhận", "Not taken yet") } else { k.who().into() },
            }
        })
        .collect())
}

fn figures(v: &Visit) -> Result<Vec<Figure>> {
    let all = load(v, "(ended IS NULL OR began>=?1)", [v.now - 30 * DAY])?;
    let open = all.iter().filter(|k| k.ended.is_none()).count();
    let ended: Vec<_> = all.iter().filter(|k| k.ended.is_some()).collect();
    let mut out = vec![Figure {
        value: open.to_string(),
        name: say!(v, "sự cố đang mở", "open incidents"),
        sub: say!(v, "xem danh sách", "see the list"),
        link: Some("/incidents/list?state=open".into()),
    }];
    if !ended.is_empty() {
        let (n, good) = (ended.len(), ended.iter().filter(|k| !k.late(v.now)).count());
        out.push(Figure {
            value: format!("{good}/{n}"),
            name: say!(v, "sự cố xử lý đúng hạn", "incidents over in time"),
            sub: say!(v, "trong 30 ngày", "in 30 days"),
            link: Some("/incidents/list".into()),
        });
    }
    Ok(out)
}

fn about(v: &Visit, device: i64) -> Result<Vec<Line>> {
    let all = load(v, "id IN (SELECT incident FROM incidents_device WHERE asset=?1) ORDER BY began DESC LIMIT 5", [device])?;
    Ok(all
        .into_iter()
        .map(|k| {
            let since = moment(v, k.began);
            Line {
                kind: say!(v, "Sự cố", "Incident"),
                text: k.what(v),
                sub: k.ended.map_or_else(|| say!(v, "từ {since}", "since {since}"), |t| format!("{since} · {}", v.lang.span(t - k.began))),
                link: Some(k.link()),
                mark: k.ended.is_none().then(|| k.mark(v)),
            }
        })
        .collect())
}

fn search(v: &Visit, words: &str) -> Result<Vec<Hit>> {
    Ok(load(v, "began>=?1 ORDER BY began DESC", [v.now - 2 * 366 * 24 * HOUR])?
        .into_iter()
        .filter(|k| found(v, k, words))
        .take(20)
        .map(|k| Hit { kind: say!(v, "Sự cố", "Incident"), text: k.what(v), sub: format!("{} · {}", k.code(), moment(v, k.began)), link: k.link() })
        .collect())
}

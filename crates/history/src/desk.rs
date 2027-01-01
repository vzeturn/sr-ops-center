//! What will run out first, and the graphs of one device.

use crate::{Forecast, Outcome, forecast, forecast::FURTHEST};
use base::{
    DAY, HOUR, Lang, Result,
    desk::{Answer, Look, Mark, Page, Part, View, Visit, button, card, choice, link, link_button, moment, plain, row, table, two},
    html,
    html::Html,
    rusqlite::params,
    say,
    text::{self, csv_line},
    user::Role,
};

pub const DESK: Part = Part {
    group: ("Vận hành", "Operations"),
    views: &[
        View { path: "", menu: Some(("Sắp hết trước", "Runs out next")), need: Role::Reader, build: list },
        View { path: "device", menu: None, need: Role::Reader, build: device },
        View { path: "export", menu: None, need: Role::Reader, build: export },
    ],
    ..Part::EMPTY
};

/// The name of a measure, with the part it is about.
fn what(v: &Visit, measure: &str, part: &str) -> String {
    let name = v.lang.pick(match measure {
        "supply" => ("Mực, vật tư", "Supply"),
        "disk" => ("Ổ đĩa đã dùng", "Disk used"),
        "runtime" => ("Thời gian chạy bằng pin UPS", "UPS minutes on battery"),
        "memory" => ("Bộ nhớ đã dùng", "Memory used"),
        "cpu" => ("CPU", "CPU"),
        "clients" => ("Máy đang kết nối", "Clients"),
        "battery" => ("Mức sạc pin UPS", "UPS battery charge"),
        "ups_load" => ("Tải của UPS", "Load of the UPS"),
        "speed" => ("Tốc độ cổng", "Port speed"),
        "ping" => ("Thời gian trả lời", "Answer time"),
        "loss" => ("Mất gói", "Loss"),
        _ => ("Số đo", "Reading"),
    });
    if part.is_empty() { name.to_string() } else { format!("{name}: {part}") }
}

fn number(lang: Lang, n: f64) -> String {
    let text = format!("{n:.1}");
    let text = text.strip_suffix(".0").unwrap_or(&text);
    let text = if text == "-0" { "0" } else { text };
    if lang == Lang::Vi { text.replace('.', ",") } else { text.to_string() }
}

fn with_unit(v: &Visit, n: f64, unit: &str) -> String {
    let n = number(v.lang, n);
    match unit {
        "" => n,
        "%" => format!("{n} %"),
        "min" => say!(v, "{n} phút", "{n} min"),
        unit => format!("{n} {unit}"),
    }
}

/// What can run out: which value of a day counts, whether it fills up, and where it is at its end.
fn ends(measure: &str) -> Option<(&'static str, bool, f64)> {
    match measure {
        "supply" => Some(("last", false, 0.0)),
        "disk" => Some(("last", true, 90.0)),
        "memory" => Some(("mean", true, 90.0)),
        // The greatest of a day: a power cut does not count as ageing.
        "runtime" => Some(("most", false, 5.0)),
        _ => None,
    }
}

struct Next {
    thing: i64,
    device: String,
    what: String,
    now: f64,
    unit: String,
    told: Forecast,
}

/// Everything that can run out and was read in the last day, the soonest first.
fn coming(v: &Visit) -> Result<Vec<Next>> {
    let today = v.now.div_euclid(DAY);
    let mut parts = v.db.prepare(
        "SELECT id,link,key,measure,part,thing,device,unit,value FROM history_part WHERE at>=?1 AND measure IN ('supply','disk','memory','runtime')",
    )?;
    let mut rows = parts.query([v.now - DAY])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let (id, link, key, measure): (i64, i64, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
        let thing: i64 = r.get(5)?;
        // A device that was removed since has nothing coming.
        if !connect::thing(v.db, thing)?.is_some_and(|t| (t.0, t.1.as_str()) == (link, key.as_str())) {
            continue;
        }
        let Some((column, rising, limit)) = ends(&measure) else { continue };
        let points = v
            .db
            .prepare_cached(&format!("SELECT at/?3,{column} FROM history_day WHERE part=?1 AND at>=?2 ORDER BY at"))?
            .query_map(params![id, (today - crate::forecast::DAYS) * DAY, DAY], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<base::rusqlite::Result<Vec<(i64, f64)>>>()?;
        out.push(Next {
            thing,
            device: r.get(6)?,
            what: what(v, &measure, &r.get::<_, String>(4)?),
            now: r.get(8)?,
            unit: r.get(7)?,
            told: forecast(&points, rising, limit, today),
        });
    }
    let when = |n: &Next| match n.told.outcome {
        Outcome::On { day, .. } => day,
        _ => i64::MAX,
    };
    out.sort_by(|a, b| (when(a), &a.device, &a.what).cmp(&(when(b), &b.device, &b.what)));
    Ok(out)
}

/// The day and how sure it is, or why there is none.
fn told(v: &Visit, o: &Outcome) -> (String, String) {
    match *o {
        Outcome::On { day, sure } => {
            let sure = if sure { say!(v, "chắc", "sure") } else { say!(v, "khoảng", "about") };
            (text::day(day * DAY + DAY / 2), sure)
        }
        Outcome::TooFew => (String::new(), say!(v, "chưa đủ 5 ngày số liệu", "fewer than 5 days of data")),
        Outcome::NoDirection => (String::new(), say!(v, "không có chiều hướng rõ", "no clear direction")),
        Outcome::TooFar => (String::new(), say!(v, "còn hơn {FURTHEST} ngày", "more than {FURTHEST} days away")),
    }
}

fn per_day(v: &Visit, n: &Next) -> String {
    let Some(step) = n.told.per_day else { return String::new() };
    // No "+" and a true minus sign: a spreadsheet would take both signs for the start of a formula.
    let sign = if step <= -0.05 { "−" } else { "" };
    format!("{sign}{}", with_unit(v, step.abs(), &n.unit))
}

fn heads(v: &Visit) -> [String; 5] {
    [say!(v, "Thiết bị", "Device"), say!(v, "Mục", "What"), say!(v, "Hiện tại", "Now"), say!(v, "Mỗi ngày", "Per day"), say!(v, "Ngày hết", "Runs out")]
}

fn list(v: &Visit) -> Result<Answer> {
    let rows = coming(v)?
        .iter()
        .map(|n| {
            let (day, why) = told(v, &n.told.outcome);
            let mark = match n.told.outcome {
                Outcome::On { day: at, .. } if at - v.now.div_euclid(DAY) <= 14 => Mark(Look::Warn, day).html(),
                Outcome::On { .. } => plain(&day),
                _ => plain("–"),
            };
            row(&[
                link(&format!("/history/device/{}", n.thing), &n.device),
                plain(&n.what),
                plain(&with_unit(v, n.now, &n.unit)),
                plain(&per_day(v, n)),
                two(mark, &why),
            ])
        })
        .collect();
    let nothing = say!(
        v,
        "Chưa có số liệu. Số đo từ các thiết bị đã kết nối được ghi lại năm phút một lần.",
        "No readings yet. What connected devices say is written down every five minutes."
    );
    let hint = say!(
        v,
        "Ổ đĩa và bộ nhớ tính là hết ở 90 %, mực ở 0 %, pin UPS ở 5 phút. Dự báo theo đường thẳng của 30 ngày gần nhất.",
        "Disks and memory count as full at 90 %, supplies as used up at 0 %, a UPS at 5 minutes. The forecast is a straight line over the last 30 days."
    );
    Ok(Answer::Page(Page {
        title: say!(v, "Sắp hết trước", "Runs out next"),
        right: link_button("/history/export", &say!(v, "Xuất CSV", "Export CSV")),
        body: html!("<section class=\"card\">{}<p class=\"hint\">{}</p></section>", table(&heads(v).each_ref().map(String::as_str), rows, &nothing), hint),
        ..Page::default()
    }))
}

fn export(v: &Visit) -> Result<Answer> {
    let mut heads = heads(v).to_vec();
    heads.push(say!(v, "Ghi chú", "Note"));
    let mut out = String::from("\u{feff}") + &csv_line(&heads.iter().map(String::as_str).collect::<Vec<_>>());
    for n in coming(v)? {
        let (day, why) = told(v, &n.told.outcome);
        out += &csv_line(&[&n.device, &n.what, &with_unit(v, n.now, &n.unit), &per_day(v, &n), &day, &why]);
    }
    let name = format!("{}-{}.csv", say!(v, "sap-het", "runs-out"), text::day(v.now));
    Ok(Answer::File { name, kind: "text/csv; charset=utf-8", bytes: out.into_bytes() })
}

/// A length of time to look back: its key, name, length, table and the time of one row there.
struct Span {
    key: &'static str,
    name: (&'static str, &'static str),
    long: i64,
    table: &'static str,
    step: i64,
}

const SPANS: [Span; 4] = [
    Span { key: "day", name: ("24 giờ", "Day"), long: DAY, table: "history_hour", step: HOUR },
    Span { key: "week", name: ("7 ngày", "Week"), long: 7 * DAY, table: "history_hour", step: HOUR },
    Span { key: "month", name: ("30 ngày", "Month"), long: 30 * DAY, table: "history_day", step: DAY },
    Span { key: "year", name: ("1 năm", "Year"), long: 365 * DAY, table: "history_day", step: DAY },
];

/// The row of one hour or day: its beginning, least, mean and greatest.
type Point = (i64, f64, f64, f64);

/// The top of the axis: a round number that is not below `most`.
fn top(most: f64, unit: &str) -> f64 {
    if unit == "%" {
        return 100.0;
    }
    let size = 10_f64.powf(most.max(1.0).log10().floor());
    [1.0, 2.0, 5.0, 10.0].iter().map(|n| n * size).find(|n| *n >= most).unwrap_or(10.0 * size)
}

/// The line of the means and the area between least and greatest; a gap in the readings is a gap in both.
fn paths(all: &[Point], from: i64, long: i64, step: i64, high: f64) -> (String, String) {
    let x = |at: i64| (at + step / 2 - from) as f64 / long as f64 * 1000.0;
    let y = |n: f64| 199.0 - (n / high).clamp(0.0, 1.0) * 198.0;
    let (mut mean, mut band) = (String::new(), String::new());
    for run in all.chunk_by(|a, b| b.0 - a.0 <= step) {
        for (i, p) in run.iter().enumerate() {
            mean += &format!("{}{:.1} {:.1}", if i == 0 { "M" } else { "L" }, x(p.0), y(p.2));
            band += &format!("{}{:.1} {:.1}", if i == 0 { "M" } else { "L" }, x(p.0), y(p.3));
        }
        // One value alone would not be seen.
        if run.len() == 1 {
            mean += "h2";
        }
        for p in run.iter().rev() {
            band += &format!("L{:.1} {:.1}", x(p.0), y(p.1));
        }
        band += "Z";
    }
    (mean, band)
}

fn chart(v: &Visit, span: &Span, all: &[Point], unit: &str) -> Html {
    let from = v.now - span.long;
    let (Some(least), Some(most)) = (all.iter().map(|p| p.1).min_by(f64::total_cmp), all.iter().map(|p| p.3).max_by(f64::total_cmp)) else {
        return html!("<p class=\"sub\">{}</p>", say!(v, "Chưa có số liệu trong khoảng này.", "No data in this time."));
    };
    let high = top(most, unit);
    let (mean, band) = paths(all, from, span.long, span.step, high);
    let (least, most) = (with_unit(v, least, unit), with_unit(v, most, unit));
    let told = say!(v, "Thấp nhất {least}, cao nhất {most}.", "Least {least}, greatest {most}.");
    html!(
        "<p class=\"sub\">{}</p><div class=\"plot\"><span>{}</span><svg viewBox=\"0 0 1000 200\" preserveAspectRatio=\"none\" role=\"img\" aria-label=\"{}\"><path class=\"base\" d=\"M0 1H1000M0 100H1000M0 199H1000\"/><path class=\"band\" d=\"{}\"/><path class=\"mid\" d=\"{}\"/></svg><span>0</span><p class=\"ends\"><span>{}</span><span>{}</span></p></div>",
        told,
        with_unit(v, high, unit),
        told,
        band,
        mean,
        moment(v, from),
        moment(v, v.now)
    )
}

fn device(v: &Visit) -> Result<Answer> {
    let Some(id) = v.id else { return Ok(Answer::Missing) };
    let Some((link_id, key, name)) = connect::thing(v.db, id)? else { return Ok(Answer::Missing) };
    let asked = v.sent.get("span");
    let span = SPANS.iter().find(|s| s.key == asked).unwrap_or(&SPANS[1]);
    let spans = SPANS.iter().map(|s| (s.key.to_string(), v.lang.pick(s.name)));
    let mut body = html!(
        "<section class=\"card\"><form method=\"get\" class=\"inline\"><div>{}</div>{}</form><p class=\"hint\">{}</p></section>",
        choice("span", &say!(v, "Khoảng thời gian", "Time"), span.key, spans),
        button(&say!(v, "Xem", "Show"), false),
        say!(v, "Đường là trung bình, vùng mờ là từ thấp nhất đến cao nhất.", "The line is the mean, the shaded area goes from least to greatest.")
    );
    let parts = v
        .db
        .prepare(
            "SELECT id,measure,part,unit FROM history_part WHERE link=?1 AND key=?2
             ORDER BY INSTR('supply disk runtime battery ups_load memory cpu clients ping loss speed',measure),part",
        )?
        .query_map(params![link_id, key], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<base::rusqlite::Result<Vec<(i64, String, String, String)>>>()?;
    let mut ports = Html::new();
    for (part, measure, about, unit) in &parts {
        let all = v
            .db
            .prepare_cached(&format!("SELECT at,least,mean,most FROM {} WHERE part=?1 AND at>=?2 AND at<=?3 ORDER BY at", span.table))?
            .query_map([*part, v.now - span.long - span.step / 2, v.now], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<base::rusqlite::Result<Vec<Point>>>()?;
        let one = card(&what(v, measure, about), chart(v, span, &all, unit));
        if measure == "speed" {
            ports.push(one);
        } else {
            body.push(one);
        }
    }
    if !ports.is_empty() {
        body.push(html!("<details><summary>{}</summary>{}</details>", say!(v, "Tốc độ các cổng", "Speed of the ports"), ports));
    }
    if parts.is_empty() {
        let none = say!(v, "Chưa ghi được số đo nào của thiết bị này.", "No reading of this device was written down yet.");
        body.push(html!("<section class=\"card\"><p class=\"sub\">{}</p></section>", none));
    }
    Ok(Answer::Page(Page {
        title: name,
        sub: plain(&say!(v, "Lịch sử số đo", "History of the readings")),
        right: html!(
            "{}{}",
            link_button(&format!("/connect/thing/{id}"), &say!(v, "Thiết bị", "Device")),
            link_button("/history", &say!(v, "Sắp hết trước", "Runs out next"))
        ),
        body,
        ..Page::default()
    }))
}

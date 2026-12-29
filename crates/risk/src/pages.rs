//! The wall pages of the risk register: counts and levels, never the title of a risk or the name of a person.

use crate::register::{Due, Item, Level, Register};
use base::{
    Ctx, Lang, Result, Value, json, say,
    text::month_end,
    wall::{Fig, Scene, Today, Tone},
};

pub const RISK: (&str, &str) = ("Rủi ro và bảo mật", "Risk and security");
pub const NIST: (&str, &str) = ("Rủi ro theo khung NIST", "Risks by NIST function");
pub const BEFORE: (&str, &str) = ("Rủi ro trước khi có biện pháp", "Risks before controls");

const CSF: [(&str, &str); 6] =
    [("Quản trị", "Govern"), ("Nhận diện", "Identify"), ("Bảo vệ", "Protect"), ("Phát hiện", "Detect"), ("Ứng phó", "Respond"), ("Phục hồi", "Recover")];

fn level_name(lang: Lang, level: Level) -> &'static str {
    lang.pick([("thấp", "low"), ("trung bình", "medium"), ("cao", "high"), ("rất cao", "critical")][level as usize])
}

fn after(i: &Item) -> (i64, i64) {
    i.after
}
fn before_controls(i: &Item) -> (i64, i64) {
    i.before
}

fn empty(c: &Ctx, name: (&str, &str)) -> Vec<Scene> {
    let place = c.lang.pick(name);
    vec![match c.lang {
        Lang::Vi => {
            Scene::empty(place, "Chưa có rủi ro nào", "Sổ rủi ro đang trống.", "Ghi rủi ro đầu tiên trên máy tính, ở mục Rủi ro. Màn hình này tự cập nhật.")
        }
        Lang::En => Scene::empty(place, "No risk yet", "The register is empty.", "Enter the first risk on a PC, under Risks. This screen updates by itself."),
    }]
}

/// Everything that makes the page yellow, the most pressing first. Each is a fact that can be counted, never an opinion.
fn open_points(c: &Ctx, r: &Register) -> Vec<String> {
    let s = |n: usize| if n == 1 { "" } else { "s" };
    let mut all = Vec::new();
    let n = r.overdue(Due::Action);
    if n > 0 {
        let s = s(n);
        all.push(say!(c, "{n} việc quá hạn", "{n} overdue action{s}"));
    }
    let n = r.overdue(Due::Review);
    if n > 0 {
        let s = s(n);
        all.push(say!(c, "{n} đánh giá rủi ro trễ hạn", "{n} overdue review{s}"));
    }
    let n = r.count(Level::Critical, after);
    if n > 0 {
        let s = s(n);
        all.push(say!(c, "{n} rủi ro mức rất cao", "{n} critical risk{s}"));
    }
    let n = r.proposals;
    if n > 0 {
        let s = s(n);
        all.push(say!(c, "{n} đề nghị đổi mức chờ quyết định", "{n} proposed change{s} to decide"));
    }
    all
}

/// The state on the left, the same on the three pages.
fn verdict(c: &Ctx, r: &Register) -> (Tone, String, Vec<String>) {
    let mut points = open_points(c, r);
    if points.is_empty() {
        let next = r.due.iter().find(|d| d.1 == Due::Review && d.0 >= 0).map(|d| match d.0 {
            0 => say!(c, "Đánh giá tiếp theo: hôm nay.", "Next review: today."),
            n => {
                let days = c.lang.count(n, ("ngày", "day"));
                say!(c, "Đánh giá tiếp theo sau {days}.", "Next review in {days}.")
            }
        });
        return (Tone::Ok, say!(c, "Không có việc quá hạn", "Nothing is overdue"), next.into_iter().collect());
    }
    let first = points.remove(0);
    (Tone::Warn, first, points.into_iter().map(|p| format!("{p}.")).collect())
}

fn cells(r: &Register, of: fn(&Item) -> (i64, i64)) -> Vec<Value> {
    let map = r.map(of);
    (1..=5).rev().flat_map(|l| (1..=5).map(move |i| (l, i))).map(|at| json!([r.level(at).class(), map.get(&at).copied().unwrap_or(0)])).collect()
}

fn axes(c: &Ctx) -> Value {
    json!({"up": [say!(c, "Khó xảy ra", "Unlikely"), say!(c, "Dễ xảy ra", "Likely")], "right": [say!(c, "Tác động nhỏ", "Small impact"), say!(c, "Tác động lớn", "Large impact")]})
}

/// Open risks at the end of the last twelve months, as far back as the register goes.
fn months(c: &Ctx, r: &Register) -> Vec<usize> {
    let first = r.items.iter().map(|i| i.identified.as_str()).min().unwrap_or("9");
    (0..12).rev().map(|back| month_end(c.now, back)).filter(|day| first <= day.as_str()).map(|day| r.open_on(&day)).collect()
}

fn year_ago(c: &Ctx, r: &Register) -> Option<usize> {
    let day = month_end(c.now, 12);
    r.items.iter().any(|i| i.identified <= day).then(|| r.open_on(&day))
}

pub fn risk(c: &Ctx) -> Result<Vec<Scene>> {
    let r = Register::load(c)?;
    if r.items.is_empty() {
        return Ok(empty(c, RISK));
    }
    let (tone, say, more) = verdict(c, &r);
    let (open, high) = (r.open().count(), r.high(after));
    let trend = months(c, &r);
    let most = trend.iter().copied().max().unwrap_or(0).max(1);
    let bars: Vec<_> = if trend.len() > 1 { trend.iter().map(|n| n * 100 / most).collect() } else { vec![] };
    let facts = json!([
        [{"n": open.to_string(), "bars": bars, "text": match year_ago(c, &r) { Some(old) => say!(c, "rủi ro đang mở, năm trước {old}", "open risks, a year ago {old}"), None => say!(c, "rủi ro đang mở", "open risks") }}],
        [{"n": r.proven.to_string(), "of": r.controls.to_string(), "text": say!(c, "biện pháp có bằng chứng", "controls with evidence")}],
        [{"n": r.overdue(Due::Action).to_string(), "text": say!(c, "việc quá hạn", "actions overdue")}, {"n": r.overdue(Due::Review).to_string(), "text": say!(c, "đánh giá trễ hạn", "reviews overdue")}],
    ]);
    Ok(vec![Scene {
        kind: "risk",
        place: c.lang.pick(RISK).into(),
        tone,
        say,
        more,
        fig: Some(Fig { n: high.to_string(), of: String::new(), text: vec![say!(c, "rủi ro mức cao trở lên", "risks high or above")] }),
        d: json!({"cells": cells(&r, after), "axes": axes(c), "facts": facts}),
        ..Scene::default()
    }])
}

pub fn nist(c: &Ctx) -> Result<Vec<Scene>> {
    let r = Register::load(c)?;
    if r.items.is_empty() {
        return Ok(empty(c, NIST));
    }
    let count = |f: Option<usize>| r.open().filter(|i| i.csf == f).count();
    let mut rows: Vec<(String, usize)> = CSF.iter().enumerate().map(|(i, name)| (c.lang.pick(*name).to_string(), count(Some(i)))).collect();
    let most = rows.iter().max_by_key(|x| x.1).filter(|x| x.1 > 0).cloned();
    if count(None) > 0 {
        rows.push((say!(c, "Chưa phân nhóm", "Not assigned"), count(None)));
    }
    let top = rows.iter().map(|x| x.1).max().unwrap_or(0).max(1);
    let (tone, say, mut more) = verdict(c, &r);
    if tone == Tone::Ok
        && let Some((name, n)) = &most
        && rows.iter().filter(|x| x.1 == *n).count() == 1
    {
        more = vec![say!(c, "Nhiều nhất ở nhóm {name}.", "Most of them under {name}.")];
    }
    Ok(vec![Scene {
        kind: "nist",
        place: c.lang.pick(NIST).into(),
        tone,
        say,
        more,
        fig: Some(Fig { n: r.open().count().to_string(), of: String::new(), text: vec![say!(c, "rủi ro đang mở", "open risks")] }),
        d: json!({"rows": rows.iter().map(|(name, n)| json!([name, n, n * 100 / top])).collect::<Vec<_>>()}),
        ..Scene::default()
    }])
}

/// The map as it would be without controls, with today's counts beside it.
pub fn before(c: &Ctx) -> Result<Vec<Scene>> {
    let r = Register::load(c)?;
    if r.items.is_empty() {
        return Ok(empty(c, BEFORE));
    }
    let (tone, say, mut more) = verdict(c, &r);
    let (was, is) = (r.high(before_controls), r.high(after));
    let change = say!(c, "Từ {was} còn {is} rủi ro cao", "High risks went from {was} to {is}");
    let less = tone == Tone::Ok && is < was;
    let say = if less { change.clone() } else { say };
    if tone == Tone::Ok {
        more.clear();
    }
    if !less && is < was {
        more.push(format!("{change}."));
    }
    more.truncate(3);
    more.insert(0, say!(c, "Hình bên là mức rủi ro khi chưa có biện pháp kiểm soát.", "The picture shows the risks without any controls."));
    let fact = |levels: &[Level], text: String| {
        let sum = |of| levels.iter().map(|l| r.count(*l, of)).sum::<usize>();
        json!([{"n": format!("{} → {}", sum(before_controls), sum(after)), "text": text}])
    };
    let facts = json!([
        fact(&[Level::High, Level::Critical], say!(c, "cao trở lên", "high or above")),
        fact(&[Level::Medium], say!(c, "trung bình", "medium")),
        fact(&[Level::Low], say!(c, "thấp", "low"))
    ]);
    Ok(vec![Scene {
        kind: "risk",
        place: c.lang.pick(BEFORE).into(),
        tone,
        say,
        more,
        fig: (r.controls > 0).then(|| Fig {
            n: r.proven.to_string(),
            of: r.controls.to_string(),
            text: vec![say!(c, "biện pháp có bằng chứng", "controls with evidence")],
        }),
        d: json!({"cells": cells(&r, before_controls), "axes": axes(c), "facts": facts}),
        ..Scene::default()
    }])
}

pub fn today(c: &Ctx) -> Result<Today> {
    let r = Register::load(c)?;
    if r.items.is_empty() {
        return Ok(Today { tone: Tone::None, ..Today::default() });
    }
    let open = r.open().count();
    let s = if open == 1 { "" } else { "s" };
    let parts: Vec<Value> = Level::ALL
        .iter()
        .map(|l| (*l, r.count(*l, after)))
        .filter(|x| x.1 > 0)
        .map(|(l, n)| json!({"level": l.class(), "n": n, "text": format!("{n}\u{a0}{}", level_name(c.lang, l))}))
        .collect();
    let mut bands = vec![
        json!({"kind": "mix", "title": say!(c, "{open} rủi ro đang mở", "{open} open risk{s}"), "note": year_ago(c, &r).map(|old| say!(c, "một năm trước là {old}", "a year ago {old}")), "parts": parts, "least": (open as f64 * 0.24).ceil()}),
    ];
    // The next three days on which something is due; what falls on one day is counted together.
    let mut next: Vec<(i64, Due, usize)> = Vec::new();
    for &(days, kind) in r.due.iter().filter(|d| d.0 >= 0) {
        match next.last_mut() {
            Some(last) if (last.0, last.1) == (days, kind) => last.2 += 1,
            _ => next.push((days, kind, 1)),
        }
    }
    if !next.is_empty() {
        let items: Vec<Value> = next
            .iter()
            .take(3)
            .map(|&(days, kind, n)| {
                let when = if days == 0 { say!(c, "hôm nay", "today") } else { c.lang.count(days, ("ngày", "day")) };
                let s = if n == 1 { "" } else { "s" };
                json!([
                    when,
                    match kind {
                        Due::Action => say!(c, "{n} việc giảm rủi ro", "{n} action{s}"),
                        Due::Review => say!(c, "{n} rủi ro cần đánh giá", "{n} risk{s} to review"),
                    }
                ])
            })
            .collect();
        bands.push(json!({"kind": "next", "title": say!(c, "Sắp đến hạn", "Due next"), "items": items}));
    }
    let points = open_points(c, &r);
    Ok(Today { tone: if points.is_empty() { Tone::Ok } else { Tone::Warn }, notes: points.into_iter().map(|p| format!("{p}.")).collect(), fig: None, bands })
}

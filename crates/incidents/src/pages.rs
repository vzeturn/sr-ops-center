//! The wall page of incidents: counts, times and limits, never a device or a person.

use crate::{Case, HIGH, NORMAL, cases, of_reference};
use base::{
    Ctx, DAY, HOUR, Result, json, say,
    wall::{Fig, Scene, Step, Today, Tone},
};

pub const NAME: (&str, &str) = ("Xử lý sự cố, 24 giờ", "Incident response, 24 hours");
const SEVERITY: [(&str, &str); 4] = [("khẩn", "urgent"), ("cao", "high"), ("thường", "normal"), ("thấp", "low")];

fn average(all: impl Iterator<Item = i64>) -> Option<i64> {
    let (sum, n) = all.fold((0, 0), |(s, n), v| (s + v, n + 1));
    (n > 0).then(|| sum / n)
}

pub fn response(c: &Ctx) -> Result<Vec<Scene>> {
    let name = c.lang.pick(NAME);
    let first: Option<i64> = c.db.query_row("SELECT MIN(began) FROM incidents_case", [], |r| r.get(0))?;
    let Some(first) = first else {
        return Ok(vec![match c.lang {
            base::Lang::Vi => Scene::empty(name, "Chưa có sự cố nào", "Phần mềm chưa ghi sự cố nào.", "Khi một thiết bị mất kết nối, sự cố tự hiện ở đây."),
            base::Lang::En => Scene::empty(
                name,
                "No incident so far",
                "The software has not recorded one yet.",
                "When a device loses its connection, the incident shows here by itself.",
            ),
        }]);
    };
    let from = c.now - DAY;
    let day = cases(c, "joined IS NULL AND began>?1 AND began<=?2", [from, c.now])?;
    let open = cases(c, "joined IS NULL AND ended IS NULL", [])?;
    let mut late: Vec<&Case> = open.iter().filter(|k| k.late(c.now)).collect();
    late.sort_by_key(|k| (k.severity, k.due));

    let mut hours = [0usize; 24];
    for k in &day {
        hours[((k.began - from - 1) / HOUR).clamp(0, 23) as usize] += 1;
    }
    let step = 88.0 / hours.iter().copied().max().unwrap_or(1).max(3) as f64;
    let bars: Vec<_> = hours.iter().map(|n| json!([n, (*n as f64 * step).round()])).collect();

    let count = day.len();
    let s = if count == 1 { "" } else { "s" };
    let before: i64 =
        c.db.query_row("SELECT COUNT(*) FROM incidents_case WHERE joined IS NULL AND began>?1 AND began<=?2", [from - DAY, from], |r| r.get(0))?;
    let older = late.iter().filter(|k| k.began <= from).count();
    // An open incident counts once it is past its limit; until then nobody knows. One that is open and late counts however old it is.
    let known: Vec<&Case> = day.iter().filter(|k| k.ended.is_some() || k.late(c.now)).chain(late.iter().copied().filter(|k| k.began <= from)).collect();
    let good = known.iter().filter(|k| !k.late(c.now)).count();
    let dash = || "–".to_string();
    let parts: Vec<_> =
        (1..=3).map(|s| json!([day.iter().filter(|k| k.severity.min(NORMAL) == s).count().to_string(), c.lang.pick(SEVERITY[s as usize - 1])])).collect();
    let figs = json!([
        {"n": count.to_string(), "text": if first <= from { say!(c, "sự cố, hôm\u{a0}trước\u{a0}{before}", "incident{s}, the day before {before}") } else { say!(c, "sự cố", "incident{s}") }},
        {"parts": parts},
        {"n": average(day.iter().filter_map(|k| k.ended.map(|e| e - k.began))).map_or_else(dash, |t| c.lang.span(t)), "text": say!(c, "để khắc phục, trung bình", "to resolve, on average")},
        {"n": if known.is_empty() { dash() } else { good.to_string() }, "of": if known.is_empty() { String::new() } else { known.len().to_string() }, "text": if older > 0 { say!(c, "đúng thời hạn, {older}\u{a0}từ\u{a0}hôm\u{a0}trước", "within the limit, {older}\u{a0}older") } else { say!(c, "đúng thời hạn", "within the limit") }},
    ]);
    let (n, overdue) = (open.len(), late.len());
    let say = match (overdue, n) {
        (0, 0) => say!(c, "Không còn sự cố nào mở", "No open incident"),
        (0, _) => {
            let k = c.lang.count(n as i64, ("sự cố đang mở", "open incident"));
            say!(c, "{k}", "{k}")
        }
        _ => past(c, overdue),
    };
    let more = match late.first() {
        Some(k) => {
            let (level, time) = (c.lang.pick(SEVERITY[k.severity as usize - 1]), c.lang.span(c.now - k.due));
            vec![say!(c, "Mức {level}, quá hạn {time}.", "Severity {level}, {time} late.")]
        }
        None if n > 0 => vec![say!(c, "Vẫn trong thời hạn.", "Still within the limit.")],
        None => vec![],
    };
    let fig = match average(day.iter().filter_map(|k| k.taken.map(|t| t - k.began))) {
        Some(t) => {
            Fig { n: c.lang.span(t), of: String::new(), text: vec![say!(c, "để có người nhận, trung bình", "until somebody took it, on average")] }
        }
        None => Fig { n: count.to_string(), of: String::new(), text: vec![say!(c, "sự cố trong 24 giờ", "incident{s} in 24 hours")] },
    };
    Ok(vec![Scene {
        kind: "response",
        place: name.into(),
        tone: if overdue > 0 { Tone::Warn } else { Tone::Ok },
        say,
        more,
        fig: Some(fig),
        d: json!({"title": say!(c, "Số sự cố mới mỗi giờ", "New incidents an hour"), "bars": bars, "figs": figs,
            "axis": [say!(c, "24 giờ trước", "24 hours ago"), say!(c, "12 giờ trước", "12 hours ago"), say!(c, "bây giờ", "now")]}),
        ..Scene::default()
    }])
}

fn past(c: &Ctx, n: usize) -> String {
    let s = if n == 1 { "" } else { "s" };
    say!(c, "{n} sự cố quá hạn", "{n} incident{s} past the limit")
}

pub fn today(c: &Ctx) -> Result<Today> {
    let late = cases(c, "joined IS NULL AND ended IS NULL", [])?.iter().filter(|k| k.late(c.now)).count();
    Ok(match late {
        0 => Today { tone: Tone::None, ..Today::default() },
        _ => Today { tone: Tone::Warn, notes: vec![format!("{}.", past(c, late))], ..Today::default() },
    })
}

/// What people did about a fault, for the page that takes the whole screen.
pub fn steps(c: &Ctx, reference: &str) -> Result<Vec<Step>> {
    let Some(k) = of_reference(c, reference)? else { return Ok(vec![]) };
    let mut all = vec![match k.taken {
        Some(t) => Step { text: say!(c, "Có người nhận", "Taken"), at: Some(c.lang.clock(t, c.now)), state: "done" },
        None => Step { text: say!(c, "Chưa có người nhận", "Not taken yet"), at: None, state: "now" },
    }];
    if k.severity <= HIGH {
        all.push(match k.told {
            Some(t) => Step { text: say!(c, "Báo tuyến trên", "Escalated"), at: Some(c.lang.clock(t, c.now)), state: "done" },
            None => Step { text: say!(c, "Chưa báo tuyến trên", "Not escalated yet"), at: None, state: "open" },
        });
    }
    Ok(all)
}

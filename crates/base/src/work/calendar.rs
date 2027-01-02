//! What is planned, by week or by month, with the plans that get in each other's way.

use super::*;
use chrono::{Days, Months, NaiveDate};
use std::collections::HashMap;

/// For every device the one it stands behind.
type Behind = HashMap<i64, i64>;

/// The device and all that stand in front of it.
fn chain(mut id: i64, behind: &Behind) -> HashSet<i64> {
    let mut all = HashSet::new();
    while all.insert(id) {
        match behind.get(&id) {
            Some(front) => id = *front,
            None => break,
        }
    }
    all
}

/// The same device, or one behind the other, at the same time.
pub(super) fn clash(a: (i64, i64, &[i64]), b: (i64, i64, &[i64]), behind: &Behind) -> bool {
    a.0 < b.1 && b.0 < a.1 && a.2.iter().any(|&x| b.2.iter().any(|&y| chain(x, behind).contains(&y) || chain(y, behind).contains(&x)))
}

/// Every time of every plan between the two moments, the later times of what repeats included. Refused and called off are left out.
fn times(db: &Connection, start: i64, end: i64) -> Result<Vec<Work>> {
    let mut all = load(db, "w.state<>2 AND w.ok<>2 AND w.until>?1 AND w.began<?2", [start, end])?;
    for w in load(db, "w.state=0 AND w.ok<>2 AND w.every<>'' AND w.began<?1", [end])? {
        let (mut from, mut until) = (w.began, w.until);
        // Some decades of a daily plan: whoever looks further ahead sees no repetition there.
        for _ in 0..20_000 {
            let (Some(a), Some(b)) = (later(from, &w.every), later(until, &w.every)) else { break };
            (from, until) = (a, b);
            if from >= end {
                break;
            }
            if until > start {
                all.push(Work { began: from, until, ..w.clone() });
            }
        }
    }
    all.sort_by_key(|w| (w.began, w.id));
    Ok(all)
}

/// The plans that get in the way of each of `these`.
fn overlaps(db: &Connection, these: &[Work], all: &[Work]) -> Result<Vec<Vec<(i64, String)>>> {
    let behind: Behind = db
        .prepare_cached("SELECT id,behind FROM base_asset WHERE behind IS NOT NULL AND removed IS NULL")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut devices: HashMap<i64, Vec<i64>> = HashMap::new();
    for w in all.iter().chain(these) {
        if let std::collections::hash_map::Entry::Vacant(free) = devices.entry(w.id) {
            free.insert(devices_of(db, w.id)?.into_iter().map(|d| d.0).collect());
        }
    }
    Ok(these
        .iter()
        .map(|a| {
            let mut with: Vec<(i64, String)> = Vec::new();
            for b in all {
                if b.id != a.id && !with.iter().any(|x| x.0 == b.id) && clash((a.began, a.until, &devices[&a.id]), (b.began, b.until, &devices[&b.id]), &behind)
                {
                    with.push((b.id, b.title.clone()));
                }
            }
            with
        })
        .collect())
}

/// The plans that get in the way of this one.
pub(super) fn beside(db: &Connection, w: &Work) -> Result<Vec<(i64, String)>> {
    let all = times(db, w.began, w.until)?;
    Ok(overlaps(db, std::slice::from_ref(w), &all)?.pop().unwrap_or_default())
}

fn midnight(day: NaiveDate) -> i64 {
    // Where the clock jumps over midnight the day begins an hour later.
    ["T00:00", "T01:00"].iter().find_map(|t| text::parse_local(&format!("{day}{t}"))).unwrap_or_default()
}

fn weekday(v: &Visit, day: NaiveDate) -> String {
    const VI: [&str; 7] = ["Thứ hai", "Thứ ba", "Thứ tư", "Thứ năm", "Thứ sáu", "Thứ bảy", "Chủ nhật"];
    const EN: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    let n = day.weekday().num_days_from_monday() as usize;
    let (vi, en, date) = (VI[n], EN[n], day.format("%d/%m"));
    say!(v, "{vi} {date}", "{en} {date}")
}

pub fn calendar(v: &Visit) -> Result<Answer> {
    let today = text::local(v.now).date_naive();
    let at = v.sent.get("at").parse::<NaiveDate>().ok().filter(|d| (2000..2100).contains(&d.year())).unwrap_or(today);
    let month = v.sent.get("view") == "month";
    let (first, end, before) = if month {
        let first = at.with_day(1).unwrap_or(at);
        (first, first + Months::new(1), first - Months::new(1))
    } else {
        let first = at - Days::new(at.weekday().num_days_from_monday().into());
        (first, first + Days::new(7), first - Days::new(7))
    };
    let all = times(v.db, midnight(first), midnight(end))?;
    let with = overlaps(v.db, &all, &all)?;
    let mut rows = Vec::new();
    let mut day = first;
    while day < end {
        let next = day + Days::new(1);
        let (from, until) = (midnight(day), midnight(next));
        for (w, with) in all.iter().zip(&with).filter(|(w, _)| w.began < until && w.until > from) {
            let clock = |t: i64| text::local(t).format("%H:%M").to_string();
            let span = if w.began >= from && w.until <= until {
                format!("{} – {}", clock(w.began), clock(w.until))
            } else {
                format!("{} – {}", moment(v, w.began), moment(v, w.until))
            };
            let n = w.devices;
            let doer = &w.doer;
            let sub = if doer.is_empty() {
                say!(v, "{n} thiết bị", "{n} devices")
            } else {
                say!(v, "{n} thiết bị, {doer} làm", "{n} devices, done by {doer}")
            };
            let marked: Html = with
                .iter()
                .map(|(id, title)| html!("{} {}<br>", Mark(Look::Warn, say!(v, "Trùng với", "Overlaps")).html(), link(&format!("/base/work/{id}"), title)))
                .collect();
            rows.push(row(&[
                plain(&weekday(v, day)),
                plain(&span),
                two(link(&format!("/base/work/{}", w.id), &w.title), &sub),
                state(v, w).html(),
                two(plain(&w.by), &moment(v, w.made)),
                w.answered_by.as_ref().map_or_else(|| plain("—"), |by| two(plain(by), &w.answered_at.map(|t| moment(v, t)).unwrap_or_default())),
                marked,
            ]));
        }
        day = next;
    }
    let heads = [
        say!(v, "Ngày", "Day"),
        say!(v, "Giờ", "Time"),
        say!(v, "Việc", "What"),
        say!(v, "Tình trạng", "State"),
        say!(v, "Người lập", "Planned by"),
        say!(v, "Người duyệt", "Approved by"),
        say!(v, "Trùng nhau", "Overlap"),
    ];
    let view = if month { "month" } else { "week" };
    let to = |view: &str, day: NaiveDate| format!("/base/calendar?view={view}&at={day}");
    let right = html!(
        "{}{}{}{}{}",
        link_button(&to(view, before), &say!(v, "Trước", "Before")),
        link_button(&to(view, today), &say!(v, "Hôm nay", "Today")),
        link_button(&to(view, end), &say!(v, "Sau", "After")),
        link_button(&to(if month { "week" } else { "month" }, at), &if month { say!(v, "Theo tuần", "By week") } else { say!(v, "Theo tháng", "By month") }),
        link_button("/base/work", &say!(v, "Danh sách", "List"))
    );
    let (a, b) = (first.format("%d/%m/%Y"), (end - Days::new(1)).format("%d/%m/%Y"));
    Ok(Answer::Page(Page {
        title: say!(v, "Lịch bảo trì", "Maintenance calendar"),
        sub: plain(&say!(v, "Từ {a} đến {b}", "From {a} to {b}")),
        right,
        body: html!(
            "<section class=\"card\">{}</section>",
            table(&heads.each_ref().map(String::as_str), rows, &say!(v, "Không có việc nào trong thời gian này.", "Nothing is planned in this time."))
        ),
        ..Page::default()
    }))
}

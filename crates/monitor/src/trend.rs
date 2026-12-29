//! Trends: the last day, week or month against the same time before it.

use crate::{
    desk::{device_link, names, percent},
    figures::{self, Fault, Month, month},
};
use base::{DAY, HOUR, Result, asset::Park, desk::*, html, html::Html, rusqlite::Connection, say};
use std::collections::{BTreeMap, HashMap};

/// Days to look back, and hours of one point in the chart.
const SPANS: [(i64, i64); 3] = [(1, 1), (7, 2), (30, 12)];
const WORST: usize = 15;
/// Size of a chart, in units of its own. The page stretches it.
const WIDE: f64 = 1000.0;
const HIGH: f64 = 200.0;

/// Reliability in one length of time.
#[derive(Default)]
struct Sums {
    reach: Month,
    /// The longest time that one device was measured: a young installation has less than the page shows.
    watched: i64,
    faults: usize,
    /// Middle time from the beginning to the end of a fault.
    repair: Option<i64>,
}

fn average(all: impl Iterator<Item = i64>) -> Option<i64> {
    let (sum, n) = all.fold((0, 0), |(s, n), x| (s + x, n + 1));
    (n > 0).then(|| sum / n)
}

fn sums(of: &HashMap<i64, Month>, faults: &[Fault]) -> Sums {
    Sums {
        reach: of.values().fold(Month::default(), |a, m| a.add(*m)),
        watched: of.values().map(|m| m.measured).max().unwrap_or(0),
        faults: faults.len(),
        repair: average(faults.iter().filter_map(|f| f.ended.map(|e| e - f.began))),
    }
}

/// Of the answer times in each step: the middle one, and the one that 95 of 100 stay below.
fn answers(db: &Connection, from: i64, step: i64, points: usize) -> Result<Vec<Option<(f64, f64)>>> {
    let mut by: Vec<Vec<f64>> = vec![Vec::new(); points];
    let mut query = db.prepare_cached(
        "SELECT h.hour,h.avg_ms FROM monitor_hour h JOIN base_asset a ON a.id=h.asset AND a.removed IS NULL WHERE h.hour>=?1 AND h.hour<?2 AND h.avg_ms IS NOT NULL",
    )?;
    for row in query.query_map([from, from + step * points as i64], |r| Ok((r.get(0)?, r.get(1)?)))? {
        let (hour, ms): (i64, f64) = row?;
        by[((hour - from) / step) as usize].push(ms);
    }
    Ok(by
        .into_iter()
        .map(|mut v| {
            v.sort_by(f64::total_cmp);
            let last = v.len().checked_sub(1)?;
            Some((v[last / 2], v[(last as f64 * 0.95).round() as usize]))
        })
        .collect())
}

/// A line that is broken where nothing was measured.
fn line(values: impl Iterator<Item = Option<f64>>, points: usize, top: f64) -> String {
    let (mut out, mut down) = (String::new(), false);
    for (i, v) in values.enumerate() {
        let Some(v) = v else {
            down = false;
            continue;
        };
        let (x, y) = ((i as f64 + 0.5) * WIDE / points as f64, HIGH - v / top * HIGH);
        // The short piece makes a single point visible.
        out += &if down { format!("L{x:.1} {y:.1}") } else { format!("M{x:.1} {y:.1}h1") };
        down = true;
    }
    out
}

/// A round number that is not below the value.
fn round_up(v: f64) -> f64 {
    let unit = 10_f64.powf(v.max(1.0).log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|n| n * unit).find(|n| *n >= v).unwrap_or(v)
}

fn chart(v: &Visit, from: i64, step: i64, points: usize) -> Result<Html> {
    let all = answers(v.db, from, step, points)?;
    let Some(most) = all.iter().flatten().map(|p| p.1).max_by(f64::total_cmp) else {
        return Ok(html!("<p class=\"sub\">{}</p>", say!(v, "Chưa có số liệu.", "No data yet.")));
    };
    let top = round_up(most);
    let ms = |x: f64| format!("{} ms", v.lang.num(x, if x < 10.0 { 1 } else { 0 }));
    let (peak, middle) = (ms(most), figures::median(all.iter().flatten().map(|p| p.0).collect()).map(ms).unwrap_or_default());
    let told = say!(v, "Thường là {middle}; cao nhất {peak}.", "Usually {middle}; at most {peak}.");
    let whole = from + step * points as i64;
    Ok(html!(
        "<p class=\"sub\">{}</p><div class=\"plot\"><span>{}</span><svg viewBox=\"0 0 1000 200\" preserveAspectRatio=\"none\" role=\"img\" aria-label=\"{}\"><path class=\"base\" d=\"M0 1H1000M0 100H1000M0 199H1000\"/><path class=\"most\" d=\"{}\"/><path class=\"mid\" d=\"{}\"/></svg><span>0</span><p class=\"ends\"><span>{}</span><span>{}</span></p></div><p class=\"keys\"><span class=\"mid\">{}</span> <span class=\"most\">{}</span></p>",
        told,
        ms(top),
        told,
        line(all.iter().map(|p| p.map(|p| p.1)), points, top),
        line(all.iter().map(|p| p.map(|p| p.0)), points, top),
        moment(v, from),
        moment(v, whole),
        say!(v, "Một nửa số thiết bị nhanh hơn mức này", "Half of the devices are faster than this"),
        say!(v, "95 trên 100 thiết bị nhanh hơn mức này", "95 of 100 devices are faster than this")
    ))
}

/// Losses of one device, cut to the time that is shown.
fn losses(db: &Connection, from: i64, until: i64) -> Result<HashMap<i64, Vec<(i64, i64)>>> {
    let mut out: HashMap<i64, Vec<(i64, i64)>> = HashMap::new();
    // Time in which the program stood still is not counted, so it is not drawn either.
    let runs = figures::runs(db, from, until)?;
    let mut query = db.prepare_cached(
        "SELECT asset,MAX(began,?1),MIN(COALESCE(ended,?2),?2),1 FROM monitor_loss WHERE began<?2 AND (ended IS NULL OR ended>?1)
         UNION ALL SELECT p.asset,MAX(p.began,?1),MIN(p.ended,?2,COALESCE(s.first_up,?2)),0 FROM monitor_past p LEFT JOIN monitor_state s ON s.asset=p.asset
         WHERE p.status=0 AND p.ended>?1 AND p.began<MIN(?2,COALESCE(s.first_up,?2)) ORDER BY 2",
    )?;
    for row in query.query_map([from, until], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))? {
        let (id, a, b, own): (i64, i64, i64, bool) = row?;
        let all = out.entry(id).or_default();
        if own {
            all.extend(runs.iter().map(|r| (a.max(r.0), b.min(r.1))).filter(|p| p.0 < p.1));
        } else {
            all.push((a, b));
        }
    }
    Ok(out)
}

/// A figure, and how it was in the same time before.
fn figure(name: &str, now: Option<String>, before: String) -> Html {
    html!("<div><span class=\"sub\">{}</span><strong>{}</strong><span class=\"sub\">{}</span></div>", name, now.unwrap_or_else(|| "–".into()), before)
}

pub fn trend(v: &Visit) -> Result<Answer> {
    let (days, step) = SPANS.into_iter().find(|s| s.0.to_string() == v.sent.get("days")).unwrap_or(SPANS[1]);
    let (until, long, step) = (v.now, days * DAY, step * HOUR);
    let from = until - long;
    let park = Park::load(v.db)?;
    let names = names(v)?;
    let of = month(v.db, from, until)?;
    let now = sums(&of, &figures::faults(v.db, from, until)?);
    let past = sums(&month(v.db, from - long, from)?, &figures::faults(v.db, from - long, from)?);
    let known = past.reach.measured > 0;
    let before =
        |text: String| if known { say!(v, "trước đó {text}", "before: {text}") } else { say!(v, "trước đó chưa có số liệu", "no data before") };
    let span = |t: Option<i64>| t.map(|t| v.lang.span(t));
    let between = |s: &Sums| (s.reach.measured > 0 && s.faults > 0).then(|| s.watched / s.faults as i64);
    // Three faults in one measured day are not fewer than four in thirty.
    let past_faults = if past.watched < long / 10 * 9 {
        let (n, time) = (past.faults, v.lang.span(past.watched));
        say!(v, "{n} trong {time} có đo", "{n} in {time} of measuring")
    } else {
        past.faults.to_string()
    };
    let none = || say!(v, "không có lỗi", "no fault");
    let text_of = |s: Option<String>| s.unwrap_or_else(none);
    let figures = html!(
        "<div class=\"now\">{}{}{}{}</div><p class=\"hint\">{}</p>",
        figure(&say!(v, "Có kết nối", "Connected"), now.reach.share().map(|s| v.lang.percent(s)), before(percent(v, past.reach))),
        figure(&say!(v, "Số lỗi", "Faults"), (now.reach.measured > 0).then(|| now.faults.to_string()), before(past_faults)),
        figure(&say!(v, "Trung bình đến khi có lại", "Average until it is back"), span(now.repair), before(text_of(span(past.repair)))),
        figure(&say!(v, "Trung bình một lỗi mỗi", "On average one fault every"), span(between(&now)), before(text_of(span(between(&past))))),
        say!(
            v,
            "\"Trước đó\" là khoảng thời gian dài bằng như vậy, ngay trước khoảng đang xem.",
            "\"Before\" is the same length of time just before the one that is shown."
        )
    );

    // The hours that are over, so that the last point is not half an hour.
    let points = (long / step) as usize;
    let chart = chart(v, until - until.rem_euclid(HOUR) - long, step, points)?;

    let lost = losses(v.db, from, until)?;
    let mut worst: Vec<_> = park.assets.iter().filter_map(|a| of.get(&a.id).filter(|m| m.lost > 0).map(|m| (a, *m))).collect();
    worst.sort_by(|a, b| b.1.lost.cmp(&a.1.lost).then_with(|| names[&a.0.id].cmp(&names[&b.0.id])));
    let more = worst.len().saturating_sub(WORST);
    let x = |t: i64| (t - from) as f64 / long as f64 * WIDE;
    let nothing: Vec<(i64, i64)> = Vec::new();
    let rows = worst
        .iter()
        .take(WORST)
        .map(|(a, m)| {
            let parts = lost.get(&a.id).unwrap_or(&nothing);
            let total = v.lang.span(m.lost);
            // A loss of seconds would be too thin to be seen.
            let bars = parts.iter().map(|(a, b)| (x(*a).min(WIDE - 2.0), (x(*b) - x(*a)).max(2.0), "gone"));
            row(&[device_link(a.id, &names[&a.id]), strip(&say!(v, "Mất kết nối {total}", "Without connection {total}"), bars), plain(&total)])
        })
        .collect();
    let mut offenders = table(
        &[&say!(v, "Thiết bị", "Device"), &say!(v, "Lúc mất kết nối", "When it was lost"), &say!(v, "Tổng cộng", "In all")],
        rows,
        &say!(v, "Không thiết bị nào mất kết nối.", "No device lost the connection."),
    );
    if more > 0 {
        offenders.push(html!("<p class=\"hint\">{}</p>", say!(v, "Và {more} thiết bị khác, mất ít hơn.", "And {more} more, lost for a shorter time.")));
    }

    let part = long / if days == 1 { 24 } else { days };
    let slots = (long / part) as usize;
    let mut sites: BTreeMap<usize, (Month, i64, Vec<i64>)> = BTreeMap::new();
    let mut kinds: BTreeMap<String, (Month, i64)> = BTreeMap::new();
    let place: HashMap<i64, usize> = park.sites.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
    for a in &park.assets {
        let Some(m) = of.get(&a.id) else { continue };
        let kind = if a.kind == "device" { say!(v, "Chưa ghi loại", "No kind entered") } else { a.kind.clone() };
        let k = kinds.entry(kind).or_default();
        *k = (k.0.add(*m), k.1 + 1);
        let s = sites.entry(place[&a.site]).or_insert_with(|| (Month::default(), 0, vec![0; slots]));
        (s.0, s.1) = (s.0.add(*m), s.1 + 1);
        for (began, ended) in lost.get(&a.id).unwrap_or(&nothing) {
            for (i, sum) in s.2.iter_mut().enumerate() {
                let start = from + part * i as i64;
                *sum += (ended.min(&(start + part)) - began.max(&start)).max(0);
            }
        }
    }
    let of_sites = sites
        .into_iter()
        .map(|(i, (m, n, by))| {
            let wide = WIDE / slots as f64;
            let cells = by.iter().enumerate().map(|(i, lost)| {
                // The share of its devices that were away in this part of the time.
                let share = *lost as f64 / (n * part) as f64;
                let class = if *lost == 0 {
                    "none"
                } else if share < 0.01 {
                    "low"
                } else if share < 0.1 {
                    "some"
                } else {
                    "much"
                };
                (i as f64 * wide, wide - 3.0, class)
            });
            let total = if m.lost > 0 { v.lang.span(m.lost) } else { "0".into() };
            row(&[
                plain(&park.sites[i].name),
                strip(&say!(v, "Các thiết bị mất kết nối tổng cộng {total}", "Its devices were without connection for {total} in all"), cells),
                plain(&percent(v, m)),
            ])
        })
        .collect();
    let of_kinds = kinds.into_iter().map(|(k, (m, n))| row(&[plain(&k), plain(&n.to_string()), plain(&percent(v, m)), plain(&m.losses.to_string())])).collect();
    let empty = say!(v, "Chưa có số liệu.", "No data yet.");
    let each =
        if days == 1 { say!(v, "Mỗi ô là một giờ.", "Each box is one hour.") } else { say!(v, "Mỗi ô là 24 giờ.", "Each box is 24 hours.") };

    let spans = [(1, say!(v, "24 giờ", "24 hours")), (7, say!(v, "7 ngày", "7 days")), (30, say!(v, "30 ngày", "30 days"))];
    let mut body = html!(
        "<section class=\"card\"><form method=\"get\" class=\"inline\"><div>{}</div>{}</form></section>",
        choice("days", &say!(v, "Khoảng thời gian", "Length of time"), &days.to_string(), spans.iter().map(|(k, t)| (k.to_string(), t.as_str()))),
        button(&say!(v, "Xem", "Show"), false)
    );
    body.push(card(&say!(v, "Độ tin cậy", "Reliability"), figures));
    body.push(card(&say!(v, "Thời gian phản hồi", "Answer time"), chart));
    body.push(card(&say!(v, "Mất kết nối lâu nhất", "Longest without connection"), offenders));
    let mut heat = table(
        &[&say!(v, "Tòa nhà", "Building"), &say!(v, "Mức mất kết nối theo thời gian", "Loss over the time"), &say!(v, "Có kết nối", "Connected")],
        of_sites,
        &empty,
    );
    heat.push(html!(
        "<p class=\"keys\">{} <span class=\"none\">{}</span> <span class=\"low\">{}</span> <span class=\"some\">{}</span> <span class=\"much\">{}</span></p>",
        each,
        say!(v, "không mất", "none"),
        say!(v, "dưới 1 %", "below 1%"),
        say!(v, "dưới 10 %", "below 10%"),
        say!(v, "từ 10 %", "10% or more")
    ));
    body.push(card(&say!(v, "Theo tòa nhà", "By building"), heat));
    body.push(card(
        &say!(v, "Theo loại thiết bị", "By kind of device"),
        table(
            &[&say!(v, "Loại", "Kind"), &say!(v, "Thiết bị", "Devices"), &say!(v, "Có kết nối", "Connected"), &say!(v, "Số lần mất", "Times lost")],
            of_kinds,
            &empty,
        ),
    ));
    let sub = if now.reach.measured > 0 {
        let (a, b) = (moment(v, from), moment(v, until));
        say!(v, "Từ {a} đến {b}", "From {a} to {b}")
    } else {
        say!(v, "Chưa có số liệu trong khoảng này.", "There is no data in this time.")
    };
    Ok(Answer::Page(Page { title: say!(v, "Xu hướng", "Trends"), sub: plain(&sub), body, ..Page::default() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_breaks_where_nothing_was_measured() {
        assert_eq!(line([Some(10.0), Some(5.0), None, Some(0.0)].into_iter(), 4, 10.0), "M125.0 0.0h1L375.0 100.0M875.0 200.0h1");
        assert_eq!([0.2, 1.0, 1.1, 18.0, 50.0, 51.0].map(round_up), [1.0, 1.0, 2.0, 20.0, 50.0, 100.0]);
    }

    #[test]
    fn the_average_leaves_out_what_is_not_over() {
        let f = |began, ended| Fault { id: 1, began, ended, major: false, place: String::new(), devices: 1, zones: vec![] };
        let s = sums(&HashMap::new(), &[f(0, Some(10)), f(5, Some(25)), f(9, None)]);
        assert_eq!((s.faults, s.repair), (3, Some(15)));
        assert_eq!(sums(&HashMap::new(), &[]).repair, None);
    }
}

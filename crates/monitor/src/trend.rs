//! Trends: the last day, week or month against the same time before it.

use crate::{
    desk::{device_link, names, percent, target},
    figures::{self, Fault, Month, month},
};
use base::{
    DAY, HOUR, MINUTE, Result,
    asset::{Asset, Park},
    desk::*,
    html,
    html::Html,
    rusqlite::Connection,
    say,
};
use std::collections::{BTreeMap, HashMap, HashSet};

/// A length of time to look back.
struct Span {
    key: &'static str,
    name: (&'static str, &'static str),
    long: i64,
    /// Time of one point in the chart.
    step: i64,
    /// Time of one box in the table of places.
    part: i64,
    part_name: (&'static str, &'static str),
}

const SPANS: [Span; 4] = [
    Span { key: "hour", name: ("1 giờ qua", "Last hour"), long: HOUR, step: MINUTE, part: 5 * MINUTE, part_name: ("5 phút", "5 minutes") },
    Span { key: "1", name: ("24 giờ qua", "Last 24 hours"), long: DAY, step: HOUR, part: HOUR, part_name: ("một giờ", "one hour") },
    Span { key: "7", name: ("7 ngày qua", "Last 7 days"), long: 7 * DAY, step: 2 * HOUR, part: DAY, part_name: ("một ngày", "one day") },
    Span { key: "30", name: ("30 ngày qua", "Last 30 days"), long: 30 * DAY, step: 12 * HOUR, part: DAY, part_name: ("một ngày", "one day") },
];
const WORST: usize = 15;
const SLOWEST: usize = 10;

fn span_of(v: &Visit) -> &'static Span {
    let asked = v.sent.get("days");
    SPANS.iter().find(|s| s.key == asked).unwrap_or(&SPANS[2])
}

fn span_form(v: &Visit, now: &Span, more: Html) -> Html {
    let spans = SPANS.iter().map(|s| (s.key.to_string(), v.lang.pick(s.name)));
    html!(
        "<section class=\"card\"><form method=\"get\" class=\"inline\"><div>{}</div>{}{}</form></section>",
        choice("days", &say!(v, "Khoảng thời gian", "Time"), now.key, spans),
        more,
        button(&say!(v, "Xem", "Show"), false)
    )
}

/// The measurements a span reads: hours are kept long, but the last hour is seen only in the minutes.
fn source(step: i64) -> (&'static str, &'static str) {
    if step < HOUR { ("monitor_minute", "minute") } else { ("monitor_hour", "hour") }
}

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

/// One measured answer time: when, which device, the average and the highest.
type Answered = (i64, i64, f64, f64);

/// The answer times between two moments, of the devices that are wanted.
fn answers(v: &Visit, span: &Span, from: i64, until: i64, wanted: impl Fn(i64) -> bool) -> Result<Vec<Answered>> {
    let (table, at) = source(span.step);
    let mut query =
        v.db.prepare_cached(&format!("SELECT {at},asset,avg_ms,COALESCE(max_ms,avg_ms) FROM {table} WHERE {at}>=?1 AND {at}<?2 AND avg_ms IS NOT NULL"))?;
    let all = query.query_map([from, until], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<base::rusqlite::Result<Vec<Answered>>>()?;
    Ok(all.into_iter().filter(|a| wanted(a.1)).collect())
}

/// In each step of the chart, what `two` makes of its values.
fn steps(all: &[Answered], from: i64, step: i64, points: usize, two: impl Fn(Vec<(f64, f64)>) -> (f64, f64)) -> Vec<Option<(f64, f64)>> {
    let mut by: Vec<Vec<(f64, f64)>> = vec![Vec::new(); points];
    for (at, _, avg, max) in all {
        if let Some(b) = by.get_mut((at - from).div_euclid(step) as usize) {
            b.push((*avg, *max));
        }
    }
    by.into_iter().map(|b| (!b.is_empty()).then(|| two(b))).collect()
}

/// Of many devices: the middle one, and the one that 95 of 100 stay below.
fn of_many(all: Vec<(f64, f64)>) -> (f64, f64) {
    let mut v: Vec<f64> = all.into_iter().map(|p| p.0).collect();
    v.sort_by(f64::total_cmp);
    let last = v.len() - 1;
    (v[last / 2], v[(last as f64 * 0.95).round() as usize])
}

/// Of one device: its average and its highest.
fn of_one(all: Vec<(f64, f64)>) -> (f64, f64) {
    (all.iter().map(|p| p.0).sum::<f64>() / all.len() as f64, all.iter().map(|p| p.1).fold(0.0, f64::max))
}

fn ms(v: &Visit, x: f64) -> String {
    format!("{} ms", v.lang.num(x, if x < 10.0 { 1 } else { 0 }))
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

fn chart(v: &Visit, from: i64, until: i64, all: &[Option<(f64, f64)>], [mid, high]: [String; 2]) -> Html {
    let points = all.len();
    let Some(most) = all.iter().flatten().map(|p| p.1).max_by(f64::total_cmp) else {
        return html!("<p class=\"sub\">{}</p>", say!(v, "Chưa có số liệu.", "No data yet."));
    };
    let top = round_up(most);
    let (peak, middle) = (ms(v, most), figures::median(all.iter().flatten().map(|p| p.0).collect()).map(|m| ms(v, m)).unwrap_or_default());
    let told = say!(v, "Thường là {middle}; cao nhất {peak}.", "Usually {middle}; at most {peak}.");
    html!(
        "<p class=\"sub\">{}</p><div class=\"plot\"><span>{}</span><svg viewBox=\"0 0 1000 200\" preserveAspectRatio=\"none\" role=\"img\" aria-label=\"{}\"><path class=\"base\" d=\"M0 1H1000M0 100H1000M0 199H1000\"/><path class=\"most\" d=\"{}\"/><path class=\"mid\" d=\"{}\"/></svg><span>0</span><p class=\"ends\"><span>{}</span><span>{}</span></p></div><p class=\"keys\"><span class=\"mid\">{}</span> <span class=\"most\">{}</span></p>",
        told,
        ms(v, top),
        told,
        line(all.iter().map(|p| p.map(|p| p.1)), points, top),
        line(all.iter().map(|p| p.map(|p| p.0)), points, top),
        moment(v, from),
        moment(v, until),
        mid,
        high
    )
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

/// Of a place: how it was reached, how many devices it has, the time lost in each part, and the answer times.
struct Place {
    reach: Month,
    devices: i64,
    lost: Vec<i64>,
    ms: Vec<f64>,
}

pub fn trend(v: &Visit) -> Result<Answer> {
    let span = span_of(v);
    let (until, long) = (v.now, span.long);
    let from = until - long;
    let park = Park::load(v.db)?;
    let names = names(v)?;
    let site = v.sent.get("site").parse::<i64>().ok().and_then(|id| park.sites.iter().find(|s| s.id == id));
    let assets: HashMap<i64, &Asset> = park.assets.iter().filter(|a| site.is_none_or(|s| s.id == a.site)).map(|a| (a.id, a)).collect();
    let zones: HashSet<i64> = park.zones.iter().filter(|z| site.is_none_or(|s| s.id == z.site)).map(|z| z.id).collect();
    let both = |from: i64, until: i64| -> Result<(HashMap<i64, Month>, Sums)> {
        let mut of = month(v.db, from, until)?;
        of.retain(|id, _| assets.contains_key(id));
        let mut faults = figures::faults(v.db, from, until)?;
        faults.retain(|f| site.is_none() || f.zones.iter().any(|z| zones.contains(z)));
        let sums = sums(&of, &faults);
        Ok((of, sums))
    };
    let (of, now) = both(from, until)?;
    let past = both(from - long, from)?.1;
    let known = past.reach.measured > 0;
    let before =
        |text: String| if known { say!(v, "trước đó {text}", "before: {text}") } else { say!(v, "trước đó chưa có số liệu", "no data before") };
    let time = |t: Option<i64>| t.map(|t| v.lang.span(t));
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
    let goal = target(v)?;
    let used = |s: &Sums| s.reach.share().filter(|_| goal < 1.0).map(|s| v.lang.percent((1.0 - s) / (1.0 - goal)));
    let aim = v.lang.percent(goal);
    let figures = html!(
        "<div class=\"now\">{}{}{}{}{}</div><p class=\"hint\">{}</p>",
        figure(&say!(v, "Có kết nối", "Connected"), now.reach.share().map(|s| v.lang.percent(s)), before(percent(v, past.reach))),
        figure(&say!(v, "Phần được phép mất đã dùng", "Allowed loss used"), used(&now), before(used(&past).unwrap_or_else(|| "–".into()))),
        figure(&say!(v, "Số lỗi", "Faults"), (now.reach.measured > 0).then(|| now.faults.to_string()), before(past_faults)),
        figure(&say!(v, "Trung bình đến khi có lại", "Average until it is back"), time(now.repair), before(text_of(time(past.repair)))),
        figure(&say!(v, "Trung bình một lỗi mỗi", "On average one fault every"), time(between(&now)), before(text_of(time(between(&past))))),
        say!(
            v,
            "\"Trước đó\" là khoảng thời gian dài bằng như vậy, ngay trước khoảng đang xem. Mục tiêu là {aim} có kết nối; quá 100 % phần được phép mất nghĩa là không đạt.",
            "\"Before\" is the same length of time just before the one that is shown. The target is {aim} connected; more than 100% of the allowed loss means it is missed."
        )
    );

    // Only steps that are over, so that the last point is not half an hour.
    let points = (long / span.step) as usize;
    let whole = until - until.rem_euclid(span.step.min(HOUR));
    let answered = answers(v, span, whole - long, whole, |id| assets.contains_key(&id))?;
    let chart = chart(
        v,
        whole - long,
        whole,
        &steps(&answered, whole - long, span.step, points, of_many),
        [
            say!(v, "Một nửa số thiết bị nhanh hơn mức này", "Half of the devices are faster than this"),
            say!(v, "95 trên 100 thiết bị nhanh hơn mức này", "95 of 100 devices are faster than this"),
        ],
    );
    let mut per: HashMap<i64, Vec<(f64, f64)>> = HashMap::new();
    for (_, id, avg, max) in &answered {
        per.entry(*id).or_default().push((*avg, *max));
    }
    let mut slowest: Vec<(i64, f64, f64)> = per.into_iter().map(|(id, all)| (id, of_one(all))).map(|(id, (avg, max))| (id, avg, max)).collect();
    slowest.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let slow_rows = slowest.iter().take(SLOWEST).map(|(id, avg, max)| row(&[chart_link(*id, &names[id]), plain(&ms(v, *avg)), plain(&ms(v, *max))])).collect();

    let lost = losses(v.db, from, until)?;
    let mut worst: Vec<_> = of.iter().filter(|(_, m)| m.lost > 0).collect();
    worst.sort_by(|a, b| b.1.lost.cmp(&a.1.lost).then_with(|| names[a.0].cmp(&names[b.0])));
    let more = worst.len().saturating_sub(WORST);
    let nothing: Vec<(i64, i64)> = Vec::new();
    let rows = worst
        .iter()
        .take(WORST)
        .map(|(id, m)| {
            let total = v.lang.span(m.lost);
            row(&[chart_link(**id, &names[*id]), loss_strip(v, lost.get(*id).unwrap_or(&nothing), from, long, &total), plain(&total)])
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

    let slots = (long / span.part) as usize;
    // Buildings, or the areas of the one that was chosen.
    let place_of = |a: &Asset| if site.is_some() { a.zone } else { a.site };
    let mut places: HashMap<i64, Place> = HashMap::new();
    let mut kinds: BTreeMap<String, (Month, i64)> = BTreeMap::new();
    for (id, a) in &assets {
        let Some(m) = of.get(id) else { continue };
        let kind = if a.kind == "device" { say!(v, "Chưa ghi loại", "No kind entered") } else { a.kind.clone() };
        let k = kinds.entry(kind).or_default();
        *k = (k.0.add(*m), k.1 + 1);
        let p = places.entry(place_of(a)).or_insert_with(|| Place { reach: Month::default(), devices: 0, lost: vec![0; slots], ms: vec![] });
        (p.reach, p.devices) = (p.reach.add(*m), p.devices + 1);
        for (began, ended) in lost.get(id).unwrap_or(&nothing) {
            for (i, sum) in p.lost.iter_mut().enumerate() {
                let start = from + span.part * i as i64;
                *sum += (ended.min(&(start + span.part)) - began.max(&start)).max(0);
            }
        }
    }
    for (_, id, avg, _) in &answered {
        if let Some(p) = assets.get(id).and_then(|a| places.get_mut(&place_of(a))) {
            p.ms.push(*avg);
        }
    }
    let of_place = |id: i64, name: Html, p: Place| {
        let wide = WIDE / slots as f64;
        let cells = p.lost.iter().enumerate().map(|(i, lost)| {
            // The share of its devices that were away in this part of the time.
            let share = *lost as f64 / (p.devices * span.part) as f64;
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
        let total = if p.reach.lost > 0 { v.lang.span(p.reach.lost) } else { "0".into() };
        let told = say!(v, "Các thiết bị mất kết nối tổng cộng {total}", "Its devices were without connection for {total} in all");
        let cells = strip(&told, cells);
        (id, row(&[name, cells, plain(&percent(v, p.reach)), plain(&figures::median(p.ms).map_or_else(|| "–".into(), |m| ms(v, m)))]))
    };
    let of_places: Vec<Html> = if site.is_some() {
        park.zones.iter().filter_map(|z| places.remove(&z.id).map(|p| of_place(z.id, plain(&z.name), p).1)).collect()
    } else {
        park.sites
            .iter()
            .filter_map(|s| places.remove(&s.id).map(|p| of_place(s.id, link(&format!("/monitor/trend?days={}&site={}", span.key, s.id), &s.name), p).1))
            .collect()
    };
    let of_kinds = kinds.into_iter().map(|(k, (m, n))| row(&[plain(&k), plain(&n.to_string()), plain(&percent(v, m)), plain(&m.losses.to_string())])).collect();
    let empty = say!(v, "Chưa có số liệu.", "No data yet.");
    let (each, connected) = (v.lang.pick(span.part_name), say!(v, "Có kết nối", "Connected"));

    let every = say!(v, "Tất cả", "All");
    let sites = std::iter::once((String::new(), every.as_str())).chain(park.sites.iter().map(|s| (s.id.to_string(), s.name.as_str())));
    let chosen = site.map(|s| s.id.to_string()).unwrap_or_default();
    let mut body = span_form(v, span, html!("<div>{}</div>", choice("site", &say!(v, "Tòa nhà", "Building"), &chosen, sites)));
    body.push(card(&say!(v, "Độ tin cậy", "Reliability"), figures));
    body.push(card(&say!(v, "Thời gian phản hồi", "Answer time"), chart));
    body.push(card(
        &say!(v, "Phản hồi chậm nhất", "Slowest to answer"),
        table(&[&say!(v, "Thiết bị", "Device"), &say!(v, "Trung bình", "Average"), &say!(v, "Cao nhất", "Highest")], slow_rows, &empty),
    ));
    body.push(card(&say!(v, "Mất kết nối lâu nhất", "Longest without connection"), offenders));
    let (head, title) = if site.is_some() {
        (say!(v, "Khu vực", "Area"), say!(v, "Theo khu vực", "By area"))
    } else {
        (say!(v, "Tòa nhà", "Building"), say!(v, "Theo tòa nhà", "By building"))
    };
    let mut heat =
        table(&[&head, &say!(v, "Mức mất kết nối theo thời gian", "Loss over the time"), &connected, &say!(v, "Phản hồi", "Answer time")], of_places, &empty);
    heat.push(html!(
        "<p class=\"keys\">{} <span class=\"none\">{}</span> <span class=\"low\">{}</span> <span class=\"some\">{}</span> <span class=\"much\">{}</span></p>",
        say!(v, "Mỗi ô là {each}.", "Each box is {each}."),
        say!(v, "không mất", "none"),
        say!(v, "dưới 1 %", "below 1%"),
        say!(v, "dưới 10 %", "below 10%"),
        say!(v, "từ 10 %", "10% or more")
    ));
    body.push(card(&title, heat));
    body.push(card(
        &say!(v, "Theo loại thiết bị", "By kind of device"),
        table(&[&say!(v, "Loại", "Kind"), &say!(v, "Thiết bị", "Devices"), &connected, &say!(v, "Số lần mất", "Times lost")], of_kinds, &empty),
    ));
    let sub = if now.reach.measured > 0 {
        let (a, b) = (moment(v, from), moment(v, until));
        say!(v, "Từ {a} đến {b}", "From {a} to {b}")
    } else {
        say!(v, "Chưa có số liệu trong khoảng này.", "There is no data in this time.")
    };
    Ok(Answer::Page(Page { title: say!(v, "Xu hướng", "Trends"), sub: plain(&sub), body, ..Page::default() }))
}

fn chart_link(id: i64, name: &str) -> Html {
    link(&format!("/monitor/device/{id}"), name)
}

fn loss_strip(v: &Visit, parts: &[(i64, i64)], from: i64, long: i64, total: &str) -> Html {
    let x = |t: i64| (t - from) as f64 / long as f64 * WIDE;
    // A loss of seconds would be too thin to be seen.
    let bars = parts.iter().map(|(a, b)| (x(*a).min(WIDE - 2.0), (x(*b) - x(*a)).max(2.0), "gone"));
    strip(&say!(v, "Mất kết nối {total}", "Without connection {total}"), bars)
}

/// One device: its answer time and every loss.
pub fn device(v: &Visit) -> Result<Answer> {
    let Some(id) = v.id else { return Ok(Answer::Missing) };
    let names = names(v)?;
    let Some(name) = names.get(&id) else { return Ok(Answer::Missing) };
    let span = span_of(v);
    let (until, long) = (v.now, span.long);
    let from = until - long;
    let whole = until - until.rem_euclid(span.step.min(HOUR));
    let answered = answers(v, span, whole - long, whole, |a| a == id)?;
    let points = (long / span.step) as usize;
    let chart = chart(
        v,
        whole - long,
        whole,
        &steps(&answered, whole - long, span.step, points, of_one),
        [say!(v, "Trung bình", "Average"), say!(v, "Cao nhất", "Highest")],
    );
    let m = month(v.db, from, until)?.remove(&id).unwrap_or_default();
    let parts = losses(v.db, from, until)?.remove(&id).unwrap_or_default();
    let total = v.lang.span(m.lost);
    let longest = parts.iter().map(|(a, b)| b - a).max();
    let mut reached = html!(
        "<div class=\"now\">{}{}{}</div>",
        figure(&say!(v, "Có kết nối", "Connected"), m.share().map(|s| v.lang.percent(s)), String::new()),
        figure(&say!(v, "Số lần mất", "Times lost"), (m.measured > 0).then(|| parts.len().to_string()), String::new()),
        figure(&say!(v, "Lần lâu nhất", "Longest"), longest.map(|t| v.lang.span(t)), String::new())
    );
    if m.measured > 0 {
        reached.push(loss_strip(v, &parts, from, long, &total));
        reached.push(html!("<p class=\"ends\"><span>{}</span><span>{}</span></p>", moment(v, from), moment(v, until)));
    }
    let all: Vec<(i64, i64, Option<i64>)> = v
        .db
        .prepare_cached("SELECT fault,began,ended FROM monitor_loss WHERE asset=?1 AND began<?3 AND (ended IS NULL OR ended>?2) ORDER BY began DESC LIMIT 200")?
        .query_map([id, from, until], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<base::rusqlite::Result<_>>()?;
    let rows = all
        .into_iter()
        .map(|(fault, began, ended)| {
            row(&[
                link(&format!("/monitor/fault/{fault}"), &moment(v, began)),
                plain(&ended.map_or_else(|| say!(v, "đang mất", "still away"), |t| moment(v, t))),
                plain(&v.lang.span(ended.unwrap_or(until) - began)),
            ])
        })
        .collect();
    let mut body = span_form(v, span, Html::new());
    body.push(card(&say!(v, "Kết nối", "Connection"), reached));
    body.push(card(&say!(v, "Thời gian phản hồi", "Answer time"), chart));
    body.push(card(
        &say!(v, "Những lần mất kết nối", "Losses of connection"),
        table(
            &[&say!(v, "Bắt đầu", "Began"), &say!(v, "Kết thúc", "Ended"), &say!(v, "Kéo dài", "Lasted")],
            rows,
            &say!(v, "Không lần nào trong khoảng này.", "None in this time."),
        ),
    ));
    Ok(Answer::Page(Page { title: name.clone(), sub: device_link(id, &say!(v, "Trang của thiết bị", "Page of the device")), body, ..Page::default() }))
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

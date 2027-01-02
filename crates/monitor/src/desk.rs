//! The working pages of monitoring: what is wrong now, one fault, and the report of a month.

use crate::{
    EVERY, TARGET, check,
    figures::{self, Fault, Mark as State, Month, Now, month},
};
use base::{
    DAY, HOUR, Result,
    asset::{self, Park},
    db,
    desk::*,
    html,
    html::Html,
    net,
    rusqlite::OptionalExtension,
    say,
    text::{self, fold, month_start},
    user::Role,
};
use std::collections::HashMap;

pub const DESK: Part = Part {
    group: ("Vận hành", "Operations"),
    views: &[
        View { path: "now", menu: Some(("Giám sát", "Monitoring")), need: Role::Reader, build: now },
        View { path: "map", menu: Some(("Sơ đồ mạng", "Network map")), need: Role::Reader, build: crate::map::map },
        View { path: "fault", menu: None, need: Role::Reader, build: fault },
        View { path: "report", menu: Some(("Báo cáo sẵn sàng", "Availability")), need: Role::Reader, build: report },
        View { path: "trend", menu: Some(("Xu hướng", "Trends")), need: Role::Reader, build: crate::trend::trend },
        View { path: "device", menu: None, need: Role::Reader, build: crate::trend::device },
        View { path: "export", menu: None, need: Role::Reader, build: export },
        View { path: "find", menu: Some(("Tìm thiết bị", "Find devices")), need: Role::Operator, build: crate::find_desk::find },
    ],
    acts: &[
        Act { path: "find-list", need: Role::Admin, run: crate::find_desk::list },
        Act { path: "find-go", need: Role::Admin, run: crate::find_desk::go },
        Act { path: "find-start", need: Role::Admin, run: crate::find_desk::start },
        Act { path: "find-stop", need: Role::Operator, run: crate::find_desk::stop },
        Act { path: "find-take", need: Role::Operator, run: crate::find_desk::take },
    ],
    figures: Some(for_overview),
    marks: Some(marks),
    about: Some(about),
    facts: Some(facts),
    talks: Some(talks),
    settings: &[
        Setting {
            key: EVERY.0,
            name: ("Hỏi mỗi thiết bị, giây một lần", "Ask every device, seconds between"),
            help: (
                "Từ 5 đến 300. Thiết bị im lặng ba lần liền thì tính là mất kết nối.",
                "From 5 to 300. A device that is silent three times in a row has lost the connection.",
            ),
            usual: "10",
            valid: |t| t.parse::<i64>().is_ok_and(|n| (5..=300).contains(&n)),
        },
        Setting {
            key: TARGET.0,
            name: ("Mục tiêu sẵn sàng, phần trăm", "Target of availability, percent"),
            help: ("Từ 50 đến 100, ví dụ 99.5.", "From 50 to 100, for example 99.5."),
            usual: "99.5",
            valid: |t| t.parse::<f64>().is_ok_and(|n| (50.0..=100.0).contains(&n)),
        },
    ],
    ..Part::EMPTY
};

/// Months that can be chosen; the measurements of the hours are kept as long.
const MONTHS: u32 = 13;
/// So many losses in one month make a device unstable.
const OFTEN: i64 = 3;
const DEVICE: (&str, &str) = ("thiết bị", "device");

/// The names of the devices. The pages of a wall never have them, so the park does not carry them.
pub fn names(v: &Visit) -> Result<HashMap<i64, String>> {
    Ok(v.db.prepare_cached("SELECT id,name FROM base_asset")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<base::rusqlite::Result<_>>()?)
}

pub fn places(park: &Park) -> HashMap<i64, String> {
    let sites: HashMap<i64, &str> = park.sites.iter().map(|s| (s.id, s.name.as_str())).collect();
    park.zones.iter().map(|z| (z.id, format!("{}, {}", z.name, sites.get(&z.site).unwrap_or(&"")))).collect()
}

pub fn word(v: &Visit, state: State) -> Mark {
    match state {
        State::Ok => Mark(Look::Good, say!(v, "Phản hồi", "Responds")),
        State::Slow => Mark(Look::Warn, say!(v, "Chậm", "Slow")),
        State::Bad => Mark(Look::Bad, say!(v, "Mất kết nối", "No connection")),
        State::Maint => Mark(Look::Info, say!(v, "Bảo trì", "Maintenance")),
        State::Wait => Mark(Look::Quiet, say!(v, "Chưa có số liệu", "No data yet")),
    }
}

/// Why a device does not answer, for a person; empty if nobody knows.
pub(crate) fn reason(v: &base::Ctx, why: &str) -> String {
    match why {
        check::SILENT => say!(v, "không trả lời", "no answer"),
        check::NAME => say!(v, "không tìm thấy tên máy trong mạng", "the host name is not known"),
        check::NEAR => {
            say!(v, "địa chỉ 169.254 hoặc fe80 không được hỏi theo cổng hay trang", "an address of 169.254 or fe80 is not asked for ports and pages")
        }
        check::REFUSED => say!(v, "cổng không nhận kết nối", "the port takes no connection"),
        check::TLS => say!(
            v,
            "không mở được HTTPS, có thể vì mã hóa của trang quá cũ; khi đó hãy kiểm cổng: tcp://máy:443",
            "HTTPS cannot be opened, perhaps because its encryption is too old; then watch the port: tcp://host:443"
        ),
        check::ODD => say!(v, "không trả lời như một trang web", "does not answer like a web page"),
        _ => match why.strip_prefix(check::HTTP) {
            Some(n) => say!(v, "trang web báo lỗi {n}", "the web page reports error {n}"),
            None => String::new(),
        },
    }
}

/// The state of a device now. One that is asked but never answered well may have a wrong address; that is not the same as no data.
fn mark_of(v: &Visit, n: &Now, a: &base::asset::Asset) -> Mark {
    match n.mark(a) {
        State::Maint if a.paused.is_some() => Mark(Look::Quiet, say!(v, "Tạm dừng", "Paused")),
        State::Wait if !n.state[&a.id].why.is_empty() => Mark(Look::Quiet, say!(v, "Chưa trả lời lần nào", "Never answered yet")),
        state => word(v, state),
    }
}

pub fn device_link(id: i64, name: &str) -> Html {
    link(&format!("/base/device/{id}"), name)
}

pub fn target(v: &Visit) -> Result<f64> {
    Ok(db::setting_or(v.db, TARGET.0, TARGET.1)?.clamp(50.0, 100.0) / 100.0)
}

pub fn devices(v: &Visit, n: i64) -> String {
    v.lang.count(n, DEVICE)
}

fn fault_rows(v: &Visit, all: &[Fault]) -> Vec<Html> {
    all.iter()
        .map(|f| {
            row(&[
                Mark(if f.major { Look::Bad } else { Look::Warn }, if f.major { say!(v, "Lớn", "Large") } else { say!(v, "Nhỏ", "Small") }).html(),
                two(link(&format!("/monitor/fault/{}", f.id), &f.place), &devices(v, f.devices)),
                plain(&moment(v, f.began)),
                match f.ended {
                    Some(t) => plain(&v.lang.span(t - f.began)),
                    None => html!("{} {}", Mark(Look::Bad, say!(v, "Đang mất", "Still away")).html(), v.lang.span(v.now - f.began)),
                },
            ])
        })
        .collect()
}

fn now(v: &Visit) -> Result<Answer> {
    let n = Now::load(&v.c)?;
    let (names, places) = (names(v)?, places(&n.park));
    let since: HashMap<i64, i64> =
        v.db.prepare_cached("SELECT asset,began FROM monitor_loss WHERE ended IS NULL")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<base::rusqlite::Result<_>>()?;
    let mut wrong: Vec<_> =
        n.park.assets.iter().filter(|a| matches!(n.mark(a), State::Bad | State::Slow | State::Maint) || !n.state[&a.id].why.is_empty()).collect();
    wrong.sort_by_key(|a| (std::cmp::Reverse(n.mark(a)), since.get(&a.id).or(n.state[&a.id].slow_since.as_ref()).copied()));
    let rows = wrong
        .iter()
        .map(|a| {
            let from = match n.mark(a) {
                State::Bad => since.get(&a.id).copied(),
                State::Slow => n.state[&a.id].slow_since,
                _ => a.paused.or(a.maint.map(|m| m.0)),
            };
            let last = &n.state[&a.id];
            row(&[
                mark_of(v, &n, a).html(),
                two(device_link(a.id, &names[&a.id]), &places[&a.zone]),
                plain(&a.address),
                plain(&from.map(|t| moment(v, t)).unwrap_or_default()),
                plain(&last.ms.map_or_else(|| reason(v, &last.why), |ms| format!("{} ms", v.lang.num(ms, 0)))),
            ])
        })
        .collect();
    let open = figures::open_faults(v.db)?;
    let past: Vec<Fault> = figures::faults(v.db, v.now - 7 * DAY, v.now + 1)?.into_iter().rev().filter(|f| f.ended.is_some()).take(50).collect();
    let (all, up) = (n.park.assets.len(), n.count(State::Ok) + n.count(State::Slow));
    let sub = if all == 0 {
        say!(v, "Chưa có thiết bị nào.", "There is no device yet.")
    } else if !n.measured() {
        say!(v, "Chưa có số liệu. Dịch vụ nền có đang chạy không?", "No data yet. Is the service in the background running?")
    } else {
        say!(v, "{up} trên {all} thiết bị phản hồi", "{up} of {all} devices respond")
    };
    let heads = [say!(v, "Cỡ", "Size"), say!(v, "Nơi", "Place"), say!(v, "Bắt đầu", "Began"), say!(v, "Kéo dài", "Lasted")];
    let heads = heads.each_ref().map(String::as_str);
    let of_devices = [
        say!(v, "Tình trạng", "State"),
        say!(v, "Thiết bị", "Device"),
        say!(v, "Địa chỉ", "Address"),
        say!(v, "Từ lúc", "Since"),
        say!(v, "Phản hồi", "Response"),
    ];
    let mut body =
        card(&say!(v, "Lỗi đang mở", "Open faults"), table(&heads, fault_rows(v, &open), &say!(v, "Không có lỗi nào đang mở.", "No fault is open.")));
    body.push(card(
        &say!(v, "Thiết bị cần để ý", "Devices to look at"),
        table(&of_devices.each_ref().map(String::as_str), rows, &say!(v, "Mọi thiết bị đều phản hồi bình thường.", "All devices respond as usual.")),
    ));
    body.push(card(
        &say!(v, "Đã khôi phục trong 7 ngày", "Recovered in 7 days"),
        table(&heads, fault_rows(v, &past), &say!(v, "Không có lỗi nào.", "There was no fault.")),
    ));
    let right = if v.may(Role::Operator) { link_button("/monitor/find", &say!(v, "Tìm thiết bị", "Find devices")) } else { Html::new() };
    Ok(Answer::Page(Page { title: say!(v, "Giám sát", "Monitoring"), sub: plain(&sub), right, body, ..Page::default() }))
}

fn fault(v: &Visit) -> Result<Answer> {
    let Some(id) = v.id else { return Ok(Answer::Missing) };
    type Row = (i64, Option<i64>, String, bool, Option<i64>);
    let found: Option<Row> = v
        .db
        .query_row("SELECT began,ended,place,major,front FROM monitor_fault WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
        .optional()?;
    let Some((began, ended, place, major, front)) = found else { return Ok(Answer::Missing) };
    let names = names(v)?;
    let park = Park::load(v.db)?;
    let places = places(&park);
    let by_id = park.by_id();
    let all: Vec<(i64, i64, Option<i64>)> =
        v.db.prepare_cached("SELECT asset,began,ended FROM monitor_loss WHERE fault=?1 ORDER BY began,asset")?
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<base::rusqlite::Result<_>>()?;
    let rows = all
        .iter()
        .map(|(asset, from, until)| {
            let name = names.get(asset).map_or("?", String::as_str);
            let place = by_id.get(asset).and_then(|a| places.get(&a.zone)).cloned();
            let what = if by_id.contains_key(asset) { device_link(*asset, name) } else { plain(name) };
            let first = if front == Some(*asset) {
                say!(v, " · điểm nối của các thiết bị còn lại", " · the others stand behind it")
            } else {
                String::new()
            };
            row(&[
                two(what, &format!("{}{first}", place.unwrap_or_else(|| say!(v, "đã gỡ", "removed")))),
                plain(&moment(v, *from)),
                match until {
                    Some(t) => plain(&moment(v, *t)),
                    None => Mark(Look::Bad, say!(v, "Đang mất", "Still away")).html(),
                },
                plain(&v.lang.span(until.unwrap_or(v.now) - from)),
            ])
        })
        .collect();
    let heads = [say!(v, "Thiết bị", "Device"), say!(v, "Mất lúc", "Lost"), say!(v, "Có lại lúc", "Back"), say!(v, "Kéo dài", "Lasted")];
    let (since, n) = (moment(v, began), devices(v, all.len() as i64));
    let lasted = v.lang.span(ended.unwrap_or(v.now) - began);
    Ok(Answer::Page(Page {
        title: say!(v, "{place}: mất kết nối", "{place}: no connection"),
        sub: plain(&say!(v, "Từ {since}, kéo dài {lasted}, {n}", "Since {since}, lasted {lasted}, {n}")),
        mark: match (ended, major) {
            (Some(_), _) => Mark(Look::Good, say!(v, "Đã khôi phục", "Recovered")).html(),
            (None, true) => Mark(Look::Bad, say!(v, "Lỗi lớn", "Large fault")).html(),
            (None, false) => Mark(Look::Warn, say!(v, "Đang mất kết nối", "Still away")).html(),
        },
        body: html!("<section class=\"card\">{}</section>", table(&heads.each_ref().map(String::as_str), rows, "")),
        ..Page::default()
    }))
}

/// One device in the report.
struct Entry {
    id: i64,
    name: String,
    site: String,
    zone: String,
    m: Month,
}

struct Report {
    back: u32,
    /// "2026-12"
    month: String,
    from: i64,
    until: i64,
    all: Vec<Entry>,
    /// Devices of the list that were never measured in this month.
    without: usize,
}

fn chosen(v: &Visit) -> Result<Report> {
    let back = v.sent.get("back").parse::<u32>().unwrap_or(0).min(MONTHS - 1);
    let from = month_start(v.now, back);
    let until = if back == 0 { v.now } else { month_start(v.now, back - 1) };
    let park = Park::load(v.db)?;
    let names = names(v)?;
    let measured = month(v.db, from, until)?;
    let zones: HashMap<i64, (&str, &str)> =
        park.zones.iter().map(|z| (z.id, (park.sites.iter().find(|s| s.id == z.site).map_or("", |s| s.name.as_str()), z.name.as_str()))).collect();
    let words = fold(v.sent.get("q"));
    let fits = |e: &Entry| {
        let text = fold(&format!("{} {} {}", e.name, e.zone, e.site));
        words.split(' ').all(|w| text.contains(w))
    };
    let mut without = 0;
    let mut all = Vec::new();
    for a in &park.assets {
        let (site, zone) = zones[&a.zone];
        let m = measured.get(&a.id).copied();
        let e = Entry { id: a.id, name: names[&a.id].clone(), site: site.into(), zone: zone.into(), m: m.unwrap_or_default() };
        if fits(&e) {
            if m.is_some() { all.push(e) } else { without += 1 }
        }
    }
    // The worst first.
    all.sort_by(|a, b| a.m.share().unwrap_or(1.0).total_cmp(&b.m.share().unwrap_or(1.0)).then_with(|| a.name.cmp(&b.name)));
    Ok(Report { back, month: text::local(from).format("%Y-%m").to_string(), from, until, all, without })
}

pub fn percent(v: &Visit, m: Month) -> String {
    m.share().map_or_else(|| "–".into(), |s| v.lang.percent(s))
}

/// How often a device was lost. One that comes and goes needs another repair than one that is away for long.
fn times(v: &Visit, n: i64) -> Html {
    if n < OFTEN {
        return plain(&n.to_string());
    }
    html!("{} {}", n, Mark(Look::Warn, say!(v, "Chập chờn", "Unstable")).html())
}

fn report(v: &Visit) -> Result<Answer> {
    let (r, goal) = (chosen(v)?, target(v)?);
    let total = r.all.iter().fold(Month::default(), |a, e| a.add(e.m));
    let good = |m: Month| m.share().is_some_and(|s| s >= goal);
    let state = |m: Month| if good(m) { Mark(Look::Good, percent(v, m)) } else { Mark(Look::Bad, percent(v, m)) }.html();
    let mut zones: Vec<((String, String), Month, usize)> = Vec::new();
    for e in &r.all {
        let key = (e.site.clone(), e.zone.clone());
        match zones.iter_mut().find(|z| z.0 == key) {
            Some(z) => {
                z.1 = z.1.add(e.m);
                z.2 += 1;
            }
            None => zones.push((key, e.m, 1)),
        }
    }
    zones.sort_by(|a, b| a.1.share().unwrap_or(1.0).total_cmp(&b.1.share().unwrap_or(1.0)).then_with(|| a.0.cmp(&b.0)));
    let of_zones = zones
        .iter()
        .map(|((site, zone), m, n)| {
            row(&[
                two(plain(zone), site),
                plain(&n.to_string()),
                state(*m),
                plain(&if m.lost > 0 { v.lang.span(m.lost) } else { "–".into() }),
                plain(&m.losses.to_string()),
            ])
        })
        .collect();
    let length = (r.until - r.from).max(1);
    let of_devices = r
        .all
        .iter()
        .map(|e| {
            row(&[
                two(device_link(e.id, &e.name), &format!("{}, {}", e.zone, e.site)),
                state(e.m),
                plain(&if e.m.lost > 0 { v.lang.span(e.m.lost) } else { "–".into() }),
                times(v, e.m.losses),
                plain(&v.lang.percent((e.m.measured as f64 / length as f64).min(1.0))),
            ])
        })
        .collect();
    let months: Vec<(String, String)> = (0..MONTHS).map(|b| (b.to_string(), text::local(month_start(v.now, b)).format("%m/%Y").to_string())).collect();
    let find = html!(
        "<form method=\"get\" class=\"inline\"><div>{}</div><div>{}</div>{}</form>",
        choice("back", &say!(v, "Tháng", "Month"), &r.back.to_string(), months.iter().map(|(k, t)| (k.clone(), t.as_str()))),
        field("q", &say!(v, "Tìm thiết bị hoặc nơi", "Find a device or a place"), v.sent.get("q"), ""),
        button(&say!(v, "Xem", "Show"), false)
    );
    let (n, met) = (r.all.len(), r.all.iter().filter(|e| good(e.m)).count());
    let aim = v.lang.percent(goal);
    let mut sub = if n == 0 {
        say!(v, "Tháng này chưa có số liệu.", "There is no data for this month.")
    } else {
        let share = percent(v, total);
        say!(
            v,
            "{share} thời gian có kết nối, mục tiêu {aim}. {met} trên {n} thiết bị đạt mục tiêu.",
            "Connected {share} of the time, target {aim}. {met} of {n} devices meet it."
        )
    };
    if r.without > 0 && n > 0 {
        let k = devices(v, r.without as i64);
        sub += &say!(v, " {k} không có số liệu trong tháng.", " {k} without data in this month.");
    }
    let heads = [
        say!(v, "Khu vực", "Area"),
        say!(v, "Thiết bị", "Devices"),
        say!(v, "Sẵn sàng", "Available"),
        say!(v, "Mất kết nối", "Without connection"),
        say!(v, "Số lần", "Times"),
    ];
    let heads2 = [
        say!(v, "Thiết bị", "Device"),
        say!(v, "Sẵn sàng", "Available"),
        say!(v, "Mất kết nối", "Without connection"),
        say!(v, "Số lần", "Times"),
        say!(v, "Thời gian có đo", "Time measured"),
    ];
    let nothing = say!(v, "Chưa có số liệu.", "No data yet.");
    let mut body = html!("<section class=\"card\">{}</section>", find);
    body.push(card(&say!(v, "Theo khu vực", "By area"), table(&heads.each_ref().map(String::as_str), of_zones, &nothing)));
    body.push(card(&say!(v, "Theo thiết bị", "By device"), table(&heads2.each_ref().map(String::as_str), of_devices, &nothing)));
    body.push(html!(
        "<p class=\"sub\">{}</p>",
        say!(
            v,
            "Chỉ tính thời gian có đo: không tính lúc bảo trì, lúc tạm dừng và lúc phần mềm không chạy.",
            "Only the time that was measured counts: not maintenance, not a pause, and not the time in which the software did not run."
        )
    ));
    let again = query(&[("back", &r.back.to_string()), ("q", v.sent.get("q"))]);
    Ok(Answer::Page(Page {
        title: say!(v, "Báo cáo sẵn sàng", "Availability"),
        sub: plain(&sub),
        right: link_button(&format!("/monitor/export?{again}"), &say!(v, "Xuất báo cáo", "Export the report")),
        body,
        ..Page::default()
    }))
}

fn export(v: &Visit) -> Result<Answer> {
    let (r, goal) = (chosen(v)?, target(v)?);
    let mut out = String::from("\u{feff}");
    out += &text::csv_line(
        &v.lang
            .pick((
                "Tháng|Thiết bị|Khu vực|Nơi|Sẵn sàng %|Mất kết nối phút|Số lần|Giờ có đo|Đạt mục tiêu",
                "Month|Device|Area|Site|Available %|Minutes without connection|Times|Hours measured|Meets the target",
            ))
            .split('|')
            .collect::<Vec<_>>(),
    );
    for e in &r.all {
        let share = e.m.share().unwrap_or(1.0);
        out += &text::csv_line(&[
            &r.month,
            &e.name,
            &e.zone,
            &e.site,
            &format!("{:.3}", share * 100.0),
            &format!("{:.1}", e.m.lost as f64 / 60_000.0),
            &e.m.losses.to_string(),
            &format!("{:.1}", e.m.measured as f64 / HOUR as f64),
            v.lang.pick(if share >= goal { ("có", "yes") } else { ("không", "no") }),
        ]);
    }
    Ok(Answer::File { name: format!("san-sang-{}.csv", r.month), kind: "text/csv; charset=utf-8", bytes: out.into_bytes() })
}

fn for_overview(v: &Visit) -> Result<Vec<Figure>> {
    let n = Now::load(&v.c)?;
    if !n.measured() {
        return Ok(vec![]);
    }
    let (all, up) = (n.park.assets.len(), n.count(State::Ok) + n.count(State::Slow));
    let mut out = vec![Figure {
        value: format!("{up}/{all}"),
        name: say!(v, "thiết bị phản hồi", "devices respond"),
        sub: say!(v, "xem giám sát", "see monitoring"),
        link: Some("/monitor/now".into()),
    }];
    let total = month(v.db, v.now - 30 * DAY, v.now)?.into_values().fold(Month::default(), Month::add);
    if total.measured > 0 {
        let aim = v.lang.percent(target(v)?);
        out.push(Figure {
            value: percent(v, total),
            name: say!(v, "thời gian có kết nối", "of the time connected"),
            sub: say!(v, "trong 30 ngày, mục tiêu {aim}", "in 30 days, target {aim}"),
            link: Some("/monitor/report".into()),
        });
    }
    Ok(out)
}

fn marks(v: &Visit) -> Result<HashMap<i64, Mark>> {
    let n = Now::load(&v.c)?;
    Ok(n.park.assets.iter().map(|a| (a.id, mark_of(v, &n, a))).collect())
}

fn talks(v: &Visit) -> Result<Vec<Talk>> {
    let usual = db::setting_or(v.db, EVERY.0, EVERY.1)?;
    let mut out: Vec<Talk> = Park::load(v.db)?
        .assets
        .into_iter()
        .map(|a| {
            let every = a.every.unwrap_or(usual);
            let how = match asset::way(&a.address) {
                Some(asset::Way::Port { port, .. }) => format!("TCP {port}"),
                Some(asset::Way::Web { tls, port, .. }) => format!("{}, TCP {port}", if tls { "HTTPS" } else { "HTTP" }),
                _ => "ICMP echo (ping)".into(),
            };
            Talk {
                comes: false,
                to: a.address,
                how,
                every: say!(v, "{every} giây", "{every} s"),
                why: say!(v, "Thiết bị còn trả lời không", "Whether the device answers"),
            }
        })
        .collect();
    out.push(Talk {
        comes: false,
        to: say!(v, "Các địa chỉ quản trị viên ghi ở trang Tìm thiết bị", "The addresses an administrator writes on Find devices"),
        how: say!(v, "ping, TCP đúng các cổng ghi cạnh địa chỉ", "ping, TCP on just the ports written beside the address"),
        every: say!(v, "Khi quản trị viên bấm, từng địa chỉ một, cách 1 giây", "When an administrator asks, one after the other, 1 s apart"),
        why: say!(v, "Nhận thiết bị vào danh sách", "To take devices into the list"),
    });
    if net::ranges_on(v.db)? {
        out.push(Talk {
            comes: false,
            to: say!(v, "Cả dải địa chỉ quản trị viên ghi", "Whole ranges an administrator writes"),
            how: format!("ping, TCP {}", crate::find::PORTS.map(|p| p.to_string()).join(", ")),
            every: say!(v, "Khi quản trị viên bấm", "When an administrator asks"),
            why: say!(v, "Tìm thiết bị chưa có trong danh sách", "To find devices that are not in the list"),
        });
    }
    Ok(out)
}

fn facts(v: &Visit) -> Result<Vec<Fact>> {
    let park = Park::load(v.db)?;
    let every = db::setting_or(v.db, EVERY.0, EVERY.1)?;
    let of = |start: &[&str]| park.assets.iter().filter(|a| start.iter().any(|s| a.address.starts_with(s))).count();
    let (ports, sites) = (of(&["tcp://"]), of(&["http://", "https://"]));
    let pings = park.assets.len() - ports - sites;
    Ok(vec![
        Fact {
            goes_out: true,
            what: say!(v, "Hỏi các thiết bị", "Asking the devices"),
            text: say!(
                v,
                "Mỗi {every} giây: {pings} thiết bị bằng ping, {ports} bằng cổng, {sites} bằng trang web. Không đăng nhập vào thiết bị nào và không gửi mật khẩu.",
                "Every {every} seconds: {pings} by ping, {ports} by port, {sites} by web page. It signs in to no device and sends no password."
            ),
        },
        Fact {
            goes_out: false,
            what: say!(v, "Số liệu giám sát", "Figures of the monitoring"),
            text: say!(v, "Từng phút trong 14 ngày, từng giờ trong 13 tháng.", "Every minute for 14 days, every hour for 13 months."),
        },
    ])
}

fn about(v: &Visit, device: i64) -> Result<Vec<Line>> {
    let n = Now::load(&v.c)?;
    let kind = say!(v, "Giám sát", "Monitoring");
    let mut out = Vec::new();
    if let Some(a) = n.park.assets.iter().find(|a| a.id == device) {
        let m = month(v.db, v.now - 30 * DAY, v.now)?.get(&device).copied().unwrap_or_default();
        let share = percent(v, m);
        out.push(Line {
            kind: kind.clone(),
            text: n.state[&device].ms.map_or_else(
                || [mark_of(v, &n, a).1, reason(v, &n.state[&device].why)].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(": "),
                |ms| {
                    let ms = v.lang.num(ms, 0);
                    say!(v, "Phản hồi trong {ms} ms", "Responds in {ms} ms")
                },
            ),
            sub: if m.measured > 0 { say!(v, "có kết nối {share} trong 30 ngày", "connected {share} of 30 days") } else { String::new() },
            link: None,
            mark: Some(mark_of(v, &n, a)),
        });
    }
    out.push(Line {
        kind: kind.clone(),
        text: say!(v, "Biểu đồ và mọi lần mất kết nối", "Chart and every loss of connection"),
        sub: String::new(),
        link: Some(format!("/monitor/device/{device}")),
        mark: None,
    });
    let losses: Vec<(i64, i64, Option<i64>)> =
        v.db.prepare_cached("SELECT fault,began,ended FROM monitor_loss WHERE asset=?1 ORDER BY began DESC LIMIT 5")?
            .query_map([device], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<base::rusqlite::Result<_>>()?;
    for (fault, began, ended) in losses {
        let lasted = v.lang.span(ended.unwrap_or(v.now) - began);
        out.push(Line {
            kind: kind.clone(),
            text: say!(v, "Mất kết nối {lasted}", "No connection for {lasted}"),
            sub: moment(v, began),
            link: Some(format!("/monitor/fault/{fault}")),
            mark: ended.is_none().then(|| word(v, State::Bad)),
        });
    }
    Ok(out)
}

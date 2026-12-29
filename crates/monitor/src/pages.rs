//! The wall pages of monitoring. They carry the names of buildings and areas and counts, never a device or an address.

use crate::{
    EVERY, TARGET,
    figures::{self, Fault, Mark, Now, Reach},
};
use base::{
    Ctx, DAY, HOUR, Lang, MINUTE, Result, SECOND, Value,
    asset::{Asset, Site, in_front},
    db, json, say,
    text::day_start,
    wall::{Fig, Scene, Steps, Today, Tone},
};
use std::collections::{BTreeSet, HashMap};

pub const INFRA: (&str, &str) = ("Hạ tầng", "Infrastructure");
pub const LINKS: (&str, &str) = ("Đường kết nối", "Connections");
pub const STABLE: (&str, &str) = ("Độ ổn định, 7 ngày", "Stability, 7 days");
const DEVICE: (&str, &str) = ("thiết bị", "device");

/// Buildings on one page, areas of a building, marks of an area.
const SITES: usize = 3;
const ROWS: usize = 3;
const MARKS: usize = 14;

/// How old a measurement may be.
pub fn patience(c: &Ctx) -> Result<i64> {
    Ok(3 * db::setting_or(c.db, EVERY.0, EVERY.1)?.clamp(5, 300) * SECOND + 5 * SECOND)
}

pub fn seen(c: &Ctx) -> Result<Option<(i64, i64)>> {
    let last: Option<i64> =
        c.db.query_row("SELECT MAX(s.last_at) FROM monitor_state s JOIN base_asset a ON a.id=s.asset AND a.removed IS NULL", [], |r| r.get(0))?;
    // States that were kept over a restart, but not one answer since: their age counts from the restart.
    let last = match last {
        Some(at) => Some(at),
        None => c.db.query_row("SELECT MAX(began) FROM monitor_run WHERE EXISTS(SELECT 1 FROM monitor_state WHERE up IS NOT NULL)", [], |r| r.get(0))?,
    };
    let limit = patience(c)?;
    Ok(last.map(|at| (at, limit)))
}

/// What to say when there is nothing to show yet.
fn not_yet(c: &Ctx, n: &Now, name: (&str, &str)) -> Option<Scene> {
    let place = c.lang.pick(name);
    if n.park.assets.is_empty() {
        return Some(match c.lang {
            Lang::Vi => {
                Scene::empty(place, "Sẵn sàng", "Đang chờ thiết bị đầu tiên.", "Thêm thiết bị đầu tiên trên máy tính, ở mục Tài sản. Màn hình này tự cập nhật.")
            }
            Lang::En => {
                Scene::empty(place, "Ready", "Waiting for the first device.", "Add the first device on a PC, under Assets. This screen updates by itself.")
            }
        });
    }
    (!n.measured()).then(|| no_data(c, name))
}

fn no_data(c: &Ctx, name: (&str, &str)) -> Scene {
    let place = c.lang.pick(name);
    match c.lang {
        Lang::Vi => Scene::empty(place, "Chưa nhận được số liệu", "Số liệu sẽ tự hiện trên màn\u{a0}hình.", "Máy chủ chưa gửi kết quả đo nào."),
        Lang::En => Scene::empty(place, "No data yet", "The screen starts by itself with the first data.", "The server has not sent a result yet."),
    }
}

struct Row<'a> {
    name: String,
    zones: Vec<i64>,
    assets: Vec<&'a Asset>,
    slow: bool,
}

struct Building<'a> {
    site: &'a Site,
    rows: Vec<Row<'a>>,
    slow: Option<i64>,
    bad: usize,
}

/// The buildings that have devices; with more than one page of them, those in trouble come first.
fn buildings<'a>(c: &Ctx, n: &'a Now) -> Vec<Building<'a>> {
    let mut all: Vec<Building> = n
        .park
        .sites
        .iter()
        .filter_map(|site| {
            let mut rows: Vec<Row> = n
                .park
                .zones
                .iter()
                .filter(|z| z.site == site.id)
                .filter_map(|z| {
                    let assets: Vec<&Asset> = n.park.assets.iter().filter(|a| a.zone == z.id).collect();
                    (!assets.is_empty()).then(|| Row { name: z.name.clone(), zones: vec![z.id], assets, slow: n.zone_slow(z.id).is_some() })
                })
                .collect();
            if rows.is_empty() {
                return None;
            }
            let slow = rows.iter().filter_map(|r| n.zone_slow(r.zones[0])).min();
            let bad = rows.iter().flat_map(|r| &r.assets).filter(|a| n.mark(a) == Mark::Bad).count();
            if rows.len() > ROWS {
                rows.sort_by_key(|r| std::cmp::Reverse((r.assets.iter().any(|a| n.mark(a) == Mark::Bad), r.slow)));
                let rest = rows.split_off(ROWS - 1);
                let count = rest.len();
                rows.push(Row {
                    name: say!(c, "{count} khu vực khác", "{count} other areas"),
                    slow: rest.iter().any(|r| r.slow),
                    zones: rest.iter().flat_map(|r| r.zones.clone()).collect(),
                    assets: rest.into_iter().flat_map(|r| r.assets).collect(),
                });
            }
            Some(Building { site, rows, slow, bad })
        })
        .collect();
    if all.len() > SITES {
        all.sort_by_key(|b| std::cmp::Reverse((b.bad > 0, b.slow.is_some())));
    }
    all
}

/// One mark a device; a large area shows its troubled devices and a number for the rest.
fn marks(n: &Now, row: &Row) -> Value {
    let mut all: Vec<Mark> = row
        .assets
        .iter()
        .map(|a| match n.mark(a) {
            Mark::Slow if !row.slow => Mark::Ok,
            m => m,
        })
        .collect();
    let count = all.len();
    if count > MARKS {
        all.sort_by_key(|m| std::cmp::Reverse(*m));
        // The number takes the room of two marks.
        all.truncate(MARKS - 2);
    }
    json!({"marks": all.iter().map(|m| m.class()).collect::<Vec<_>>(), "rest": count - all.len()})
}

fn part_of(c: &Ctx, name: (&str, &str), i: usize, all: usize) -> String {
    let name = c.lang.pick(name);
    if all <= SITES {
        return name.into();
    }
    let (from, to) = (i * SITES + 1, ((i + 1) * SITES).min(all));
    let name = name.split(',').next().unwrap_or(name);
    if from == to {
        say!(c, "{name}, tòa nhà {from} trong {all}", "{name}, building {from} of {all}")
    } else {
        say!(c, "{name}, tòa nhà {from} đến {to} trong {all}", "{name}, buildings {from} to {to} of {all}")
    }
}

/// State of the whole infrastructure in words; the same on every page that speaks of it.
struct Verdict {
    tone: Tone,
    say: String,
    more: Vec<String>,
}

fn verdict(c: &Ctx, n: &Now, all: &[Building]) -> Result<Verdict> {
    let open = figures::open_faults(c.db)?;
    let bad = n.count(Mark::Bad);
    if bad > 0 {
        let devices = c.lang.count(bad as i64, DEVICE);
        let tone = if open.iter().any(|f| f.major) { Tone::Bad } else { Tone::Warn };
        let mut more: Vec<String> = open
            .iter()
            .take(2)
            .map(|f| {
                let (place, at) = (&f.place, c.lang.clock(f.began, c.now));
                say!(c, "{place}, từ {at}.", "{place}, since {at}.")
            })
            .collect();
        if open.len() > 2 {
            let rest = open.len() - 2;
            more.push(say!(c, "Và {rest} nơi khác.", "And {rest} more places."));
        }
        return Ok(Verdict { tone, say: say!(c, "{devices} không phản hồi", "{devices} not responding"), more });
    }
    let slow: Vec<&Building> = all.iter().filter(|b| b.slow.is_some()).collect();
    if let Some(first) = slow.iter().filter_map(|b| b.slow).min() {
        let at = c.lang.clock(first, c.now);
        let say = match slow[..] {
            [one] => {
                let name = &one.site.name;
                say!(c, "{name} phản hồi chậm", "{name} responds slowly")
            }
            _ => {
                let count = slow.len();
                say!(c, "{count} tòa nhà phản hồi chậm", "{count} buildings respond slowly")
            }
        };
        return Ok(Verdict {
            tone: Tone::Warn,
            say,
            more: vec![say!(
                c,
                "Chậm hơn mức bình thường từ {at}. Chưa có thiết bị nào mất kết nối.",
                "Slower than usual since {at}. No device has lost its connection."
            )],
        });
    }
    // No silent device, but a fault that nobody has ended: that is not good news yet.
    if let Some(f) = open.first() {
        let (place, at) = (&f.place, c.lang.clock(f.began, c.now));
        return Ok(Verdict {
            tone: Tone::Warn,
            say: say!(c, "Một sự cố chưa rõ đã hết", "One fault may still be open"),
            more: vec![say!(c, "{place}, từ {at}.", "{place}, since {at}.")],
        });
    }
    Ok(Verdict { tone: Tone::Ok, say: say!(c, "Không có sự cố", "No faults"), more: vec![] })
}

fn answering(c: &Ctx, n: &Now) -> Fig {
    let (maint, wait) = (n.count(Mark::Maint), n.count(Mark::Wait));
    let total = n.park.assets.len();
    let up = n.count(Mark::Ok) + n.count(Mark::Slow);
    let mut notes = Vec::new();
    if maint > 0 {
        notes.push(say!(c, "{maint}\u{a0}đang\u{a0}bảo\u{a0}trì", "{maint}\u{a0}in\u{a0}maintenance"));
    }
    if wait > 0 {
        notes.push(say!(c, "{wait}\u{a0}chờ\u{a0}đo", "{wait}\u{a0}not\u{a0}measured\u{a0}yet"));
    }
    let mut text = vec![say!(c, "thiết bị phản hồi", "devices respond")];
    if !notes.is_empty() {
        text[0].push(',');
        text.push(notes.join(", "));
    }
    Fig { n: c.lang.num(up as f64, 0), of: c.lang.num(total as f64, 0), text }
}

fn ms(c: &Ctx, v: Option<f64>) -> Value {
    json!(v.map(|v| c.lang.num(v, if v < 100.0 { 1 } else { 0 })))
}

/// Losses of a day, one entry a day for the last seven, today last. Nothing for a day without measuring.
fn days(c: &Ctx, faults: &[Fault], of: impl Fn(&Fault) -> bool) -> Result<Vec<Option<usize>>> {
    let runs = figures::runs(c.db, day_start(c.now, 6), c.now)?;
    Ok((0..7)
        .rev()
        .map(|back| {
            let (from, until) = (day_start(c.now, back), if back == 0 { c.now } else { day_start(c.now, back - 1) });
            runs.iter().any(|&(a, b)| a < until && b >= from).then(|| faults.iter().filter(|f| f.began >= from && f.began < until && of(f)).count())
        })
        .collect())
}

pub fn infra(c: &Ctx) -> Result<Vec<Scene>> {
    let n = Now::load(c)?;
    if let Some(s) = not_yet(c, &n, INFRA) {
        return Ok(vec![s]);
    }
    const POINTS: i64 = 61;
    let (all, curves) = (buildings(c, &n), figures::curves(c, POINTS)?);
    let v = verdict(c, &n, &all)?;
    let faults = figures::faults(c.db, day_start(c.now, 6), c.now + 1)?;
    let last = faults.last().map(|f| {
        let (at, span) = (c.lang.clock(f.began, c.now), f.ended.map(|e| c.lang.span(e - f.began)));
        match span {
            Some(s) => say!(c, "gần nhất {at}, {s}", "last {at}, {s}"),
            None => say!(c, "gần nhất {at}, chưa xong", "last {at}, still open"),
        }
    });
    let week = json!({"title": say!(c, "Mất kết nối, 7 ngày", "Losses, 7 days"), "days": days(c, &faults, |_| true)?, "last": last.unwrap_or_else(|| say!(c, "chưa có lần nào", "none so far"))});
    // One scale for the buildings side by side on a page, so that their curves can be compared: above nearly all values of
    // the hour and above the last one; a single peak does not press the curves flat.
    let scale = |some: &[Building]| {
        let high = some
            .iter()
            .filter_map(|b| {
                let mut known: Vec<f64> = curves.get(&b.site.id)?.iter().flatten().copied().collect();
                let last = *known.last()?;
                known.sort_by(f64::total_cmp);
                Some(known[(known.len() * 95 / 100).min(known.len() - 1)].max(last))
            })
            .fold(0.0, f64::max);
        [10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0].into_iter().find(|m| *m >= high).unwrap_or(2000.0)
    };
    let draw = |b: &Building, mark: f64| {
        let assets: Vec<&Asset> = b.rows.iter().flat_map(|r| r.assets.iter().copied()).collect();
        let points = curves.get(&b.site.id).cloned().unwrap_or_else(|| vec![None; POINTS as usize]);
        json!({
            "name": b.site.name, "slow": b.slow.is_some(), "all": assets.len(),
            "up": assets.iter().filter(|a| matches!(n.mark(a), Mark::Ok | Mark::Slow)).count(),
            "ms": ms(c, n.ms(assets.iter().copied())), "label": say!(c, "phản hồi, 1 giờ", "response, 1 hour"),
            "rows": b.rows.iter().map(|r| json!({"name": r.name, "dots": marks(&n, r)})).collect::<Vec<_>>(),
            "curve": {"points": points, "mark": mark, "text": say!(c, "{mark} ms", "{mark} ms"), "from": c.now - c.now.rem_euclid(MINUTE)},
        })
    };
    let count = all.len();
    Ok(all
        .chunks(SITES)
        .enumerate()
        .map(|(i, some)| Scene {
            kind: "infra",
            place: part_of(c, INFRA, i, count),
            tone: v.tone,
            say: v.say.clone(),
            more: v.more.clone(),
            fig: Some(answering(c, &n)),
            d: json!({"sites": some.iter().map(|b| draw(b, scale(some))).collect::<Vec<_>>(), "week": week}),
            ..Scene::default()
        })
        .collect())
}

/// Only what people entered is drawn. A building without an entered order gets no line, and the page says so.
pub fn links(c: &Ctx) -> Result<Vec<Scene>> {
    let n = Now::load(c)?;
    if let Some(s) = not_yet(c, &n, LINKS) {
        return Ok(vec![s]);
    }
    let order: HashMap<i64, Option<i64>> = n.park.assets.iter().map(|a| (a.id, a.behind)).collect();
    let by_id = n.park.by_id();
    let mut below: HashMap<i64, Vec<&Asset>> = HashMap::new();
    for a in &n.park.assets {
        for front in in_front(&order, a.id) {
            below.entry(front).or_default().push(a);
        }
    }
    // Between: devices that others stand behind. Shared: those that serve more than one building.
    let sites_below = |id: i64| below[&id].iter().map(|a| a.site).collect::<BTreeSet<_>>();
    let mut shared: Vec<(usize, i64)> = below.keys().filter(|id| sites_below(**id).len() > 1).map(|id| (in_front(&order, *id).len(), *id)).collect();
    shared.sort_unstable();
    let all = buildings(c, &n);
    let v = verdict(c, &n, &all)?;
    let worst = |ids: &[i64]| ids.iter().map(|id| n.state[id].mark).max().unwrap_or(Mark::Ok).class();
    let depths: BTreeSet<usize> = shared.iter().map(|s| s.0).collect();
    // At most two columns in front of the buildings: the way out, and everything between it and them.
    let columns: Vec<Vec<i64>> = match depths.len() {
        0 => vec![],
        1 => vec![shared.iter().map(|s| s.1).collect()],
        _ => {
            let first = *depths.first().expect("two");
            let (a, b): (Vec<_>, Vec<_>) = shared.iter().copied().partition(|s: &(usize, i64)| s.0 == first);
            vec![a.into_iter().map(|s| s.1).collect(), b.into_iter().map(|s| s.1).collect()]
        }
    };
    let names = match columns.len() {
        2 => vec![say!(c, "Cổng ra", "Way out"), say!(c, "Lõi", "Core")],
        1 => vec![say!(c, "Lõi", "Core")],
        _ => vec![],
    };
    let column: Vec<Value> = columns.iter().zip(names).map(|(ids, name)| json!({"name": name, "mark": worst(ids)})).collect();
    let mut unknown = 0;
    let drawn: Vec<Value> = all.iter().map(|b| {
        let own: Vec<i64> = below.keys().copied().filter(|id| by_id[id].site == b.site.id && !shared.iter().any(|s| s.1 == *id)).collect();
        // The building hangs on the shared ones if any of its devices does.
        let tied = b.rows.iter().flat_map(|r| &r.assets).any(|a| in_front(&order, a.id).iter().any(|f| shared.iter().any(|s| s.1 == *f)));
        let known = !own.is_empty() || tied;
        unknown += usize::from(!known);
        json!({
            "name": b.site.name, "slow": b.slow.is_some(), "tied": tied, "known": known, "mark": if own.is_empty() { if b.slow.is_some() { "warn" } else { "" } } else { worst(&own) },
            "rows": b.rows.iter().map(|r| json!({"name": r.name, "ms": ms(c, n.ms(r.assets.iter().copied())), "slow": r.slow, "wait": say!(c, "chờ đo", "not yet"),
                "known": r.assets.iter().any(|a| !in_front(&order, a.id).is_empty()), "dots": marks(&n, r)})).collect::<Vec<_>>(),
        })
    }).collect();
    let none = unknown == all.len();
    let mut more = v.more.clone();
    more.push(if none {
        say!(c, "Chưa nhập thứ tự đường dây, nên hình không vẽ đường nối.", "The order of the lines was not entered, so no line is drawn.")
    } else if unknown > 0 {
        let of = all.len();
        say!(c, "Chưa nhập thứ tự đường dây của {unknown} trong {of} tòa nhà.", "The order of the lines is missing for {unknown} of {of} buildings.")
    } else {
        say!(c, "Thứ tự đường dây do IT nhập, không phải tự đo.", "The order of the lines was entered by IT, not measured.")
    });
    let between: Vec<Mark> = below.keys().map(|id| n.state[id].mark).filter(|m| !matches!(m, Mark::Maint | Mark::Wait)).collect();
    let fig = if none || between.is_empty() {
        answering(c, &n)
    } else {
        Fig {
            n: c.lang.num(between.iter().filter(|m| **m != Mark::Bad).count() as f64, 0),
            of: c.lang.num(between.len() as f64, 0),
            text: vec![say!(c, "thiết bị đầu nhánh phản hồi", "devices in front respond")],
        }
    };
    let say = match v.tone {
        Tone::Ok if none && n.count(Mark::Wait) > 0 => say!(c, "Các khu vực đã đo đều phản hồi", "Every measured area responds"),
        Tone::Ok if none => say!(c, "Mọi khu vực đều phản hồi", "Every area responds"),
        Tone::Ok => say!(c, "Mọi đường đều thông", "Every line is open"),
        _ => v.say.clone(),
    };
    let count = all.len();
    Ok(drawn
        .chunks(SITES)
        .enumerate()
        .map(|(i, some)| {
            // A page on which nothing is known shows the plain list, also when other buildings have an order.
            let plain = some.iter().all(|b| b["known"] == json!(false));
            Scene {
                kind: if plain { "areas" } else { "links" },
                place: part_of(c, LINKS, i, count),
                tone: v.tone,
                say: say.clone(),
                more: more.clone(),
                fig: Some(fig.clone()),
                d: json!({"columns": column, "sites": some}),
                ..Scene::default()
            }
        })
        .collect())
}

pub fn stable(c: &Ctx) -> Result<Vec<Scene>> {
    let n = Now::load(c)?;
    if let Some(s) = not_yet(c, &n, STABLE) {
        return Ok(vec![s]);
    }
    let target = db::setting_or(c.db, TARGET.0, TARGET.1)?.clamp(50.0, 100.0) / 100.0;
    let from = day_start(c.now, 6);
    let before = from - 7 * DAY;
    let (reach, earlier) = (figures::reach(c.db, from, c.now)?, figures::reach(c.db, before, from)?);
    let sum = |r: &HashMap<i64, Reach>| r.values().fold(Reach::default(), |a, b| a.add(*b));
    let Some(share) = sum(&reach).share() else {
        return Ok(vec![no_data(c, STABLE)]);
    };
    let (faults, old) = (figures::faults(c.db, from, c.now + 1)?, figures::faults(c.db, before, from)?);
    let all = buildings(c, &n);
    let of_zones =
        |zones: &[i64]| n.park.assets.iter().filter(|a| zones.contains(&a.zone)).filter_map(|a| reach.get(&a.id)).fold(Reach::default(), |a, b| a.add(*b));
    let low = share < target;
    let goal = c.lang.percent(target);
    let mut more = vec![match sum(&earlier).share() {
        Some(s) => {
            let s = c.lang.percent(s);
            say!(c, "Mục tiêu {goal}, tuần trước {s}.", "Target {goal}, the week before {s}.")
        }
        None => say!(c, "Mục tiêu {goal}.", "Target {goal}."),
    }];
    if low {
        let worst = all.iter().flat_map(|b| b.rows.iter().map(move |r| (b, r))).max_by_key(|(_, r)| of_zones(&r.zones).lost);
        if let Some((b, r)) = worst {
            let (zone, site) = (&r.name, &b.site.name);
            more.push(say!(c, "{zone}, {site} mất kết nối lâu nhất.", "{zone}, {site} was away longest."));
        }
    } else if target < 1.0 {
        let used = c.lang.num(((1.0 - share) / (1.0 - target) * 100.0).ceil(), 0);
        more.push(say!(c, "Đã dùng {used}% thời gian dừng cho phép.", "{used}% of the allowed downtime is used."));
    }
    let measured: i64 = figures::runs(c.db, from, c.now)?.iter().map(|r| r.1 - r.0).sum();
    let spans: Vec<i64> = faults.iter().filter_map(|f| f.ended.map(|e| e - f.began)).collect();
    let good = reach.values().filter(|r| r.share().is_some_and(|s| s >= target)).count();
    let count = faults.len();
    let dash = || "–".to_string();
    let figs = json!([
        {"n": count.to_string(), "text": if sum(&earlier).measured > 0 { let o = old.len(); say!(c, "lần mất kết nối, tuần trước {o}", "losses, the week before {o}") } else { say!(c, "lần mất kết nối", "losses") }},
        {"n": if count > 1 { c.lang.span(measured / count as i64) } else { dash() }, "text": say!(c, "trung bình giữa hai lần", "between two of them, on average")},
        {"n": if spans.is_empty() { dash() } else { c.lang.span(spans.iter().sum::<i64>() / spans.len() as i64) }, "text": say!(c, "để khôi phục, trung bình", "to recover, on average")},
        {"n": good.to_string(), "of": reach.len().to_string(), "text": say!(c, "thiết bị đạt mục tiêu", "devices meet the target")},
    ]);
    let head: Vec<&str> = (0..7).rev().map(|back| c.lang.weekday(day_start(c.now, back) + 12 * HOUR)).collect();
    let buildings = all.len();
    all.chunks(SITES).enumerate().map(|(i, some)| {
        let rows = some.iter().flat_map(|b| b.rows.iter().map(move |r| (b, r))).map(|(b, r)| {
            let share = of_zones(&r.zones).share();
            Ok(json!({"site": b.site.name, "name": r.name, "days": days(c, &faults, |f| f.zones.iter().any(|z| r.zones.contains(z)))?, "share": share.map_or_else(dash, |s| c.lang.percent(s))}))
        }).collect::<Result<Vec<_>>>()?;
        Ok(Scene {
            kind: "stable", place: part_of(c, STABLE, i, buildings), tone: if low { Tone::Warn } else { Tone::Ok },
            say: if low { say!(c, "Dưới mục tiêu", "Below the target") } else { say!(c, "Đạt mục tiêu", "On target") },
            more: more.clone(), fig: Some(Fig { n: c.lang.percent(share), of: String::new(), text: vec![say!(c, "thời gian có kết nối", "of the time connected")] }),
            d: json!({"title": say!(c, "Số lần mất kết nối mỗi ngày", "Losses a day"), "head": head, "rows": rows, "figs": figs}), ..Scene::default()
        })
    }).collect()
}

/// The band of the last 24 hours, half an hour a mark.
pub fn today(c: &Ctx) -> Result<Today> {
    let n = Now::load(c)?;
    if n.park.assets.is_empty() || !n.measured() {
        // Said aloud, so that a green page never hides that nothing is measured.
        return Ok(Today {
            tone: Tone::None, notes: vec![say!(c, "Hạ tầng chưa có số liệu.", "Infrastructure has no data yet.")], ..Today::default()
        });
    }
    const HALF: i64 = 30 * MINUTE;
    let from = c.now - DAY;
    let v = verdict(c, &n, &buildings(c, &n))?;
    let (faults, runs) = (figures::faults(c.db, from, c.now + 1)?, figures::runs(c.db, from, c.now)?);
    let marks: Vec<&str> = (0..48)
        .map(|i| {
            let (a, b) = (from + i * HALF, from + (i + 1) * HALF);
            if i == 47 && v.tone >= Tone::Warn {
                return if v.tone == Tone::Bad { "bad" } else { "warn" };
            }
            if faults.iter().any(|f| f.began >= a && f.began < b) {
                return "n";
            }
            if runs.iter().any(|r| r.0 < b && r.1 >= a) { "" } else { "none" }
        })
        .collect();
    let share = figures::reach(c.db, from, c.now)?.values().fold(Reach::default(), |a, b| a.add(*b)).share();
    let k = faults.len();
    let s = if k == 1 { "" } else { "es" };
    let count = say!(c, "{k} lần mất kết nối", "{k} loss{s}");
    let quiet = figures::quiet_since(c.db, c.now)?.map(|t| (c.now - t) / DAY).unwrap_or(0);
    let fig = (v.tone != Tone::Bad).then(|| match quiet {
        0 => Fig {
            n: c.lang.num((n.count(Mark::Ok) + n.count(Mark::Slow)) as f64, 0),
            of: c.lang.num(n.park.assets.len() as f64, 0),
            text: vec![say!(c, "thiết bị phản hồi", "devices respond")],
        },
        d => Fig { n: c.lang.num(d as f64, 0), of: String::new(), text: vec![say!(c, "ngày không có sự cố lớn", "days without a large fault")] },
    });
    let say = &v.say;
    Ok(Today {
        tone: v.tone,
        notes: if v.tone >= Tone::Warn { vec![format!("{say}.")] } else { vec![] },
        fig,
        bands: vec![
            json!({"kind": "day", "title": say!(c, "Hạ tầng, 24 giờ qua", "Infrastructure, 24 hours"), "note": count, "num": share.map(|s| c.lang.percent(s)), "marks": marks,
            "axis": [say!(c, "24 giờ trước", "24 hours ago"), say!(c, "12 giờ trước", "12 hours ago"), say!(c, "bây giờ", "now")]}),
        ],
    })
}

/// Large faults take the whole screen until they are over.
pub fn alarm(c: &Ctx, steps: &Steps) -> Result<Option<Scene>> {
    let large: Vec<Fault> = figures::open_faults(c.db)?.into_iter().filter(|f| f.major).collect();
    if large.is_empty() {
        return Ok(None);
    }
    let n = Now::load(c)?;
    let devices: i64 = large.iter().map(|f| f.devices).sum();
    let up = n.count(Mark::Ok) + n.count(Mark::Slow);
    let place = say!(c, "Sự cố lớn", "Large fault");
    let fig =
        Some(Fig { n: c.lang.num(devices as f64, 0), of: String::new(), text: vec![say!(c, "thiết bị không phản hồi", "devices not responding")] });
    if let [f] = &large[..] {
        let front: Option<i64> = c.db.query_row("SELECT front FROM monitor_fault WHERE id=?1", [f.id], |r| r.get(0))?;
        let everything = up == 0;
        let name = &f.place;
        let say = if everything {
            say!(c, "Không thiết bị nào phản hồi", "No device responds")
        } else {
            say!(c, "{name} mất kết nối", "{name} lost the connection")
        };
        let more = if everything {
            say!(c, "Có thể chính máy chủ giám sát đang mất mạng.", "Perhaps the monitoring server itself is cut off.")
        } else {
            match front {
                Some(_) => say!(c, "Các thiết bị này đứng sau cùng một điểm nối.", "These devices stand behind the same point."),
                None => {
                    let z = f.zones.len();
                    if z > 1 {
                        say!(c, "{z} khu vực mất kết nối cùng lúc.", "{z} areas went away together.")
                    } else {
                        say!(c, "Cả khu vực mất kết nối cùng lúc.", "The whole area went away together.")
                    }
                }
            }
        };
        let behind = f.devices - 1;
        let shape = match front {
            Some(_) if behind > 0 => {
                json!({"front": true, "behind": behind.min(8), "rest": (behind - 8).max(0), "text": say!(c, "1 thiết bị đầu nhánh, {behind} thiết bị phía sau", "1 device in front, {behind} behind it")})
            }
            _ => {
                let count = c.lang.count(f.devices, DEVICE);
                json!({"front": false, "behind": f.devices.min(10), "rest": (f.devices - 10).max(0), "text": say!(c, "{count}, chưa rõ điểm hỏng", "{count}, the broken point is not known")})
            }
        };
        let hour: Vec<bool> = (0..60).map(|i| c.now - (59 - i) * MINUTE > f.began).collect();
        let mut all = vec![json!({"text": say!(c, "Phát hiện", "Detected"), "at": c.lang.clock(f.began, c.now), "state": "done"})];
        all.extend(steps(&format!("fault:{}", f.id)).into_iter().map(|s| json!(s)));
        return Ok(Some(Scene {
            kind: "fault",
            place,
            tone: Tone::Bad,
            say,
            more: vec![more],
            fig,
            d: json!({"since": f.began, "lasted": say!(c, "Đã kéo dài", "Lasting"), "still": say!(c, "Vẫn phản hồi", "Still responding"), "up": up, "shape": shape, "title": if everything { say!(c, "Mọi thiết bị, 60 phút qua", "All devices, last 60 minutes") } else { say!(c, "{name}, 60 phút qua", "{name}, last 60 minutes") }, "hour": hour, "steps": all}),
            ..Scene::default()
        }));
    }
    let count = large.len();
    let mut open = 0;
    let mut list = Vec::new();
    for f in &large {
        let step = steps(&format!("fault:{}", f.id)).into_iter().next();
        open += usize::from(step.as_ref().is_some_and(|s| s.state == "now"));
        list.push(json!({"name": f.place, "since": f.began, "devices": f.devices, "word": say!(c, "thiết bị", "devices"), "step": step}));
    }
    let rest = count.saturating_sub(3);
    list.truncate(3);
    let more = if open > 0 { vec![say!(c, "{open} nơi chưa có người nhận.", "{open} not taken by anyone yet.")] } else { vec![] };
    Ok(Some(Scene {
        kind: "faults",
        place,
        tone: Tone::Bad,
        say: say!(c, "{count} nơi mất kết nối", "{count} places lost the connection"),
        more,
        fig,
        d: json!({"list": list, "rest": if rest > 0 { say!(c, "và {rest} nơi khác", "and {rest} more") } else { String::new() }}),
        ..Scene::default()
    }))
}

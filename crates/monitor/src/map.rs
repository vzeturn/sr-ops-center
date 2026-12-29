//! The map of the network: which device stands behind which, and where a loss begins.

use crate::{
    desk::{device_link, devices, names, places, word},
    figures::{Mark as State, Now},
};
use base::{Result, asset::Asset, desk::*, html, html::Html, say};
use std::collections::{HashMap, HashSet};

/// Below this many levels the devices are only listed. No network is that deep, but a list that was typed in may be.
const DEEPEST: usize = 12;
/// So many levels are always open; a deeper one opens by itself when something is wrong in it.
const OPEN: usize = 2;
/// A group of more devices than this is closed while all is well.
const MANY: usize = 12;

#[derive(Clone, Copy, Default)]
struct Below {
    all: i64,
    lost: i64,
    wrong: bool,
}

struct Map<'a> {
    v: &'a Visit<'a>,
    now: &'a Now,
    names: HashMap<i64, String>,
    places: HashMap<i64, String>,
    /// Devices that stand directly behind this one, by name.
    next: HashMap<i64, Vec<&'a Asset>>,
    below: HashMap<i64, Below>,
    /// Lost, and one in front of it is lost too: the fault is not here.
    cut_off: HashSet<i64>,
    /// Those of the tree that are on this page.
    shown: HashSet<i64>,
    /// Nothing stands in front of these, but something behind them.
    first: Vec<&'a Asset>,
    /// Nothing in front, nothing behind.
    alone: Vec<&'a Asset>,
}

impl<'a> Map<'a> {
    /// The map of one building with all that stands in front of it, or of everything.
    fn new(v: &'a Visit<'a>, now: &'a Now, site: Option<i64>) -> Result<Self> {
        let names = names(v)?;
        let mut all: Vec<&Asset> = now.park.assets.iter().collect();
        all.sort_by_cached_key(|a| names[&a.id].to_lowercase());
        let front = |a: &Asset| a.behind.filter(|b| now.state.contains_key(b));
        let mut next = HashMap::<i64, Vec<&Asset>>::new();
        for a in &all {
            if let Some(b) = front(a) {
                next.entry(b).or_default().push(*a);
            }
        }
        let fits = |a: &Asset| site.is_none_or(|s| a.site == s);
        let lost = |id: i64| now.state[&id].mark == State::Bad;
        // From the front to the back, each device after the one in front of it.
        let first: Vec<&Asset> = all.iter().copied().filter(|a| front(a).is_none() && next.contains_key(&a.id)).collect();
        let (mut row, mut after, mut at) = (first.clone(), HashSet::new(), 0);
        while let Some(a) = row.get(at).copied() {
            for b in next.get(&a.id).into_iter().flatten() {
                if lost(a.id) || after.contains(&a.id) {
                    after.insert(b.id);
                }
                row.push(*b);
            }
            at += 1;
        }
        let cut_off = after.into_iter().filter(|id| lost(*id)).collect();
        // A device that nothing leads to, because the data has a circle, stands with those that stand alone.
        let drawn: HashSet<i64> = row.iter().map(|a| a.id).collect();
        let alone = all.iter().copied().filter(|a| !drawn.contains(&a.id) && fits(a)).collect();
        // And back again: what is behind each one.
        let (mut below, mut shown) = (HashMap::<i64, Below>::new(), HashSet::new());
        for a in row.iter().rev() {
            let own = below.get(&a.id).copied().unwrap_or_default();
            if own.all == 0 && !fits(a) {
                continue;
            }
            shown.insert(a.id);
            if let Some(b) = front(a) {
                let b = below.entry(b).or_default();
                b.all += own.all + 1;
                b.lost += own.lost + i64::from(lost(a.id));
                b.wrong |= own.wrong || matches!(now.mark(a), State::Bad | State::Slow);
            }
        }
        next.values_mut().for_each(|all| all.retain(|a| shown.contains(&a.id)));
        next.retain(|_, all| !all.is_empty());
        let first = first.into_iter().filter(|a| shown.contains(&a.id)).collect();
        Ok(Map { v, now, names, places: places(&now.park), next, below, cut_off, shown, first, alone })
    }

    fn state(&self, a: &Asset) -> Html {
        match self.now.mark(a) {
            State::Ok => Html::default(),
            _ if self.cut_off.contains(&a.id) => Mark(Look::Warn, say!(self.v, "Đứng sau thiết bị mất", "Behind a lost one")).html(),
            state => word(self.v, state).html(),
        }
    }

    fn wrong(&self, a: &Asset) -> bool {
        matches!(self.now.mark(a), State::Bad | State::Slow)
    }

    /// Devices side by side, those with a fault first.
    fn list(&self, mut all: Vec<&Asset>) -> Html {
        all.sort_by_key(|a| (std::cmp::Reverse(self.now.mark(a)), self.cut_off.contains(&a.id)));
        let each = all.into_iter().map(|a| html!("<li>{} {}</li>", device_link(a.id, &self.names[&a.id]), self.state(a)));
        html!("<ul class=\"side\">{}</ul>", each.collect::<Html>())
    }

    /// All that stand behind a device, whatever the level.
    fn deep(&self, a: &Asset) -> Vec<&'a Asset> {
        let (mut out, mut seen) = (Vec::new(), HashSet::from([a.id]));
        let mut left = vec![a.id];
        while let Some(id) = left.pop() {
            for b in self.next.get(&id).into_iter().flatten().filter(|b| seen.insert(b.id)) {
                out.push(*b);
                left.push(b.id);
            }
        }
        out
    }

    fn branch(&self, a: &Asset, level: usize) -> Html {
        let title = || html!("<b>{}</b> {} <span class=\"sub\">{}", device_link(a.id, &self.names[&a.id]), self.state(a), self.places[&a.zone]);
        // On the map of one building the first device can stand here while all behind it is elsewhere.
        let (Some(below), Some(next)) = (self.below.get(&a.id), self.next.get(&a.id)) else {
            return html!(
                "<li>{}<br>{}</span></li>",
                title(),
                say!(self.v, "Các thiết bị phía sau ở tòa nhà khác", "What stands behind it is in other buildings")
            );
        };
        let mut text = devices(self.v, below.all);
        if below.lost > 0 {
            let n = below.lost;
            text += &say!(self.v, ", {n} mất kết nối", ", {n} without connection");
        }
        let inner = if level + 1 >= DEEPEST {
            self.list(self.deep(a))
        } else {
            let (more, last): (Vec<_>, Vec<_>) = next.iter().copied().partition(|b| self.next.contains_key(&b.id));
            let mut inner = if last.is_empty() { Html::default() } else { self.list(last) };
            if !more.is_empty() {
                inner.push(html!("<ul class=\"tree\">{}</ul>", more.into_iter().map(|b| self.branch(b, level + 1)).collect::<Html>()));
            }
            inner
        };
        let head = html!("{}<br>{}</span>", title(), say!(self.v, "Phía sau: {text}", "Behind it: {text}"));
        fold(level < OPEN || below.wrong, head, inner)
    }
}

fn fold(open: bool, head: Html, inner: Html) -> Html {
    if open {
        html!("<li><details open><summary>{}</summary>{}</details></li>", head, inner)
    } else {
        html!("<li><details><summary>{}</summary>{}</details></li>", head, inner)
    }
}

pub fn map(v: &Visit) -> Result<Answer> {
    let now = Now::load(&v.c)?;
    let site = v.sent.get("site").parse::<i64>().ok().filter(|id| now.park.sites.iter().any(|s| s.id == *id));
    let m = Map::new(v, &now, site)?;
    let trees: Html = m.first.iter().map(|a| m.branch(a, 0)).collect();
    let mut areas: Vec<(i64, Vec<&Asset>)> = now.park.zones.iter().map(|z| (z.id, Vec::new())).collect();
    for a in &m.alone {
        if let Some(z) = areas.iter_mut().find(|z| z.0 == a.zone) {
            z.1.push(a);
        }
    }
    let alone: Html = areas
        .into_iter()
        .filter(|(_, all)| !all.is_empty())
        .map(|(zone, all)| {
            let head = html!("<b>{}</b> <span class=\"sub\">{}</span>", m.places[&zone], devices(v, all.len() as i64));
            fold(all.len() <= MANY || all.iter().any(|a| m.wrong(a)), head, m.list(all))
        })
        .collect();

    let shown: Vec<&Asset> = now.park.assets.iter().filter(|a| m.shown.contains(&a.id)).chain(m.alone.iter().copied()).collect();
    let lost = shown.iter().filter(|a| now.mark(a) == State::Bad).count();
    let begins = shown.iter().filter(|a| now.mark(a) == State::Bad && !m.cut_off.contains(&a.id)).count();
    let n = devices(v, shown.len() as i64);
    let sub = match lost {
        _ if shown.is_empty() => say!(v, "Chưa có thiết bị nào.", "There is no device yet."),
        0 => say!(v, "{n}, không thiết bị nào mất kết nối.", "{n}, none has lost the connection."),
        _ => say!(
            v,
            "{n}, {lost} mất kết nối. Lỗi bắt đầu ở {begins} thiết bị có chữ \"Mất kết nối\".",
            "{n}, {lost} without connection. The fault begins at the {begins} marked \"No connection\"."
        ),
    };
    let mut body = Html::default();
    if now.park.sites.len() > 1 {
        let all = [(String::new(), say!(v, "Tất cả", "All"))]
            .into_iter()
            .chain(now.park.sites.iter().map(|s| (s.id.to_string(), s.name.clone())))
            .collect::<Vec<_>>();
        body.push(html!(
            "<section class=\"card\"><form method=\"get\" class=\"inline\"><div>{}</div>{}</form></section>",
            choice("site", &say!(v, "Tòa nhà", "Building"), &site.map(|s| s.to_string()).unwrap_or_default(), all.iter().map(|(k, t)| (k.clone(), t.as_str()))),
            button(&say!(v, "Xem", "Show"), false)
        ));
    }
    if !trees.is_empty() {
        body.push(card(&say!(v, "Thiết bị nào đứng sau thiết bị nào", "Which device stands behind which"), html!("<ul class=\"tree\">{}</ul>", trees)));
    }
    if !alone.is_empty() {
        let hint = say!(
            v,
            "Để nối vào sơ đồ: mở thiết bị, bấm Sửa, rồi điền ô \"Đứng sau thiết bị\". Nhiều thiết bị thì nhập danh sách từ Excel, có cột \"Phía sau\".",
            "To put one into the map: open the device, choose Change and fill in \"Stands behind\". For many, import a list from Excel with the column \"Behind\"."
        );
        body.push(card(&say!(v, "Chưa nối vào sơ đồ", "Not in the map yet"), html!("<p class=\"sub\">{}</p><ul class=\"tree\">{}</ul>", hint, alone)));
    }
    Ok(Answer::Page(Page { title: say!(v, "Sơ đồ mạng", "Network map"), sub: plain(&sub), body, ..Page::default() }))
}

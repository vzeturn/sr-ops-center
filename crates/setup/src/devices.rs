//! The devices sheet. It is taken as a whole: a device may stand behind, or run on, one that comes later.

use crate::book::{DEVICES, Line, RACKS, ROOMS, Tab};
use crate::known::{Known, name_free};
use crate::places::{change, stand};
use crate::run::{Row, Run, outcome};
use base::{Result, desk::Fields, desk::Refused, desk::refuse, park, say};
use plan::{Device, Place};
use std::collections::{HashMap, HashSet};
use std::net::IpAddr;

/// More than one address in a cell. A page ("https://…/x") or a port ("tcp://…:502") of one host is one address.
fn a_range(text: &str) -> bool {
    let page = ["http://", "https://"].iter().find_map(|s| text.strip_prefix(s)).map(|rest| rest.split('/').next().unwrap_or_default());
    let host = page.or_else(|| text.strip_prefix("tcp://")).unwrap_or(text);
    host.contains(['/', ',', ';', '*']) || text.contains(char::is_whitespace) || host.split_once('-').is_some_and(|(a, _)| a.parse::<IpAddr>().is_ok())
}

struct One<'a> {
    row: Row<'a>,
    /// The device this row is, once there is one.
    id: String,
    before: Option<Device>,
    /// An earlier import knew it by this code already.
    coded: bool,
    /// The address it has or gets; empty: it is not asked and lives in the list of the plan only.
    address: String,
}

fn fields(all: &[(&str, &str)]) -> Fields {
    Fields(all.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect())
}

fn up(code: &str) -> String {
    code.split_whitespace().collect::<Vec<_>>().join(" ").to_uppercase()
}

/// Rows of which `column` leads back to themselves.
fn circles(run: &mut Run, tab: &Tab, column: &'static str) -> HashSet<String> {
    let of: HashMap<String, (String, usize)> =
        tab.lines.iter().map(|l| (up(tab.get(l, tab.def.code)), (up(tab.get(l, column)), l.no))).filter(|(c, _)| !c.is_empty()).collect();
    let mut bad = HashSet::new();
    for (code, (_, line)) in &of {
        let mut at = code;
        for _ in 0..=of.len() {
            match of.get(at) {
                Some((next, _)) if next == code => {
                    let what = say!(
                        run.v,
                        "Đi theo cột này thì quay lại chính thiết bị {code}. Hãy bỏ vòng tròn.",
                        "Following this column leads back to {code} itself. Remove the circle."
                    );
                    run.fault(DEVICES, *line, column, what);
                    bad.insert(code.clone());
                    break;
                }
                Some((next, _)) if !next.is_empty() => at = next,
                _ => break,
            }
        }
    }
    bad
}

pub(crate) fn all(run: &mut Run, tab: &Tab) -> Result<()> {
    let mut circle = circles(run, tab, "Nối qua");
    circle.extend(circles(run, tab, "Mã máy chủ chứa"));
    let mut rows = Vec::new();
    for line in &tab.lines {
        if let Some(row) = run.gate(tab, line, &[])?
            && !circle.contains(&row.code)
        {
            rows.push(row);
        }
    }
    let mut ones = resolve(run, tab, rows)?;
    measured(run, tab, &mut ones)?;
    let mut done = Vec::new();
    for mut one in ones {
        match gear(run, &mut one) {
            Ok(()) if !one.id.is_empty() => {
                run.remember(DEVICES, &one.row.code, &one.id)?;
                done.push(one);
            }
            // The list refused it; its fault is written down.
            Ok(()) => {}
            Err(e) => run.refused(&one.row, "Tên", e)?,
        }
    }
    // Each step needs the one before it for every device: a host has to be a server before anything runs on it.
    let mut failed = HashSet::new();
    for step in [details, host] {
        for one in &done {
            if !failed.contains(&one.row.code)
                && let Err(e) = step(run, one)
            {
                failed.insert(one.row.code.clone());
                run.refused(&one.row, "Tên", e)?;
            }
        }
    }
    run.known = Known::load(run.v.db)?;
    run.many = None;
    done.retain(|o| !failed.contains(&o.row.code));
    let was = run.doc.places.clone();
    let good = placed(run, &done)?;
    for one in done.iter().zip(good).filter(|(_, good)| *good).map(|(one, _)| one) {
        let registered = match run.register(&one.row) {
            Ok(put) => put,
            Err(e) => {
                run.refused(&one.row, "Tên", e)?;
                continue;
            }
        };
        let text = |d: Option<&Device>| d.map(|d| format!("{d:?}"));
        let differs = text(one.before.as_ref()) != text(run.known.get(&one.id)) || was.get(&one.id) != run.doc.places.get(&one.id);
        run.settle(&one.row, outcome(one.before.is_none(), !one.coded || differs, registered))?;
    }
    Ok(())
}

/// Finds the device each row is: by its code from an earlier import, else by its name or address.
fn resolve<'a>(run: &mut Run, tab: &Tab, rows: Vec<Row<'a>>) -> Result<Vec<One<'a>>> {
    let mut names: HashMap<String, usize> = HashMap::new();
    for line in &tab.lines {
        let name = base::text::fold(tab.get(line, "Tên"));
        if !name.is_empty() && *names.entry(name).or_insert(line.no) != line.no {
            let what = say!(run.v, "Hai thiết bị cùng tên. Hãy cho mỗi thiết bị một tên.", "Two devices have this name. Give every device its own.");
            run.fault(DEVICES, line.no, "Tên", what);
        }
    }
    let mut claimed: HashSet<String> = HashSet::new();
    for line in &tab.lines {
        if let Some(id) = run.value(DEVICES, tab.get(line, tab.def.code))? {
            claimed.insert(id);
        }
    }
    let mut ones = Vec::new();
    for row in rows {
        if a_range(row.get("Địa chỉ")) {
            let what = say!(
                run.v,
                "Mỗi thiết bị một địa chỉ: không ghi dải, mạng con hay nhiều địa chỉ.",
                "One address per device: no range, no network, no list of addresses."
            );
            run.fault(DEVICES, row.line.no, "Địa chỉ", what);
            continue;
        }
        if let Err(e) = run.needed(&row, "Tên") {
            run.refused(&row, "Tên", e)?;
            continue;
        }
        let before = run.value(DEVICES, &row.code)?.and_then(|id| run.known.get(&id)).cloned();
        ones.push(One { row, id: String::new(), coded: before.is_some(), before, address: String::new() });
    }
    // The names of all rows come before any address: an address may have gone from one device to another.
    for by_name in [true, false] {
        for one in ones.iter_mut().filter(|o| o.before.is_none()) {
            let (name, address) = (one.row.get("Tên"), one.row.get("Địa chỉ"));
            let free = |d: &&Device| !claimed.contains(&d.id);
            let found = if by_name { run.known.named(name).find(free) } else { run.known.at(address).find(free) };
            if let Some(d) = found.cloned() {
                claimed.insert(d.id.clone());
                one.before = Some(d);
            }
        }
    }
    for one in &mut ones {
        let there = one.before.as_ref().map_or("", |d| &d.address);
        one.address = Some(one.row.get("Địa chỉ")).filter(|a| !a.is_empty()).unwrap_or(there).to_string();
        one.id = one.before.as_ref().map_or(String::new(), |d| d.id.clone());
    }
    Ok(ones)
}

/// The lines of the sheet by their code.
type Lines<'t> = HashMap<String, &'t Line>;

/// The name of the nearest device in front that is asked itself: one without an address cannot be a step.
fn front(run: &Run, tab: &Tab, lines: &Lines, code: &str) -> Result<Option<String>> {
    let mut at = up(code);
    for _ in 0..=lines.len() {
        let line = lines.get(&at);
        let device = run.value(DEVICES, &at)?.and_then(|id| run.known.get(&id));
        let name = line.map(|l| tab.get(l, "Tên")).filter(|n| !n.is_empty()).or_else(|| device.map(|d| d.name.as_str()));
        let address = line.map(|l| tab.get(l, "Địa chỉ")).filter(|a| !a.is_empty()).or_else(|| device.map(|d| d.address.as_str()));
        match (name, address, line) {
            (Some(name), Some(address), _) if !address.is_empty() => return Ok(Some(name.to_string())),
            (Some(_), _, Some(l)) if !tab.get(l, "Nối qua").is_empty() => at = up(tab.get(l, "Nối qua")),
            (Some(_), ..) => return Ok(None),
            (None, ..) => {
                return Err(refuse(
                    format!("Nối qua: không có mã {at} ở trang Thiết bị, cả trong tệp này lẫn ở lần nhập trước."),
                    format!("Nối qua: there is no code {at} on the devices sheet, neither in this file nor imported before."),
                ));
            }
        }
    }
    Ok(None)
}

/// A new name in the file is given first: what comes after knows a device by its name.
fn rename(run: &mut Run, one: &One) -> Result<()> {
    let name = one.row.get("Tên");
    let Some(d) = one.before.as_ref().filter(|d| d.name != name) else { return Ok(()) };
    name_free(run, &d.id, name)?;
    plan::save(run.v.db, run.v.now, &run.v.who.name, &fields(&[("id", &d.id), ("name", name)]))?;
    run.known.read(run.v.db, &d.id)
}

/// The devices that are asked go through the take-over of a list, as one: names in front are found in any order.
fn measured(run: &mut Run, tab: &Tab, ones: &mut Vec<One>) -> Result<()> {
    let mut lines = Lines::new();
    for line in &tab.lines {
        lines.entry(up(tab.get(line, tab.def.code))).or_insert(line);
    }
    let mut list = park::List::default();
    let mut refused = HashSet::new();
    for one in ones.iter().filter(|o| !o.address.is_empty()) {
        let (column, done) = match park_row(run, tab, &lines, one) {
            Ok(row) => ("Tên", rename(run, one).map(|()| row)),
            Err(e) => ("Nối qua", Err(e)),
        };
        match done {
            Ok(row) => list.rows.push(row),
            Err(e) => {
                refused.insert(one.row.line.no);
                run.refused(&one.row, column, e)?;
            }
        }
    }
    if !list.rows.is_empty() {
        let out = park::take(run.v.db, run.v.now, &run.v.who.name, list)?;
        for note in out.left.iter().chain(&out.partly) {
            let what = run.v.lang.pick((&note.why.0, &note.why.1)).to_string();
            run.fault(DEVICES, note.line, "Địa chỉ", what);
        }
        refused.extend(out.left.iter().map(|n| n.line));
        run.known = Known::load(run.v.db)?;
        for one in ones.iter_mut().filter(|o| !o.address.is_empty() && !refused.contains(&o.row.line.no)) {
            if let Some(d) = run.known.named(one.row.get("Tên")).find(|d| !d.address.is_empty()) {
                one.id = d.id.clone();
            }
        }
    }
    ones.retain(|o| !refused.contains(&o.row.line.no));
    Ok(())
}

fn park_row(run: &mut Run, tab: &Tab, lines: &Lines, one: &One) -> Result<park::Row> {
    let row = &one.row;
    let mut site = None;
    let mut zone = None;
    let room = match (row.get("Mã phòng"), row.get("Mã tủ rack")) {
        ("", _) => None,
        _ => run.look(row, "Mã phòng", ROOMS)?,
    };
    if let Some(room) = room {
        for b in &run.doc.buildings {
            if let Some(r) = b.floors.iter().flat_map(|f| &f.rooms).find(|r| r.id == room) {
                (site, zone) = (Some(b.name.clone()), Some(r.name.clone()));
            }
        }
    }
    let every = run.number(row, "Hỏi mỗi (giây)", 5.0, 3600.0)?.map(|n| Some(n as i64));
    let misses = run.number(row, "Số lần hỏng", 1.0, 20.0)?.map(|n| Some(n as i64));
    let behind = match row.get("Nối qua") {
        "" => None,
        code => front(run, tab, lines, code)?,
    };
    Ok(park::Row {
        line: row.line.no,
        name: row.get("Tên").to_string(),
        address: one.address.clone(),
        site,
        zone,
        kind: None,
        owner: Some(run.person(row.get("Người phụ trách"))?).filter(|o| !o.is_empty()),
        note: Some(row.get("Ghi chú").to_string()).filter(|n| !n.is_empty()),
        behind,
        critical: run.yes(row, "Quan trọng")?,
        every,
        misses,
        paused: run.yes(row, "Tạm dừng")?,
        was_paused: false,
    })
}

/// A device without an address is kept in the list of the plan.
fn gear(run: &mut Run, one: &mut One) -> Result<()> {
    if !one.address.is_empty() {
        return Ok(());
    }
    rename(run, one)?;
    let row = &one.row;
    let owner = run.person(row.get("Người phụ trách"))?;
    let mut send = vec![("id", one.id.as_str()), ("name", row.get("Tên"))];
    if !owner.is_empty() {
        send.push(("owner", &owner));
    }
    if !row.get("Ghi chú").is_empty() {
        send.push(("note", row.get("Ghi chú")));
    }
    one.id = plan::save(run.v.db, run.v.now, &run.v.who.name, &fields(&send))?;
    if ["Quan trọng", "Hỏi mỗi (giây)", "Số lần hỏng", "Tạm dừng", "Nối qua"].iter().any(|c| !row.get(c).is_empty()) {
        let what = say!(
            run.v,
            "Thiết bị không có địa chỉ thì không được hỏi: Quan trọng, nhịp hỏi, Tạm dừng và Nối qua không dùng.",
            "A device without an address is not asked: importance, pace, pause and what it stands behind are not used."
        );
        run.warn(row, "Địa chỉ", what);
    }
    Ok(())
}

fn details(run: &mut Run, one: &One) -> Result<()> {
    let row = &one.row;
    let kind = row.get("Loại").to_lowercase();
    let mut send = vec![("id", one.id.as_str())];
    if !kind.is_empty() {
        send.push(("type", &kind));
    }
    for (field, head) in
        [("maker", "Hãng"), ("model", "Model"), ("serial", "Số sê-ri"), ("height", "Số U chiếm"), ("virt", "Nền ảo hóa"), ("port", "Cổng nối qua")]
    {
        if !row.get(head).is_empty() {
            send.push((field, row.get(head)));
        }
    }
    if send.len() > 1 {
        plan::save(run.v.db, run.v.now, &run.v.who.name, &fields(&send))?;
    }
    Ok(())
}

fn host(run: &mut Run, one: &One) -> Result<()> {
    if one.row.get("Mã máy chủ chứa").is_empty() {
        return Ok(());
    }
    if let Some(host) = run.look(&one.row, "Mã máy chủ chứa", DEVICES)? {
        plan::save(run.v.db, run.v.now, &run.v.who.name, &fields(&[("id", &one.id), ("host", &host)]))?;
    }
    Ok(())
}

/// Where the file puts a device.
enum Spot {
    /// The file does not say.
    Stays,
    At(Place),
    /// Its rack or room has a fault itself.
    Lost,
}

fn spot(run: &mut Run, one: &One) -> Result<Spot> {
    let row = &one.row;
    let now = run.doc.places.get(&one.id).cloned();
    if !row.get("Mã tủ rack").is_empty() {
        let Some(rack) = run.look(row, "Mã tủ rack", RACKS)? else { return Ok(Spot::Lost) };
        let u = run.number(row, "U dưới cùng", 1.0, 100.0)?.map(|n| n as i64);
        let side = Some(row.get("Mặt tủ").to_lowercase()).filter(|s| !s.is_empty());
        let here = now.as_ref().filter(|p| p.rack.as_deref() == Some(&rack));
        let (u, side) = (u.or(here.and_then(|p| p.u)), side.or(here.and_then(|p| p.side.clone())));
        return Ok(Spot::At(Place { u, side, rack: Some(rack), ..Place::default() }));
    }
    if row.get("Mã phòng").is_empty() {
        return Ok(Spot::Stays);
    }
    let (x, y) = (run.number(row, "X (m)", -10_000.0, 10_000.0)?, run.number(row, "Y (m)", -10_000.0, 10_000.0)?);
    let Some(room) = run.look(row, "Mã phòng", ROOMS)? else { return Ok(Spot::Lost) };
    // A virtual machine is where its host is.
    let place = if row.get("Loại").eq_ignore_ascii_case("vm") { None } else { stand(run, &room, now.as_ref(), x, y, None) };
    Ok(place.map_or(Spot::Stays, |p| Spot::At(p.0)))
}

/// Puts the devices on the plan. Says for each of them whether it went well.
fn placed(run: &mut Run, done: &[One]) -> Result<Vec<bool>> {
    let mut good = vec![true; done.len()];
    let mut places = Vec::new();
    for (at, one) in done.iter().enumerate() {
        match spot(run, one) {
            Ok(Spot::Stays) => {}
            Ok(Spot::At(place)) => places.push((at, place)),
            Ok(Spot::Lost) => good[at] = false,
            Err(e) => {
                good[at] = false;
                run.refused(&one.row, "Tên", e)?;
            }
        }
    }
    let mut bad = Vec::new();
    lay(run, done, &places, &mut bad)?;
    for (at, e) in bad {
        good[at] = false;
        run.refused(&done[at].row, "Tên", e)?;
    }
    Ok(good)
}

/// All places at once, as the plan looks at the whole each time. When it refuses, in halves, until each row that is wrong is found.
fn lay(run: &mut Run, done: &[One], places: &[(usize, Place)], bad: &mut Vec<(usize, base::Error)>) -> Result<()> {
    let tried = change(run, |doc| doc.places.extend(places.iter().map(|(at, place)| (done[*at].id.clone(), place.clone()))));
    match tried {
        Err(e) if e.downcast_ref::<Refused>().is_none() => Err(e),
        Err(e) if places.len() == 1 => {
            bad.push((places[0].0, e));
            Ok(())
        }
        Err(_) => {
            let (first, rest) = places.split_at(places.len() / 2);
            lay(run, done, first, bad)?;
            lay(run, done, rest, bad)
        }
        Ok(()) => Ok(()),
    }
}

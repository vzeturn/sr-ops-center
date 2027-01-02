//! The devices sheet. It is taken as a whole: a device may stand behind, or run on, one that comes later.

use crate::book::{DEVICES, RACKS, ROOMS, Tab};
use crate::places::{change, stand};
use crate::run::{Put, Row, Run, both, same_name};
use base::{Result, desk::Fields, desk::refuse, park, say};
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
    let there = plan::all(run.v.db)?;
    let mut ones = resolve(run, tab, rows, &there)?;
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
    let after = plan::all(run.v.db)?;
    for one in &done {
        if failed.contains(&one.row.code) {
            continue;
        }
        match finish(run, one, &after) {
            Ok(Some(put)) => run.settle(&one.row, put)?,
            Ok(None) => {}
            Err(e) => run.refused(&one.row, "Tên", e)?,
        }
    }
    Ok(())
}

/// Finds the device each row is: by its code from an earlier import, else by its name or address.
fn resolve<'a>(run: &mut Run, tab: &Tab, rows: Vec<Row<'a>>, there: &[Device]) -> Result<Vec<One<'a>>> {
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
        let known = run.value(DEVICES, &row.code)?;
        let address = row.get("Địa chỉ");
        if a_range(address) {
            let what = say!(
                run.v,
                "Mỗi thiết bị một địa chỉ: không ghi dải, mạng con hay nhiều địa chỉ.",
                "One address per device: no range, no network, no list of addresses."
            );
            run.fault(DEVICES, row.line.no, "Địa chỉ", what);
            continue;
        }
        let before = there
            .iter()
            .find(|d| known.as_deref() == Some(&d.id))
            .or_else(|| {
                let free = || there.iter().filter(|d| !claimed.contains(&d.id));
                free().find(|d| same_name(&d.name, row.get("Tên"))).or_else(|| free().find(|d| !address.is_empty() && d.address.eq_ignore_ascii_case(address)))
            })
            .cloned();
        if let Some(d) = &before {
            claimed.insert(d.id.clone());
        }
        let address = if address.is_empty() { before.as_ref().map_or(String::new(), |d| d.address.clone()) } else { address.to_string() };
        let id = before.as_ref().map_or(String::new(), |d| d.id.clone());
        match run.needed(&row, "Tên") {
            Ok(_) => ones.push(One { row, id, before, address }),
            Err(e) => run.refused(&row, "Tên", e)?,
        }
    }
    Ok(ones)
}

/// The name of the nearest device in front that is asked itself: one without an address cannot be a step.
fn front(run: &Run, tab: &Tab, code: &str, there: &[Device]) -> Result<Option<String>> {
    let mut at = up(code);
    for _ in 0..=tab.lines.len() {
        let line = tab.lines.iter().find(|l| up(tab.get(l, tab.def.code)) == at);
        let device = run.value(DEVICES, &at)?.and_then(|id| there.iter().find(|d| d.id == id));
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

/// The devices that are asked go through the take-over of a list, as one: names in front are found in any order.
fn measured(run: &mut Run, tab: &Tab, ones: &mut Vec<One>) -> Result<()> {
    let there = plan::all(run.v.db)?;
    let mut list = park::List::default();
    let mut refused = HashSet::new();
    for one in ones.iter().filter(|o| !o.address.is_empty()) {
        match park_row(run, tab, one, &there) {
            Ok(row) => {
                // The take-over knows a device by its name: a new name in the file is given first.
                if let Some(d) = &one.before
                    && d.name != one.row.get("Tên")
                    && let Err(e) = plan::save(run.v.db, run.v.now, &run.v.who.name, &fields(&[("id", &d.id), ("name", one.row.get("Tên"))]))
                {
                    refused.insert(one.row.line.no);
                    run.refused(&one.row, "Tên", e)?;
                    continue;
                }
                list.rows.push(row);
            }
            Err(e) => {
                refused.insert(one.row.line.no);
                run.refused(&one.row, "Nối qua", e)?;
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
        let now = plan::all(run.v.db)?;
        for one in ones.iter_mut().filter(|o| !o.address.is_empty() && !refused.contains(&o.row.line.no)) {
            if let Some(d) = now.iter().find(|d| same_name(&d.name, one.row.get("Tên")) && !d.address.is_empty()) {
                one.id = d.id.clone();
            }
        }
    }
    ones.retain(|o| !refused.contains(&o.row.line.no));
    Ok(())
}

fn park_row(run: &mut Run, tab: &Tab, one: &One, there: &[Device]) -> Result<park::Row> {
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
        code => front(run, tab, code, there)?,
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

/// Where the device stands on the plan, and what the register keeps about it.
fn finish(run: &mut Run, one: &One, after: &[Device]) -> Result<Option<Put>> {
    let row = &one.row;
    let now = run.doc.places.get(&one.id).cloned();
    let place = if !row.get("Mã tủ rack").is_empty() {
        let Some(rack) = run.look(row, "Mã tủ rack", RACKS)? else { return Ok(None) };
        let u = run.number(row, "U dưới cùng", 1.0, 100.0)?.map(|n| n as i64);
        let side = Some(row.get("Mặt tủ").to_lowercase()).filter(|s| !s.is_empty());
        let here = now.as_ref().filter(|p| p.rack.as_deref() == Some(&rack));
        Some(Place { u: u.or(here.and_then(|p| p.u)), side: side.or(here.and_then(|p| p.side.clone())), rack: Some(rack), ..Place::default() })
    } else if !row.get("Mã phòng").is_empty() {
        let (x, y) = (run.number(row, "X (m)", -10_000.0, 10_000.0)?, run.number(row, "Y (m)", -10_000.0, 10_000.0)?);
        let Some(room) = run.look(row, "Mã phòng", ROOMS)? else { return Ok(None) };
        // A virtual machine is where its host is.
        if row.get("Loại").eq_ignore_ascii_case("vm") { None } else { stand(run, &room, now.as_ref(), x, y, None).map(|p| p.0) }
    } else {
        None
    };
    let mut moved = false;
    if let Some(place) = place {
        moved = now.as_ref() != Some(&place);
        change(run, |doc| {
            doc.places.insert(one.id.clone(), place);
        })?;
    }
    let mut values: Vec<(&str, &str)> = vec![("Tên", row.get("Tên"))];
    let kind = register::kind(DEVICES);
    values.extend(kind.iter().flat_map(|k| k.fields.iter()).filter(|f| f.vi != "Tên").map(|f| (f.vi, row.get(f.vi))).filter(|(_, v)| !v.is_empty()));
    let registered = match kind {
        Some(k) => register::put(run.v.db, run.v.now, &run.v.who.name, k.id, &row.code, &values)?,
        None => Put::Same,
    };
    let text = |d: Option<&Device>| d.map(|d| format!("{d:?}"));
    let put = match (&one.before, one.before.as_ref().map(|b| text(Some(b)) != text(after.iter().find(|d| d.id == one.id)))) {
        (None, _) => Put::Added,
        (_, Some(true)) => Put::Changed,
        _ if moved => Put::Changed,
        _ => Put::Same,
    };
    Ok(Some(both(put, if one.before.is_none() { Put::Added } else { registered })))
}

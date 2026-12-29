//! Takes in a list of devices: CSV as Excel writes it, or a copy of Uptime Kuma. The look and the import are the same work;
//! the look is undone at the end, so both give the same numbers.

use crate::{
    Result, Value, asset, db, refuse,
    text::{self, fold},
};
use rusqlite::{Connection, params};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    /// Line in the file, counted from 1.
    pub line: usize,
    pub name: String,
    pub address: String,
    /// `None`: the list has no such column, so what is there stays.
    pub site: Option<String>,
    pub zone: Option<String>,
    pub kind: Option<String>,
    pub owner: Option<String>,
    pub note: Option<String>,
    pub behind: Option<String>,
    pub critical: Option<bool>,
    /// Seconds between two questions; the inner `None` is the usual pace.
    pub every: Option<Option<i64>>,
    /// Questions without an answer until it counts as lost.
    pub misses: Option<Option<i64>>,
    pub paused: Option<bool>,
    /// Paused in the program it comes from: a new device comes in paused, one that is here already stays as it is.
    pub was_paused: bool,
}

#[derive(Debug, Default)]
pub struct List {
    pub rows: Vec<Row>,
    /// What cannot be taken over: line, name and the reason in both languages.
    pub left: Vec<Note>,
    /// Taken over, but asked in a simpler way than before.
    pub simpler: Vec<Note>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub line: usize,
    pub name: String,
    pub why: (String, String),
}

fn note(line: usize, name: &str, vi: impl Into<String>, en: impl Into<String>) -> Note {
    Note { line, name: name.into(), why: (vi.into(), en.into()) }
}

#[derive(Debug, Default, PartialEq)]
pub struct Outcome {
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub same: usize,
    /// Not taken in.
    pub left: Vec<Note>,
    /// Taken in, but something of it could not be entered.
    pub partly: Vec<Note>,
    /// Asked in a simpler way than in the program the list comes from.
    pub simpler: Vec<Note>,
}

/// Where a device goes when nobody said it.
pub const NOWHERE: (&str, &str) = ("Chưa xếp tòa nhà", "Chưa xếp khu vực");

/// Names of the columns, as [`fold`] writes them.
const COLUMNS: [(&str, &[&str]); 12] = [
    ("name", &["ten", "ten thiet bi", "thiet bi", "ten may", "name", "device", "device name", "hostname", "host name", "friendly name"]),
    ("address", &["dia chi", "dia chi ip", "ip", "address", "ip address", "host", "dia chi mang"]),
    ("site", &["toa nha", "toa", "nha may", "co so", "building", "site"]),
    ("zone", &["khu vuc", "khu", "vi tri", "phong", "area", "zone", "location"]),
    ("kind", &["loai", "loai thiet bi", "type", "kind", "device type"]),
    ("owner", &["nguoi quan ly", "phu trach", "owner", "managed by"]),
    ("note", &["ghi chu", "note", "notes", "description", "mo ta"]),
    ("behind", &["phia sau", "dung sau", "noi qua", "ket noi qua", "behind", "parent", "upstream"]),
    ("critical", &["quan trong", "thiet bi quan trong", "critical", "important"]),
    ("every", &["nhip hoi", "nhip hoi giay", "chu ky", "interval", "interval seconds", "check interval"]),
    ("paused", &["tam dung", "paused"]),
    ("misses", &["so lan hong", "so lan khong tra loi", "misses", "failures"]),
];

/// More lines than this are not one site, and would hold the database for too long.
pub const LARGEST: usize = 5_000;

/// Reads the text of a file, whatever of the known kinds it is.
pub fn read(text: &str) -> Result<List> {
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        return Err(refuse("Chưa có nội dung nào để đọc.", "There is nothing to read yet."));
    }
    if text.contains('\u{fffd}') {
        return Err(refuse(
            "Tệp này không phải UTF-8 nên chữ có dấu bị mất. Trong Excel hãy lưu theo kiểu \"CSV UTF-8\" rồi chọn lại.",
            "This file is not UTF-8, so letters with marks are lost. Save it in Excel as \"CSV UTF-8\" and choose it again.",
        ));
    }
    let list = if text.trim_start().starts_with('{') { kuma(text) } else { table(text) }?;
    if list.rows.len() > LARGEST {
        return Err(refuse(format!("Danh sách có hơn {LARGEST} dòng."), format!("The list has more than {LARGEST} lines.")));
    }
    Ok(list)
}

/// Fields of a CSV text with their line. Quotes may hold the separator, a line break and a doubled quote.
fn cells(text: &str, by: char) -> Vec<(usize, Vec<String>)> {
    let (mut out, mut row, mut cell) = (Vec::new(), Vec::new(), String::new());
    let (mut quoted, mut line, mut began) = (false, 1, 1);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' {
            line += 1;
        }
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.trim().is_empty() => {
                cell.clear();
                quoted = true;
            }
            c if quoted => cell.push(c),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut cell));
                out.push((began, std::mem::take(&mut row)));
                began = line;
            }
            c if c == by => row.push(std::mem::take(&mut cell)),
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        out.push((began, row));
    }
    out.retain(|(_, r)| r.iter().any(|c| !c.trim().is_empty()));
    out
}

fn table(text: &str) -> Result<List> {
    let head = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let by = [';', '\t', ','].into_iter().max_by_key(|c| head.matches(*c).count()).unwrap_or(',');
    let mut all = cells(text, by).into_iter();
    let (_, head) = all.next().unwrap_or_default();
    let mut at: HashMap<&str, usize> = HashMap::new();
    for (i, h) in head.iter().enumerate() {
        let h = fold(&h.replace(['_', '(', ')'], " "));
        if let Some((column, _)) = COLUMNS.iter().find(|(_, names)| names.contains(&h.as_str())) {
            at.entry(column).or_insert(i);
        }
    }
    let (Some(&name), Some(&address)) = (at.get("name"), at.get("address")) else {
        return Err(refuse("Dòng đầu tiên phải có cột \"Tên\" và cột \"Địa chỉ\".", "The first line must have a column \"Name\" and a column \"Address\"."));
    };
    let mut list = List::default();
    for (line, r) in all {
        let cell = |i: usize| r.get(i).map(|c| text::csv_cell(c.trim()).to_string()).unwrap_or_default();
        let of = |column: &str| at.get(column).map(|i| cell(*i));
        let yes = |column: &str| match of(column).map(|c| fold(&c)).as_deref() {
            None | Some("") => Ok(None),
            Some("0" | "khong" | "no" | "false" | "n") => Ok(Some(false)),
            Some("1" | "co" | "yes" | "true" | "x" | "y" | "cao" | "high") => Ok(Some(true)),
            Some(other) => Err(other.to_string()),
        };
        let (critical, paused) = match (yes("critical"), yes("paused")) {
            (Ok(c), Ok(p)) => (c, p),
            (Err(other), _) => {
                list.left.push(note(
                    line,
                    &cell(name),
                    format!("Cột \"Quan trọng\" ghi \"{other}\"; chỉ nhận có hoặc không."),
                    format!("Column \"Critical\" says \"{other}\"; only yes or no is known."),
                ));
                continue;
            }
            (_, Err(other)) => {
                list.left.push(note(
                    line,
                    &cell(name),
                    format!("Cột \"Tạm dừng\" ghi \"{other}\"; chỉ nhận có hoặc không."),
                    format!("Column \"Paused\" says \"{other}\"; only yes or no is known."),
                ));
                continue;
            }
        };
        let number = |column: &str, range: std::ops::RangeInclusive<i64>| match of(column).as_deref() {
            None => Ok(None),
            Some("") => Ok(Some(None)),
            Some(t) => t.parse().ok().filter(|n| range.contains(n)).map(|n| Some(Some(n))).ok_or_else(|| t.to_string()),
        };
        // A pace nobody can read is no reason to leave the device out.
        let every = number("every", asset::EVERY).unwrap_or_else(|t| {
            list.simpler.push(note(
                line,
                &cell(name),
                format!("Nhịp hỏi ghi \"{t}\" nên bỏ qua; phải là số giây từ 5 đến 3600."),
                format!("The interval says \"{t}\" and was left out; it must be 5 to 3600 seconds."),
            ));
            None
        });
        let misses = number("misses", asset::MISSES).unwrap_or_else(|t| {
            list.simpler.push(note(
                line,
                &cell(name),
                format!("Số lần hỏng ghi \"{t}\" nên bỏ qua; phải từ 1 đến 20."),
                format!("The number of misses says \"{t}\" and was left out; it must be 1 to 20."),
            ));
            None
        });
        list.rows.push(Row {
            line,
            name: cell(name),
            address: cell(address),
            site: of("site"),
            zone: of("zone"),
            kind: of("kind"),
            owner: of("owner"),
            note: of("note"),
            behind: of("behind"),
            critical,
            every,
            misses,
            paused,
            was_paused: false,
        });
    }
    Ok(list)
}

/// The copy that Uptime Kuma 1 writes under Settings, Backup. Its groups become areas.
fn kuma(text: &str) -> Result<List> {
    let unknown = || refuse("Tệp này không phải bản sao của Uptime Kuma.", "This file is not a copy of Uptime Kuma.");
    let all: Value = serde_json::from_str(text).map_err(|_| unknown())?;
    let monitors = all["monitorList"].as_array().ok_or_else(unknown)?;
    let groups: HashMap<i64, &str> = monitors.iter().filter(|m| m["type"] == "group").filter_map(|m| Some((m["id"].as_i64()?, m["name"].as_str()?))).collect();
    let mut list = List::default();
    for (i, m) in monitors.iter().enumerate() {
        let (line, name, kind) = (i + 1, m["name"].as_str().unwrap_or("").trim(), m["type"].as_str().unwrap_or(""));
        if kind == "group" {
            continue;
        }
        let paused = m["active"].as_bool() == Some(false) || m["active"].as_i64() == Some(0);
        // Taken over as it is, it would be well when it is bad.
        if m["upsideDown"].as_bool() == Some(true) || m["upsideDown"].as_i64() == Some(1) {
            list.left.push(note(line, name, "Kiểu đảo ngược (có trả lời là lỗi) chưa có ở đây.", "Upside down (an answer is a fault) is not known here."));
            continue;
        }
        let address = match kind {
            "ping" => m["hostname"].as_str().unwrap_or("").trim().to_string(),
            "port" => {
                let host = m["hostname"].as_str().unwrap_or("").trim();
                let host = if host.contains(':') { format!("[{host}]") } else { host.into() };
                let port = m["port"].as_i64().map(|p| p.to_string());
                format!("tcp://{host}:{}", port.as_deref().or(m["port"].as_str()).unwrap_or(""))
            }
            "http" | "keyword" | "json-query" => page_of(m["url"].as_str().unwrap_or("").trim()),
            other => {
                list.left.push(note(line, name, format!("Kiểu \"{other}\" chưa đọc được."), format!("Type \"{other}\" is not known here.")));
                continue;
            }
        };
        let codes = m["accepted_statuscodes"].as_array().is_some_and(|all| all.iter().any(|c| !c.as_str().is_some_and(|c| c.starts_with(['2', '3']))));
        if matches!(kind, "keyword" | "json-query") || kind == "http" && codes {
            list.simpler.push(note(
                line,
                name,
                "Chỉ xem trang có trả lời hay không; điều kiện về nội dung hoặc mã trả lời không được nhập.",
                "Only whether the page answers is looked at; the condition on its content or on the code of the answer is not taken over.",
            ));
        }
        if paused {
            list.simpler.push(note(
                line,
                name,
                "Đang tạm dừng trong Uptime Kuma. Thiết bị mới vào ở trạng thái tạm dừng; thiết bị đã có ở đây giữ nguyên.",
                "It is paused in Uptime Kuma. A new device comes in paused; one that is here already stays as it is.",
            ));
        }
        let zone = m["parent"].as_i64().and_then(|p| groups.get(&p)).map(|g| g.to_string());
        list.rows.push(Row { line, name: name.into(), address, zone, was_paused: paused, ..Row::default() });
    }
    Ok(list)
}

/// The page without the sign-in in front of its host and without what follows the question mark: both may hold a secret.
fn page_of(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return url.into() };
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let (place, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    format!("{scheme}://{}{path}", place.rsplit_once('@').map_or(place, |x| x.1))
}

struct Known {
    id: i64,
    name: String,
    address: String,
    site: String,
    zone: String,
    kind: String,
    owner: String,
    note: String,
    critical: bool,
    behind: Option<i64>,
    every: Option<i64>,
    misses: Option<i64>,
    paused: bool,
}

fn known(db: &Connection) -> Result<Vec<Known>> {
    let all = db
        .prepare("SELECT a.id,a.name,a.address,s.name,z.name,a.kind,a.owner,a.note,a.critical,a.behind,a.every,a.misses,a.paused IS NOT NULL FROM base_asset a JOIN base_zone z ON z.id=a.zone JOIN base_site s ON s.id=z.site WHERE a.removed IS NULL ORDER BY a.id")?
        .query_map([], |r| {
            Ok(Known {
                id: r.get(0)?,
                name: r.get(1)?,
                address: r.get(2)?,
                site: r.get(3)?,
                zone: r.get(4)?,
                kind: r.get(5)?,
                owner: r.get(6)?,
                note: r.get(7)?,
                critical: r.get(8)?,
                behind: r.get(9)?,
                every: r.get(10)?,
                misses: r.get(11)?,
                paused: r.get(12)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(all)
}

/// Takes the list in. Runs inside a transaction of the caller. The same list again changes nothing.
pub fn take(db: &Connection, now: i64, who: &str, list: List) -> Result<Outcome> {
    let before = known(db)?;
    let heavy = crate::arrange::critical_kinds(db)?;
    let mut by_name: HashMap<String, Vec<&Known>> = HashMap::new();
    let mut by_address: HashMap<String, Vec<&Known>> = HashMap::new();
    for k in &before {
        by_name.entry(fold(&k.name)).or_default().push(k);
        by_address.entry(fold(&k.address)).or_default().push(k);
    }
    let named: HashSet<String> = list.rows.iter().map(|r| fold(&r.name)).collect();
    let mut out = Outcome { left: list.left, ..Outcome::default() };
    let mut seen: HashMap<String, usize> = HashMap::new();
    // Row, device, whether it is new, whether a value was changed.
    let mut taken: Vec<(Row, i64, bool, bool)> = Vec::new();
    // A device that was there stands for one row only.
    let mut used: HashSet<i64> = HashSet::new();
    for mut r in list.rows {
        (r.name, r.address) = (r.name.trim().into(), r.address.trim().into());
        if let Err(e) = asset::check(&r.name, &r.address) {
            let why = e.downcast::<crate::desk::Refused>()?;
            out.left.push(note(r.line, &r.name, why.text(crate::Lang::Vi), why.text(crate::Lang::En)));
            continue;
        }
        if let Some(first) = seen.insert(fold(&r.name), r.line) {
            out.left.push(note(r.line, &r.name, format!("Trùng tên với dòng {first}."), format!("Same name as line {first}.")));
            seen.insert(fold(&r.name), first);
            continue;
        }
        let old = match by_name.get(&fold(&r.name)).map(Vec::as_slice) {
            Some([one]) => Some(*one),
            Some(_) => {
                out.left.push(note(r.line, &r.name, "Đã có nhiều thiết bị cùng tên này.", "Several devices have this name already."));
                continue;
            }
            // The same address under another name is the same device, unless the list names that one too.
            None => match by_address.get(&fold(&r.address)).map(Vec::as_slice) {
                Some([one]) if !named.contains(&fold(&one.name)) && !used.contains(&one.id) => Some(*one),
                _ => None,
            },
        };
        used.extend(old.map(|k| k.id));
        let keep = |new: &Option<String>, old: &str, usual: &str| match new.as_deref() {
            Some("") | None if old.is_empty() => usual.to_string(),
            Some("") | None => old.to_string(),
            Some(n) => n.to_string(),
        };
        let site = keep(&r.site, old.map_or("", |k| &k.site), NOWHERE.0);
        // Another building without an area is not the area of the same name there.
        let zone = keep(&r.zone, old.map_or("", |k| &k.zone), NOWHERE.1);
        let kind = keep(&r.kind, old.map_or("", |k| &k.kind), "device");
        let owner = r.owner.clone().unwrap_or_else(|| old.map_or(String::new(), |k| k.owner.clone()));
        let text = r.note.clone().unwrap_or_else(|| old.map_or(String::new(), |k| k.note.clone()));
        let critical = r.critical.unwrap_or_else(|| old.map_or_else(|| heavy.contains(&fold(&kind)), |k| k.critical));
        let every = r.every.unwrap_or(old.and_then(|k| k.every));
        let misses = r.misses.unwrap_or(old.and_then(|k| k.misses));
        let paused = r.paused.unwrap_or_else(|| old.map_or(r.was_paused, |k| k.paused));
        if let Some(k) = old
            && (k.every, k.misses, k.paused) == (every, misses, paused)
            && (&k.name, &k.address, &k.site, &k.zone, &k.kind, &k.owner, &k.note, k.critical)
                == (&r.name, &r.address, &site, &zone, &kind, &owner, &text, critical)
        {
            taken.push((r, k.id, false, false));
            continue;
        }
        let zone = asset::zone(db, asset::site(db, &site)?, &zone)?;
        let id = match old {
            Some(k) => k.id,
            None => asset::add(db, now, zone, &r.name, &r.address)?,
        };
        db.execute(
            "UPDATE base_asset SET zone=?2,name=?3,address=?4,kind=?5,owner=?6,note=?7,critical=?8,every=?9,misses=?10,paused=CASE WHEN ?11 THEN COALESCE(paused,?12) END,version=version+1 WHERE id=?1",
            params![id, zone, r.name, r.address, kind, owner, text, critical, every, misses, paused, now],
        )?;
        taken.push((r, id, old.is_none(), true));
    }
    // Only now every name of the list is there.
    let mut names: HashMap<String, Vec<i64>> = HashMap::new();
    let mut front: HashMap<i64, Option<i64>> = HashMap::new();
    for k in known(db)? {
        names.entry(fold(&k.name)).or_default().push(k.id);
        front.insert(k.id, k.behind);
    }
    for (r, id, new, mut changed) in taken {
        if let Some(b) = &r.behind {
            let want = match (b.as_str(), names.get(&fold(b)).map(Vec::as_slice)) {
                ("", _) => Ok(None),
                (_, Some([one])) => Ok(Some(*one)),
                (_, Some(_)) => Err((format!("Có nhiều thiết bị tên \"{b}\"."), format!("Several devices are named \"{b}\"."))),
                (_, None) => Err((format!("Không có thiết bị nào tên \"{b}\"."), format!("No device is named \"{b}\"."))),
            };
            match want {
                Ok(f) if front.get(&id).copied().flatten() == f => {}
                Ok(Some(f)) if f == id || asset::in_front(&front, f).contains(&id) => out.partly.push(note(
                    r.line,
                    &r.name,
                    format!("Không thể đứng sau \"{b}\" vì sẽ thành vòng tròn."),
                    format!("Cannot stand behind \"{b}\": that would be a circle."),
                )),
                Ok(f) => {
                    db.execute("UPDATE base_asset SET behind=?2 WHERE id=?1", params![id, f])?;
                    front.insert(id, f);
                    changed = true;
                }
                Err((vi, en)) => out.partly.push(note(r.line, &r.name, vi, en)),
            }
        }
        match (new, changed) {
            (true, _) => out.added.push(r.name),
            (_, true) => out.changed.push(r.name),
            _ => out.same += 1,
        }
    }
    out.left.sort_by_key(|n| n.line);
    out.simpler = list.simpler.into_iter().filter(|n| !out.left.iter().any(|l| l.line == n.line)).collect();
    if !out.added.is_empty() || !out.changed.is_empty() {
        db::audit(db, now, who, "device.import", "", &format!("+{} ~{} ={} -{}", out.added.len(), out.changed.len(), out.same, out.left.len()))?;
    }
    Ok(out)
}

/// The same work, undone at the end.
pub fn look(db: &Connection, now: i64, who: &str, list: List) -> Result<Outcome> {
    db.execute_batch("SAVEPOINT look")?;
    let done = take(db, now, who, list);
    db.execute_batch("ROLLBACK TO look; RELEASE look")?;
    done
}

/// The devices as a list that can be taken in again. A cell that Excel would calculate is made a text.
pub fn write(db: &Connection, lang: crate::Lang) -> Result<String> {
    let all = known(db)?;
    let names: HashMap<i64, &str> = all.iter().map(|k| (k.id, k.name.as_str())).collect();
    let heads = lang.pick((
        "Tên,Địa chỉ,Tòa nhà,Khu vực,Loại,Người quản lý,Ghi chú,Phía sau,Quan trọng,Nhịp hỏi (giây),Số lần hỏng,Tạm dừng",
        "Name,Address,Building,Area,Kind,Owner,Note,Behind,Critical,Interval (seconds),Misses,Paused",
    ));
    let mut out = format!("\u{feff}{heads}\r\n");
    let number = |n: Option<i64>| n.map(|n| n.to_string()).unwrap_or_default();
    for k in &all {
        let behind = k.behind.and_then(|b| names.get(&b)).copied().unwrap_or("");
        let yes = |on: bool| lang.pick(if on { ("có", "yes") } else { ("không", "no") });
        out += &text::csv_line(&[
            &k.name,
            &k.address,
            &k.site,
            &k.zone,
            &k.kind,
            &k.owner,
            &k.note,
            behind,
            yes(k.critical),
            &number(k.every),
            &number(k.misses),
            yes(k.paused),
        ]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(db: &Connection, text: &str) -> Outcome {
        let first = look(db, 1, "an", read(text).unwrap()).unwrap();
        let count = |db: &Connection| {
            db.query_row("SELECT COUNT(*)||'/'||(SELECT COUNT(*) FROM base_audit)||'/'||(SELECT COUNT(*) FROM base_zone) FROM base_asset", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap()
        };
        let before = count(db);
        look(db, 1, "an", read(text).unwrap()).unwrap();
        assert_eq!(count(db), before, "the look leaves nothing behind");
        let done = take(db, 1, "an", read(text).unwrap()).unwrap();
        assert_eq!(first, done, "the look promises what the import does");
        done
    }

    #[test]
    fn every_way_of_writing_a_list_is_read() {
        let same = [
            "Tên,Địa chỉ,Tòa nhà,Khu vực\r\nMáy in 1,10.0.0.1,A,Kho\r\n",
            "\u{feff}Khu vực;Tòa nhà;Địa chỉ IP;Tên thiết bị\nKho;A;10.0.0.1;Máy in 1",
            "name\taddress\tbuilding\tarea\n\"Máy in 1\"\t 10.0.0.1 \tA\tKho\n\n\t\t\t\n",
            "HOSTNAME,IP,site,ZONE,unknown\n\"Máy in 1\",10.0.0.1,A,Kho,\"a,\"\"b\"\"\nc\"\n",
        ];
        for text in same {
            let list = read(text).unwrap();
            assert!(list.left.is_empty());
            let r = &list.rows[0];
            assert_eq!(
                (list.rows.len(), r.name.as_str(), r.address.as_str(), r.site.as_deref(), r.zone.as_deref()),
                (1, "Máy in 1", "10.0.0.1", Some("A"), Some("Kho")),
                "{text}"
            );
        }
        for wrong in ["", "  \n ", "Tên,Loại\na,b", "{\"a\":1}", "{oops"] {
            assert!(read(wrong).unwrap_err().downcast_ref::<crate::desk::Refused>().is_some(), "{wrong}");
        }
        // A quoted cell with line breaks: the next line keeps its true number.
        let list = read("Tên,Địa chỉ,Ghi chú\na,1.1.1.1,\"x\ny\nz\"\n,2.2.2.2,\n").unwrap();
        assert_eq!(list.rows[1].line, 5);
    }

    #[test]
    fn a_list_is_taken_in_once_and_says_what_it_did() {
        let db = db::for_test(&[]);
        let text = "Tên,Địa chỉ,Tòa nhà,Khu vực,Phía sau,Quan trọng\n\
                    SW-1,10.0.0.1,A,Phòng máy,,có\n\
                    PC-1,10.0.0.2,A,Kho,sw-1,\n\
                    PC-2,10.0.0.3,A,Kho,SW-9,\n\
                    pc-1,10.0.0.4,A,Kho,,\n\
                    ,10.0.0.5,A,Kho,,\n\
                    PC-3,,A,Kho,,\n\
                    PC-4,10.0.0.6,A,Kho,,có lẽ\n";
        let o = run(&db, text);
        assert_eq!((o.added.len(), o.changed.len(), o.same), (3, 0, 0));
        assert_eq!(o.left.iter().map(|n| n.line).collect::<Vec<_>>(), [5, 6, 7, 8]);
        assert_eq!(o.partly.iter().map(|n| n.line).collect::<Vec<_>>(), [4]);
        let o = run(&db, text);
        assert_eq!((o.added.len(), o.changed.len(), o.same), (0, 0, 3), "again");
        // A new address, a new name for a known address, and a column that is not there changes nothing.
        let o = run(&db, "Tên,Địa chỉ\nPC-1,10.0.0.9\nPC-2b,10.0.0.3\nSW-1,10.0.0.1\nPC-5,10.0.0.1\n");
        assert_eq!((o.added, o.changed, o.same), (vec!["PC-5".into()], vec!["PC-1".into(), "PC-2b".into()], 1));
        let kept: (String, i64) = db
            .query_row("SELECT z.name,a.critical FROM base_asset a JOIN base_zone z ON z.id=a.zone WHERE a.name='SW-1'", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(kept, ("Phòng máy".into(), 1));
        let behind: String = db.query_row("SELECT b.name FROM base_asset a JOIN base_asset b ON b.id=a.behind WHERE a.name='PC-1'", [], |r| r.get(0)).unwrap();
        assert_eq!(behind, "SW-1");
    }

    #[test]
    fn one_device_never_stands_for_two_rows() {
        let db = db::for_test(&[]);
        run(&db, "Tên,Địa chỉ\nold,10.0.0.5\n");
        let text = "Tên,Địa chỉ\nweb,10.0.0.5\nsql,10.0.0.5\n";
        let o = look(&db, 5, "t", read(text).unwrap()).unwrap();
        assert_eq!((&o.changed, &o.added), (&vec!["web".to_string()], &vec!["sql".to_string()]), "the preview says the same");
        let o = run(&db, text);
        assert_eq!((o.changed, o.added), (vec!["web".into()], vec!["sql".into()]));
        let all: i64 = db.query_row("SELECT count(*) FROM base_asset WHERE removed IS NULL AND name IN('web','sql')", [], |r| r.get(0)).unwrap();
        assert_eq!(all, 2);
        assert_eq!(run(&db, text).same, 2, "again");
    }

    #[test]
    fn a_list_that_is_too_long_or_not_utf_8_is_refused() {
        let long = |n: usize| (0..n).fold(String::from("Tên,Địa chỉ\n"), |t, i| t + &format!("d{i},10.{}.{}.{}\n", i >> 16, i >> 8 & 255, i & 255));
        assert!(read(&long(LARGEST)).is_ok());
        assert!(read(&long(LARGEST + 1)).is_err());
        let kuma = |n: usize| {
            let all: Vec<String> = (0..n).map(|i| format!(r#"{{"id":{i},"name":"d{i}","type":"ping","hostname":"h{i}","active":true}}"#)).collect();
            format!(r#"{{"version":"1.23.0","monitorList":[{}]}}"#, all.join(","))
        };
        assert!(read(&kuma(LARGEST)).is_ok());
        assert!(read(&kuma(LARGEST + 1)).is_err());
        assert!(read("Tên,Địa chỉ\nM\u{fffd}y in,10.0.0.1\n").is_err());
    }

    #[test]
    fn a_circle_in_the_list_is_named() {
        let db = db::for_test(&[]);
        let o = run(&db, "Tên,Địa chỉ,Phía sau\na,1.1.1.1,b\nb,1.1.1.2,c\nc,1.1.1.3,a\nd,1.1.1.4,d\n");
        assert_eq!((o.added.len(), o.partly.iter().map(|n| n.line).collect::<Vec<_>>()), (4, vec![4, 5]));
    }

    #[test]
    fn a_copy_of_uptime_kuma_is_read() {
        let db = db::for_test(&[]);
        let o = run(
            &db,
            r#"{"version":"1.23.0","monitorList":[
            {"id":1,"name":"Kho","type":"group"},
            {"id":2,"name":"SW","type":"ping","hostname":"10.0.0.1","parent":1,"active":true},
            {"id":3,"name":"Web","type":"http","url":"https://user:word@intra.local:8443/x?y","active":1},
            {"id":4,"name":"SQL","type":"port","hostname":"10.0.0.3","port":1433},
            {"id":5,"name":"Cũ","type":"ping","hostname":"10.0.0.4","active":false},
            {"id":6,"name":"Push","type":"push"},
            {"id":7,"name":"Turned","type":"http","url":"http://a.local","upsideDown":true},
            {"id":8,"name":"Word","type":"keyword","url":" https://b.local/ ","upsideDown":false,"accepted_statuscodes":["200-299"]},
            {"id":9,"name":"Codes","type":"http","url":"https://c.local/","accepted_statuscodes":["200-299","404"]},
            {"id":10,"name":"Slash","type":"http","url":"https://admin:12/x@d.local/"},
            {"id":11,"name":"Usual","type":"http","url":"https://e.local/","accepted_statuscodes":["200-299"]}]}"#,
        );
        assert_eq!((o.added.len(), o.left.iter().map(|n| n.line).collect::<Vec<_>>()), (7, vec![6, 7, 10]));
        assert_eq!(o.simpler.iter().map(|n| n.line).collect::<Vec<_>>(), [5, 8, 9]);
        let paused: Vec<String> =
            db.prepare("SELECT name FROM base_asset WHERE paused IS NOT NULL").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(paused, ["Cũ"], "what nobody watched there is not watched here either");
        let all: Vec<(String, String)> = db
            .prepare("SELECT a.address,z.name FROM base_asset a JOIN base_zone z ON z.id=a.zone ORDER BY a.id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(all[0], ("10.0.0.1".into(), "Kho".into()));
        assert_eq!(all[1], ("https://intra.local:8443/x".into(), NOWHERE.1.into()), "no sign-in is taken over");
        assert_eq!(all[2].0, "tcp://10.0.0.3:1433");
        assert_eq!(all[4].0, "https://b.local/", "without the spaces");
    }

    #[test]
    fn what_is_written_can_be_read_again() {
        let db = db::for_test(&[]);
        run(&db, "Tên,Địa chỉ,Ghi chú,Phía sau\n-d,1.1.1.3,'@e,\n\"a, \"\"b\"\"\",1.1.1.1,\"x\ny\",\nc,1.1.1.2,,\"a, \"\"b\"\"\"\n");
        db.execute("UPDATE base_asset SET note=CASE name WHEN 'c' THEN '=1+1' WHEN '-d' THEN '''@e' ELSE note END", []).unwrap();
        let text = write(&db, crate::Lang::Vi).unwrap();
        assert!(["\n'-d,", ",'=1+1,", ",''@e,"].iter().all(|t| text.contains(t)), "{text}");
        let o = run(&db, &write(&db, crate::Lang::Vi).unwrap());
        assert_eq!((o.added.len(), o.changed.len(), o.same, o.left.len()), (0, 0, 3, 0));
    }

    #[test]
    fn a_pause_goes_out_and_comes_in_with_the_list() {
        let db = db::for_test(&[]);
        let o = run(&db, "Tên,Địa chỉ,Tạm dừng\na,1.1.1.1,có\nb,1.1.1.2,\nc,1.1.1.3,không\nd,1.1.1.4,có lẽ\n");
        assert_eq!((o.added.len(), o.left.iter().map(|n| n.line).collect::<Vec<_>>()), (3, vec![5]));
        let paused = |db: &Connection| -> String {
            db.query_row("SELECT group_concat(name,'') FROM (SELECT name FROM base_asset WHERE paused IS NOT NULL ORDER BY id)", [], |r| {
                r.get::<_, Option<String>>(0)
            })
            .unwrap()
            .unwrap_or_default()
        };
        assert_eq!(paused(&db), "a");
        for lang in [crate::Lang::Vi, crate::Lang::En] {
            assert_eq!(run(&db, &write(&db, lang).unwrap()).same, 3, "what is written says the same");
        }
        let o = run(&db, "Tên,Địa chỉ,Tạm dừng\na,1.1.1.1,không\nb,1.1.1.2,có\nc,1.1.1.3,\n");
        assert_eq!((o.changed.len(), o.same, paused(&db).as_str()), (2, 1, "b"));
        assert_eq!(run(&db, "Tên,Địa chỉ\nb,1.1.1.2\n").same, 1, "a list without the column pauses and wakes nobody");
        assert_eq!(paused(&db), "b");
        // The other program only says how a device begins here.
        let kuma = r#"{"version":"1.23.0","monitorList":[{"id":1,"name":"b","type":"ping","hostname":"1.1.1.2","active":true},
            {"id":2,"name":"c","type":"ping","hostname":"1.1.1.3","active":false},{"id":3,"name":"e","type":"ping","hostname":"1.1.1.5","active":false}]}"#;
        run(&db, kuma);
        assert_eq!(paused(&db), "be");
    }

    #[test]
    fn a_pace_that_cannot_be_read_leaves_no_device_out() {
        let db = db::for_test(&[]);
        let o = run(&db, "Tên,Địa chỉ,Nhịp hỏi (giây),Số lần hỏng\na,1.1.1.1,1m,3\nb,1.1.1.2,30,99\n");
        assert_eq!((o.added.len(), o.left.len()), (2, 0));
        assert_eq!(o.simpler.iter().map(|n| n.line).collect::<Vec<_>>(), [2, 3]);
        let all: String = db.query_row("SELECT group_concat(COALESCE(every,'-')||'/'||COALESCE(misses,'-'),' ') FROM base_asset", [], |r| r.get(0)).unwrap();
        assert_eq!(all, "-/3 30/-");
    }

    #[test]
    fn a_long_list_is_quick() {
        let db = db::for_test(&[]);
        let mut text = String::from("Tên,Địa chỉ,Phía sau\n");
        (0..500).for_each(|i| text += &format!("PC-{i},10.0.{}.{},{}\n", i / 250, i % 250, if i > 0 { format!("PC-{}", i / 10) } else { String::new() }));
        let began = std::time::Instant::now();
        let o = take(&db, 1, "an", read(&text).unwrap()).unwrap();
        assert_eq!((o.added.len(), o.partly.len()), (500, 0));
        assert!(began.elapsed().as_secs() < 5, "{:?}", began.elapsed());
    }
}

//! Which devices lack important updates. The list comes from outside; a machine that is no device is shown and never
//! made one.

use crate::{
    due,
    sheet::{self, Refused},
};
use base::{
    DAY, Result, asset, db, park, refuse,
    rusqlite::{Connection, OptionalExtension, params},
    text,
};
use std::collections::BTreeMap;

/// Days a device may stay behind.
pub const CRITICAL: &str = "review.patch.critical";
pub const USUAL_CRITICAL: i64 = 14;
pub const OTHER: &str = "review.patch.other";
pub const USUAL_OTHER: i64 = 30;

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub machine: String,
    /// Day of the last patch; None when not known.
    pub patched: Option<String>,
    /// Missing important updates; None when not known.
    pub missing: Option<i64>,
    /// Separated by one space.
    pub cves: String,
    /// Day of the look.
    pub looked: String,
    /// Day of a later look that the machine did not answer.
    pub silent: Option<String>,
}

/// What is known after one more line. A look without an answer does not take the place of numbers that are known: "did
/// not answer" is not "nothing missing".
fn joined(old: &Row, new: Row) -> Row {
    let (mut next, other) = match (old.missing, new.missing) {
        (Some(_), None) => (old.clone(), Some(new.looked)),
        (None, Some(_)) => (new, Some(old.looked.clone())),
        _ if new.looked >= old.looked => (new, old.silent.clone()),
        _ => (old.clone(), new.silent),
    };
    next.silent = next.silent.max(other).filter(|day| *day > next.looked);
    next
}

const COLUMNS: [&[&str]; 5] = [
    &["machine", "may", "ten may", "computer"],
    &["looked", "day of the look", "ngay xem", "ngay kiem tra"],
    &["missing", "missing updates", "thieu", "so ban va thieu"],
    &["patched", "day of the last patch", "last patch", "ngay va gan nhat", "ngay cap nhat gan nhat"],
    &["cves", "cve", "cve ids", "ma cve"],
];

fn cve(id: &str) -> bool {
    let mut parts = id.split('-');
    let digits = |p: Option<&str>, least: usize| p.is_some_and(|p| (least..=10).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()));
    parts.next() == Some("CVE") && digits(parts.next(), 4) && digits(parts.next(), 4) && parts.next().is_none()
}

pub fn parse(text: &str, now: i64) -> Result<(Vec<Row>, Vec<Refused>)> {
    let (mut rows, mut refused) = (Vec::new(), Vec::new());
    let tomorrow = text::day(now + DAY);
    for (line, [machine, looked, missing, patched, cves]) in sheet::read(text, COLUMNS, 3)? {
        let looked = sheet::day(&looked, now).filter(|d| !d.is_empty() && *d <= tomorrow);
        let patched = sheet::day(&patched, now);
        let missing = if missing.is_empty() { Some(None) } else { missing.parse::<i64>().ok().filter(|n| (0..=100_000).contains(n)).map(Some) };
        let mut ids: Vec<String> = cves.split([' ', ',', ';', '|']).filter(|s| !s.is_empty()).map(str::to_ascii_uppercase).collect();
        ids.sort();
        ids.dedup();
        let why = if machine.is_empty() || machine.chars().count() > 100 || machine.chars().any(char::is_control) {
            ["Không có tên máy đọc được", "No machine name that can be read"]
        } else if looked.is_none() {
            ["Ngày xem thiếu, sai hoặc ở tương lai", "The day of the look is missing, wrong or in the future"]
        } else if missing.is_none() {
            ["Số bản vá thiếu không phải là số", "The number of missing updates is no number"]
        } else if patched.as_ref().is_none_or(|p| looked.as_ref().is_some_and(|l| p > l)) {
            ["Ngày vá sai hoặc sau ngày xem", "The day of the last patch is wrong or after the look"]
        } else if ids.len() > 2000 || !ids.iter().all(|id| cve(id)) {
            ["Mã CVE không đúng dạng", "A CVE id has the wrong form"]
        } else {
            let (patched, missing, looked) = (patched.filter(|p| !p.is_empty()), missing.flatten(), looked.unwrap_or_default());
            rows.push(Row { machine, patched, missing, cves: ids.join(" "), looked, silent: None });
            continue;
        };
        refused.push(Refused { line, why });
    }
    Ok((rows, refused))
}

/// The one device of that name, else of that address. Two of one name are nobody.
fn find(assets: &[(i64, String, String)], machine: &str) -> Option<i64> {
    let wanted = machine.to_lowercase();
    let short = match wanted.split_once('.') {
        Some((first, _)) if wanted.parse::<std::net::IpAddr>().is_err() => first,
        _ => &wanted,
    };
    let one = |fits: &dyn Fn(&(i64, String, String)) -> bool| {
        let mut all = assets.iter().filter(|a| fits(a));
        match (all.next(), all.next()) {
            (Some(a), None) => Some(a.0),
            _ => None,
        }
    };
    one(&|a| a.1 == wanted).or_else(|| one(&|a| a.2 == wanted)).or_else(|| one(&|a| a.1 == short))
}

fn names(db: &Connection) -> Result<BTreeMap<i64, String>> {
    Ok(db
        .prepare_cached("SELECT id,name FROM base_asset WHERE removed IS NULL")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<std::result::Result<_, _>>()?)
}

fn stored(db: &Connection, asset: i64) -> Result<Option<Row>> {
    Ok(db
        .prepare_cached("SELECT machine,patched,missing,cves,looked,silent FROM review_machine WHERE asset=?1")?
        .query_row([asset], |r| Ok(Row { machine: r.get(0)?, patched: r.get(1)?, missing: r.get(2)?, cves: r.get(3)?, looked: r.get(4)?, silent: r.get(5)? }))
        .optional()?)
}

pub struct Look {
    /// Devices that would get newer data.
    pub changed: Vec<(i64, Row)>,
    pub same: usize,
    /// Older than what is known: not taken.
    pub older: usize,
    pub strangers: Vec<Row>,
    pub refused: Vec<Refused>,
}

pub fn look(db: &Connection, text: &str, now: i64) -> Result<Look> {
    let (rows, refused) = parse(text, now)?;
    let names = names(db)?;
    let named: Vec<(i64, String, String)> =
        asset::Park::load(db)?.assets.iter().map(|a| (a.id, names.get(&a.id).map_or_else(String::new, |n| n.to_lowercase()), park::host(&a.address))).collect();
    let mut found: BTreeMap<i64, Row> = BTreeMap::new();
    let mut strangers: BTreeMap<String, Row> = BTreeMap::new();
    for row in rows {
        let slot = match find(&named, &row.machine) {
            Some(id) => found.entry(id).or_insert_with(|| row.clone()),
            None => strangers.entry(row.machine.to_lowercase()).or_insert_with(|| row.clone()),
        };
        // Of two lines for one machine the newer look counts, and of one day the later line.
        *slot = joined(slot, row);
    }
    let mut look = Look { changed: Vec::new(), same: 0, older: 0, strangers: strangers.into_values().collect(), refused };
    for (id, row) in found {
        let Some(old) = stored(db, id)? else {
            look.changed.push((id, row));
            continue;
        };
        let older = row.looked < old.looked;
        let next = joined(&old, row);
        if next != old {
            look.changed.push((id, next));
        } else if older {
            look.older += 1;
        } else {
            look.same += 1;
        }
    }
    Ok(look)
}

/// Takes the list in; the caller holds one transaction.
pub fn take(db: &Connection, now: i64, who: &str, text: &str) -> Result<Look> {
    let look = look(db, text, now)?;
    if look.changed.is_empty() && look.same == 0 && look.older == 0 && look.strangers.is_empty() {
        return Err(refuse("Không có dòng nào đọc được.", "No line can be read."));
    }
    for (asset, r) in &look.changed {
        db.prepare_cached("INSERT OR REPLACE INTO review_machine(asset,machine,patched,missing,cves,looked,silent,at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)")?
            .execute(params![asset, r.machine, r.patched, r.missing, r.cves, r.looked, r.silent, now])?;
        // A name that was a stranger once is a device now.
        db.execute("DELETE FROM review_stranger WHERE machine=?1", [r.machine.to_lowercase()])?;
    }
    for r in &look.strangers {
        db.prepare_cached(
            "INSERT INTO review_stranger(machine,missing,looked,at) VALUES(?1,?2,?3,?4)
             ON CONFLICT(machine) DO UPDATE SET missing=?2,looked=?3,at=?4 WHERE looked<=?3",
        )?
        .execute(params![r.machine.to_lowercase(), r.missing, r.looked, now])?;
    }
    if !look.changed.is_empty() {
        let detail = format!("{} devices, {} not found", look.changed.len(), look.strangers.len());
        db::audit(db, now, who, "review.patches", "", &detail)?;
    }
    due::settle(db, now)?;
    Ok(look)
}

/// Where a device stands. The order is the order of the list.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Updates are missing and the day of the last patch is not known.
    OverUnknown,
    /// So many days over what is allowed.
    Over(i64),
    /// No data, or data too old to say that nothing is missing.
    Unknown,
    /// Updates are missing, within the days.
    Within,
    Good,
}

impl State {
    fn rank(&self) -> (u8, i64) {
        match self {
            State::OverUnknown => (0, 0),
            State::Over(days) => (1, -days),
            State::Unknown => (2, 0),
            State::Within => (3, 0),
            State::Good => (4, 0),
        }
    }
}

pub fn assess(row: Option<&Row>, limit: i64, now: i64) -> State {
    let age = |day: &str| text::days_until(now, day).map(|d| -d);
    let Some((row, missing)) = row.and_then(|r| r.missing.map(|m| (r, m))) else { return State::Unknown };
    if missing == 0 {
        return match age(&row.looked) {
            Some(days) if days <= limit => State::Good,
            _ => State::Unknown,
        };
    }
    match row.patched.as_deref().and_then(age) {
        None => State::OverUnknown,
        Some(days) if days > limit => State::Over(days - limit),
        Some(_) => State::Within,
    }
}

pub struct Line {
    pub asset: i64,
    pub name: String,
    pub critical: bool,
    pub limit: i64,
    pub row: Option<Row>,
    pub state: State,
}

/// Every device: critical ones first, then by how far over.
pub fn lines(db: &Connection, now: i64) -> Result<Vec<Line>> {
    let (critical, other) = (db::setting_or(db, CRITICAL, USUAL_CRITICAL)?, db::setting_or(db, OTHER, USUAL_OTHER)?);
    let mut names = names(db)?;
    let mut all = Vec::new();
    for a in asset::Park::load(db)?.assets {
        let name = names.remove(&a.id).unwrap_or_default();
        let row = stored(db, a.id)?;
        let limit = if a.critical { critical } else { other };
        let state = assess(row.as_ref(), limit, now);
        all.push(Line { asset: a.id, name, critical: a.critical, limit, row, state });
    }
    all.sort_by(|a, b| (!a.critical, a.state.rank(), &a.name).cmp(&(!b.critical, b.state.rank(), &b.name)));
    Ok(all)
}

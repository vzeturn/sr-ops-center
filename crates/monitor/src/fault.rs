//! Which silent devices are one fault, and the record of it.

use base::{
    MINUTE, Result,
    asset::{Park, in_front},
    db, json,
    rusqlite::{Connection, params},
};
use std::collections::{BTreeSet, HashMap, HashSet};

/// What goes away later than this after the one before it is another fault: a device that has been dead for days has no part
/// in what fails today, and nobody would hear of it.
const TOGETHER: i64 = 15 * MINUTE;
/// So long after the last device came back, the few that stay away are no longer the large fault. More than half of it still is.
const SETTLED: i64 = 2 * MINUTE;

/// Setting with the number of the last fault.
const NUMBER: &str = "monitor.last_fault";

/// After going back to a copy no fault gets the number of one that people were told about since.
pub(crate) fn carry(db: &base::rusqlite::Connection, _: i64) -> base::Result<()> {
    let copy: i64 = base::db::setting_or(db, NUMBER, 0)?;
    base::back::setting(db, NUMBER)?;
    if base::db::setting_or(db, NUMBER, 0)? < copy { base::db::set(db, NUMBER, &copy.to_string()) } else { Ok(()) }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub devices: BTreeSet<i64>,
    pub zones: BTreeSet<i64>,
    /// The device the others stand behind, when that was entered.
    pub front: Option<i64>,
    /// Takes the whole screen of a TV.
    pub major: bool,
    /// Large by its extent, not because one device is important.
    pub wide: bool,
    /// Nothing answers at all: perhaps the server itself is cut off.
    pub everything: bool,
}

/// Divides the silent devices, each with the time since when, into faults. `answered` are all devices that ever answered and are not in maintenance.
pub fn groups(park: &Park, silent: &HashMap<i64, i64>, answered: &HashSet<i64>) -> Vec<Group> {
    let order: HashMap<i64, Option<i64>> = park.assets.iter().map(|a| (a.id, a.behind)).collect();
    let mut part_of: HashMap<i64, i64> = silent.keys().map(|&id| (id, id)).collect();
    fn head(part_of: &HashMap<i64, i64>, mut id: i64) -> i64 {
        while part_of[&id] != id {
            id = part_of[&id];
        }
        id
    }
    let mut join = |a: i64, b: i64| {
        let (a, b) = (head(&part_of, a), head(&part_of, b));
        part_of.insert(a.max(b), a.min(b));
    };
    // Behind each other, without a gap of answering devices.
    for &id in silent.keys() {
        if let Some(front) = in_front(&order, id).first().filter(|f| silent.contains_key(f)) {
            join(id, *front);
        }
    }
    // A whole area, and then a whole building, went away together.
    let whole = |members: Vec<i64>| {
        let known: Vec<i64> = members.into_iter().filter(|id| answered.contains(id)).collect();
        (known.len() >= 2 && known.iter().all(|id| silent.contains_key(id))).then_some(known)
    };
    // Several that went away together and left nothing standing are a large fault: those with the last device, not what was
    // away before. One more single device of a dead area is none.
    let last = |all: &[i64]| all.iter().copied().max_by_key(|id| (silent[id], *id));
    let mut wholes: Vec<(Vec<i64>, bool)> = Vec::new();
    for z in &park.zones {
        if let Some(all) = whole(park.assets.iter().filter(|a| a.zone == z.id).map(|a| a.id).collect()) {
            all.windows(2).for_each(|w| join(w[0], w[1]));
            wholes.push((all, false));
        }
    }
    for s in &park.sites {
        if let Some(all) = whole(park.assets.iter().filter(|a| a.site == s.id).map(|a| a.id).collect()) {
            all.windows(2).for_each(|w| join(w[0], w[1]));
        }
    }
    let everything = silent.len() >= 3 && silent.len() == answered.len();
    let all: Vec<i64> = silent.keys().copied().collect();
    if everything {
        all.windows(2).for_each(|w| join(w[0], w[1]));
        wholes.push((all, true));
    }

    let by_id = park.by_id();
    let mut parts: HashMap<i64, BTreeSet<i64>> = HashMap::new();
    for &id in silent.keys() {
        parts.entry(head(&part_of, id)).or_default().insert(id);
    }
    let mut out: Vec<Group> = parts
        .into_values()
        .flat_map(|devices| {
            let mut by_time: Vec<i64> = devices.into_iter().collect();
            by_time.sort_by_key(|id| (silent[id], *id));
            by_time.chunk_by(|a, b| silent[b] - silent[a] <= TOGETHER).map(|c| c.iter().copied().collect()).collect::<Vec<BTreeSet<i64>>>()
        })
        .map(|devices| {
            let part = |all: &[i64]| last(all).is_some_and(|id| devices.contains(&id)) && all.iter().filter(|id| devices.contains(id)).count() >= 2;
            let everything = wholes.iter().any(|(all, every)| *every && part(all));
            let front = devices
                .iter()
                .copied()
                .filter(|id| !in_front(&order, *id).first().is_some_and(|f| devices.contains(f)))
                .max_by_key(|id| (behind(&order, &devices, *id), -id))
                .filter(|id| behind(&order, &devices, *id) > 0);
            let zones: BTreeSet<i64> = devices.iter().filter_map(|id| by_id.get(id)).map(|a| a.zone).collect();
            let wide = wholes.iter().any(|(all, _)| part(all)) || front.is_some_and(|f| behind(&order, &devices, f) >= 2);
            let major = wide || devices.iter().any(|id| by_id.get(id).is_some_and(|a| a.critical));
            Group { devices, zones, front, major, wide, everything }
        })
        .collect();
    out.sort_by_key(|g| g.devices.first().copied());
    out
}

fn behind(order: &HashMap<i64, Option<i64>>, devices: &BTreeSet<i64>, front: i64) -> usize {
    devices.iter().filter(|id| in_front(order, **id).contains(&front)).count()
}

/// "Kho, Tòa B" for one area; the building when several of its areas are concerned.
pub fn place(park: &Park, zones: &BTreeSet<i64>) -> String {
    let named: Vec<_> = park.zones.iter().filter(|z| zones.contains(&z.id)).collect();
    let site = |id: i64| park.sites.iter().find(|s| s.id == id).map_or("", |s| s.name.as_str());
    if let [z] = named[..] {
        return format!("{}, {}", z.name, site(z.site));
    }
    let mut sites: Vec<&str> = named.iter().map(|z| site(z.site)).collect();
    sites.dedup();
    if sites.len() > 2 { format!("{} (+{})", sites[..2].join(", "), sites.len() - 2) } else { sites.join(", ") }
}

fn begin(db: &Connection, now: i64, g: &Group, place: &str, silent: &HashMap<i64, i64>) -> Result<i64> {
    let began = g.devices.iter().map(|id| silent[id]).min().unwrap_or(now);
    // A number is never used twice, also when its fault went into another one: incidents and messages know a fault by it.
    let used: i64 = db.query_row(
        "SELECT MAX(COALESCE((SELECT MAX(id) FROM monitor_fault),0),COALESCE((SELECT CAST(value AS INTEGER) FROM base_setting WHERE key=?1),0),
           COALESCE((SELECT MAX(CAST(substr(ref,7) AS INTEGER)) FROM base_event WHERE ref LIKE 'fault:%'),0))",
        [NUMBER],
        |r| r.get(0),
    )?;
    let id = used + 1;
    db::set(db, NUMBER, &id.to_string())?;
    db.execute(
        "INSERT INTO monitor_fault(id,began,front,major,place,devices) VALUES(?1,?2,?3,?4,?5,?6)",
        params![id, began, g.front, g.major, place, g.devices.len() as i64],
    )?;
    db::event(
        db,
        now,
        "fault.began",
        &format!("fault:{id}"),
        &json!({"began": began, "place": place, "major": g.major, "everything": g.everything, "devices": g.devices.len(), "assets": g.devices}),
    )?;
    Ok(id)
}

/// The open fault that all devices of this group were part of until a short while ago.
fn again(db: &Connection, g: &Group, silent: &HashMap<i64, i64>) -> Result<Option<i64>> {
    let mut ask =
        db.prepare_cached("SELECT MIN(l.fault) FROM monitor_loss l JOIN monitor_fault f ON f.id=l.fault WHERE l.asset=?1 AND l.ended>=?2 AND f.ended IS NULL")?;
    let mut all = g.devices.iter().map(|id| ask.query_row([*id, silent[id] - TOGETHER], |r| r.get::<_, Option<i64>>(0)));
    let Some(first) = all.next().transpose()?.flatten() else { return Ok(None) };
    for one in all {
        if one? != Some(first) {
            return Ok(None);
        }
    }
    Ok(Some(first))
}

/// The event says how many of its devices answered again, and how many are `aside`: they never did, but were paused, taken out,
/// changed or put into maintenance. Those that are still silent have a fault of their own.
fn end(db: &Connection, now: i64, fault: i64, ended: i64, silent: &HashMap<i64, i64>, back: &impl Fn(i64) -> Option<i64>) -> Result<()> {
    if db.execute("UPDATE monitor_fault SET ended=MAX(began,?2) WHERE id=?1 AND ended IS NULL", [fault, ended])? == 1 {
        let all =
            db.prepare_cached("SELECT DISTINCT asset FROM monitor_loss WHERE fault=?1")?.query_map([fault], |r| r.get(0))?.collect::<Result<Vec<i64>, _>>()?;
        let (came, away): (Vec<i64>, Vec<i64>) = all.into_iter().filter(|id| !silent.contains_key(id)).partition(|id| back(*id).is_some());
        db::event(db, now, "fault.ended", &format!("fault:{fault}"), &json!({"ended": ended, "back": came.len(), "aside": away.len()}))?;
    }
    Ok(())
}

/// Writes down what is silent now: begins, joins and ends faults. `silent` says since when, `back` when a device came back.
/// Gives back when to look again although no answer changes.
pub fn record(
    db: &Connection,
    now: i64,
    park: &Park,
    silent: &HashMap<i64, i64>,
    answered: &HashSet<i64>,
    back: impl Fn(i64) -> Option<i64>,
) -> Result<Option<i64>> {
    let open: Vec<(i64, i64, i64, i64)> = db
        .prepare_cached("SELECT id,asset,fault,began FROM monitor_loss WHERE ended IS NULL")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;
    let mut touched = BTreeSet::new();
    let mut fault_of = HashMap::new();
    for (loss, asset, fault, began) in open {
        if silent.contains_key(&asset) {
            fault_of.insert(asset, fault);
        } else {
            db.execute("UPDATE monitor_loss SET ended=?2 WHERE id=?1", params![loss, back(asset).unwrap_or(now).clamp(began, now.max(began))])?;
            touched.insert(fault);
        }
    }
    let mut now_of: HashMap<i64, Vec<(Group, String)>> = HashMap::new();
    for g in groups(park, silent, answered) {
        let known: BTreeSet<i64> = g.devices.iter().filter_map(|id| fault_of.get(id).copied()).collect();
        let place = place(park, &g.zones);
        // A device that comes and goes belongs to the fault it was just part of.
        let known = if known.is_empty() { again(db, &g, silent)?.into_iter().collect() } else { known };
        let fault = match known.first() {
            Some(&first) => {
                for &other in known.iter().skip(1) {
                    db.execute("UPDATE monitor_loss SET fault=?1 WHERE fault=?2", [first, other])?;
                    db.execute("INSERT OR IGNORE INTO monitor_fault_zone SELECT ?1,zone FROM monitor_fault_zone WHERE fault=?2", [first, other])?;
                    db.execute("UPDATE monitor_fault SET began=MIN(began,(SELECT began FROM monitor_fault WHERE id=?2)) WHERE id=?1", [first, other])?;
                    db.execute("DELETE FROM monitor_fault WHERE id=?1", [other])?;
                    db::event(db, now, "fault.joined", &format!("fault:{other}"), &json!({"into": format!("fault:{first}")}))?;
                    // Another part of it may be in a group of its own, before or after this one.
                    fault_of.values_mut().filter(|f| **f == other).for_each(|f| *f = first);
                    if let Some(parts) = now_of.remove(&other) {
                        now_of.entry(first).or_default().extend(parts);
                    }
                }
                first
            }
            None => begin(db, now, &g, &place, silent)?,
        };
        let (was_major, had): (bool, i64) = db.query_row("SELECT major,devices FROM monitor_fault WHERE id=?1", [fault], |r| Ok((r.get(0)?, r.get(1)?)))?;
        if g.major && !was_major {
            db.execute("UPDATE monitor_fault SET major=1 WHERE id=?1", [fault])?;
            if !known.is_empty() {
                db::event(db, now, "fault.major", &format!("fault:{fault}"), &json!({"place": place, "everything": g.everything}))?;
            }
        }
        // The largest extent stays on record while the fault gets smaller.
        if g.devices.len() as i64 > had || (known.is_empty() || known.len() > 1) {
            db.execute(
                "UPDATE monitor_fault SET devices=MAX(devices,?2),front=?3,place=?4 WHERE id=?1",
                params![fault, g.devices.len() as i64, g.front, place],
            )?;
        }
        for z in &g.zones {
            db.execute("INSERT OR IGNORE INTO monitor_fault_zone VALUES(?1,?2)", [fault, *z])?;
        }
        let more: Vec<i64> = g.devices.iter().copied().filter(|id| !fault_of.contains_key(id)).collect();
        if !known.is_empty() && !more.is_empty() {
            db::event(db, now, "fault.more", &format!("fault:{fault}"), &json!({"assets": more}))?;
        }
        for id in &more {
            db.execute("INSERT INTO monitor_loss(asset,fault,began) VALUES(?1,?2,?3)", params![id, fault, silent[id]])?;
        }
        touched.remove(&fault);
        now_of.entry(fault).or_default().push((g, place));
    }
    for fault in touched {
        let ended: i64 = db.query_row("SELECT COALESCE(MAX(COALESCE(ended,?2)),?2) FROM monitor_loss WHERE fault=?1", [fault, now], |r| r.get(0))?;
        let still: i64 = db.query_row("SELECT COUNT(*) FROM monitor_loss WHERE fault=?1 AND ended IS NULL", [fault], |r| r.get(0))?;
        if still == 0 {
            end(db, now, fault, ended, silent, &back)?;
        }
    }
    // A large fault of which only single devices are left is over, and those are a fault of their own. Otherwise one device
    // that never comes back would keep the walls red, and the next large fault would not be a new one.
    let large: Vec<(i64, i64)> = db
        .prepare_cached("SELECT f.id,MAX(l.ended) FROM monitor_fault f JOIN monitor_loss l ON l.fault=f.id WHERE f.ended IS NULL AND f.major GROUP BY f.id HAVING MAX(l.ended) IS NOT NULL")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut look: Option<i64> = None;
    for (fault, last) in large {
        let Some(rest) = now_of.get(&fault).filter(|all| !all.iter().any(|(g, _)| g.wide)) else { continue };
        let had: i64 = db.query_row("SELECT COUNT(DISTINCT asset) FROM monitor_loss WHERE fault=?1", [fault], |r| r.get(0))?;
        // An important device and one behind it were never more than that device.
        let small = had <= 2 && rest.iter().any(|(g, _)| g.major);
        if small || 2 * rest.iter().map(|(g, _)| g.devices.len() as i64).sum::<i64>() > had {
            continue;
        }
        if now < last + SETTLED {
            look = Some(look.map_or(last + SETTLED, |t| t.min(last + SETTLED)));
            continue;
        }
        end(db, now, fault, last, silent, &back)?;
        for (g, place) in rest {
            let id = begin(db, now, g, place, silent)?;
            for z in &g.zones {
                db.execute("INSERT INTO monitor_fault_zone VALUES(?1,?2)", [id, *z])?;
            }
            for d in &g.devices {
                db.execute("UPDATE monitor_loss SET fault=?1 WHERE asset=?2 AND ended IS NULL", [id, *d])?;
            }
        }
    }
    Ok(look)
}

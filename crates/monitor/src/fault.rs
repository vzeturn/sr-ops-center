//! Which silent devices are one fault, and the record of it.

use base::{
    Result,
    asset::{Park, in_front},
    db, json,
    rusqlite::{Connection, params},
};
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub devices: BTreeSet<i64>,
    pub zones: BTreeSet<i64>,
    /// The device the others stand behind, when that was entered.
    pub front: Option<i64>,
    /// Takes the whole screen of a TV.
    pub major: bool,
    /// Nothing answers at all: perhaps the server itself is cut off.
    pub everything: bool,
}

/// Divides the silent devices into faults. `answered` are all devices that ever answered and are not in maintenance.
pub fn groups(park: &Park, silent: &HashSet<i64>, answered: &HashSet<i64>) -> Vec<Group> {
    let order: HashMap<i64, Option<i64>> = park.assets.iter().map(|a| (a.id, a.behind)).collect();
    let mut part_of: HashMap<i64, i64> = silent.iter().map(|&id| (id, id)).collect();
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
    for &id in silent {
        if let Some(front) = in_front(&order, id).first().filter(|f| silent.contains(f)) {
            join(id, *front);
        }
    }
    // A whole area, and then a whole building, went away together.
    let whole = |members: Vec<i64>| {
        let known: Vec<i64> = members.into_iter().filter(|id| answered.contains(id)).collect();
        (known.len() >= 2 && known.iter().all(|id| silent.contains(id))).then_some(known)
    };
    let mut whole_zones = HashSet::new();
    for z in &park.zones {
        if let Some(all) = whole(park.assets.iter().filter(|a| a.zone == z.id).map(|a| a.id).collect()) {
            whole_zones.insert(z.id);
            all.windows(2).for_each(|w| join(w[0], w[1]));
        }
    }
    for s in &park.sites {
        if let Some(all) = whole(park.assets.iter().filter(|a| a.site == s.id).map(|a| a.id).collect()) {
            all.windows(2).for_each(|w| join(w[0], w[1]));
        }
    }
    let everything = silent.len() >= 3 && silent.len() == answered.len();
    if everything {
        let all: Vec<i64> = silent.iter().copied().collect();
        all.windows(2).for_each(|w| join(w[0], w[1]));
    }

    let by_id = park.by_id();
    let mut parts: HashMap<i64, BTreeSet<i64>> = HashMap::new();
    for &id in silent {
        parts.entry(head(&part_of, id)).or_default().insert(id);
    }
    let mut out: Vec<Group> = parts
        .into_values()
        .map(|devices| {
            let front = devices
                .iter()
                .copied()
                .filter(|id| !in_front(&order, *id).first().is_some_and(|f| devices.contains(f)))
                .max_by_key(|id| (behind(&order, &devices, *id), -id))
                .filter(|id| behind(&order, &devices, *id) > 0);
            let zones: BTreeSet<i64> = devices.iter().filter_map(|id| by_id.get(id)).map(|a| a.zone).collect();
            let major = everything
                || zones.iter().any(|z| whole_zones.contains(z))
                || devices.iter().any(|id| by_id.get(id).is_some_and(|a| a.critical))
                || front.is_some_and(|f| behind(&order, &devices, f) >= 2);
            Group { devices, zones, front, major, everything }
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

/// Writes down what is silent now: begins, joins and ends faults. `silent` says since when, `back` when a device came back.
pub fn record(db: &Connection, now: i64, park: &Park, silent: &HashMap<i64, i64>, answered: &HashSet<i64>, back: impl Fn(i64) -> Option<i64>) -> Result<()> {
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
    let ids: HashSet<i64> = silent.keys().copied().collect();
    for g in groups(park, &ids, answered) {
        let known: BTreeSet<i64> = g.devices.iter().filter_map(|id| fault_of.get(id).copied()).collect();
        let began = g.devices.iter().map(|id| silent[id]).min().unwrap_or(now);
        let place = place(park, &g.zones);
        let fault = match known.first() {
            Some(&first) => {
                for &other in known.iter().skip(1) {
                    db.execute("UPDATE monitor_loss SET fault=?1 WHERE fault=?2", [first, other])?;
                    db.execute("INSERT OR IGNORE INTO monitor_fault_zone SELECT ?1,zone FROM monitor_fault_zone WHERE fault=?2", [first, other])?;
                    db.execute("UPDATE monitor_fault SET began=MIN(began,(SELECT began FROM monitor_fault WHERE id=?2)) WHERE id=?1", [first, other])?;
                    db.execute("DELETE FROM monitor_fault WHERE id=?1", [other])?;
                    db::event(db, now, "fault.joined", &format!("fault:{other}"), &json!({"into": format!("fault:{first}")}))?;
                }
                first
            }
            None => {
                db.execute(
                    "INSERT INTO monitor_fault(began,front,major,place,devices) VALUES(?1,?2,0,?3,?4)",
                    params![began, g.front, place, g.devices.len() as i64],
                )?;
                let id = db.last_insert_rowid();
                db::event(
                    db,
                    now,
                    "fault.began",
                    &format!("fault:{id}"),
                    &json!({"began": began, "place": place, "major": g.major, "everything": g.everything, "devices": g.devices.len(), "assets": g.devices}),
                )?;
                id
            }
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
    }
    for fault in touched {
        let ended: i64 = db.query_row("SELECT COALESCE(MAX(COALESCE(ended,?2)),?2) FROM monitor_loss WHERE fault=?1", [fault, now], |r| r.get(0))?;
        let still: i64 = db.query_row("SELECT COUNT(*) FROM monitor_loss WHERE fault=?1 AND ended IS NULL", [fault], |r| r.get(0))?;
        if still == 0 && db.execute("UPDATE monitor_fault SET ended=MAX(began,?2) WHERE id=?1 AND ended IS NULL", [fault, ended])? == 1 {
            db::event(db, now, "fault.ended", &format!("fault:{fault}"), &json!({"ended": ended}))?;
        }
    }
    Ok(())
}

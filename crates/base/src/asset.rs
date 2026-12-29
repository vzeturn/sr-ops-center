//! Buildings, areas and devices, and which device stands behind which.

use crate::{Result, bail, refuse};
use rusqlite::{Connection, params};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
pub struct Site {
    pub id: i64,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct Zone {
    pub id: i64,
    pub site: i64,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct Asset {
    pub id: i64,
    pub zone: i64,
    pub site: i64,
    pub address: String,
    pub kind: String,
    pub behind: Option<i64>,
    pub critical: bool,
    pub maint: Option<(i64, i64)>,
}

impl Asset {
    pub fn in_maintenance(&self, now: i64) -> bool {
        self.maint.is_some_and(|(from, until)| from <= now && now < until)
    }
}

/// Everything that is watched, in the order in which people arranged it.
#[derive(Clone, Debug, Default)]
pub struct Park {
    pub sites: Vec<Site>,
    pub zones: Vec<Zone>,
    pub assets: Vec<Asset>,
}

impl Park {
    pub fn load(db: &Connection) -> Result<Park> {
        let sites = db
            .prepare_cached("SELECT id,name FROM base_site ORDER BY pos,name")?
            .query_map([], |r| Ok(Site { id: r.get(0)?, name: r.get(1)? }))?
            .collect::<Result<_, _>>()?;
        let zones = db
            .prepare_cached("SELECT id,site,name FROM base_zone ORDER BY pos,name")?
            .query_map([], |r| Ok(Zone { id: r.get(0)?, site: r.get(1)?, name: r.get(2)? }))?
            .collect::<Result<_, _>>()?;
        let assets = db
            .prepare_cached("SELECT a.id,a.zone,z.site,a.address,a.kind,a.behind,a.critical,a.maint_from,a.maint_until FROM base_asset a JOIN base_zone z ON z.id=a.zone WHERE a.removed IS NULL ORDER BY a.id")?
            .query_map([], |r| {
                let maint = r.get::<_, Option<i64>>(7)?.map(|f| Ok::<_, rusqlite::Error>((f, r.get::<_, Option<i64>>(8)?.unwrap_or(i64::MAX)))).transpose()?;
                Ok(Asset { id: r.get(0)?, zone: r.get(1)?, site: r.get(2)?, address: r.get(3)?, kind: r.get(4)?, behind: r.get(5)?, critical: r.get(6)?, maint })
            })?
            .collect::<Result<_, _>>()?;
        Ok(Park { sites, zones, assets })
    }

    pub fn by_id(&self) -> HashMap<i64, &Asset> {
        self.assets.iter().map(|a| (a.id, a)).collect()
    }
}

/// The devices in front of `id`, nearest first. Stops at a circle instead of running for ever.
pub fn in_front(behind: &HashMap<i64, Option<i64>>, id: i64) -> Vec<i64> {
    let (mut seen, mut path, mut at) = (HashSet::from([id]), Vec::new(), id);
    while let Some(Some(next)) = behind.get(&at) {
        if !behind.contains_key(next) || !seen.insert(*next) {
            break;
        }
        path.push(*next);
        at = *next;
    }
    path
}

pub fn site(db: &Connection, name: &str) -> Result<i64> {
    db.execute("INSERT INTO base_site(name,pos) VALUES(?1,(SELECT COUNT(*) FROM base_site)) ON CONFLICT(name) DO NOTHING", [name])?;
    Ok(db.query_row("SELECT id FROM base_site WHERE name=?1", [name], |r| r.get(0))?)
}

pub fn zone(db: &Connection, site: i64, name: &str) -> Result<i64> {
    db.execute(
        "INSERT INTO base_zone(site,name,pos) VALUES(?1,?2,(SELECT COUNT(*) FROM base_zone WHERE site=?1)) ON CONFLICT(site,name) DO NOTHING",
        params![site, name],
    )?;
    Ok(db.query_row("SELECT id FROM base_zone WHERE site=?1 AND name=?2", params![site, name], |r| r.get(0))?)
}

/// What every device needs, in words for the person who typed it.
pub fn check(name: &str, address: &str) -> Result<()> {
    let (name, address) = (name.trim(), address.trim());
    if name.is_empty() {
        return Err(refuse("Thiếu tên.", "The name is missing."));
    }
    if name.chars().count() > 120 || name.chars().any(char::is_control) {
        return Err(refuse("Tên dài quá 120 ký tự hoặc có ký tự lạ.", "The name is longer than 120 characters or has strange ones."));
    }
    if address.is_empty() {
        return Err(refuse("Thiếu địa chỉ.", "The address is missing."));
    }
    let letters = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '%');
    if address.len() > 253 || address.starts_with('-') || !address.chars().all(letters) {
        return Err(refuse(
            "Địa chỉ phải là IP hoặc tên máy, không có dấu cách hay đường dẫn.",
            "The address must be an IP or a host name, without spaces or a path.",
        ));
    }
    Ok(())
}

pub fn add(db: &Connection, now: i64, zone: i64, name: &str, address: &str) -> Result<i64> {
    check(name, address)?;
    let (name, address) = (name.trim(), address.trim());
    db.execute("INSERT INTO base_asset(zone,name,address,created) VALUES(?1,?2,?3,?4)", params![zone, name, address, now])?;
    Ok(db.last_insert_rowid())
}

/// Enters that `id` stands behind `front`. A circle is refused.
pub fn set_behind(db: &Connection, id: i64, front: Option<i64>) -> Result<()> {
    if let Some(front) = front {
        let order = db
            .prepare("SELECT id,behind FROM base_asset WHERE removed IS NULL")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<HashMap<i64, Option<i64>>, _>>()?;
        if !order.contains_key(&front) || front == id || in_front(&order, front).contains(&id) {
            bail!("a device cannot stand behind itself");
        }
    }
    db.execute("UPDATE base_asset SET behind=?2 WHERE id=?1", params![id, front])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_circle_is_refused_and_harmless_in_the_data() {
        let db = crate::db::for_test(&[]);
        let z = zone(&db, site(&db, "A").unwrap(), "x").unwrap();
        let ids: Vec<i64> = (0..3).map(|i| add(&db, 0, z, &format!("d{i}"), "10.0.0.1").unwrap()).collect();
        set_behind(&db, ids[1], Some(ids[0])).unwrap();
        set_behind(&db, ids[2], Some(ids[1])).unwrap();
        assert!(set_behind(&db, ids[0], Some(ids[2])).is_err());
        assert!(set_behind(&db, ids[0], Some(ids[0])).is_err());
        assert!(set_behind(&db, ids[0], Some(99)).is_err());
        let circle = HashMap::from([(1, Some(2)), (2, Some(3)), (3, Some(1))]);
        assert_eq!(in_front(&circle, 1), [2, 3]);
    }

    #[test]
    fn an_address_with_a_space_or_nothing_is_refused() {
        let db = crate::db::for_test(&[]);
        let z = zone(&db, site(&db, "A").unwrap(), "x").unwrap();
        for bad in ["", "  ", "10.0.0.1 -x", "a\nb"] {
            assert!(add(&db, 0, z, "n", bad).is_err(), "{bad:?}");
        }
    }
}

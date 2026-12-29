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
    /// Since when nobody asks it any more, until a person says so.
    pub paused: Option<i64>,
    /// Seconds between two questions, when it is not the general value.
    pub every: Option<i64>,
    /// So many questions without an answer are a loss, when it is not the general value.
    pub misses: Option<u32>,
}

/// What a person may enter as the pace of one device, in seconds, and as the number of misses.
pub const EVERY: std::ops::RangeInclusive<i64> = 5..=3600;
pub const MISSES: std::ops::RangeInclusive<i64> = 1..=20;

impl Asset {
    pub fn in_maintenance(&self, now: i64) -> bool {
        self.paused.is_some() || self.maint.is_some_and(|(from, until)| from <= now && now < until)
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
            .prepare_cached("SELECT a.id,a.zone,z.site,a.address,a.kind,a.behind,a.critical,a.maint_from,a.maint_until,a.paused,a.every,a.misses FROM base_asset a JOIN base_zone z ON z.id=a.zone WHERE a.removed IS NULL ORDER BY a.id")?
            .query_map([], |r| {
                let maint = r.get::<_, Option<i64>>(7)?.map(|f| Ok::<_, rusqlite::Error>((f, r.get::<_, Option<i64>>(8)?.unwrap_or(i64::MAX)))).transpose()?;
                Ok(Asset {
                    id: r.get(0)?,
                    zone: r.get(1)?,
                    site: r.get(2)?,
                    address: r.get(3)?,
                    kind: r.get(4)?,
                    behind: r.get(5)?,
                    critical: r.get(6)?,
                    maint,
                    paused: r.get(9)?,
                    every: r.get(10)?,
                    misses: r.get(11)?,
                })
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
    if way(address).is_none() {
        return Err(refuse(
            "Địa chỉ phải là IP hoặc tên máy. Cổng ghi tcp://máy:cổng, trang web ghi http:// hoặc https:// như trên trình duyệt, không kèm tài khoản, dấu cách, và không có phần từ dấu ? hay dấu # trở đi.",
            "The address must be an IP or a host name. A port is written tcp://host:port, a web page http:// or https:// as in the browser, without an account or a space, and without what follows a ? or a #.",
        ));
    }
    Ok(())
}

/// How a device is asked. The address alone says it, so a list needs no further column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way<'a> {
    Ping(&'a str),
    Port { host: &'a str, port: u16 },
    Web { tls: bool, host: &'a str, port: u16, path: &'a str },
}

/// Nothing if the address is none. An account in it is refused, and so is all behind a question mark, where keys are found:
/// everybody who may read sees the address.
pub fn way(address: &str) -> Option<Way<'_>> {
    let named = |h: &str| {
        h.len() <= 253
            && h.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
            && h.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    };
    let v6 = |h: &str| h.parse::<std::net::Ipv6Addr>().is_ok();
    let Some((scheme, rest)) = address.split_once("://") else {
        let (ip, scope) = address.split_once('%').unwrap_or((address, "0"));
        let scoped = v6(ip) && !scope.is_empty() && scope.chars().all(|c| c.is_ascii_alphanumeric());
        return (named(address) || scoped).then_some(Way::Ping(address));
    };
    let (place, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    let (host, port) = match place.strip_prefix('[') {
        Some(p) => p.split_once(']').filter(|x| v6(x.0))?,
        None => Some(place.split_at(place.find(':').unwrap_or(place.len()))).filter(|x| named(x.0))?,
    };
    let port = match port.strip_prefix(':') {
        Some(p) if p.chars().all(|c| c.is_ascii_digit()) => Some(p.parse().ok().filter(|p| *p > 0)?),
        None if port.is_empty() => None,
        _ => return None,
    };
    if address.len() > 500 || !path.chars().all(|c| c.is_ascii_graphic() && !matches!(c, '?' | '@' | '#' | '"' | '<' | '>' | '\\')) {
        return None;
    }
    match scheme.to_ascii_lowercase().as_str() {
        "tcp" if path.is_empty() => Some(Way::Port { host, port: port? }),
        "http" => Some(Way::Web { tls: false, host, port: port.unwrap_or(80), path }),
        "https" => Some(Way::Web { tls: true, host, port: port.unwrap_or(443), path }),
        _ => None,
    }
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
    fn the_address_says_how_a_device_is_asked() {
        let web = |tls, host, port, path| Some(Way::Web { tls, host, port, path });
        for (address, want) in [
            ("10.0.0.1", Some(Way::Ping("10.0.0.1"))),
            ("srv-1.example", Some(Way::Ping("srv-1.example"))),
            ("fe80::1%12", Some(Way::Ping("fe80::1%12"))),
            ("tcp://srv:1433", Some(Way::Port { host: "srv", port: 1433 })),
            ("tcp://[fd00::1]:22", Some(Way::Port { host: "fd00::1", port: 22 })),
            ("http://srv", web(false, "srv", 80, "")),
            ("HTTPS://srv:8443/a/b.html", web(true, "srv", 8443, "/a/b.html")),
            ("https://[fd00::1]/x", web(true, "fd00::1", 443, "/x")),
        ] {
            assert_eq!(way(address), want, "{address}");
        }
        for wrong in [
            "",
            "-srv",
            "a b",
            "a/b",
            "srv:443",
            "10.0.0.1%1",
            "ftp://srv",
            "tcp://srv",
            "tcp://srv:0",
            "tcp://srv:70000",
            "tcp://srv:+22",
            "tcp://srv:22/x",
            "tcp://:22",
            "http://",
            "http:///x",
            "http://user:secret@srv/",
            "http://user@srv/",
            "http://srv:/",
            "http://srv:80x/",
            "http://srv/a b",
            "http://srv/#top",
            "http://srv?x",
            "http://srv/?token=x",
            "http://user:1/2@srv/",
            "http://srv/\r\nX: y",
            "http://srv/trang-chủ",
            "http://[srv]/",
            "http://[fd00::1/",
            "http://[fd00::1]x/",
            "http://-srv/",
        ] {
            assert_eq!(way(wrong), None, "{wrong}");
        }
        assert_eq!(way(&format!("http://srv/{}", "a".repeat(500))), None);
    }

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

//! What was read last, as plain numbers, for those who keep them over time. Only what is fresh, of devices that answer.

use crate::OLD;
use base::{
    Result, Value,
    rusqlite::{Connection, OptionalExtension},
    serde_json,
};
use std::collections::HashMap;

/// One number of one device at one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Figure {
    /// The row of the device now. It is known again by `link` and `key`.
    pub thing: i64,
    pub link: i64,
    pub key: String,
    pub device: String,
    pub address: String,
    /// "cpu", "memory", "clients", "supply", "disk", "battery", "runtime", "ups_load" or "speed".
    pub measure: &'static str,
    /// Which toner, volume or port; empty for the whole device.
    pub part: String,
    pub value: f64,
    pub unit: &'static str,
    /// When the device said it.
    pub at: i64,
}

/// The name and the place of a device by its row: connection, key, name.
pub fn thing(db: &Connection, id: i64) -> Result<Option<(i64, String, String)>> {
    Ok(db.query_row("SELECT link,key,name FROM connect_thing WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?)
}

/// The numbers of one device: measure, part, value, unit.
fn numbers(cpu: Option<f64>, memory: Option<f64>, detail: &Value) -> Vec<(&'static str, String, f64, &'static str)> {
    let mut out = Vec::new();
    let mut one = |measure, part: &str, value: Option<f64>, unit| {
        if let Some(value) = value.filter(|n| n.is_finite() && *n >= 0.0) {
            out.push((measure, part.to_string(), value, unit));
        }
    };
    one("cpu", "", cpu, "%");
    one("memory", "", memory, "%");
    one("clients", "", detail["clients"].as_f64(), "");
    one("battery", "", detail["ups"]["charge"].as_f64(), "%");
    one("runtime", "", detail["ups"]["minutes"].as_f64(), "min");
    one("ups_load", "", detail["ups"]["load"].as_f64(), "%");
    let list = |of: &str| detail[of].as_array().map(Vec::as_slice).unwrap_or_default();
    // Two of the same name are told apart by their order.
    let mut count: HashMap<String, u32> = HashMap::new();
    let mut unique = |measure: &str, name: &str| {
        let n = count.entry(format!("{measure} {name}")).or_default();
        *n += 1;
        if *n == 1 { name.to_string() } else { format!("{name} #{n}") }
    };
    for s in list("supplies") {
        let part = unique("supply", s["name"].as_str().unwrap_or(""));
        one("supply", &part, s["percent"].as_f64(), "%");
    }
    for s in list("volumes") {
        let part = unique("disk", s["name"].as_str().unwrap_or(""));
        let used = match (s["used"].as_f64(), s["size"].as_f64()) {
            (Some(used), Some(size)) if size > 0.0 => Some(100.0 * used / size),
            _ => None,
        };
        one("disk", &part, used, "%");
    }
    for p in list("ports") {
        let part = unique("speed", p["name"].as_str().unwrap_or(""));
        one("speed", &part, p["speed"].as_f64().filter(|n| *n > 0.0 && p["up"] == true), "Mbps");
    }
    out
}

/// Every number of every device that answers and was read lately.
pub fn figures(db: &Connection, now: i64) -> Result<Vec<Figure>> {
    let mut query = db.prepare_cached(
        "SELECT t.id,t.link,t.key,t.name,t.address,t.cpu,t.memory,t.detail,t.detailed FROM connect_thing t JOIN connect_link l ON l.id=t.link
         WHERE l.active AND l.ran>=?1 AND t.state='on' AND t.detailed>=?1 ORDER BY t.id",
    )?;
    let mut rows = query.query([now - OLD])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let detail: Value = r.get::<_, Option<String>>(7)?.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let (thing, link, key, device, address, at): (i64, i64, String, String, String, i64) =
            (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(8)?);
        for (measure, part, value, unit) in numbers(r.get(5)?, r.get(6)?, &detail) {
            let (key, device, address) = (key.clone(), device.clone(), address.clone());
            out.push(Figure { thing, link, key, device, address, measure, part, value, unit, at });
        }
    }
    Ok(out)
}

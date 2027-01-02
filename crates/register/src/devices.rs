//! The devices of the product, and how a text of the workbook (a code, a name, an address) finds one of them.

use crate::store::Values;
use base::{Lang, Result, rusqlite::Connection, serde_json};
use std::collections::HashMap;

pub(crate) struct Device {
    pub id: i64,
    pub name: String,
    pub address: String,
    pub owner: String,
    pub live: bool,
}

pub(crate) struct Devices {
    pub all: Vec<Device>,
    at: HashMap<i64, usize>,
    /// The devices that are not removed, by name and by address in small letters.
    names: HashMap<String, Vec<i64>>,
    addresses: HashMap<String, Vec<i64>>,
    /// What each device row names its device with, by its code in small letters.
    codes: HashMap<String, String>,
}

impl Devices {
    pub fn load(db: &Connection) -> Result<Devices> {
        let all: Vec<Device> = db
            .prepare_cached("SELECT id,name,address,owner,removed IS NULL FROM base_asset ORDER BY name,id")?
            .query_map([], |r| Ok(Device { id: r.get(0)?, name: r.get(1)?, address: r.get(2)?, owner: r.get(3)?, live: r.get(4)? }))?
            .collect::<std::result::Result<_, _>>()?;
        let mut codes = HashMap::new();
        let mut q = db.prepare_cached("SELECT key,data FROM register_row WHERE kind='device' AND removed IS NULL")?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            let mut values: Values = serde_json::from_str(&r.get::<_, String>(1)?)?;
            codes.insert(r.get(0)?, values.remove("name").unwrap_or_default());
        }
        let by = |of: fn(&Device) -> &str| {
            let mut out: HashMap<String, Vec<i64>> = HashMap::new();
            for d in all.iter().filter(|d| d.live) {
                out.entry(of(d).to_lowercase()).or_default().push(d.id);
            }
            out
        };
        Ok(Devices { at: all.iter().enumerate().map(|(n, d)| (d.id, n)).collect(), names: by(|d| &d.name), addresses: by(|d| &d.address), all, codes })
    }

    pub fn get(&self, id: i64) -> Option<&Device> {
        self.at.get(&id).map(|&n| &self.all[n])
    }

    /// By "#12", or by the name or else the address of exactly one device. Two that fit are none.
    pub fn direct(&self, text: &str) -> Option<i64> {
        if let Some(id) = text.strip_prefix('#') {
            return id.parse().ok().filter(|&id| self.get(id).is_some());
        }
        let want = text.to_lowercase();
        match self.names.get(&want).or_else(|| self.addresses.get(&want))?.as_slice() {
            [one] => Some(*one),
            _ => None,
        }
    }

    /// The device row of this code names its device so from now on.
    pub fn code(&mut self, key: String, names: String) {
        self.codes.insert(key, names);
    }

    /// As [`Devices::direct`], but a code of a device row comes first.
    pub fn resolve(&self, text: &str) -> Option<i64> {
        match self.codes.get(&text.to_lowercase()) {
            Some(name) if !name.is_empty() => self.direct(name),
            _ => self.direct(text),
        }
    }

    /// A stored value as a person reads it.
    pub fn show(&self, lang: Lang, stored: &str) -> String {
        match stored.strip_prefix('#').and_then(|id| self.get(id.parse().ok()?)) {
            Some(d) if d.live => d.name.clone(),
            Some(d) => format!("{} ({})", d.name, lang.pick(("đã gỡ", "removed"))),
            None => stored.to_string(),
        }
    }
}

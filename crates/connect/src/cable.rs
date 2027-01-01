//! Cables that devices themselves tell of (LLDP, CDP), said once for both ends.

use base::{Result, Value, rusqlite::Connection, serde_json};
use std::collections::HashMap;

/// One end: the name and the address under which a device is known, as far as it was told.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct End {
    pub name: String,
    pub address: String,
    pub port: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cable {
    /// The one that told of it.
    pub from: End,
    pub to: End,
    /// "LLDP" or "CDP".
    pub by: String,
}

/// What was read last. A device that does not answer now keeps the cables it told of before.
pub fn cables(db: &Connection) -> Result<Vec<Cable>> {
    let mut query =
        db.prepare_cached("SELECT name,address,detail FROM connect_thing WHERE detail LIKE '%\"near\":[{%' OR detail LIKE '%\"mac\":\"%' ORDER BY link,key")?;
    let all = query
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        .map(|r| r.map(|(name, address, detail)| (End { name, address, port: String::new() }, serde_json::from_str::<Value>(&detail).unwrap_or_default())))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    // A neighbour known only by its hardware address is often one that is read itself.
    let by_mac: HashMap<&str, &End> = all.iter().filter_map(|(end, d)| Some((d["mac"].as_str().filter(|m| !m.is_empty())?, end))).collect();
    let mut out = Vec::new();
    for (end, detail) in &all {
        for near in detail["near"].as_array().into_iter().flatten() {
            let word = |key: &str| near[key].as_str().unwrap_or_default().to_string();
            let mut to =
                by_mac.get(word("mac").as_str()).map_or_else(|| End { name: word("name"), address: word("address"), ..End::default() }, |e| (*e).clone());
            to.port = word("far");
            if to.name.is_empty() && to.address.is_empty() {
                continue;
            }
            out.push(Cable { from: End { port: word("port"), ..end.clone() }, to, by: word("by") });
        }
    }
    Ok(out)
}

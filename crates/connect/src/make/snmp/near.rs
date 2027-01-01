//! The cables a device knows of: who is at the other end of each port, by LLDP (IEEE 802.1AB) and by CDP (Cisco).

use super::{Got, Row, Table, Talk, Trouble, Value, below, json};
use std::collections::{BTreeMap, HashMap};

const LLDP: &[u64] = &[1, 0, 8802, 1, 1, 2, 1];
const CDP: &[u64] = &[1, 3, 6, 1, 4, 1, 9, 9, 23, 1, 2, 1, 1];
const NAMES: &[u64] = &[1, 3, 6, 1, 2, 1, 31, 1, 1, 1, 1];
const MOST: usize = 256;

fn bytes<'a>(r: &'a Row, c: u64) -> &'a [u8] {
    match r.0.get(&c) {
        Some(Got::Text(b)) => b,
        _ => &[],
    }
}

fn mac(b: &[u8]) -> String {
    if b.len() == 6 { b.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(":") } else { String::new() }
}

/// The name of a port from its kind, its id and its description. The id may be a hardware address, which nobody reads off a switch.
fn port(kind: Option<i64>, r: &Row, id: u64, about: u64) -> String {
    let (word, about) = (r.text(id), r.text(about));
    match kind {
        Some(3 | 4) if about.is_empty() => mac(bytes(r, id)),
        Some(3 | 4) => about,
        // Assigned locally: often just a number, and then the description says more.
        Some(7) if !about.is_empty() && word.chars().all(|c| c.is_ascii_digit()) => about,
        _ if word.is_empty() => about,
        _ => word,
    }
}

/// The hardware address by which its neighbours know this device.
pub(super) async fn own(talk: &mut Talk) -> Result<String, Trouble> {
    let kind = talk.first(&below(LLDP, &[3, 1])).await?.and_then(|g| g.number());
    match talk.first(&below(LLDP, &[3, 2])).await? {
        Some(Got::Text(b)) if kind == Some(4) => Ok(mac(&b)),
        _ => Ok(String::new()),
    }
}

pub(super) async fn read(talk: &mut Talk) -> Result<Vec<Value>, Trouble> {
    let mut all: BTreeMap<(u64, u64), Value> = BTreeMap::new();
    let far = Table::some(talk, &below(LLDP, &[4, 1, 1]), &[4, 5, 6, 7, 8, 9], MOST).await?;
    if !far.0.is_empty() {
        let here = Table::read(talk, &below(LLDP, &[3, 7, 1]), &[2, 3, 4]).await?;
        // The address is part of the row's name: time, port, neighbour, family 1, four bytes.
        let mut at: HashMap<[u64; 2], String> = HashMap::new();
        for (row, _) in talk.some(&below(LLDP, &[4, 2, 1, 3]), 2 * MOST).await? {
            if let [_, port, far, 1, 4, ip @ ..] = row.as_slice()
                && ip.len() == 4
            {
                at.entry([*port, *far]).or_insert_with(|| ip.iter().map(u64::to_string).collect::<Vec<_>>().join("."));
            }
        }
        for (row, cells) in &far.0 {
            let ([_, local, index], r) = (row.as_slice(), Row(cells)) else { continue };
            let near = here.0.get(&vec![*local]).map(Row).map(|h| port(h.number(2), &h, 3, 4)).unwrap_or_default();
            let chassis = bytes(&r, 5);
            let address = at.get(&[*local, *index]).cloned().or_else(|| match (r.number(4), chassis) {
                (Some(5), [1, ip @ ..]) if ip.len() == 4 => Some(ip.iter().map(u8::to_string).collect::<Vec<_>>().join(".")),
                _ => None,
            });
            all.insert(
                (*local, *index),
                json!({
                    "port": if near.is_empty() { local.to_string() } else { near }, "name": r.text(9), "far": port(r.number(6), &r, 7, 8),
                    "mac": if r.number(4) == Some(4) { mac(chassis) } else { String::new() }, "address": address.unwrap_or_default(), "by": "LLDP",
                }),
            );
        }
    }
    let mut out: Vec<Value> = all.into_values().collect();
    let cisco = Table::some(talk, CDP, &[3, 4, 6, 7], MOST).await?;
    if !cisco.0.is_empty() {
        let names: HashMap<Vec<u64>, String> = talk.column(NAMES).await?.into_iter().map(|(row, got)| (row, got.text())).collect();
        for (row, cells) in &cisco.0 {
            let ([face, _], r) = (row.as_slice(), Row(cells)) else { continue };
            let near = names.get(&vec![*face]).cloned().unwrap_or_else(|| face.to_string());
            let name = r.text(6);
            // Most of them speak both: one cable, said once.
            if out.iter().any(|o| o["port"] == near.as_str() && (o["name"] == name.as_str() || o["name"] == "")) {
                continue;
            }
            let address = match (r.number(3), bytes(&r, 4)) {
                (Some(1), ip) if ip.len() == 4 => ip.iter().map(u8::to_string).collect::<Vec<_>>().join("."),
                _ => String::new(),
            };
            out.push(json!({"port": near, "name": name, "far": r.text(7), "mac": "", "address": address, "by": "CDP"}));
        }
    }
    out.truncate(MOST);
    Ok(out)
}

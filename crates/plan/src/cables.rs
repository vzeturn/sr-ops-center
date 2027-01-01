//! The cables that were read from the devices, between devices of the plan, and what they say about "connected to".

use crate::devices::Device;
use base::{asset, text::fold};
use connect::{Cable, End};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Link {
    pub a: String,
    pub a_port: String,
    pub b: String,
    pub b_port: String,
    pub by: String,
}

/// What the cables would write into the field "connected to" of a device.
#[derive(Debug, PartialEq, Serialize)]
pub struct Hint {
    pub id: String,
    pub parent: String,
    pub port: Option<String>,
}

fn host(address: &str) -> String {
    let host = match asset::way(address) {
        Some(asset::Way::Ping(h) | asset::Way::Port { host: h, .. } | asset::Way::Web { host: h, .. }) => h,
        None => address,
    };
    host.to_lowercase()
}

/// A device tells its name with or without the domain.
fn short(name: &str) -> String {
    let name = fold(name);
    if name.parse::<std::net::IpAddr>().is_ok() { name } else { name.split('.').next().unwrap_or_default().to_string() }
}

/// Each cable once, whoever told of it. Two devices that share a name or an address are nobody: a wrong line is worse than none.
pub fn links(devices: &[Device], told: &[Cable]) -> Vec<Link> {
    type Known<'a> = HashMap<String, Option<&'a str>>;
    let (mut at, mut named) = (Known::new(), Known::new());
    for d in devices.iter().filter(|d| d.r#type != "rack") {
        if !d.address.is_empty() {
            at.entry(host(&d.address)).and_modify(|e| *e = None).or_insert(Some(&d.id));
        }
        named.entry(short(&d.name)).and_modify(|e| *e = None).or_insert(Some(&d.id));
    }
    let who = |e: &End| {
        let by_address = (!e.address.is_empty()).then(|| at.get(&e.address.to_lowercase()).copied().flatten()).flatten();
        by_address.or_else(|| (!e.name.is_empty()).then(|| named.get(&short(&e.name)).copied().flatten()).flatten())
    };
    // For a pair of devices the one that knows more of their cables is believed.
    let mut pairs: BTreeMap<(&str, &str), [Vec<Link>; 2]> = BTreeMap::new();
    for c in told {
        let (Some(from), Some(to)) = (who(&c.from), who(&c.to)) else { continue };
        if from == to {
            continue;
        }
        let turned = from > to;
        let (a, b, x, y) = if turned { (to, from, &c.to, &c.from) } else { (from, to, &c.from, &c.to) };
        let link = Link { a: a.into(), a_port: x.port.clone(), b: b.into(), b_port: y.port.clone(), by: c.by.clone() };
        let side = &mut pairs.entry((a, b)).or_default()[usize::from(turned)];
        if !side.contains(&link) {
            side.push(link);
        }
    }
    pairs.into_values().flat_map(|[one, other]| if other.len() > one.len() { other } else { one }).collect()
}

/// The devices that pass traffic on, and how near to the way out they usually stand.
fn rank(kind: &str) -> Option<u8> {
    match kind {
        "firewall" => Some(0),
        "router" => Some(1),
        "switch" => Some(2),
        _ => None,
    }
}

fn port_number(word: &str) -> Option<String> {
    let digits: String = word.chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
    digits.parse::<u32>().ok().filter(|n| (1..=9999).contains(n)).map(|n| n.to_string())
}

/// From the way out to the ends, along the cables; only for devices that have no "connected to" yet.
pub fn hints(devices: &[Device], links: &[Link]) -> Vec<Hint> {
    let by: HashMap<&str, &Device> = devices.iter().map(|d| (d.id.as_str(), d)).collect();
    let mut next: HashMap<&str, Vec<(&str, &str)>> = HashMap::new();
    for l in links {
        next.entry(&l.a).or_default().push((&l.b, &l.a_port));
        next.entry(&l.b).or_default().push((&l.a, &l.b_port));
    }
    let mut roots: Vec<(u8, usize, &str)> =
        devices.iter().filter_map(|d| Some((rank(&d.r#type)?, usize::MAX - next.get(d.id.as_str())?.len(), d.id.as_str()))).collect();
    roots.sort_unstable();
    let (mut seen, mut out): (HashSet<&str>, Vec<Hint>) = Default::default();
    for (_, _, root) in roots {
        if !seen.insert(root) {
            continue;
        }
        let mut wait = VecDeque::from([root]);
        while let Some(front) = wait.pop_front() {
            for (id, port) in next.get(front).into_iter().flatten() {
                // Only what passes traffic on can have something behind it.
                if rank(&by[front].r#type).is_none() || !seen.insert(id) {
                    continue;
                }
                let d = by[id];
                // Only measured devices stand behind one another.
                if d.parent.is_none() && d.r#type != "vm" && !circle(&by, front, id) && d.id.starts_with('a') && front.starts_with('a') {
                    out.push(Hint { id: d.id.clone(), parent: front.into(), port: port_number(port) });
                }
                wait.push_back(id);
            }
        }
    }
    out
}

/// Whether `front` already stands behind `id`, by what people wrote.
fn circle(by: &HashMap<&str, &Device>, front: &str, id: &str) -> bool {
    let (mut at, mut steps) = (Some(front), 0);
    while let Some(now) = at {
        if now == id || steps > by.len() {
            return true;
        }
        steps += 1;
        at = by.get(now).and_then(|d| d.parent.as_deref());
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, name: &str, kind: &str, address: &str) -> Device {
        Device { id: id.into(), name: name.into(), r#type: kind.into(), address: address.into(), ..Device::default() }
    }

    fn cable(from: (&str, &str), to: (&str, &str, &str)) -> Cable {
        let end = |name: &str, address: &str, port: &str| End { name: name.into(), address: address.into(), port: port.into() };
        Cable { from: end("", from.0, from.1), to: end(to.0, to.1, to.2), by: "LLDP".into() }
    }

    #[test]
    fn a_cable_told_by_both_ends_is_one_and_everything_hangs_on_what_is_nearer_to_the_way_out() {
        let all = [
            device("a1", "FW", "firewall", "192.0.2.1"),
            device("a2", "SW-CORE", "switch", "192.0.2.2"),
            device("a3", "SW-2", "switch", "192.0.2.3"),
            device("a4", "AP-1", "ap", "192.0.2.4"),
            device("a5", "TWIN", "server", "192.0.2.5"),
            device("a6", "TWIN", "server", "192.0.2.6"),
        ];
        let told = [
            cable(("192.0.2.2", "Gi1/0/1"), ("fw.example.org", "", "port3")),
            cable(("192.0.2.2", "Gi1/0/24"), ("", "192.0.2.3", "24")),
            cable(("192.0.2.3", "24"), ("sw-core", "", "Gi1/0/24")),
            cable(("192.0.2.3", "7"), ("AP-1", "", "eth0")),
            cable(("192.0.2.3", "8"), ("TWIN", "", "eth0")),
        ];
        let links = links(&all, &told);
        let pairs: Vec<_> = links.iter().map(|l| (l.a.as_str(), l.a_port.as_str(), l.b.as_str(), l.b_port.as_str())).collect();
        assert_eq!(pairs, [("a1", "port3", "a2", "Gi1/0/1"), ("a2", "Gi1/0/24", "a3", "24"), ("a3", "7", "a4", "eth0")]);
        let hints: Vec<_> = hints(&all, &links).into_iter().map(|h| (h.id, h.parent, h.port.unwrap_or_default())).collect();
        let want = [("a2", "a1", "3"), ("a3", "a2", "24"), ("a4", "a3", "7")].map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()));
        assert_eq!(hints, want);
    }
}

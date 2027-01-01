//! Cisco Meraki by its Dashboard API, version 1: the cloud of the maker knows every device of an organization. The key of an
//! administrator who may only read is enough.

use super::{By, Field, Kind, Seen, State, Thing, Tried, snmp::note, text};
use crate::reach::{Line, STRANGE, Trouble, other};
use base::{Value, json};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// Where the maker runs this cloud: most countries, Canada, China, India and the government of the United States.
const HOSTS: &[&str] = &["https://api.meraki.com", "https://api.meraki.ca", "https://api.meraki.cn", "https://api.meraki.in", "https://api.gov-meraki.com"];

pub const KIND: Kind = Kind {
    id: "meraki",
    name: "Cisco Meraki",
    by: By::Cloud(HOSTS),
    fields: &[Field { key: "key", name: ("API key", "API key"), secret: true, choice: &[] }],
    account: (
        "Trong Meraki Dashboard, thêm một quản trị viên chỉ đọc (Read-only, không dùng SAML/SSO) cho tổ chức cần xem. Đăng nhập bằng người đó, mở Organization > API & Webhooks > API keys and access và bấm Generate API Key. Máy chủ này cần ra được Internet tới địa chỉ đã chọn.",
        "In the Meraki Dashboard add an administrator who may only read (Read-only, not by SAML/SSO) for the organization to watch. Sign in as this person, open Organization > API & Webhooks > API keys and access and press Generate API Key. This server needs a way out to the chosen address.",
    ),
    sees: (
        "Access point, switch, gateway, camera và cảm biến của mọi mạng: trạng thái, cảnh báo của Meraki, model, firmware, từng cổng switch, đường Internet, nhiệt độ, độ ẩm, cửa, nước và số máy dùng Wi-Fi.",
        "Access points, switches, gateways, cameras and sensors of all networks: state, the alerts of Meraki, model, firmware, each switch port, the Internet lines, temperature, humidity, doors, water and the number of Wi-Fi clients.",
    ),
    tried: Tried::Sample,
};

const ROOT: &str = "/api/v1/organizations";
/// A list with more pages is not read to the end.
const PAGES: usize = 60;
/// After this time nothing more is asked about single devices.
const DETAILS: Duration = Duration::from_secs(15);
/// What may be asked is counted by the second, together with the other programs of the organization.
const PAUSE: Duration = Duration::from_secs(2);
const REFUSED: Trouble = Trouble::Denied("the API key is refused");

fn bad(status: u16, _: &Value) -> Trouble {
    match status {
        401 => REFUSED,
        403 => Trouble::Denied("the API key may not read this"),
        429 => Trouble::Slower,
        n => other(format!("it answers {n}")),
    }
}

/// One page, and where the next one is.
async fn page(line: &mut Line, path: &str) -> Result<(Vec<Value>, Option<String>), Trouble> {
    let mut v = match line.json(path, bad).await {
        Err(Trouble::Slower) => {
            tokio::time::sleep(PAUSE).await;
            line.json(path, bad).await?
        }
        heard => heard?,
    };
    let all = if v.is_object() { v["items"].take() } else { v };
    let Value::Array(all) = all else { return Err(other(STRANGE)) };
    let next = line.next.take();
    // The next page belongs to the same question.
    if next.as_ref().is_some_and(|n| n.split('?').next() != path.split('?').next()) {
        return Err(other(STRANGE));
    }
    Ok((all, next))
}

async fn list(line: &mut Line, path: &str) -> Result<Vec<Value>, Trouble> {
    let (mut all, mut path) = (Vec::new(), path.to_string());
    for _ in 0..PAGES {
        let (more, next) = page(line, &path).await?;
        all.extend(more);
        match next {
            Some(next) => path = next,
            None => return Ok(all),
        }
    }
    Err(other("more devices than can be read"))
}

/// What is good to know but not always there: an organization without a switch or a sensor may refuse the question. Says too
/// whether this was all.
async fn extra(line: &mut Line, path: String, began: Instant) -> Result<(Vec<Value>, bool), Trouble> {
    let (mut all, mut path) = (Vec::new(), path);
    while began.elapsed() < DETAILS {
        match page(line, &path).await {
            Ok((more, next)) => {
                all.extend(more);
                match next {
                    Some(next) => path = next,
                    None => return Ok((all, true)),
                }
            }
            Err(REFUSED) => return Err(REFUSED),
            Err(_) => break,
        }
    }
    Ok((all, false))
}

fn thing(v: &Value, org: &str, nets: &HashMap<String, String>, states: &HashMap<String, String>) -> Option<Thing> {
    // What lies in the cupboard belongs to no network.
    let net = v["networkId"].as_str().filter(|n| !n.is_empty())?;
    let key = text(&v["serial"]);
    let said = states.get(&key).map_or("", String::as_str);
    let places = [org, nets.get(net).map_or("", String::as_str)];
    Some(Thing {
        name: [text(&v["name"]), text(&v["mac"]), key.clone()].into_iter().find(|n| !n.is_empty())?,
        kind: match v["productType"].as_str().unwrap_or("") {
            "appliance" | "cellularGateway" | "secureConnect" => "gateway",
            "switch" => "switch",
            "wireless" => "ap",
            "camera" => "camera",
            "sensor" => "sensor",
            _ => "device",
        },
        model: text(&v["model"]),
        address: text(&v["lanIp"]),
        version: text(&v["firmware"]),
        place: places.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", "),
        state: match said {
            "online" | "alerting" => State::On,
            // Dormant is offline for longer than a week.
            "offline" | "dormant" => State::Off,
            _ => State::Unknown,
        },
        key,
        ..Thing::default()
    })
}

/// By the serial number, which is not always called the same.
fn named(all: Vec<Value>) -> HashMap<String, Value> {
    all.into_iter().map(|v| (text(&v["serial"]), v)).collect()
}

/// "2.5 Gbps" as megabits.
fn speed(t: &str) -> Option<i64> {
    let (n, unit) = t.split_once(' ')?;
    let n: f64 = n.parse().ok()?;
    Some((n * if unit == "Gbps" { 1000.0 } else { 1.0 }) as i64)
}

fn ports(v: &Value, notes: &mut Vec<Value>) -> Vec<Value> {
    let all = v["ports"].as_array().map(Vec::as_slice).unwrap_or_default().iter().take(128);
    let all = all.map(|p| {
        let up = p["status"] == "Connected";
        // A port without a cable calls that an error too.
        let wrong: Vec<String> = p["errors"].as_array().filter(|_| up).into_iter().flatten().map(text).filter(|t| !t.is_empty()).collect();
        if !wrong.is_empty() && notes.len() < 8 {
            notes.push(note("port_error", &text(&p["portId"]), None, false));
        }
        let poe = (wrong.is_empty() && p["poe"]["isAllocated"] == true).then_some("up");
        json!({"name": text(&p["portId"]), "up": up, "speed": speed(p["speed"].as_str().unwrap_or("")), "poe": poe, "type": wrong.join(", ")})
    });
    all.collect()
}

/// The Internet lines of a gateway. A line without a cable is a spare one, unless no line works.
fn lines(v: &Value, notes: &mut Vec<Value>) -> Vec<Value> {
    let all: Vec<(String, &str)> =
        v["uplinks"].as_array().into_iter().flatten().take(8).map(|u| (text(&u["interface"]).to_uppercase(), u["status"].as_str().unwrap_or(""))).collect();
    let works = |s: &str| matches!(s, "active" | "ready");
    let failed: Vec<&String> = all.iter().filter(|(_, s)| *s == "failed").map(|(name, _)| name).collect();
    notes.extend(failed.iter().map(|name| note("wan_down", name, None, true)));
    if failed.is_empty() && !all.is_empty() && !all.iter().any(|(_, s)| works(s) || *s == "connecting") {
        notes.push(note("wan_down", "WAN", None, true));
    }
    let row = |(name, s): &(String, &str)| {
        let up = if *s == "connecting" { None } else { Some(works(s)) };
        json!({"name": name, "up": up, "speed": null, "type": if *s == "active" { "" } else { *s }})
    };
    all.iter().map(row).collect()
}

fn sensor(v: &Value, notes: &mut Vec<Value>) -> Value {
    let all = v["readings"].as_array().map(Vec::as_slice).unwrap_or_default();
    let of = |metric: &str, at: &str| all.iter().find(|r| r["metric"] == metric).and_then(|r| r[metric].pointer(at)).cloned().unwrap_or_default();
    let (battery, water) = (of("battery", "/percentage"), of("water", "/present"));
    if water == true {
        notes.push(note("water", "", None, true));
    }
    if battery.as_i64().is_some_and(|n| n <= 10) {
        notes.push(note("battery_low", "", None, false));
    }
    json!({"celsius": of("temperature", "/celsius"), "humidity": of("humidity", "/relativePercentage"), "co2": of("co2", "/concentration"),
        "pm25": of("pm25", "/concentration"), "tvoc": of("tvoc", "/concentration"), "noise": of("noise", "/ambient/level"),
        "door": of("door", "/open"), "water": water, "battery": battery})
}

pub async fn read(line: &mut Line) -> Result<Seen, Trouble> {
    let began = Instant::now();
    let mut orgs = list(line, ROOT).await?;
    orgs.retain(|o| o["api"]["enabled"] != false);
    // Lost access is not "no devices": what was read before stays, and the connection shows it.
    if orgs.is_empty() {
        return Err(other("the key sees no organization whose API is on"));
    }
    let (mut clients, mut things) = (None, Vec::new());
    let mut parts = Vec::new();
    for org in &orgs {
        // What goes into an address is only taken as the description says.
        let id = org["id"].as_str().filter(|t| (1..=32).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit())).ok_or_else(|| other(STRANGE))?;
        let root = format!("{ROOT}/{id}");
        let nets = list(line, &format!("{root}/networks?perPage=1000")).await?;
        let nets: HashMap<String, String> = nets.iter().map(|n| (text(&n["id"]), text(&n["name"]))).collect();
        let states = list(line, &format!("{root}/devices/availabilities?perPage=1000")).await?;
        let states: HashMap<String, String> = states.iter().map(|s| (text(&s["serial"]), text(&s["status"]))).collect();
        let place = if orgs.len() > 1 { text(&org["name"]) } else { String::new() };
        let first = things.len();
        things.extend(list(line, &format!("{root}/devices?perPage=1000")).await?.iter().filter_map(|v| thing(v, &place, &nets, &states)));
        parts.push((root, first..things.len(), states));
    }
    for (root, r, states) in parts {
        let all = &mut things[r];
        let has = |kind: &str| all.iter().any(|t| t.kind == kind);
        let (aps, gateways, sensors, switches) = (has("ap"), has("gateway"), has("sensor"), has("switch"));
        let (alerts, _) = extra(line, format!("{root}/assurance/alerts?perPage=300"), began).await?;
        if aps {
            // Only numbers: no client is named in this answer.
            if let (each, true) = extra(line, format!("{root}/wireless/clients/overview/byDevice?perPage=1000"), began).await? {
                let n: i64 = each.iter().filter_map(|v| v["counts"]["byStatus"]["online"].as_i64()).filter(|n| (0..1_000_000).contains(n)).sum();
                clients = Some(clients.unwrap_or(0) + n);
            }
        }
        let mut more = HashMap::new();
        for (is_there, path) in [
            (gateways, "appliance/uplink/statuses?perPage=1000"),
            (gateways, "cellularGateway/uplink/statuses?perPage=1000"),
            (sensors, "sensor/readings/latest?perPage=1000"),
            (switches, "switch/ports/statuses/bySwitch?perPage=20"),
        ] {
            if is_there {
                more.extend(named(extra(line, format!("{root}/{path}"), began).await?.0));
            }
        }
        for t in all {
            let about = more.get(&t.key);
            // Without an answer about it what was read before stays.
            if about.is_none() && matches!(t.kind, "gateway" | "sensor" | "switch") {
                continue;
            }
            let about = about.unwrap_or(&Value::Null);
            let concerns = |a: &&Value| a["scope"]["devices"].as_array().is_some_and(|all| all.iter().any(|d| d["serial"] == t.key.as_str()));
            let mut notes: Vec<Value> =
                alerts.iter().filter(concerns).take(5).map(|a| note("said", &text(&a["title"]), None, a["severity"] == "critical")).collect();
            if notes.is_empty() && states.get(&t.key).is_some_and(|s| s == "alerting") {
                notes.push(note("alerting", "", None, false));
            }
            let mut detail = json!({"serial": t.key, "ports": [], "radios": []});
            match t.kind {
                "gateway" => detail["ports"] = lines(about, &mut notes).into(),
                "switch" => detail["ports"] = ports(about, &mut notes).into(),
                "sensor" => detail["sensor"] = sensor(about, &mut notes),
                _ => {}
            }
            detail["notes"] = notes.into();
            t.detail = Some(detail);
        }
    }
    Ok(Seen { clients, things, ..Seen::default() })
}

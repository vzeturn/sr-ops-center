//! Omada controller (hardware, software or cloud) by its Open API, with a client that only views.

use super::{By, Config, Field, Kind, Known, Seen, State, Thing, Tried, percent, snmp::note, text};
use crate::reach::{Line, STRANGE, Trouble, other};
use base::{Value, json};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

pub const KIND: Kind = Kind {
    id: "omada",
    name: "TP-Link Omada",
    by: By::Https,
    fields: &[
        Field { key: "controller", name: ("Omada ID", "Omada ID"), secret: false, choice: &[] },
        Field { key: "client", name: ("Client ID", "Client ID"), secret: false, choice: &[] },
        Field { key: "secret", name: ("Client Secret", "Client Secret"), secret: true, choice: &[] },
    ],
    account: (
        "Trong Omada, mở Settings > Platform Integration > Open API: thêm một ứng dụng kiểu Client, vai trò Viewer, chọn các site cần xem. Omada ID và địa chỉ cho phần mềm (Interface Access Address) hiện ở nút View.",
        "In Omada open Settings > Platform Integration > Open API: add an application of the mode Client with the role Viewer and the sites to watch. The button View shows the Omada ID and the address for programs (Interface Access Address).",
    ),
    sees: (
        "Access point, switch và gateway của mọi site: trạng thái, model, firmware, CPU, bộ nhớ, từng cổng switch, đường Internet và số máy đang kết nối.",
        "Access points, switches and gateways of all sites: state, model, firmware, processor, memory, each switch port, the Internet lines and the number of clients.",
    ),
    tried: Tried::Sample,
};

const PAGE: usize = 200;
/// A controller with more is not read to the end.
const PAGES: usize = 25;
/// After this time no more details are asked for.
const DETAILS: Duration = Duration::from_secs(20);
const MAY_NOT: Trouble = Trouble::Denied("the account may not read this");
const REFUSED: Trouble = Trouble::Denied("the client ID or its secret is refused");
const NO_ID: Trouble = Trouble::Denied("the Omada ID is not known");

fn bad(status: u16, v: &Value) -> Trouble {
    match (v["errorCode"].as_i64().map(said), status) {
        (Some(known @ (Trouble::Denied(_) | Trouble::Slower)), _) => known,
        (_, 401) => REFUSED,
        (_, 403) => MAY_NOT,
        (_, 429) => Trouble::Slower,
        (_, n) => other(format!("it answers {n}")),
    }
}

/// What the controller says is wrong. A word that is no longer good (-44113) is no refusal: the next reading takes a new one.
fn said(code: i64) -> Trouble {
    match code {
        -44106 | -44116 => REFUSED,
        -7131 => NO_ID,
        -44111 | -44118 => Trouble::Denied("the application in Omada is not of the mode Client"),
        -1005 | -1007 => MAY_NOT,
        -7132 => Trouble::Slower,
        n => other(format!("it answers {n}")),
    }
}

/// What stands in the answer. The controller says inside of it if something is wrong.
fn result(mut v: Value) -> Result<Value, Trouble> {
    match v["errorCode"].as_i64() {
        Some(0) => Ok(v["result"].take()),
        Some(n) => Err(said(n)),
        None => Err(other(STRANGE)),
    }
}

async fn ask(line: &mut Line, path: &str) -> Result<Value, Trouble> {
    result(line.json(path, bad).await?)
}

/// What goes into an address is only taken as the description says.
fn id<'a>(v: &'a Value, key: &str) -> Result<&'a str, Trouble> {
    v[key].as_str().filter(|t| (1..=64).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')).ok_or_else(|| other(STRANGE))
}

async fn list(line: &mut Line, path: &str) -> Result<Vec<Value>, Trouble> {
    let mut all = Vec::new();
    for page in 1..=PAGES {
        let mut v = ask(line, &format!("{path}?page={page}&pageSize={PAGE}")).await?;
        let total = v["totalRows"].as_u64().ok_or_else(|| other(STRANGE))? as usize;
        let Value::Array(more) = v["data"].take() else { return Err(other(STRANGE)) };
        let end = more.is_empty();
        all.extend(more);
        if end || all.len() >= total {
            return Ok(all);
        }
    }
    Err(other("more devices than can be read"))
}

/// None for what is only seen on the network and belongs to nobody or to another controller.
fn thing(v: &Value, place: &str) -> Result<Option<Thing>, Trouble> {
    let state = match (v["status"].as_i64(), v["detailStatus"].as_i64()) {
        (_, Some(20 | 21 | 26 | 27)) => return Ok(None),
        (_, Some(10..=13 | 22 | 23 | 50)) => State::Busy,
        (Some(0 | 3 | 4), _) => State::Off,
        (Some(1), _) => State::On,
        (Some(2), None) => return Ok(None),
        _ => State::Unknown,
    };
    Ok(Some(Thing {
        key: id(v, "mac")?.to_string(),
        name: text(&v["name"]),
        kind: match v["type"].as_str() {
            Some("gateway") => "gateway",
            Some("ap") => "ap",
            _ => "switch",
        },
        model: text(&v["modelName"]),
        address: text(&v["ip"]),
        version: text(&v["firmwareVersion"]),
        place: place.to_string(),
        state,
        cpu: v["cpuUtil"].as_f64().and_then(percent),
        memory: v["memUtil"].as_f64().and_then(percent),
        ..Thing::default()
    }))
}

/// The Internet lines of a gateway. A line without a cable is a spare one, unless no line has one.
fn lines(all: &Value) -> Option<Value> {
    let wan: Vec<&Value> = all.as_array()?.iter().filter(|p| p["mode"] == 0).take(16).collect();
    let ports = wan.iter().map(|p| {
        let speed = p["speed"].as_u64().and_then(|n| [None, Some(10), Some(100), Some(1000)].get(n as usize).copied().flatten());
        let late = p["latency"].as_i64().filter(|n| *n >= 0).map(|n| format!("{n} ms")).unwrap_or_default();
        json!({"name": text(&p["name"]), "up": p["status"].as_i64().map(|s| s == 1), "speed": speed, "type": late})
    });
    let ports: Vec<Value> = ports.collect();
    let mut notes: Vec<Value> =
        wan.iter().filter(|p| p["status"] == 1 && p["internetState"] == 0).map(|p| note("wan_down", &text(&p["name"]), None, true)).collect();
    if !wan.is_empty() && wan.iter().all(|p| p["status"] == 0) {
        notes.push(note("wan_down", "WAN", None, true));
    }
    Some(json!({"ports": ports, "radios": [], "notes": notes}))
}

fn port(p: &Value) -> Value {
    let speed = p["linkSpeed"].as_u64().and_then(|n| [None, Some(10), Some(100), Some(1000), Some(10_000)].get(n as usize).copied().flatten());
    let name = Some(text(&p["portName"])).filter(|n| !n.is_empty()).or_else(|| Some(p["port"].as_i64()?.to_string()));
    json!({"name": name, "up": match p["connectedStatus"].as_i64() { Some(0) => Some(true), Some(1) => Some(false), _ => None }, "speed": speed})
}

pub async fn read(line: &mut Line, c: &Config, known: &Known) -> Result<Seen, Trouble> {
    let began = Instant::now();
    let controller = json!({"id": c.get("controller")});
    let root = format!("/openapi/v1/{}/sites", id(&controller, "id").map_err(|_| NO_ID)?);
    let to = json!({"omadacId": c.get("controller"), "client_id": c.get("client"), "client_secret": c.get("secret")});
    // The only question that is no GET: it changes nothing and gives a word that is good for two hours.
    let word = result(line.sign_in("/openapi/authorize/token?grant_type=client_credentials", &to, bad).await?)?;
    let word = word["accessToken"].as_str().ok_or_else(|| other(STRANGE))?;
    line.sign("authorization", format!("AccessToken={word}"))?;
    let sites = list(line, &root).await?;
    let (mut clients, mut things, mut parts) = (None, Vec::new(), Vec::new());
    for site in &sites {
        let path = format!("{root}/{}", id(site, "siteId")?);
        let place = if sites.len() > 1 { text(&site["name"]) } else { String::new() };
        let first = things.len();
        for v in list(line, &format!("{path}/devices")).await? {
            things.extend(thing(&v, &place)?);
        }
        // Only numbers: no client is named in this answer. A client may be allowed to see devices and not this.
        match ask(line, &format!("{path}/dashboard/overview-diagram")).await {
            Ok(v) => clients = v["totalClientNum"].as_i64().filter(|n| *n >= 0).map_or(clients, |n| Some(clients.unwrap_or(0) + n)),
            Err(MAY_NOT) => {}
            Err(e) => return Err(e),
        }
        parts.push((path, first..things.len()));
    }
    // The site whose details are the oldest comes first.
    parts.sort_by_key(|(_, r)| things[r.clone()].iter().filter(|t| t.kind != "ap").map(|t| known.detailed.get(&t.key).copied().unwrap_or(0)).min());
    for (path, r) in parts {
        details(line, &path, &mut things[r], began).await?;
    }
    Ok(Seen { version: String::new(), clients, things, ..Seen::default() })
}

async fn details(line: &mut Line, path: &str, things: &mut [Thing], began: Instant) -> Result<(), Trouble> {
    if things.iter().any(|t| t.kind == "switch") && began.elapsed() < DETAILS {
        let mut of: HashMap<String, Vec<Value>> = HashMap::new();
        for p in list(line, &format!("{path}/switches/ports/overview")).await? {
            let ports = of.entry(text(&p["switchMac"])).or_default();
            if ports.len() < 128 {
                ports.push(port(&p));
            }
        }
        for t in things.iter_mut().filter(|t| t.kind == "switch") {
            t.detail = of.remove(&t.key).map(|ports| json!({"ports": ports, "radios": []}));
        }
    }
    for t in things.iter_mut().filter(|t| t.kind == "gateway" && t.state == State::On) {
        if began.elapsed() < DETAILS {
            t.detail = lines(&ask(line, &format!("{path}/gateways/{}/wan-status", t.key)).await?);
        }
    }
    Ok(())
}

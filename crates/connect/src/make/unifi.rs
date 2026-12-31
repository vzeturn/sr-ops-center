//! UniFi Network by its official local interface ("integration", version 1), with an API key.

use super::{By, Config, Field, Kind, Known, Seen, State, Thing, Tried, percent, text};
use crate::reach::{Line, STRANGE, Trouble, other};
use base::{Value, json};
use std::time::{Duration, Instant};

pub const KIND: Kind = Kind {
    id: "unifi",
    name: "UniFi Network",
    by: By::Https,
    fields: &[Field { key: "key", name: ("API key", "API key"), secret: true, choice: &[] }],
    account: (
        "Trong UniFi Network: tạo một quản trị viên chỉ có quyền xem, đăng nhập bằng người đó, mở Integrations và tạo API key.",
        "In UniFi Network: make an administrator who may only view, sign in as that person, open Integrations and create an API key.",
    ),
    sees: (
        "Access point, switch và gateway: trạng thái, model, firmware, CPU, bộ nhớ, từng cổng, PoE, tỷ lệ gửi lại của sóng và số máy đang kết nối.",
        "Access points, switches and gateways: state, model, firmware, processor, memory, each port, PoE, retries of the radios and the number of clients.",
    ),
    tried: Tried::Sample,
};

const ROOT: &str = "/proxy/network/integration/v1";
const PAGE: usize = 200;
/// A controller with more is not read to the end.
const PAGES: usize = 25;
/// After this time no more details are asked for; the next reading begins with the ones that are missing.
const DETAILS: Duration = Duration::from_secs(20);

pub fn sign(c: &Config) -> (&'static str, String) {
    ("x-api-key", c.get("key").to_string())
}

fn bad(status: u16, _: &Value) -> Trouble {
    match status {
        401 => Trouble::Denied("the API key is refused"),
        403 => Trouble::Denied("the API key may not read this"),
        429 => Trouble::Slower,
        n => other(format!("it answers {n}")),
    }
}

/// An id goes into an address, so it is only taken as the description says.
fn id(v: &Value) -> Result<&str, Trouble> {
    v["id"].as_str().filter(|t| t.len() == 36 && t.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')).ok_or_else(|| other(STRANGE))
}

async fn list(line: &mut Line, path: &str) -> Result<Vec<Value>, Trouble> {
    let mut all = Vec::new();
    for _ in 0..PAGES {
        let mut v = line.json(&format!("{path}?offset={}&limit={PAGE}", all.len()), bad).await?;
        let total = v["totalCount"].as_u64().ok_or_else(|| other(STRANGE))? as usize;
        let Value::Array(more) = v["data"].take() else { return Err(other(STRANGE)) };
        let end = more.is_empty();
        all.extend(more);
        if end || all.len() >= total {
            return Ok(all);
        }
    }
    Err(other("more devices than can be read"))
}

fn thing(v: &Value, place: &str) -> Result<Thing, Trouble> {
    let has = |what: &str| v["features"].as_array().is_some_and(|all| all.iter().any(|f| f == what));
    Ok(Thing {
        key: id(v)?.to_string(),
        name: text(&v["name"]),
        kind: if has("gateway") {
            "gateway"
        } else if has("accessPoint") {
            "ap"
        } else {
            "switch"
        },
        model: text(&v["model"]),
        address: text(&v["ipAddress"]),
        version: text(&v["firmwareVersion"]),
        place: place.to_string(),
        state: match v["state"].as_str() {
            Some("ONLINE" | "U5G_INCORRECT_TOPOLOGY") => State::On,
            Some("OFFLINE" | "CONNECTION_INTERRUPTED" | "ISOLATED") => State::Off,
            Some("PENDING_ADOPTION" | "UPDATING" | "GETTING_READY" | "ADOPTING" | "DELETING") => State::Busy,
            _ => State::Unknown,
        },
        newer: v["firmwareUpdatable"] == true,
        ..Thing::default()
    })
}

fn detail(t: &mut Thing, about: &Value, now: &Value) {
    t.cpu = now["cpuUtilizationPct"].as_f64().and_then(percent);
    t.memory = now["memoryUtilizationPct"].as_f64().and_then(percent);
    t.uptime = now["uptimeSec"].as_i64().filter(|s| *s >= 0);
    let none = Vec::new();
    let ports = about["interfaces"]["ports"].as_array().unwrap_or(&none).iter().take(128).filter_map(|p| {
        Some(json!({
            "name": p["idx"].as_i64()?.to_string(), "up": p["state"].as_str().filter(|s| *s != "UNKNOWN").map(|s| s == "UP"),
            "speed": p["speedMbps"].as_i64(), "poe": Some(text(&p["poe"]["state"]).to_ascii_lowercase()).filter(|s| !s.is_empty()),
        }))
    });
    let retries = now["interfaces"]["radios"].as_array().unwrap_or(&none);
    let radios = retries.iter().take(8).filter_map(|r| Some(json!({"band": r["frequencyGHz"].as_f64()?, "retries": r["txRetriesPct"].as_f64()})));
    t.detail = Some(json!({"ports": ports.collect::<Vec<_>>(), "radios": radios.collect::<Vec<_>>()}));
}

pub async fn read(line: &mut Line, known: &Known) -> Result<Seen, Trouble> {
    let began = Instant::now();
    let info = line.json(&format!("{ROOT}/info"), bad).await?;
    let version = text(&info["applicationVersion"]);
    if version.is_empty() {
        return Err(other(STRANGE));
    }
    let sites = list(line, &format!("{ROOT}/sites")).await?;
    let (mut clients, mut things, mut at) = (0, Vec::new(), Vec::new());
    for site in &sites {
        let path = format!("{ROOT}/sites/{}", id(site)?);
        let place = if sites.len() > 1 { text(&site["name"]) } else { String::new() };
        // Only how many there are is asked for: no client is named in the answer.
        let more = line.json(&format!("{path}/clients?limit=0"), bad).await?["totalCount"].as_i64();
        clients += more.filter(|n| (0..=1_000_000).contains(n)).ok_or_else(|| other(STRANGE))?;
        for v in list(line, &format!("{path}/devices")).await? {
            things.push(thing(&v, &place)?);
            at.push(format!("{path}/devices/{}", id(&v)?));
        }
    }
    let mut turn: Vec<usize> = (0..things.len()).filter(|i| things[*i].state == State::On).collect();
    turn.sort_by_key(|i| known.detailed.get(&things[*i].key).copied().unwrap_or(0));
    for i in turn {
        if began.elapsed() > DETAILS {
            break;
        }
        // One that was taken out in between has no details; the others still do.
        let gone = |e: Trouble| if matches!(e, Trouble::Other(_)) { Ok(Value::Null) } else { Err(e) };
        let about = line.json(&at[i], bad).await.or_else(gone)?;
        let now = line.json(&format!("{}/statistics/latest", at[i]), bad).await.or_else(gone)?;
        if about.is_object() || now.is_object() {
            detail(&mut things[i], &about, &now);
        }
    }
    Ok(Seen { version, clients: Some(clients), things, ..Seen::default() })
}

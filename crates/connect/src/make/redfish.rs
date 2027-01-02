//! The small computer inside a server that looks after its hardware (HPE iLO, Dell iDRAC, Lenovo XCC, Supermicro), by Redfish, the
//! standard of DMTF. Only GET is sent. An account that may only sign in reads all of it.

use super::{By, Field, Kind, Known, Seen, State, Thing, Tried, snmp::note, text};
use crate::reach::{Line, STRANGE, Trouble, other};
use base::{Value, json};
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

pub const KIND: Kind = Kind {
    id: "redfish",
    name: "HPE iLO, Dell iDRAC (Redfish)",
    by: By::Https,
    fields: &[
        Field { key: "user", name: ("Tài khoản", "Account"), secret: false, choice: &[] },
        Field { key: "password", name: ("Mật khẩu", "Password"), secret: true, choice: &[] },
    ],
    account: (
        "Trong iLO, mở Administration > User Administration, thêm một tài khoản chỉ có quyền Login (iDRAC: iDRAC Settings > Users, vai trò ReadOnly). Không dùng tài khoản quản trị.",
        "In iLO open Administration > User Administration and add an account with the privilege Login only (iDRAC: iDRAC Settings > Users, role ReadOnly). Do not use an administrator.",
    ),
    sees: (
        "Máy chủ: bật hay tắt, model, số serial, BIOS, nhiệt độ, quạt, nguồn điện, bộ nhớ, từng ổ đĩa và nhóm đĩa.",
        "The server: on or off, model, serial number, BIOS, temperatures, fans, power supplies, memory, each disk and volume.",
    ),
    tried: Tried::Sample,
};

const ROOT: &str = "/redfish/v1/";
/// Servers of one chassis, and disks of one server; more are not read.
const MANY: usize = 64;
/// After this time no more is asked: what was known of the parts stays.
const DETAILS: Duration = Duration::from_secs(25);

const CLOSED: &str = "the account may not read this";

fn bad(status: u16, _: &Value) -> Trouble {
    match status {
        401 => Trouble::Denied("the account or its password is refused"),
        403 => Trouble::Denied(CLOSED),
        429 => Trouble::Slower,
        n => other(format!("it answers {n}")),
    }
}

/// The place that a part of an answer points to. Only below the root of the standard, so that the account goes nowhere else.
fn place(v: &Value) -> Option<&str> {
    let at = v["@odata.id"].as_str()?;
    let good = |b: u8| b.is_ascii_alphanumeric() || b"/-_.:%,()+~'".contains(&b);
    (at.starts_with(ROOT) && at.len() <= 300 && at.bytes().all(good) && !at.contains("..")).then_some(at)
}

/// What stands there. Nothing if this device has no such page.
async fn there(line: &mut Line, v: &Value, all: &str) -> Result<Value, Trouble> {
    let Some(at) = place(v) else { return Ok(Value::Null) };
    match line.get(&format!("{at}{all}")).await? {
        (200, body) => base::serde_json::from_slice(&body).map_err(|_| other(STRANGE)),
        (404 | 405 | 501, _) => Ok(Value::Null),
        // Not every iDRAC and iLO knows the short way.
        (400, _) if !all.is_empty() => Box::pin(there(line, v, "")).await,
        (n, _) => Err(bad(n, &Value::Null)),
    }
}

/// The same for a page that tells of some parts only: one that fails, or that this account may not read, hides these parts and not
/// the server. A refused account still stops everything.
async fn part(line: &mut Line, v: &Value, all: &str, of: &[&'static str], unread: &mut BTreeSet<&'static str>) -> Result<Value, Trouble> {
    match there(line, v, all).await {
        Err(Trouble::Denied(CLOSED) | Trouble::Other(_)) => {
            unread.extend(of);
            Ok(Value::Null)
        }
        other => other,
    }
}

/// Each of a list: as it stands there if the device sent it whole, else asked for.
async fn each(line: &mut Line, list: &Value, until: Instant, of: &[&'static str], unread: &mut BTreeSet<&'static str>) -> Result<Option<Vec<Value>>, Trouble> {
    let mut out = Vec::new();
    for v in list.as_array().map(Vec::as_slice).unwrap_or_default().iter().take(MANY) {
        if v.as_object().is_some_and(|o| o.len() > 1) {
            out.push(v.clone());
            continue;
        }
        if Instant::now() > until {
            return Ok(None);
        }
        out.push(part(line, v, "", of, unread).await?);
    }
    Ok(Some(out))
}

#[derive(Default)]
struct Parts {
    parts: Vec<Value>,
    notes: Vec<Value>,
    warm: Option<i64>,
    /// The kinds of parts that could not be read, or not all of them.
    unread: BTreeSet<&'static str>,
}

impl Parts {
    /// Of what could not be read this time the last state stays, so that no fault seems to be gone.
    fn keep(&mut self, old: &Value) {
        let seen: Vec<(Value, Value)> = self.parts.iter().map(|p| (p["what"].clone(), p["name"].clone())).collect();
        for (list, of, into) in [("parts", "what", &mut self.parts), ("notes", "part", &mut self.notes)] {
            let hidden = |v: &&Value| v[of].as_str().is_some_and(|k| self.unread.contains(k)) && !seen.contains(&(v[of].clone(), v["name"].clone()));
            into.extend(old[list].as_array().map(Vec::as_slice).unwrap_or_default().iter().filter(hidden).cloned());
        }
    }

    /// One part with the state that the server itself gives it. An empty slot is none.
    fn add(&mut self, what: &str, name: &str, v: &Value, more: &str) {
        let state = v["Status"]["State"].as_str().unwrap_or("Enabled");
        if v.is_null() || state == "Absent" {
            return;
        }
        let how = match v["Status"]["Health"].as_str().or(v["Status"]["HealthRollup"].as_str()) {
            Some("Critical") => "fault",
            Some("Warning") => "look",
            _ if v["FailurePredicted"] == true => "look",
            Some("OK") => "good",
            _ => "",
        };
        if matches!(how, "fault" | "look") {
            let mut one = note("part", name, None, how == "fault");
            one["part"] = what.into();
            self.notes.push(one);
        }
        if self.parts.len() < 96 {
            self.parts.push(json!({"what": what, "name": name, "how": how, "more": more}));
        }
    }

    fn cooling(&mut self, v: &Value) {
        for f in v["Fans"].as_array().map(Vec::as_slice).unwrap_or_default() {
            let name = [text(&f["Name"]), text(&f["FanName"])].into_iter().find(|n| !n.is_empty()).unwrap_or_else(|| "Fan".into());
            let speed = f["Reading"].as_i64().map(|n| format!("{n} {}", if f["ReadingUnits"] == "RPM" { "rpm" } else { "%" })).unwrap_or_default();
            self.add("fan", &name, f, &speed);
        }
        for t in v["Temperatures"].as_array().map(Vec::as_slice).unwrap_or_default() {
            let now = t["ReadingCelsius"].as_f64().map(|n| n.round() as i64).filter(|n| (1..=150).contains(n));
            self.warm = self.warm.max(now);
            // A server has forty of them: shown is the air that comes in, the processors, and what is not well.
            let first = matches!(t["PhysicalContext"].as_str(), Some("Intake" | "CPU"));
            if now.is_some() && (first || !matches!(t["Status"]["Health"].as_str(), None | Some("OK"))) {
                self.add("warm", &text(&t["Name"]), t, &now.map(|n| format!("{n} °C")).unwrap_or_default());
            }
        }
    }

    fn power(&mut self, v: &Value) {
        for (i, p) in v["PowerSupplies"].as_array().map(Vec::as_slice).unwrap_or_default().iter().enumerate() {
            let watt = p["LastPowerOutputWatts"].as_i64().or(p["PowerOutputWatts"].as_i64()).map(|n| format!("{n} W")).unwrap_or_default();
            let name = text(&p["Name"]);
            // HPE gives all of them the same name.
            let name = if name.is_empty() || name == "HpeServerPowerSupply" { format!("PSU {}", i + 1) } else { name };
            self.add("power", &name, p, &watt);
        }
    }

    fn disk(&mut self, d: &Value) {
        let bytes = d["CapacityBytes"].as_f64().or(d["CapacityMiB"].as_f64().map(|n| n * 1_048_576.0));
        let size = bytes.map(|n| if n >= 1e12 { format!("{:.1} TB", n / 1e12) } else { format!("{:.0} GB", n / 1e9) }).unwrap_or_default();
        let at = [&d["PhysicalLocation"]["PartLocation"]["ServiceLabel"], &d["Location"], &d["Name"], &d["Id"]].into_iter().map(text).find(|t| !t.is_empty());
        let more = [text(&d["Model"]), size].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ");
        self.add("disk", &at.unwrap_or_default(), d, &more);
    }

    fn volume(&mut self, d: &Value) {
        let name = [&d["DisplayName"], &d["LogicalDriveName"], &d["Name"], &d["Id"]].into_iter().map(text).find(|t| !t.is_empty());
        let raid =
            [text(&d["RAIDType"]), text(&d["Raid"])].into_iter().find(|t| !t.is_empty()).map(|r| if r.starts_with("RAID") { r } else { format!("RAID {r}") });
        self.add("raid", &name.unwrap_or_default(), d, &raid.unwrap_or_default());
    }
}

/// Disks and volumes, by the standard, and by the older way of HPE if the standard one brings none. False: there was no time.
async fn disks(line: &mut Line, system: &Value, all: &str, until: Instant, out: &mut Parts) -> Result<bool, Trouble> {
    const BOTH: &[&str] = &["disk", "raid"];
    let stores = part(line, &system["Storage"], all, BOTH, &mut out.unread).await?;
    let Some(stores) = each(line, &stores["Members"], until, BOTH, &mut out.unread).await? else { return Ok(false) };
    let mut any = false;
    for store in &stores {
        let Some(drives) = each(line, &store["Drives"], until, &["disk"], &mut out.unread).await? else { return Ok(false) };
        any |= !drives.is_empty();
        drives.iter().for_each(|d| out.disk(d));
        let volumes = part(line, &store["Volumes"], all, &["raid"], &mut out.unread).await?;
        let Some(volumes) = each(line, &volumes["Members"], until, &["raid"], &mut out.unread).await? else { return Ok(false) };
        volumes.iter().for_each(|d| out.volume(d));
    }
    let links = ["Hpe", "Hp"].into_iter().map(|m| &system["Oem"][m]["Links"]["SmartStorage"]).find(|v| place(v).is_some());
    let Some(smart) = links.filter(|_| !any) else { return Ok(true) };
    let smart = part(line, smart, "", BOTH, &mut out.unread).await?;
    let list = part(line, &smart["Links"]["ArrayControllers"], "", BOTH, &mut out.unread).await?;
    let Some(list) = each(line, &list["Members"], until, BOTH, &mut out.unread).await? else { return Ok(false) };
    for one in &list {
        for (at, of) in [("PhysicalDrives", "disk"), ("LogicalDrives", "raid")] {
            let found = part(line, &one["Links"][at], "", &[of], &mut out.unread).await?;
            let Some(found) = each(line, &found["Members"], until, &[of], &mut out.unread).await? else { return Ok(false) };
            found.iter().for_each(|d| if of == "disk" { out.disk(d) } else { out.volume(d) });
        }
    }
    Ok(true)
}

/// The details of one server; nothing if the time was over before all was read, so that no fault seems to be gone.
/// `old`: what was read before.
async fn details(line: &mut Line, system: &Value, all: &str, until: Instant, old: &Value) -> Result<Option<Value>, Trouble> {
    let mut out = Parts::default();
    for (what, of) in [("Processor", "ProcessorSummary"), ("Memory", "MemorySummary")] {
        let (one, n) = (&system[of], &system[of]);
        let more = match of {
            "MemorySummary" => n["TotalSystemMemoryGiB"].as_f64().map(|n| format!("{n:.0} GB")),
            _ => Some([n["Count"].as_i64().map(|n| format!("{n} ×")).unwrap_or_default(), text(&n["Model"])].join(" ").trim().to_string()),
        };
        out.add("", what, one, &more.unwrap_or_default());
    }
    let Some(boxes) = each(line, &system["Links"]["Chassis"], until, &["fan", "warm", "power"], &mut out.unread).await? else { return Ok(None) };
    for one in &boxes {
        let thermal = part(line, &one["Thermal"], "", &["fan", "warm"], &mut out.unread).await?;
        out.cooling(&thermal);
        let power = part(line, &one["Power"], "", &["power"], &mut out.unread).await?;
        out.power(&power);
        if Instant::now() > until {
            return Ok(None);
        }
    }
    if !disks(line, system, all, until, &mut out).await? {
        return Ok(None);
    }
    out.keep(old);
    // The server says that something is wrong, and none of the parts above is it.
    if out.notes.is_empty() {
        let whole = json!({"Status": {"Health": system["Status"]["HealthRollup"].as_str().or(system["Status"]["Health"].as_str())}});
        if whole["Status"]["Health"] != "OK" && !whole["Status"]["Health"].is_null() {
            out.add("", "Hardware", &whole, "");
        }
    }
    let serial = [text(&system["SerialNumber"]), text(&system["SKU"])].into_iter().find(|t| !t.is_empty());
    Ok(Some(
        json!({"maker": text(&system["Manufacturer"]), "serial": serial, "warm": out.warm, "parts": out.parts, "notes": out.notes, "unread": out.unread, "ports": [], "radios": []}),
    ))
}

pub async fn read(line: &mut Line, known: &Known) -> Result<Seen, Trouble> {
    let until = Instant::now() + DETAILS;
    let root = line.json(ROOT, bad).await?;
    let version = text(&root["RedfishVersion"]);
    if version.is_empty() || place(&root["Systems"]).is_none() {
        return Err(other(STRANGE));
    }
    let all = if root["ProtocolFeaturesSupported"]["ExpandQuery"]["NoLinks"] == true { "?$expand=." } else { "" };
    let list = line.json(place(&root["Systems"]).unwrap_or(ROOT), bad).await?;
    let mut systems = Vec::new();
    for v in list["Members"].as_array().ok_or_else(|| other(STRANGE))?.iter().take(MANY) {
        let at = place(v).ok_or_else(|| other(STRANGE))?;
        systems.push((at.trim_end_matches('/').to_string(), line.json(at, bad).await?));
    }
    // The ones whose parts are not known go first, if the time is not enough for all of a chassis.
    systems.sort_by_key(|(key, _)| known.fresh.contains(key));
    let only = systems.len() == 1;
    let old = |key: &str| known.earlier.get(key).and_then(|t| base::serde_json::from_str(t).ok()).unwrap_or_default();
    let mut things = Vec::new();
    for (key, v) in systems {
        let detail = if Instant::now() < until { details(line, &v, all, until, &old(&key)).await? } else { None };
        let state = match v["PowerState"].as_str() {
            Some("On") => State::On,
            Some("Off") => State::Off,
            Some("PoweringOn" | "PoweringOff" | "Paused") => State::Busy,
            _ => State::Unknown,
        };
        let name = [&v["HostName"], &v["AssetTag"], &v["SerialNumber"], &v["Name"]].into_iter().map(text).find(|t| !t.is_empty());
        things.push(Thing {
            key,
            name: name.unwrap_or_default(),
            kind: "server",
            model: text(&v["Model"]),
            address: line.ip.filter(|_| only).map_or_else(String::new, |ip| ip.to_string()),
            version: text(&v["BiosVersion"]),
            state,
            detail,
            ..Thing::default()
        });
    }
    Ok(Seen { version, things, ..Seen::default() })
}

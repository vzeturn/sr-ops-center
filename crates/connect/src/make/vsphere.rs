//! VMware ESXi and vCenter by the vSphere Web Services API, with an account of the role Read-only. Only the five letters of
//! [`Letter`] can be sent: what is there, sign in, read, read on, sign out. None of them changes a host or a machine.

use super::{By, Config, Field, Kind, Seen, State, Thing, Tried, percent, snmp::note};
use crate::reach::{Line, STRANGE, Trouble, other};
use base::{Value, json};
use quick_xml::{
    Reader,
    escape::{escape, resolve_xml_entity},
    events::{BytesStart, Event},
};
use std::{
    collections::{HashMap, HashSet},
    net::IpAddr,
};

pub const KIND: Kind = Kind {
    id: "vsphere",
    name: "VMware ESXi, vCenter",
    by: By::Https,
    fields: &[
        Field { key: "user", name: ("Tài khoản", "Account"), secret: false, choice: &[] },
        Field { key: "password", name: ("Mật khẩu", "Password"), secret: true, choice: &[] },
    ],
    account: (
        "Trên ESXi, mở Manage > Security & users > Users, thêm một tài khoản, rồi ở Host > Actions > Permissions cho tài khoản đó vai trò Read-only. Trên vCenter: Administration > Global Permissions, vai trò Read-only, chọn Propagate to children. Cần bản 6.5 trở lên.",
        "On ESXi open Manage > Security & users > Users, add an account, then give it the role Read-only in Host > Actions > Permissions. On vCenter: Administration > Global Permissions, role Read-only with Propagate to children. Version 6.5 or newer.",
    ),
    sees: (
        "Mỗi máy chủ ESXi và máy ảo: bật hay tắt, CPU, bộ nhớ, thời gian chạy, chỗ trống của từng datastore, cảm biến phần cứng.",
        "Each ESXi host and virtual machine: on or off, processor, memory, running time, space of each datastore, hardware sensors.",
    ),
    tried: Tried::Sample,
};

const PATH: &str = "/sdk";
/// So many objects come in one answer.
const PAGE: usize = 200;
const PAGES: usize = 25;
const REFUSED: Trouble = Trouble::Denied("the account or its password is refused");
const MAY_NOT: Trouble = Trouble::Denied("the account may not read this");

const HOST: &[&str] = &[
    "name",
    "overallStatus",
    "vm",
    "datastore",
    "summary.hardware",
    "summary.quickStats",
    "summary.config.product.version",
    "summary.config.product.build",
    "runtime.connectionState",
    "runtime.powerState",
    "runtime.inMaintenanceMode",
    "runtime.healthSystemRuntime.systemHealthInfo.numericSensorInfo",
];
const MACHINE: &[&str] = &[
    "name",
    "runtime.powerState",
    "runtime.connectionState",
    "runtime.maxCpuUsage",
    "guest.ipAddress",
    "summary.config.guestFullName",
    "summary.config.memorySizeMB",
    "summary.config.template",
    "summary.quickStats.overallCpuUsage",
    "summary.quickStats.guestMemoryUsage",
    "summary.quickStats.uptimeSeconds",
];
const STORE: &[&str] = &["name", "summary.accessible", "summary.capacity", "summary.freeSpace"];

/// Everything that is ever sent.
enum Letter<'a> {
    What,
    SignIn { manager: &'a str, user: &'a str, password: &'a str },
    Read { collector: &'a str, root: &'a str },
    ReadOn { collector: &'a str, token: &'a str },
    SignOut { manager: &'a str },
}

impl Letter<'_> {
    fn text(&self) -> String {
        let body = match self {
            Letter::What => {
                r#"<RetrieveServiceContent xmlns="urn:vim25"><_this type="ServiceInstance">ServiceInstance</_this></RetrieveServiceContent>"#.to_string()
            }
            Letter::SignIn { manager, user, password } => format!(
                r#"<Login xmlns="urn:vim25"><_this type="SessionManager">{}</_this><userName>{}</userName><password>{}</password></Login>"#,
                escape(*manager),
                escape(*user),
                escape(*password)
            ),
            Letter::SignOut { manager } => {
                format!(r#"<Logout xmlns="urn:vim25"><_this type="SessionManager">{}</_this></Logout>"#, escape(*manager))
            }
            Letter::ReadOn { collector, token } => format!(
                r#"<ContinueRetrievePropertiesEx xmlns="urn:vim25"><_this type="PropertyCollector">{}</_this><token>{}</token></ContinueRetrievePropertiesEx>"#,
                escape(*collector),
                escape(*token)
            ),
            Letter::Read { collector, root } => {
                let wanted = |kind: &str, all: &[&str]| {
                    let paths: String = all.iter().map(|p| format!("<pathSet>{p}</pathSet>")).collect();
                    format!("<propSet><type>{kind}</type>{paths}</propSet>")
                };
                // The way down from the root: folders, data centres, clusters, then hosts with their machines and stores.
                let way = |name: &str, kind: &str, path: &str, on: &[&str]| {
                    let on: String = on.iter().map(|n| format!("<selectSet><name>{n}</name></selectSet>")).collect();
                    format!(
                        r#"<selectSet xsi:type="TraversalSpec"><name>{name}</name><type>{kind}</type><path>{path}</path><skip>false</skip>{on}</selectSet>"#
                    )
                };
                let ways = [
                    way("folder", "Folder", "childEntity", &["folder", "centre", "cluster", "stores"]),
                    way("centre", "Datacenter", "hostFolder", &["folder"]),
                    way("cluster", "ComputeResource", "host", &["machines"]),
                    way("stores", "ComputeResource", "datastore", &[]),
                    way("machines", "HostSystem", "vm", &[]),
                ];
                format!(
                    r#"<RetrievePropertiesEx xmlns="urn:vim25"><_this type="PropertyCollector">{}</_this><specSet>{}{}{}<objectSet><obj type="Folder">{}</obj><skip>false</skip>{}</objectSet></specSet><options><maxObjects>{PAGE}</maxObjects></options></RetrievePropertiesEx>"#,
                    escape(*collector),
                    wanted("HostSystem", HOST),
                    wanted("VirtualMachine", MACHINE),
                    wanted("Datastore", STORE),
                    escape(*root),
                    ways.concat()
                )
            }
        };
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><soapenv:Envelope xmlns:soapenv="http://schemas.xmlsoap.org/soap/envelope/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><soapenv:Body>{body}</soapenv:Body></soapenv:Envelope>"#
        )
    }
}

/// One piece of an answer.
#[derive(Debug, Default)]
struct Part {
    name: String,
    /// What kind of object its text is the name of.
    of: String,
    text: String,
    parts: Vec<Part>,
}

/// Deeper than this nothing of use stands, and a made-up answer shall not fill the stack.
const DEEP: usize = 40;

impl Part {
    fn read(body: &[u8]) -> Option<Part> {
        let mut reader = Reader::from_reader(body);
        let (mut open, mut space) = (vec![Part::default()], Vec::new());
        let start = |e: &BytesStart| {
            let of = e.try_get_attribute("type").ok().flatten().map(|a| word(&a.value)).unwrap_or_default();
            Part { name: word(e.local_name()), of, ..Part::default() }
        };
        loop {
            match reader.read_event_into(&mut space).ok()? {
                Event::Start(e) if open.len() < DEEP => open.push(start(&e)),
                Event::Start(_) => return None,
                Event::Empty(e) => open.last_mut()?.parts.push(start(&e)),
                Event::End(_) => {
                    let done = open.pop()?;
                    open.last_mut()?.parts.push(done);
                }
                Event::Text(t) => open.last_mut()?.text.push_str(&t.xml10_content()),
                Event::CData(t) => open.last_mut()?.text.push_str(&t.xml10_content()),
                Event::GeneralRef(r) => {
                    let sign = match r.resolve_char_ref().ok()? {
                        Some(c) => c.to_string(),
                        None => resolve_xml_entity(&r)?.to_string(),
                    };
                    open.last_mut()?.text.push_str(&sign);
                }
                Event::Eof => break,
                _ => {}
            }
            space.clear();
        }
        (open.len() == 1).then(|| open.pop()).flatten()
    }
    fn to<'a>(&'a self, way: &str) -> Option<&'a Part> {
        way.split('.').try_fold(self, |at, name| at.parts.iter().find(|p| p.name == name))
    }
    fn take(self, way: &str) -> Option<Part> {
        way.split('.').try_fold(self, |at, name| at.parts.into_iter().find(|p| p.name == name))
    }
    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Part> {
        self.parts.iter().filter(move |p| p.name == name)
    }
    fn find(&self, name: &str) -> Option<&Part> {
        self.parts.iter().find_map(|p| if p.name == name { Some(p) } else { p.find(name) })
    }
    /// A short text without signs that no name has.
    fn word(&self, way: &str) -> String {
        self.to(way).map(|p| p.text.chars().filter(|c| !c.is_control()).take(120).collect::<String>().trim().to_string()).unwrap_or_default()
    }
    fn number(&self, way: &str) -> Option<f64> {
        self.to(way)?.text.trim().parse().ok().filter(|n: &f64| n.is_finite())
    }
}

fn word(name: impl AsRef<[u8]>) -> String {
    String::from_utf8_lossy(name.as_ref()).into_owned()
}

async fn ask(line: &mut Line, letter: &Letter<'_>) -> Result<Part, Trouble> {
    let (status, body) = line.letter(PATH, letter.text()).await?;
    let answer = Part::read(&body);
    match status {
        200 => answer.and_then(|a| a.take("Envelope.Body")).and_then(|mut b| b.parts.pop()).ok_or_else(|| other(STRANGE)),
        401 | 403 => Err(REFUSED),
        _ => {
            let fault = answer.as_ref().and_then(|a| a.find("Fault"));
            let is = |name: &str| fault.is_some_and(|f| f.find(name).is_some());
            Err(if is("InvalidLoginFault") {
                REFUSED
            } else if is("NoPermissionFault") {
                MAY_NOT
            } else {
                other(format!("it answers {status}"))
            })
        }
    }
}

struct Object {
    of: String,
    id: String,
    has: HashMap<String, Part>,
}

impl Object {
    fn word(&self, way: &str) -> String {
        self.at(way)
            .map(|(p, rest)| if rest.is_empty() { p.text.trim().chars().filter(|c| !c.is_control()).take(120).collect() } else { p.word(rest) })
            .unwrap_or_default()
    }
    fn number(&self, way: &str) -> Option<f64> {
        self.word(way).parse().ok().filter(|n: &f64| n.is_finite())
    }
    /// The property that was asked for, and the way below it.
    fn at<'a>(&self, way: &'a str) -> Option<(&Part, &'a str)> {
        if let Some(p) = self.has.get(way) {
            return Some((p, ""));
        }
        way.match_indices('.').find_map(|(i, _)| Some((self.has.get(&way[..i])?, &way[i + 1..])))
    }
    /// The names of other objects that stand in a property.
    fn names(&self, of: &str) -> Vec<&str> {
        self.has.get(of).map(|p| p.all("ManagedObjectReference").map(|r| r.text.trim()).collect()).unwrap_or_default()
    }
}

async fn objects(line: &mut Line, collector: &str, root: &str) -> Result<Vec<Object>, Trouble> {
    let mut out = Vec::new();
    let mut page = ask(line, &Letter::Read { collector, root }).await?;
    for _ in 0..PAGES {
        // No object at all: the account sees nothing.
        let Some(got) = page.take("returnval") else { break };
        let token = got.word("token");
        for one in got.parts.into_iter().filter(|p| p.name == "objects") {
            let mut of = Object { of: String::new(), id: String::new(), has: HashMap::new() };
            for p in one.parts {
                match p.name.as_str() {
                    "obj" => (of.of, of.id) = (p.of, p.text.trim().to_string()),
                    "propSet" => {
                        let name = p.word("name");
                        if let Some(value) = p.take("val") {
                            of.has.insert(name, value);
                        }
                    }
                    _ => {}
                }
            }
            out.push(of);
        }
        if token.is_empty() {
            return Ok(out);
        }
        page = ask(line, &Letter::ReadOn { collector, token: &token }).await?;
    }
    if out.is_empty() { Err(MAY_NOT) } else { Err(other("more devices than can be read")) }
}

fn share(part: Option<f64>, all: Option<f64>) -> Option<f64> {
    percent(100.0 * part? / all.filter(|n| *n > 0.0)?).or(Some(100.0))
}

/// Fans, temperatures, power supplies and what is not well of the rest.
fn sensors(host: &Object, parts: &mut Vec<Value>, notes: &mut Vec<Value>) -> Option<i64> {
    let mut warm = None;
    let Some(all) = host.has.get("runtime.healthSystemRuntime.systemHealthInfo.numericSensorInfo") else { return warm };
    for s in all.all("HostNumericSensorInfo") {
        let sort = s.word("sensorType").to_lowercase();
        let how = match s.word("healthState.key").to_lowercase().as_str() {
            "green" => "good",
            "yellow" => "look",
            "red" => "fault",
            _ => continue,
        };
        let (what, shown) = match sort.as_str() {
            "temperature" => ("warm", true),
            "fan" => ("fan", true),
            "power" => ("power", true),
            _ => ("", false),
        };
        let now = s.number("currentReading").zip(s.number("unitModifier")).map(|(n, m)| (n * 10f64.powf(m)).round() as i64);
        let more = match (now, s.word("baseUnits").to_lowercase().as_str()) {
            (Some(n), "degrees c") => {
                warm = warm.max(Some(n).filter(|n| (1..=150).contains(n)));
                format!("{n} °C")
            }
            (Some(n), "rpm") => format!("{n} rpm"),
            (Some(n), "watts") => format!("{n} W"),
            _ => String::new(),
        };
        let name = s.word("name");
        let name = name.split(" ---").next().unwrap_or("").to_string();
        if how != "good" {
            let mut one = note("part", &name, None, how == "fault");
            one["part"] = what.into();
            notes.push(one);
        }
        if (shown || how != "good") && parts.len() < 96 {
            parts.push(json!({"what": what, "name": name, "how": how, "more": more}));
        }
    }
    warm
}

fn host(h: &Object, stores: &HashMap<&str, &Object>, told: &mut HashSet<String>, near: Option<IpAddr>) -> Thing {
    let (mut volumes, mut parts, mut notes) = (Vec::new(), Vec::new(), Vec::new());
    for s in h.names("datastore").into_iter().filter_map(|id| stores.get(id)) {
        let name = s.word("name");
        // Many hosts share one store: one of them tells of it.
        let first = told.insert(s.id.clone());
        if s.word("summary.accessible") == "false" {
            notes.extend(first.then(|| note("part", &name, None, true)));
            continue;
        }
        let (Some(all), Some(free)) = (s.number("summary.capacity").filter(|n| *n > 0.0), s.number("summary.freeSpace")) else { continue };
        let used = (all - free).max(0.0);
        notes.extend(super::snmp::full(&name, (100.0 * used / all).round() as i64).filter(|_| first));
        volumes.push(json!({"name": name, "size": all as i64, "used": used as i64}));
    }
    let warm = sensors(h, &mut parts, &mut notes);
    if notes.is_empty() && h.word("overallStatus") == "red" {
        notes.push(note("part", "vSphere", None, true));
    }
    let name = h.word("name");
    let speed = h.number("summary.hardware.cpuMhz").zip(h.number("summary.hardware.numCpuCores")).map(|(a, b)| a * b);
    let memory = h.number("summary.hardware.memorySize").map(|n| n / 1_048_576.0);
    let state = match (h.word("runtime.connectionState").as_str(), h.word("runtime.powerState").as_str()) {
        ("connected", _) if h.word("runtime.inMaintenanceMode") == "true" => State::Busy,
        ("connected", "poweredOn") => State::On,
        ("connected", "poweredOff" | "standBy") | ("disconnected" | "notResponding", _) => State::Off,
        _ => State::Unknown,
    };
    let on = state != State::Off;
    Thing {
        key: format!("host:{}", h.id),
        address: near.map_or_else(|| name.clone(), |ip| ip.to_string()),
        name,
        kind: "server",
        model: h.word("summary.hardware.model"),
        version: format!("{} ({})", h.word("summary.config.product.version"), h.word("summary.config.product.build")),
        state,
        cpu: share(h.number("summary.quickStats.overallCpuUsage"), speed).filter(|_| on),
        memory: share(h.number("summary.quickStats.overallMemoryUsage"), memory).filter(|_| on),
        uptime: h.number("summary.quickStats.uptime").map(|n| n as i64).filter(|n| on && *n > 0),
        detail: Some(
            json!({"maker": h.word("summary.hardware.vendor"), "warm": warm, "volumes": volumes, "parts": parts, "notes": notes, "ports": [], "radios": []}),
        ),
        ..Thing::default()
    }
}

fn machine(m: &Object, place: &str) -> Thing {
    let state = match (m.word("runtime.connectionState").as_str(), m.word("runtime.powerState").as_str()) {
        ("connected", "poweredOn") => State::On,
        ("connected", "poweredOff" | "suspended") => State::Off,
        _ => State::Unknown,
    };
    let on = state == State::On;
    let address = m.word("guest.ipAddress");
    Thing {
        key: format!("vm:{}", m.id),
        name: m.word("name"),
        kind: "vm",
        model: m.word("summary.config.guestFullName"),
        address: if address.to_lowercase().starts_with("fe80:") { String::new() } else { address },
        place: place.to_string(),
        state,
        cpu: share(m.number("summary.quickStats.overallCpuUsage"), m.number("runtime.maxCpuUsage")).filter(|_| on),
        memory: share(m.number("summary.quickStats.guestMemoryUsage"), m.number("summary.config.memorySizeMB")).filter(|_| on),
        uptime: m.number("summary.quickStats.uptimeSeconds").map(|n| n as i64).filter(|n| on && *n > 0),
        detail: Some(json!({"notes": [], "ports": [], "radios": []})),
        ..Thing::default()
    }
}

pub async fn read(line: &mut Line, c: &Config) -> Result<Seen, Trouble> {
    let about = ask(line, &Letter::What).await?.take("returnval").ok_or_else(|| other(STRANGE))?;
    let (root, collector, manager) = (about.word("rootFolder"), about.word("propertyCollector"), about.word("sessionManager"));
    if [&root, &collector, &manager].iter().any(|t| t.is_empty()) {
        return Err(other(STRANGE));
    }
    ask(line, &Letter::SignIn { manager: &manager, user: c.get("user"), password: c.get("password") }).await?;
    if let Some(word) = line.cookie.take() {
        line.sign("cookie", word)?;
    }
    let all = objects(line, &collector, &root).await;
    // Open sessions pile up at the host. If it does not hear this, it ends the session by itself after half an hour.
    let _ = ask(line, &Letter::SignOut { manager: &manager }).await;
    let all = all?;
    let of = |kind: &str| all.iter().filter(move |o| o.of == kind).collect::<Vec<_>>();
    let stores: HashMap<&str, &Object> = of("Datastore").into_iter().map(|s| (s.id.as_str(), s)).collect();
    let mut hosts = of("HostSystem");
    if hosts.is_empty() {
        return Err(MAY_NOT);
    }
    hosts.sort_by_key(|h| h.word("name"));
    // A host that is asked itself stands at the address that was asked; a vCenter knows its hosts by their names.
    let near = line.ip.filter(|_| about.word("about.apiType") == "HostAgent");
    let (mut told, mut places, mut things) = (HashSet::new(), HashMap::new(), Vec::new());
    for h in hosts {
        let t = host(h, &stores, &mut told, near);
        places.extend(h.names("vm").into_iter().map(|m| (m, t.name.clone())));
        things.push(t);
    }
    for m in of("VirtualMachine").into_iter().filter(|m| m.word("summary.config.template") != "true") {
        things.push(machine(m, places.get(m.id.as_str()).map_or("", String::as_str)));
    }
    Ok(Seen { version: about.word("about.fullName"), things, ..Seen::default() })
}

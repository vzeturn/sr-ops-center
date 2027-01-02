//! Printers, UPS, storage, switches and everything else that answers by SNMP, read by the public tables that all makers share:
//! RFC 3805 (printers), RFC 1628 (UPS), RFC 2790 (computers and storage) and RFC 2863 (ports).

mod maker;
mod near;

use super::{Bare, By, Config, Field, Kind, Known, Seen, State, Thing, Tried, percent};
use crate::{
    reach::{NO_ANSWER, STRANGE, Trouble, other},
    talk::{Access, Column, Got, Talk},
};
use base::{Value, asset, json};
use snmp2::v3::{AuthProtocol, Cipher};
use std::{
    collections::{BTreeMap, HashSet},
    net::{IpAddr, Ipv4Addr},
    sync::Arc,
    time::Duration,
};
use tokio::{sync::Semaphore, task::JoinSet, time::timeout};

/// Addresses in one connection, how many are asked side by side, and how long one may take.
const MANY: usize = 254;
const BESIDE: usize = 128;
const LONGEST: Duration = Duration::from_secs(15);

const SEES: super::Words = (
    "Máy in: mực, trống, giấy, số trang, lỗi, số serial. UPS: pin, tải, thời gian còn lại, đang chạy bằng pin. NAS và máy chủ: dung lượng từng ổ, CPU, bộ nhớ. Switch: từng cổng và tốc độ. Đọc sâu hơn theo bảng riêng của hãng: Cisco, HP, Aruba Instant, Ruckus (ZoneDirector, SmartZone), FortiGate, Synology, QNAP, APC.",
    "Printers: toner, drum, paper, pages, errors, serial number. UPS: battery, load, time left, running on battery. NAS and servers: space of each volume, processor, memory. Switches: each port and its speed. Read deeper by the maker's own tables: Cisco, HP, Aruba Instant, Ruckus (ZoneDirector, SmartZone), FortiGate, Synology, QNAP, APC.",
);

pub const OPEN: Kind = Kind {
    id: "snmp",
    name: "SNMP 2c / 1",
    by: By::Snmp,
    fields: &[
        Field { key: "version", name: ("Phiên bản", "Version"), secret: false, choice: &["2c", "1"] },
        Field { key: "community", name: ("Community chỉ đọc", "Read-only community"), secret: true, choice: &[] },
    ],
    account: (
        "Trên từng thiết bị: bật SNMP với một community chỉ đọc (read-only), không dùng \"public\", và chỉ cho địa chỉ của máy chủ này hỏi. Phiên bản này gửi community không mã hóa qua mạng; thiết bị nào có phiên bản 3 thì nên dùng loại SNMP 3.",
        "On each device: switch SNMP on with a community that only reads, not \"public\", and let only the address of this server ask. This version sends the community unencrypted; where a device has version 3, use the kind SNMP 3.",
    ),
    sees: SEES,
    tried: Tried::Sample,
};

const SAFE: &[&str] = &["SHA-256, AES-128", "SHA-1, AES-128", "MD5, DES"];

pub const CLOSED: Kind = Kind {
    id: "snmp3",
    name: "SNMP 3",
    by: By::Snmp,
    fields: &[
        Field { key: "user", name: ("Người dùng", "User"), secret: false, choice: &[] },
        Field { key: "safety", name: ("Cách ký và mã hóa", "Signing and encryption"), secret: false, choice: SAFE },
        Field { key: "password", name: ("Mật khẩu xác thực", "Authentication password"), secret: true, choice: &[] },
        Field { key: "privacy", name: ("Mật khẩu mã hóa", "Privacy password"), secret: true, choice: &[] },
    ],
    account: (
        "Trên từng thiết bị: tạo một người dùng SNMP phiên bản 3 chỉ đọc, mức bảo mật authPriv, với hai mật khẩu từ 8 ký tự.",
        "On each device: make a user of SNMP version 3 that only reads, with the security level authPriv and two passwords of at least 8 signs.",
    ),
    sees: SEES,
    tried: Tried::Sample,
};

fn access(kind: &str, c: &Config) -> Access {
    if kind == OPEN.id {
        return Access::Open { word: c.get("community").into(), first: c.get("version") == "1" };
    }
    let (sign, hide) = match c.get("safety") {
        "MD5, DES" => (AuthProtocol::Md5, Cipher::Des),
        "SHA-1, AES-128" => (AuthProtocol::Sha1, Cipher::Aes128),
        _ => (AuthProtocol::Sha256, Cipher::Aes128),
    };
    Access::Closed { user: c.get("user").into(), sign: (sign, c.get("password").into()), hide: (hide, c.get("privacy").into()) }
}

/// One address to ask.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub key: String,
    host: String,
    port: u16,
    /// Somebody wrote just this one, so it is shown even if it never answers.
    named: bool,
}

impl Target {
    pub fn place(&self) -> (&str, u16) {
        (&self.host, self.port)
    }
}

/// Whether a range is among them, and not only single addresses.
pub fn wide(address: &str) -> bool {
    targets(address).is_some_and(|all| all.iter().any(|t| !t.named))
}

/// What of them is asked now: an address of a range only while ranges are allowed, and only in a private network. What
/// answered before stays watched.
pub fn allowed(all: Vec<Target>, ranges: bool, met: &HashSet<String>, own: bool) -> Vec<Target> {
    let private = |t: &Target| own || t.host.parse::<Ipv4Addr>().is_ok_and(|ip| ip.is_private());
    all.into_iter().filter(|t| t.named || met.contains(&t.key) || ranges && private(t)).collect()
}

/// "192.168.2.31, 192.168.2.40-60, printer-lobby, 10.0.0.0/24:1161" one by one.
pub fn targets(address: &str) -> Option<Vec<Target>> {
    let mut all: Vec<Target> = Vec::new();
    for word in address.split([',', ';', ' ', '\n', '\r', '\t']).filter(|w| !w.is_empty()) {
        let (host, port) = match word.rsplit_once(':') {
            Some((h, p)) if !h.contains(':') => (h, p.parse().ok().filter(|p| *p > 0)?),
            _ => (word, 161),
        };
        let part = several(host)?;
        let named = part.is_none();
        for host in part.unwrap_or_else(|| vec![host.to_string()]) {
            if named && !matches!(asset::way(&host), Some(asset::Way::Ping(_))) {
                return None;
            }
            let key = if port == 161 { host.clone() } else { format!("{host}:{port}") };
            match all.iter_mut().find(|t| t.key == key) {
                Some(t) => t.named |= named,
                None => all.push(Target { key, host, port, named }),
            }
        }
        if all.len() > MANY {
            return None;
        }
    }
    (!all.is_empty()).then_some(all)
}

/// The addresses of a range or a small network; `Some(None)` if it is a single place.
fn several(host: &str) -> Option<Option<Vec<String>>> {
    let ip = |t: &str| t.parse::<Ipv4Addr>().ok().map(u32::from);
    let (from, to) = if let Some((net, bits)) = host.split_once('/') {
        let (net, bits) = (ip(net)?, bits.parse::<u32>().ok().filter(|b| (24..=30).contains(b))?);
        let size = 1u32 << (32 - bits);
        let net = net & !(size - 1);
        (net + 1, net + size - 2)
    } else {
        let Some((from, end)) = host.split_once('-').and_then(|(a, b)| Some((ip(a)?, b))) else { return Some(None) };
        let end = ip(end).or_else(|| Some(from & !255 | u32::from(end.parse::<u8>().ok()?)))?;
        (from, end)
    };
    (from <= to && to - from < MANY as u32).then(|| Some((from..=to).map(|n| IpAddr::V4(n.into()).to_string()).collect()))
}

enum Heard {
    /// The device, and what hangs on it: the access points of a controller.
    Full(Box<Thing>, Vec<Thing>),
    /// It answers, but not everything came this time.
    Half,
    Refused,
    Silent(Trouble),
}

pub async fn read(kind: &str, address: &str, config: &Config, known: &Known, own: bool) -> Result<Seen, Trouble> {
    let all = allowed(targets(address).ok_or_else(|| other(crate::reach::NO_NAME))?, known.ranges, &known.met, own);
    if all.is_empty() {
        return Err(other(crate::reach::NO_RANGE));
    }
    let (access, room) = (Arc::new(access(kind, config)), Arc::new(Semaphore::new(BESIDE)));
    let (mut seen, mut asked) = (Seen::default(), JoinSet::new());
    for t in all {
        if known.refused.contains(&t.key) {
            seen.bare.extend(hanging(known, &t.key));
            seen.bare.push(Bare { key: t.key, state: State::Refused });
            continue;
        }
        let (access, room, fresh) = (access.clone(), room.clone(), known.fresh.contains(&t.key));
        asked.spawn(async move {
            let _room = room.acquire_owned().await;
            let heard = one(&t, access, own, fresh).await;
            (t, heard)
        });
    }
    let mut silent = None;
    while let Some(done) = asked.join_next().await {
        let Ok((t, heard)) = done else { continue };
        let had = known.met.contains(&t.key);
        let state = match heard {
            Heard::Full(thing, hangs) => {
                seen.things.extend(hangs.into_iter().map(|h| Thing { key: below_key(&t.key, &h.key), ..h }));
                seen.things.push(Thing { key: t.key, ..*thing });
                continue;
            }
            Heard::Half => State::On,
            Heard::Refused => State::Refused,
            Heard::Silent(why) => {
                silent = Some(why);
                match (had, t.named) {
                    (true, _) => State::Off,
                    (_, true) => State::Unknown,
                    _ => continue,
                }
            }
        };
        seen.bare.extend(hanging(known, &t.key));
        seen.bare.push(Bare { key: t.key, state });
    }
    let any = |s: State| seen.bare.iter().any(|b| b.state == s);
    if seen.things.is_empty() && !any(State::On) && !any(State::Off) {
        // The same account is refused everywhere: a person looks at it first.
        if any(State::Refused) {
            return Err(Trouble::Denied(crate::talk::REFUSED));
        }
        return Err(silent.unwrap_or_else(|| other(NO_ANSWER)));
    }
    Ok(seen)
}

/// No address has a space in it.
fn below_key(key: &str, own: &str) -> String {
    format!("{key} {own}")
}

/// Nobody says now how the access points of a silent controller are.
fn hanging<'a>(known: &'a Known, key: &str) -> impl Iterator<Item = Bare> + use<'a> {
    let from = below_key(key, "");
    known.met.iter().filter(move |k| k.starts_with(&from)).map(|k| Bare { key: k.clone(), state: State::Unknown })
}

async fn one(t: &Target, access: Arc<Access>, own: bool, fresh: bool) -> Heard {
    let mut talk = match Talk::new(&t.host, t.port, access, own, fresh).await {
        Ok(talk) => talk,
        Err(why) => return Heard::Silent(why),
    };
    let all = async {
        let base = Base::read(&mut talk).await?;
        more(&mut talk, base).await
    };
    // One end for everything: a slow device may not take the time of the others.
    match timeout(LONGEST, all).await {
        Ok(Ok((mut thing, hangs))) => {
            if thing.name.is_empty() {
                thing.name.clone_from(&t.key);
            }
            Heard::Full(Box::new(thing), hangs)
        }
        Ok(Err(Trouble::Denied(_))) => Heard::Refused,
        _ if talk.heard => Heard::Half,
        Ok(Err(why)) => Heard::Silent(why),
        Err(_) => Heard::Silent(other(NO_ANSWER)),
    }
}

const SYSTEM: &[u64] = &[1, 3, 6, 1, 2, 1, 1];
const BRIDGE_PORTS: &[u64] = &[1, 3, 6, 1, 2, 1, 17, 1, 2];
const FACES: &[u64] = &[1, 3, 6, 1, 2, 1, 2, 2, 1];
const FACES_MORE: &[u64] = &[1, 3, 6, 1, 2, 1, 31, 1, 1, 1];
const STORES: &[u64] = &[1, 3, 6, 1, 2, 1, 25, 2, 3, 1];
const FILES: &[u64] = &[1, 3, 6, 1, 2, 1, 25, 3, 8, 1];
const PROCESSORS: &[u64] = &[1, 3, 6, 1, 2, 1, 25, 3, 3, 1, 2];
const UNITS: &[u64] = &[1, 3, 6, 1, 2, 1, 25, 3, 2, 1];
const PRINTER_ERRORS: &[u64] = &[1, 3, 6, 1, 2, 1, 25, 3, 5, 1, 2];
const UPS: &[u64] = &[1, 3, 6, 1, 2, 1, 33, 1];
const PRINTER: &[u64] = &[1, 3, 6, 1, 2, 1, 43];
const LINUX_MEMORY: &[u64] = &[1, 3, 6, 1, 4, 1, 2021, 4];
const RAM: &[u64] = &[1, 3, 6, 1, 2, 1, 25, 2, 1, 2];
const DISK: &[u64] = &[1, 3, 6, 1, 2, 1, 25, 2, 1, 4];
const IS_PRINTER: &[u64] = &[1, 3, 6, 1, 2, 1, 25, 3, 1, 5];

/// By the numbers that IANA gave to makers.
const MAKERS: &[(u64, &str)] = &[
    (9, "Cisco"),
    (11, "HP"),
    (171, "D-Link"),
    (236, "Samsung"),
    (253, "Xerox"),
    (311, "Microsoft"),
    (318, "APC"),
    (367, "Ricoh"),
    (476, "Vertiv"),
    (534, "Eaton"),
    (641, "Lexmark"),
    (1248, "Epson"),
    (1347, "Kyocera"),
    (1602, "Canon"),
    (2011, "Huawei"),
    (2435, "Brother"),
    (4526, "Netgear"),
    (6574, "Synology"),
    (10642, "Zebra"),
    (11863, "TP-Link"),
    (12356, "Fortinet"),
    (14823, "Aruba"),
    (14988, "MikroTik"),
    (18334, "Konica Minolta"),
    (24681, "QNAP"),
    (25053, "Ruckus"),
    (25506, "H3C"),
    (39165, "Hikvision"),
    (41112, "Ubiquiti"),
    (47196, "Aruba"),
];

/// What every device says about itself.
struct Base {
    about: String,
    maker: &'static str,
    uptime: Option<i64>,
    name: String,
    place: String,
    address: String,
}

fn below(root: &[u64], more: &[u64]) -> Vec<u64> {
    [root, more].concat()
}

impl Base {
    async fn read(talk: &mut Talk) -> Result<Base, Trouble> {
        let about = talk.first(&below(SYSTEM, &[1])).await?;
        let id = talk.first(&below(SYSTEM, &[2])).await?;
        if about.is_none() && id.is_none() {
            return Err(other(STRANGE));
        }
        let maker = match &id {
            Some(Got::Id(id)) if id.starts_with(&[1, 3, 6, 1, 4, 1]) => id.get(6).and_then(|n| MAKERS.iter().find(|m| m.0 == *n)).map_or("", |m| m.1),
            _ => "",
        };
        let mut word = async |n| Ok::<_, Trouble>(talk.first(&below(SYSTEM, &[n])).await?.map(|g| g.text()).unwrap_or_default());
        let (name, place) = (word(5).await?, word(6).await?);
        // Hundredths of a second.
        let uptime = talk.first(&below(SYSTEM, &[3])).await?.and_then(|g| g.number()).map(|n| n / 100);
        Ok(Base { about: about.map(|g| g.text()).unwrap_or_default(), maker, uptime, name, place, address: talk.to.ip().to_canonical().to_string() })
    }
}

/// The columns of a table, row by row.
struct Table(BTreeMap<Vec<u64>, BTreeMap<u64, Got>>);

impl Table {
    async fn read(talk: &mut Talk, root: &[u64], columns: &[u64]) -> Result<Table, Trouble> {
        Table::some(talk, root, columns, usize::MAX).await
    }
    async fn some(talk: &mut Talk, root: &[u64], columns: &[u64], most: usize) -> Result<Table, Trouble> {
        let mut all: BTreeMap<Vec<u64>, BTreeMap<u64, Got>> = BTreeMap::new();
        for c in columns {
            for (row, got) in talk.some(&below(root, &[*c]), most).await? {
                all.entry(row).or_default().insert(*c, got);
            }
        }
        Ok(Table(all))
    }
    fn rows(&self) -> impl Iterator<Item = Row<'_>> {
        self.0.values().map(Row)
    }
}

struct Row<'a>(&'a BTreeMap<u64, Got>);

impl Row<'_> {
    fn number(&self, c: u64) -> Option<i64> {
        self.0.get(&c)?.number()
    }
    fn text(&self, c: u64) -> String {
        self.0.get(&c).map(Got::text).unwrap_or_default()
    }
    fn is(&self, c: u64, id: &[u64]) -> bool {
        matches!(self.0.get(&c), Some(Got::Id(i)) if i == id)
    }
}

pub(super) fn note(what: &str, name: &str, n: Option<i64>, bad: bool) -> Value {
    json!({"what": what, "name": name, "n": n, "bad": bad})
}

/// A volume of which so many percent are used.
pub(super) fn full(name: &str, n: i64) -> Option<Value> {
    (n >= 90).then(|| note("volume_full", name, Some(n), n >= 97))
}

async fn more(talk: &mut Talk, base: Base) -> Result<(Thing, Vec<Thing>), Trouble> {
    let mut thing = Thing { address: base.address, place: base.place, name: base.name, state: State::On, uptime: base.uptime, ..Thing::default() };
    let (kind, mut detail) = if talk.first(PRINTER).await?.is_some() {
        ("printer", printer(talk, &mut thing).await?)
    } else if talk.first(UPS).await?.is_some() {
        ("ups", ups(talk, &mut thing).await?)
    } else {
        let ports = ports(talk).await?;
        let bridge = talk.first(BRIDGE_PORTS).await?.and_then(|g| g.number());
        let detail = computer(talk, &mut thing).await?;
        let kind = match base.maker {
            "Synology" | "QNAP" => "storage",
            _ if bridge.is_some_and(|n| n >= 4) => "switch",
            _ => "device",
        };
        // Many devices know no neighbours, and some answer this with an error: the rest counts without it.
        let (near, mac) = (near::read(talk).await.unwrap_or_default(), near::own(talk).await.unwrap_or_default());
        (kind, json!({"volumes": detail.0, "notes": detail.1, "ports": ports, "near": near, "mac": mac}))
    };
    thing.kind = kind;
    // The common table of printers has it all.
    let hangs = if kind == "printer" { Vec::new() } else { maker::read(talk, base.maker, &mut thing, &mut detail).await? };
    if thing.model.is_empty() {
        thing.model = base.about.chars().take(80).collect::<String>().trim().to_string();
    }
    detail["maker"] = base.maker.into();
    thing.detail = Some(detail);
    Ok((thing, hangs))
}

/// RFC 3805: minus 3 is "something is left", minus 2 is "not known".
fn level(now: Option<i64>, most: Option<i64>, in_percent: bool) -> (Option<i64>, bool) {
    let part = match (now, most) {
        (Some(n), _) if in_percent && (0..=100).contains(&n) => Some(n),
        (Some(n), Some(m)) if n >= 0 && m > 0 => percent(100.0 * n as f64 / m as f64).map(|p| p.round() as i64),
        _ => None,
    };
    (part, part.is_none() && now == Some(-3))
}

/// The bits of hrPrinterDetectedErrorState that somebody has to do something about, and whether nothing is printed until then.
const ERRORS: &[(usize, &str, bool)] = &[
    (1, "no_paper", true),
    (2, "low_toner", false),
    (3, "no_toner", true),
    (4, "door_open", true),
    (5, "jammed", true),
    (6, "offline", true),
    (7, "service", false),
    (8, "no_tray", true),
    (9, "no_output_tray", true),
    (10, "no_supply", true),
    (12, "output_full", true),
    (14, "maintenance", false),
];

async fn printer(talk: &mut Talk, thing: &mut Thing) -> Result<Value, Trouble> {
    let units = Table::read(talk, UNITS, &[2, 3]).await?;
    thing.model = units.rows().find(|r| r.is(2, IS_PRINTER)).map(|r| r.text(3)).unwrap_or_default();
    let serial = talk.first(&below(PRINTER, &[5, 1, 1, 17])).await?.map(|g| g.text()).unwrap_or_default();
    let pages = talk.first(&below(PRINTER, &[10, 2, 1, 4])).await?.and_then(|g| g.number()).filter(|n| *n >= 0);
    let mut notes = Vec::new();
    let supplies = Table::read(talk, &below(PRINTER, &[11, 1, 1]), &[4, 6, 7, 8, 9]).await?;
    let supplies: Vec<Value> = supplies
        .rows()
        .take(32)
        .map(|r| {
            let (part, some) = level(r.number(9), r.number(8), r.number(7) == Some(19));
            let name = r.text(6);
            if let Some(n) = part.filter(|n| *n <= 10) {
                // A box for waste says how much room is left.
                notes.push(note(if r.number(4) == Some(4) { "box_full" } else { "supply_low" }, &name, Some(n), n <= 2));
            }
            json!({"name": name, "percent": part, "some": some})
        })
        .collect();
    let trays = Table::read(talk, &below(PRINTER, &[8, 2, 1]), &[9, 10, 13, 18]).await?;
    let trays: Vec<Value> = trays
        .rows()
        .take(32)
        .map(|r| {
            let (part, some) = level(r.number(10), r.number(9), false);
            let name = [r.text(13), r.text(18)].into_iter().find(|t| !t.is_empty()).unwrap_or_default();
            json!({"name": name, "percent": part, "some": some})
        })
        .collect();
    if let Some(Got::Text(bits)) = talk.first(PRINTER_ERRORS).await? {
        let set = |n: usize| bits.get(n / 8).is_some_and(|b| b & (0x80 >> (n % 8)) != 0);
        let known = !notes.is_empty();
        // The supply itself says more than that one of them is low.
        notes.extend(ERRORS.iter().filter(|e| set(e.0) && !(known && e.1 == "low_toner")).map(|e| note(e.1, "", None, e.2)));
    }
    let alerts = Table::read(talk, &below(PRINTER, &[18, 1, 1]), &[2, 8]).await?;
    let alerts: Vec<String> = alerts.rows().filter(|r| matches!(r.number(2), Some(3 | 4))).map(|r| r.text(8)).filter(|t| !t.is_empty()).take(10).collect();
    Ok(json!({"serial": serial, "pages": pages, "supplies": supplies, "trays": trays, "alerts": alerts, "notes": notes}))
}

async fn ups(talk: &mut Talk, thing: &mut Thing) -> Result<Value, Trouble> {
    let of = |all: &Column, c: u64| all.iter().find(|r| r.0.first() == Some(&c)).map(|r| r.1.clone());
    let about = talk.column(&below(UPS, &[1])).await?;
    let word = |c| of(&about, c).map(|g| g.text()).unwrap_or_default();
    thing.model = format!("{} {}", word(1), word(2)).trim().to_string();
    thing.version = word(3);
    let battery = talk.column(&below(UPS, &[2])).await?;
    let number = |c| of(&battery, c).and_then(|g| g.number());
    let source = talk.first(&below(UPS, &[4, 1])).await?.and_then(|g| g.number());
    let load = talk.column(&below(UPS, &[4, 4, 1, 5])).await?.iter().filter_map(|r| r.1.number()).filter(|n| (0..=1000).contains(n)).max();
    let (ups, notes) = power(&Power {
        charge: number(4),
        minutes: number(3),
        load,
        warm: number(7),
        battery: source == Some(5) || number(2).is_some_and(|n| n > 0),
        low: matches!(number(1), Some(3 | 4)),
        bypass: matches!(source, Some(2 | 4)),
    });
    Ok(json!({"ups": ups, "notes": notes}))
}

/// How a UPS is, whichever table says so.
struct Power {
    charge: Option<i64>,
    minutes: Option<i64>,
    load: Option<i64>,
    warm: Option<i64>,
    battery: bool,
    low: bool,
    bypass: bool,
}

fn power(p: &Power) -> (Value, Vec<Value>) {
    let (charge, minutes) = (p.charge.filter(|n| (0..=100).contains(n)), p.minutes.filter(|n| *n >= 0));
    let mut notes = Vec::new();
    if p.battery {
        notes.push(note("on_battery", "", minutes, true));
    }
    if p.low {
        notes.push(note("battery_low", "", charge, true));
    }
    if let Some(n) = p.load.filter(|n| *n >= 90) {
        notes.push(note("overload", "", Some(n), n > 100));
    }
    // Bypass and "none": what hangs on it is not protected.
    if p.bypass {
        notes.push(note("bypass", "", None, true));
    }
    let warm = p.warm.filter(|n| (1..=150).contains(n));
    (json!({"charge": charge, "minutes": minutes, "load": p.load, "battery": p.battery, "warm": warm}), notes)
}

/// Space, processor and memory.
async fn computer(talk: &mut Talk, thing: &mut Thing) -> Result<(Vec<Value>, Vec<Value>), Trouble> {
    let loads: Vec<i64> = talk.column(PROCESSORS).await?.iter().filter_map(|r| r.1.number()).collect();
    if !loads.is_empty() {
        thing.cpu = percent(loads.iter().map(|n| *n as f64).sum::<f64>() / loads.len() as f64);
    }
    let stores = Table::read(talk, STORES, &[2, 3, 4, 5, 6]).await?;
    let sizes = |r: &Row| {
        let unit = r.number(4).filter(|n| *n > 0)?;
        let (all, used) = (r.number(5)?.checked_mul(unit)?, r.number(6)?.checked_mul(unit)?);
        (all > 0 && (0..=all).contains(&used)).then_some((all, used))
    };
    let part = |(all, used): (i64, i64)| 100.0 * used as f64 / all as f64;
    // Linux counts what it can give back at once as used; its own table says how much that is.
    let own = talk.column(LINUX_MEMORY).await?;
    let own = |c| own.iter().find(|r| r.0 == [c, 0]).and_then(|r| r.1.number());
    let linux = || {
        let all = own(5).filter(|n| *n > 0)?;
        percent(part((all, all.saturating_sub(own(6)?).saturating_sub(own(14).unwrap_or(0)).saturating_sub(own(15).unwrap_or(0)))))
    };
    thing.memory = linux().or_else(|| stores.rows().find(|r| r.is(2, RAM)).and_then(|r| sizes(&r)).and_then(|s| percent(part(s))));
    // An image that nobody can write to is full by nature.
    let files = Table::read(talk, FILES, &[5, 7]).await?;
    let fixed: HashSet<i64> = files.rows().filter(|r| r.number(5) == Some(2)).filter_map(|r| r.number(7)).collect();
    let (mut volumes, mut notes, mut had) = (Vec::new(), Vec::new(), HashSet::new());
    for (at, r) in stores.0.iter().map(|(at, r)| (at, Row(r))).filter(|(_, r)| r.is(2, DISK)) {
        if at.last().is_some_and(|n| fixed.contains(&(*n as i64))) {
            continue;
        }
        let name = r.text(3);
        let Some((all, used)) = sizes(&r) else { continue };
        // Not on a disk, or the same disk once more under another name.
        let system = ["/run", "/dev", "/sys", "/proc", "/tmp"].iter().any(|p| name == *p || name.starts_with(&format!("{p}/")));
        if system || name.contains("/@") || !had.insert((all, used)) || volumes.len() == 64 {
            continue;
        }
        let n = part((all, used)).round() as i64;
        notes.extend(full(&name, n));
        volumes.push(json!({"name": name, "size": all, "used": used}));
    }
    Ok((volumes, notes))
}

async fn ports(talk: &mut Talk) -> Result<Vec<Value>, Trouble> {
    let mut all = Table::read(talk, FACES, &[2, 3, 7, 8]).await?;
    for (row, more) in Table::read(talk, FACES_MORE, &[1, 15]).await?.0 {
        if let (Some(has), [_]) = (all.0.get_mut(&row), row.as_slice()) {
            // Columns of the other table, moved out of the way.
            has.extend(more.into_iter().map(|(c, got)| (c + 100, got)));
        }
    }
    // Ethernet in its two numbers, Wi-Fi, and several cables as one; not what somebody switched off.
    let real = |r: &Row| matches!(r.number(3), Some(6 | 117 | 71 | 161)) && r.number(7) != Some(2);
    let port = |r: Row| {
        let name = [r.text(101), r.text(2)].into_iter().find(|t| !t.is_empty()).unwrap_or_default();
        let kind = match r.number(3) {
            Some(71) => "Wi-Fi",
            Some(161) => "LAG",
            _ => "",
        };
        json!({"name": name, "up": r.number(8).map(|n| n == 1), "speed": r.number(115).filter(|n| *n > 0), "type": kind})
    };
    Ok(all.rows().filter(real).take(256).map(port).collect())
}

#[test]
fn addresses_are_read_one_by_one() {
    let keys = |t: &str| targets(t).map(|all| all.into_iter().map(|t| t.key).collect::<Vec<_>>());
    assert_eq!(keys("192.0.2.9-11, printer-60").unwrap(), ["192.0.2.9", "192.0.2.10", "192.0.2.11", "printer-60"]);
    assert_eq!(keys("192.0.2.0/30:1161\n192.0.2.1:1161").unwrap(), ["192.0.2.1:1161", "192.0.2.2:1161"]);
    assert_eq!(keys("192.0.2.0/24").unwrap().len(), 254);
    for no in ["", "192.0.2.9-3", "192.0.0.0/16", "192.0.2.0/24, 198.51.100.1", "http://x", "a b/c", "host:0"] {
        assert_eq!(keys(no), None, "{no}");
    }
}

#[test]
fn levels_say_what_is_known() {
    assert_eq!(level(Some(1200), Some(8000), false), (Some(15), false));
    assert_eq!(level(Some(7), Some(-2), true), (Some(7), false));
    assert_eq!(level(Some(-3), Some(500), false), (None, true));
    assert_eq!(level(Some(-2), Some(500), false), (None, false));
}

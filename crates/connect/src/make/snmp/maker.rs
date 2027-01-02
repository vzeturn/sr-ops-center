//! What the own tables of a maker say beyond the common ones. Every number is from the MIB file that the maker publishes.

use super::{Power, Row, Table, below, note, power};
use crate::{
    make::{State, Thing, percent},
    reach::Trouble,
    talk::{Got, Talk},
};
use base::{Value, json};

/// RFC 6933 and RFC 3433: the parts of a device and what they measure.
const ENTITY: &[u64] = &[1, 3, 6, 1, 2, 1, 47, 1, 1, 1, 1];
const MEASURES: &[u64] = &[1, 3, 6, 1, 2, 1, 99, 1, 1, 1];
const CISCO: &[u64] = &[1, 3, 6, 1, 4, 1, 9, 9];
const HP: &[u64] = &[1, 3, 6, 1, 4, 1, 11, 2, 14, 11, 5, 1];
const APC: &[u64] = &[1, 3, 6, 1, 4, 1, 318, 1, 1];
const SYNOLOGY: &[u64] = &[1, 3, 6, 1, 4, 1, 6574];
const FORTIGATE: &[u64] = &[1, 3, 6, 1, 4, 1, 12356, 101];
const FORTINET_SERIAL: &[u64] = &[1, 3, 6, 1, 4, 1, 12356, 100, 1, 1, 1];
const INSTANT: &[u64] = &[1, 3, 6, 1, 4, 1, 14823, 2, 3, 3, 1, 2, 1, 1];
const QNAP: &[u64] = &[1, 3, 6, 1, 4, 1, 24681, 1, 2];
const ZONE_DIRECTOR: &[u64] = &[1, 3, 6, 1, 4, 1, 25053, 1, 2, 2, 1, 1, 2, 1, 1];
const SMART_ZONE: &[u64] = &[1, 3, 6, 1, 4, 1, 25053, 1, 4, 2, 1, 1, 2, 2, 1];

/// The chassis stands among the first parts; a big switch has thousands.
const FIRST: usize = 64;
/// So many parts of a device are shown.
const PARTS: usize = 96;

#[derive(Clone, Copy, PartialEq)]
enum How {
    Good,
    Look,
    Fault,
    /// Off, and nobody needs to do anything about it.
    Rest,
    Unknown,
}

#[derive(Default)]
struct Extra {
    serial: String,
    /// The warmest place, in °C.
    warm: Option<i64>,
    parts: Vec<Value>,
    notes: Vec<Value>,
    ups: Option<Value>,
    hangs: Vec<Thing>,
}

impl Extra {
    fn part(&mut self, what: &str, name: &str, how: How, more: &str) {
        if matches!(how, How::Look | How::Fault) {
            let mut one = note("part", name, None, how == How::Fault);
            one["part"] = what.into();
            self.notes.push(one);
        }
        let word = match how {
            How::Good => "good",
            How::Look => "look",
            How::Fault => "fault",
            How::Rest => "rest",
            How::Unknown => "",
        };
        if self.parts.len() < PARTS {
            self.parts.push(json!({"what": what, "name": name, "how": word, "more": more}));
        }
    }
    fn heat(&mut self, n: Option<i64>) -> String {
        let n = n.filter(|n| (1..=150).contains(n));
        self.warm = self.warm.max(n);
        n.map(|n| format!("{n} °C")).unwrap_or_default()
    }
    /// An access point that a controller looks after; how it is comes from the controller.
    fn hang(&mut self, row: &[u64], serial: &str, clients: Option<i64>, t: Thing) {
        let key = row.iter().map(u64::to_string).collect::<Vec<_>>().join(".");
        let name = [t.name.as_str(), &t.address, serial].into_iter().find(|s| !s.is_empty()).unwrap_or(&key).to_string();
        self.hangs.push(Thing { key, name, kind: "ap", detail: Some(json!({"hangs": true, "serial": serial, "clients": clients, "notes": []})), ..t });
    }
}

/// Fills in what the maker says and gives the devices that hang on this one; their keys only name them below it.
pub(super) async fn read(talk: &mut Talk, maker: &str, thing: &mut Thing, detail: &mut Value) -> Result<Vec<Thing>, Trouble> {
    let mut x = Extra::default();
    match maker {
        "Cisco" => cisco(talk, thing, &mut x).await?,
        "HP" => hp(talk, thing).await?,
        "APC" => apc(talk, thing, &mut x).await?,
        "Synology" => synology(talk, thing, &mut x).await?,
        "QNAP" => qnap(talk, thing, &mut x).await?,
        "Fortinet" => fortinet(talk, thing, &mut x).await?,
        "Aruba" => instant(talk, thing, &mut x).await?,
        "Ruckus" => ruckus(talk, &mut x).await?,
        _ => {}
    }
    if x.serial.is_empty() {
        chassis(talk, thing, &mut x).await?;
    }
    if x.warm.is_none() {
        measures(talk, &mut x).await?;
    }
    if !x.serial.is_empty() {
        detail["serial"] = x.serial.into();
    }
    if let Some(n) = x.warm {
        detail["warm"] = n.into();
    }
    if let Some(ups) = x.ups {
        detail["ups"] = ups;
    }
    if !x.parts.is_empty() {
        detail["parts"] = x.parts.into();
    }
    if let Some(notes) = detail["notes"].as_array_mut() {
        notes.extend(x.notes);
    }
    if thing.kind == "device" && !x.hangs.is_empty() {
        thing.kind = "controller";
    }
    Ok(x.hangs)
}

/// Model, firmware and serial number of the first chassis.
async fn chassis(talk: &mut Talk, thing: &mut Thing, x: &mut Extra) -> Result<(), Trouble> {
    let all = Table::some(talk, ENTITY, &[5, 10, 11, 13], FIRST).await?;
    let Some(r) = all.rows().find(|r| r.number(5) == Some(3) && !r.text(11).is_empty()) else { return Ok(()) };
    x.serial = r.text(11);
    if thing.model.is_empty() {
        thing.model = r.text(13);
    }
    if thing.version.is_empty() {
        thing.version = r.text(10);
    }
    Ok(())
}

async fn measures(talk: &mut Talk, x: &mut Extra) -> Result<(), Trouble> {
    for r in Table::read(talk, MEASURES, &[1, 2, 3, 4]).await?.rows().filter(|r| r.number(1) == Some(8)) {
        // Thousandths or whole degrees, and then so many places after the point.
        let scale = match r.number(2) {
            Some(8) => 0.001,
            Some(9) => 1.0,
            _ => continue,
        };
        if let (Some(n), Some(places @ 0..=6)) = (r.number(4), r.number(3)) {
            x.heat(Some((n as f64 * scale / 10f64.powi(places as i32)).round() as i64));
        }
    }
    Ok(())
}

fn share(used: Option<i64>, free: Option<i64>) -> Option<f64> {
    let (used, free) = (used.filter(|n| *n >= 0)? as f64, free.filter(|n| *n >= 0)? as f64);
    percent(100.0 * used / (used + free))
}

async fn cisco(talk: &mut Talk, thing: &mut Thing, x: &mut Extra) -> Result<(), Trouble> {
    let loads = talk.column(&below(CISCO, &[109, 1, 1, 1, 1, 8])).await?;
    thing.cpu = loads.iter().filter_map(|r| r.1.number()).max().and_then(|n| percent(n as f64)).or(thing.cpu);
    // The first pool is the one of the processor.
    let pools = Table::read(talk, &below(CISCO, &[48, 1, 1, 1]), &[5, 6]).await?;
    thing.memory = pools.rows().next().and_then(|r| share(r.number(5), r.number(6))).or(thing.memory);
    for (table, what, state) in [(3, "warm", 6), (4, "fan", 3), (5, "power", 3)] {
        for r in Table::read(talk, &below(CISCO, &[13, 1, table, 1]), &[2, 3, 6]).await?.rows() {
            let how = match r.number(state) {
                Some(1) => How::Good,
                Some(2) => How::Look,
                Some(3 | 4 | 6) => How::Fault,
                // An empty place.
                Some(5) => continue,
                _ => How::Unknown,
            };
            let more = if what == "warm" { x.heat(r.number(3)) } else { String::new() };
            x.part(what, &r.text(2), how, &more);
        }
    }
    Ok(())
}

async fn hp(talk: &mut Talk, thing: &mut Thing) -> Result<(), Trouble> {
    if thing.cpu.is_none() {
        thing.cpu = talk.first(&below(HP, &[9, 6, 1])).await?.and_then(|g| g.number()).and_then(|n| percent(n as f64));
    }
    if thing.memory.is_none() {
        let all = Table::read(talk, &below(HP, &[1, 2, 1, 1, 1]), &[6, 7]).await?;
        thing.memory = all.rows().next().and_then(|r| share(r.number(7), r.number(6)));
    }
    Ok(())
}

async fn apc(talk: &mut Talk, thing: &mut Thing, x: &mut Extra) -> Result<(), Trouble> {
    let about = Table::read(talk, &below(APC, &[1, 1, 1]), &[1]).await?;
    if let Some(model) = about.rows().next().map(|r| r.text(1)) {
        let own = Table::read(talk, &below(APC, &[1, 1, 2]), &[1, 3]).await?;
        let (basic, more) = (Table::read(talk, &below(APC, &[1, 2, 1]), &[1]).await?, Table::read(talk, &below(APC, &[1, 2, 2]), &[1, 2, 3, 4]).await?);
        if let Some(r) = own.rows().next() {
            x.serial = r.text(3);
            thing.version = r.text(1);
        }
        let more = more.rows().next();
        let number = |c| more.as_ref().and_then(|r| r.number(c));
        // An older card does not know the common table.
        if thing.kind != "ups" {
            let source = talk.first(&below(APC, &[1, 4, 1, 1])).await?.and_then(|g| g.number());
            let load = talk.first(&below(APC, &[1, 4, 2, 3])).await?.and_then(|g| g.number());
            let (ups, notes) = power(&Power {
                charge: number(1),
                // Hundredths of a second.
                minutes: number(3).map(|n| n / 6000),
                load,
                warm: number(2),
                battery: source == Some(3),
                low: matches!(basic.rows().next().and_then(|r| r.number(1)), Some(3 | 4)),
                bypass: matches!(source, Some(6 | 9 | 10 | 16 | 17)),
            });
            (thing.kind, thing.model, x.ups) = ("ups", model, Some(ups));
            x.notes.extend(notes);
        }
        if number(4) == Some(2) {
            x.notes.push(note("battery_old", "", None, false));
        }
        if talk.first(&below(APC, &[1, 7, 2, 3])).await?.and_then(|g| g.number()) == Some(2) {
            x.notes.push(note("battery_test", "", None, true));
        }
    }
    // Sensors of the room that hang on the card.
    for r in Table::read(talk, &below(APC, &[25, 1, 2, 1]), &[3, 6, 7, 9, 10]).await?.rows().filter(|r| r.number(10) != Some(1)) {
        let how = match (r.number(10), r.number(9)) {
            (Some(3), _) | (_, Some(2)) => How::Look,
            (_, Some(3)) => How::Fault,
            (_, Some(1)) => How::Good,
            _ => How::Unknown,
        };
        let damp = r.number(7).filter(|n| (0..=100).contains(n)).map(|n| format!("{n} %")).unwrap_or_default();
        let warm = r.number(6).filter(|n| (-40..=150).contains(n) && *n != -1).map(|n| format!("{n} °C")).unwrap_or_default();
        let more = [warm, damp].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
        x.part("sensor", &r.text(3), how, &more);
    }
    Ok(())
}

async fn synology(talk: &mut Talk, thing: &mut Thing, x: &mut Extra) -> Result<(), Trouble> {
    let about = Table::read(talk, &below(SYNOLOGY, &[1, 5]), &[1, 2, 3, 4]).await?;
    if let Some(r) = about.rows().next() {
        (thing.model, x.serial, thing.version) = (r.text(1), r.text(2), r.text(3));
        thing.newer = r.number(4) == Some(1);
    }
    let sound = |n: Option<i64>| match n {
        Some(1) => How::Good,
        Some(2) => How::Fault,
        _ => How::Unknown,
    };
    if let Some(r) = Table::read(talk, &below(SYNOLOGY, &[1]), &[1, 2, 3]).await?.rows().next() {
        let warm = x.heat(r.number(2));
        x.part("system", "System", sound(r.number(1)), &warm);
        x.part("power", "Power supply", sound(r.number(3)), "");
    }
    if let Some(r) = Table::read(talk, &below(SYNOLOGY, &[1, 4]), &[1, 2]).await?.rows().next() {
        x.part("fan", "System fan", sound(r.number(1)), "");
        x.part("fan", "CPU fan", sound(r.number(2)), "");
    }
    for r in Table::read(talk, &below(SYNOLOGY, &[2, 1, 1]), &[2, 3, 5, 6, 13]).await?.rows() {
        let how = match (r.number(5), r.number(13)) {
            (Some(4 | 5), _) | (_, Some(3 | 4)) => How::Fault,
            (_, Some(2)) => How::Look,
            (Some(1..=3), _) => How::Good,
            _ => How::Unknown,
        };
        let warm = r.number(6).filter(|n| *n > 0).map(|n| format!("{n} °C")).unwrap_or_default();
        x.part("disk", &r.text(2), how, &join(&[r.text(3), warm]));
    }
    for r in Table::read(talk, &below(SYNOLOGY, &[3, 1, 1]), &[2, 3]).await?.rows() {
        let how = match r.number(3) {
            Some(11 | 12) => How::Fault,
            Some(2) => How::Look,
            // Being made, extended or checked.
            Some(1 | 3..=10) => How::Good,
            _ => How::Unknown,
        };
        x.part("raid", &r.text(2), how, "");
    }
    Ok(())
}

fn join(all: &[String]) -> String {
    all.iter().filter(|s| !s.is_empty()).map(String::as_str).collect::<Vec<_>>().join(", ")
}

/// "35 C/95 F" and "12.5 %" begin with the number.
fn leading(t: &str) -> Option<f64> {
    t.split(|c: char| !c.is_ascii_digit() && c != '.').next()?.parse().ok()
}

async fn qnap(talk: &mut Talk, thing: &mut Thing, x: &mut Extra) -> Result<(), Trouble> {
    if let Some(r) = Table::read(talk, QNAP, &[1, 2, 3, 6, 12]).await?.rows().next() {
        thing.model = r.text(12);
        thing.cpu = thing.cpu.or_else(|| leading(&r.text(1)).and_then(percent));
        let memory = || Some((leading(&r.text(2)).filter(|n| *n > 0.0)?, leading(&r.text(3))?));
        thing.memory = thing.memory.or_else(|| memory().and_then(|(all, free)| percent(100.0 * (all - free) / all)));
        x.heat(leading(&r.text(6)).map(|n| n as i64));
    }
    for r in Table::read(talk, &below(QNAP, &[11, 1]), &[2, 3, 4, 5, 7]).await?.rows() {
        let smart = r.text(7).to_uppercase();
        let how = match r.number(4) {
            // An empty place.
            Some(-5) => continue,
            Some(-9) => How::Fault,
            Some(0) if matches!(smart.as_str(), "" | "--" | "GOOD" | "NORMAL") => How::Good,
            Some(0 | -6) => How::Look,
            _ => How::Unknown,
        };
        let warm = leading(&r.text(3)).map(|n| format!("{n:.0} °C")).unwrap_or_default();
        x.part("disk", &r.text(2), how, &join(&[r.text(5), warm]));
    }
    for r in Table::read(talk, &below(QNAP, &[17, 1]), &[2, 6]).await?.rows() {
        let (said, low) = (r.text(6), r.text(6).to_lowercase());
        let how = match low.as_str() {
            "ready" => How::Good,
            "" | "--" => How::Unknown,
            _ if ["degrad", "fail", "error", "not active", "unmount", "read"].iter().any(|w| low.contains(w)) => How::Fault,
            _ => How::Look,
        };
        x.part("raid", &r.text(2), how, if how == How::Good { "" } else { &said });
    }
    Ok(())
}

async fn fortinet(talk: &mut Talk, thing: &mut Thing, x: &mut Extra) -> Result<(), Trouble> {
    x.serial = talk.first(FORTINET_SERIAL).await?.map(|g| g.text()).unwrap_or_default();
    let about = Table::read(talk, &below(FORTIGATE, &[4, 1]), &[1, 3, 4]).await?;
    let Some(r) = about.rows().next() else { return Ok(()) };
    (thing.kind, thing.version) = ("gateway", r.text(1));
    let part = |c| r.number(c).and_then(|n| percent(n as f64));
    (thing.cpu, thing.memory) = (part(3).or(thing.cpu), part(4).or(thing.memory));
    // One box alone also fills the table of the cluster.
    if talk.first(&below(FORTIGATE, &[13, 1, 1])).await?.and_then(|g| g.number()).is_some_and(|n| n > 1) {
        for r in Table::read(talk, &below(FORTIGATE, &[13, 2, 1, 1]), &[2, 11, 12]).await?.rows() {
            let how = match r.number(12) {
                Some(1) => How::Good,
                Some(0) => How::Look,
                _ => How::Unknown,
            };
            x.part("member", &r.text(11), how, &r.text(2));
        }
    }
    for r in Table::read(talk, &below(FORTIGATE, &[12, 2, 2, 1]), &[2, 3, 20]).await?.rows() {
        // A tunnel that nobody uses may sleep, so this alone is no alarm.
        let how = match r.number(20) {
            Some(2) => How::Good,
            Some(1) => How::Rest,
            _ => How::Unknown,
        };
        x.part("vpn", &r.text(2), how, &r.text(3));
    }
    for r in Table::read(talk, &below(FORTIGATE, &[4, 3, 2, 1]), &[2, 3, 4]).await?.rows() {
        x.part("sensor", &r.text(2), if r.number(4) == Some(1) { How::Fault } else { How::Good }, &r.text(3));
    }
    let points = Table::read(talk, &below(FORTIGATE, &[14, 4, 4, 1]), &[5, 7, 8, 12, 14, 17, 20, 21]).await?;
    let names = Table::read(talk, &below(FORTIGATE, &[14, 4, 3, 1]), &[2, 3, 4]).await?;
    for (at, r) in points.0.iter().map(|(at, r)| (at, Row(r))) {
        let own = names.0.get(at).map(Row);
        // Somebody switched it off on purpose.
        if own.as_ref().is_some_and(|o| o.number(2) == Some(2)) {
            continue;
        }
        let word = |c| own.as_ref().map(|o| o.text(c)).unwrap_or_default();
        // The row is the virtual firewall, a length and the serial number letter by letter.
        let serial: String = at.iter().skip(2).filter_map(|n| u8::try_from(*n).ok()).map(char::from).filter(char::is_ascii_graphic).collect();
        let state = match r.number(7) {
            Some(1) => State::Off,
            Some(2 | 5) => State::On,
            Some(3 | 4) => State::Busy,
            _ => State::Unknown,
        };
        let part = |c| r.number(c).filter(|_| state == State::On).and_then(|n| percent(n as f64));
        let t = Thing {
            name: word(3),
            place: word(4),
            address: address(&r, 5),
            model: r.text(12),
            version: r.text(14),
            uptime: r.number(8).map(|n| n / 100),
            cpu: part(20),
            memory: part(21),
            state,
            ..Thing::default()
        };
        x.hang(at, &serial, r.number(17), t);
    }
    Ok(())
}

/// Four numbers as they are, or written out.
fn address(r: &Row, c: u64) -> String {
    match r.0.get(&c) {
        Some(Got::Text(b)) if b.len() == 4 => b.iter().map(u8::to_string).collect::<Vec<_>>().join("."),
        _ => r.text(c),
    }
}

/// Aruba Instant: one access point speaks for all of them.
async fn instant(talk: &mut Talk, thing: &mut Thing, x: &mut Extra) -> Result<(), Trouble> {
    let all = Table::read(talk, INSTANT, &[2, 3, 4, 6, 7, 8, 9, 10, 11]).await?;
    for (at, r) in all.0.iter().map(|(at, r)| (at, Row(r))) {
        let state = match r.number(11) {
            Some(1) => State::On,
            Some(2) => State::Off,
            _ => State::Unknown,
        };
        let (serial, memory) = (r.text(4), r.number(10).zip(r.number(8)).and_then(|(all, free)| share(Some(all - free), Some(free))));
        let t = Thing {
            name: r.text(2),
            address: address(&r, 3),
            model: r.text(6),
            uptime: r.number(9).map(|n| n / 100),
            cpu: r.number(7).and_then(|n| percent(n as f64)),
            memory,
            state,
            ..Thing::default()
        };
        if t.address == thing.address {
            // The one that was asked.
            (thing.kind, thing.model, x.serial) = ("ap", t.model, serial);
            (thing.cpu, thing.memory) = (t.cpu, t.memory);
        } else {
            x.hang(at, &serial, None, t);
        }
    }
    Ok(())
}

async fn ruckus(talk: &mut Talk, x: &mut Extra) -> Result<(), Trouble> {
    for (at, r) in Table::read(talk, ZONE_DIRECTOR, &[2, 3, 4, 5, 6, 7, 10, 15]).await?.0.iter().map(|(at, r)| (at, Row(r))) {
        let state = match r.number(3) {
            Some(0) => State::Off,
            Some(1) => State::On,
            Some(3 | 4) => State::Busy,
            _ => State::Unknown,
        };
        let t = Thing {
            name: r.text(2),
            model: r.text(4),
            uptime: r.number(6).map(|n| n / 100),
            version: r.text(7),
            address: address(&r, 10),
            state,
            ..Thing::default()
        };
        x.hang(at, &r.text(5), r.number(15), t);
    }
    for (at, r) in Table::read(talk, SMART_ZONE, &[5, 6, 7, 8, 9, 10, 15, 16, 19]).await?.0.iter().map(|(at, r)| (at, Row(r))) {
        let state = match r.text(16).to_lowercase().as_str() {
            "connect" | "connected" => State::On,
            "disconnect" | "disconnected" => State::Off,
            _ => State::Unknown,
        };
        let t = Thing {
            name: r.text(5),
            uptime: r.number(6).map(|n| n / 100),
            version: r.text(7),
            model: r.text(8),
            address: address(&r, 10),
            place: r.text(19),
            state,
            ..Thing::default()
        };
        x.hang(at, &r.text(9), r.number(15), t);
    }
    Ok(())
}

#[test]
fn numbers_in_words_are_found() {
    assert_eq!(["35 C/95 F", "12.5 %", "--", ""].map(leading), [Some(35.0), Some(12.5), None, None]);
}

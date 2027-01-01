//! The story: what fails, for how long, who takes it, and what the makers would say about their devices meanwhile.

use crate::fill::{TEAMS, usual};
use base::{
    MINUTE, Result, SECOND, Value, json,
    rusqlite::{Connection, params},
};
use connect::{Seen, State, Thing};
use monitor::Pretend;
use std::collections::{HashMap, HashSet};

/// Numbers that look random. Nothing secret comes from here.
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: i64) -> Dice {
        Dice(seed as u64 | 1)
    }
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % n.max(1) as u64) as usize
    }
    fn between(&mut self, from: i64, to: i64) -> i64 {
        from + self.below((to - from) as usize) as i64
    }
}

#[derive(Clone)]
struct Device {
    id: i64,
    name: String,
    kind: String,
    address: String,
    place: String,
    new: bool,
}

/// What can go wrong: with which kinds of device, and how.
#[derive(Clone, Copy, PartialEq)]
enum Wrong {
    /// It is silent, and so is everything behind it.
    Silent,
    Slow,
    /// It answers, but its maker says this about it.
    Says(&'static str),
}

const STORIES: &[(&str, Wrong)] = &[
    ("Access point", Wrong::Silent),
    ("Access point", Wrong::Silent),
    ("Access point", Wrong::Silent),
    ("Printer", Wrong::Says("no_toner")),
    ("Printer", Wrong::Says("no_paper")),
    ("Printer", Wrong::Says("jammed")),
    ("Printer", Wrong::Silent),
    ("Switch", Wrong::Silent),
    ("Switch", Wrong::Silent),
    ("Switch", Wrong::Slow),
    ("Virtual machine", Wrong::Silent),
    ("Virtual machine", Wrong::Silent),
    ("Server", Wrong::Silent),
    ("Camera", Wrong::Silent),
    ("UPS", Wrong::Says("on_battery")),
    ("Storage", Wrong::Says("volume_full")),
];

struct Scene {
    device: i64,
    wrong: Wrong,
    began: i64,
    until: i64,
}

pub struct Play {
    dice: Dice,
    pretend: Pretend,
    devices: Vec<Device>,
    behind: HashMap<i64, Option<i64>>,
    scenes: Vec<Scene>,
    /// When the next one begins, and how many there were.
    next: i64,
    told: usize,
    /// When the makers were "asked" last.
    asked: i64,
}

impl Play {
    pub fn start(db: &Connection, now: i64) -> Result<Play> {
        let devices = db
            .prepare("SELECT a.id,a.name,a.kind,a.address,z.name,s.name FROM base_asset a JOIN base_zone z ON z.id=a.zone JOIN base_site s ON s.id=z.site ORDER BY a.id")?
            .query_map([], |r| {
                let (zone, site): (String, String) = (r.get(4)?, r.get(5)?);
                Ok(Device { id: r.get(0)?, name: r.get(1)?, kind: r.get(2)?, address: r.get(3)?, new: site.ends_with("New"), place: format!("{site}, {zone}") })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let behind = db.prepare("SELECT id,behind FROM base_asset")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<std::result::Result<_, _>>()?;
        Ok(Play { dice: Dice::new(now), pretend: Pretend::start(db, now)?, devices, behind, scenes: vec![], next: now + 15 * SECOND, told: 0, asked: 0 })
    }

    pub fn step(&mut self, db: &mut Connection, now: i64) -> Result<()> {
        self.scenes.retain(|s| now < s.until);
        if now >= self.next && self.scenes.len() < 3 {
            self.another(now);
        }
        let silent = self.silent();
        let slow: HashSet<i64> = self.scenes.iter().filter(|s| s.wrong == Wrong::Slow).map(|s| s.device).collect();
        let usual: HashMap<i64, f64> = self.devices.iter().map(|d| (d.id, usual(&d.kind, d.id))).collect();
        let dice = &mut self.dice;
        self.pretend.step(db, now, |id| {
            let ms = usual.get(&id).copied().unwrap_or(1.0) * (0.85 + dice.below(40) as f64 / 100.0);
            (!silent.contains(&id)).then(|| if slow.contains(&id) { ms * 60.0 + 90.0 } else { ms })
        })?;
        self.take(db, now)?;
        if now - self.asked >= 10 * SECOND {
            self.asked = now;
            self.makers(db, now, &silent)?;
        }
        Ok(())
    }

    /// Something else goes wrong. After every seventh time it stays calm for a while, so that the calm picture is seen too.
    fn another(&mut self, now: i64) {
        let (kind, wrong) = STORIES[self.dice.below(STORIES.len())];
        let busy: HashSet<i64> = self.scenes.iter().map(|s| s.device).collect();
        let fit: Vec<i64> = self.devices.iter().filter(|d| d.kind == kind && !d.name.starts_with("Core") && !busy.contains(&d.id)).map(|d| d.id).collect();
        if fit.is_empty() {
            return;
        }
        let device = fit[self.dice.below(fit.len())];
        let until = now + self.dice.between(90, 300) * SECOND;
        self.scenes.push(Scene { device, wrong, began: now, until });
        self.told += 1;
        self.next = if self.told.is_multiple_of(7) {
            self.scenes.iter().map(|s| s.until).max().unwrap_or(now) + self.dice.between(60, 150) * SECOND
        } else {
            now + self.dice.between(25, 120) * SECOND
        };
    }

    fn silent(&self) -> HashSet<i64> {
        let heads: HashSet<i64> = self.scenes.iter().filter(|s| s.wrong == Wrong::Silent).map(|s| s.device).collect();
        self.devices
            .iter()
            .map(|d| d.id)
            .filter(|&id| heads.contains(&id) || base::asset::in_front(&self.behind, id).iter().any(|f| heads.contains(f)))
            .collect()
    }

    /// Most incidents are taken by a team after a while.
    fn take(&mut self, db: &Connection, now: i64) -> Result<()> {
        let team = TEAMS[self.dice.below(TEAMS.len())];
        db.execute(
            "UPDATE incidents_case SET taken=?1,taken_by=?2 WHERE taken IS NULL AND ended IS NULL AND id%4<>0 AND began<?1-?3-(id%5)*15000",
            params![now, team, MINUTE],
        )?;
        Ok(())
    }

    /// What the two Wi-Fi controllers, the devices with SNMP and the checks of services would say now.
    fn makers(&mut self, db: &mut Connection, now: i64, silent: &HashSet<i64>) -> Result<()> {
        for (kind, name, address, new) in [
            ("unifi", "Wi-Fi and switches, Building Old", "192.0.2.241", Some(false)),
            ("unifi", "Wi-Fi and switches, Building New", "192.0.2.242", Some(true)),
            ("snmp3", "Printers, UPS and storage", "192.0.2.0/24", None),
        ] {
            let things: Vec<Thing> = self
                .devices
                .iter()
                .filter(|d| match d.kind.as_str() {
                    "Access point" | "Switch" => new == Some(d.new),
                    "Printer" | "UPS" | "Storage" => new.is_none(),
                    _ => false,
                })
                .map(|d| self.thing(d, now, silent.contains(&d.id)))
                .collect();
            let clients = new.map(|_| things.iter().filter_map(|t| t.detail.as_ref()?["clients"].as_i64()).sum());
            connect::pretend(db, now, kind, name, address, Seen { version: "demo".into(), clients, things, bare: vec![] })?;
        }
        for (name, kind, target, port, ms, cert_days) in [
            ("Intranet page", "web", "https://192.0.2.10/", 0, 40, Some(200)),
            ("Mail server", "port", "192.0.2.25", 25, 8, None),
            ("Booking page certificate", "cert", "192.0.2.30", 443, 30, Some(21)),
        ] {
            probe::pretend(db, now, name, kind, target, port, ms + self.dice.below(6) as i64, cert_days)?;
        }
        Ok(())
    }

    fn thing(&self, d: &Device, now: i64, off: bool) -> Thing {
        let scene = self.scenes.iter().find(|s| s.device == d.id);
        let says = scene.and_then(|s| if let Wrong::Says(what) = s.wrong { Some((what, (now - s.began) / MINUTE)) } else { None });
        // It rises and falls slowly, for each device at another time.
        let wave = |from: f64, width: f64| from + width * (1.0 + ((now / 1000 + d.id * 977) as f64 / 400.0).sin()) / 2.0;
        let (kind, model, detail) = match d.kind.as_str() {
            "Access point" => ("ap", "Wi-Fi 6 access point", self.radios(d, off, wave(4.0, 26.0))),
            "Switch" => ("switch", "48 ports, PoE", ports(d.id, off)),
            "Printer" => ("printer", if d.name.starts_with("Label") { "Label printer" } else { "Colour laser printer" }, printer(d, says)),
            "UPS" => ("ups", "3000 VA", ups(says, wave(28.0, 16.0))),
            _ => ("storage", "8 disks", storage(d.id, says)),
        };
        let computer = matches!(kind, "ap" | "switch" | "storage");
        Thing {
            key: format!("demo-{}", d.id),
            name: d.name.clone(),
            kind,
            model: model.into(),
            address: d.address.clone(),
            version: format!("7.{}.{}", d.id % 3, d.id % 10),
            place: d.place.clone(),
            state: if off { State::Off } else { State::On },
            cpu: (computer && !off).then(|| wave(6.0, 30.0).round()),
            memory: (computer && !off).then(|| wave(38.0, 14.0).round()),
            uptime: (!off).then(|| now / 1000 % (40 * 86_400) + d.id * 1000),
            newer: d.id % 9 == 0,
            detail: Some(detail),
        }
    }

    fn radios(&self, d: &Device, off: bool, clients: f64) -> Value {
        let radios = if off { json!([]) } else { json!([{"band": "2.4", "retries": 6 + d.id % 9}, {"band": "5", "retries": 2 + d.id % 4}]) };
        json!({"ports": [], "radios": radios, "clients": if off { 0 } else { clients as i64 }, "notes": []})
    }
}

fn note(what: &str, name: &str, n: Option<i64>, bad: bool) -> Value {
    json!([{"what": what, "name": name, "n": n, "bad": bad}])
}

fn ports(id: i64, off: bool) -> Value {
    let port = |n: i64| {
        let up = !off && (n * 5 + id) % 7 > 1;
        json!({"name": n.to_string(), "up": up, "speed": if !up { 0 } else if n > 46 { 10_000 } else { 1000 }, "poe": up && n % 3 == 0})
    };
    json!({"ports": (1..=48).map(port).collect::<Vec<_>>(), "radios": [], "notes": []})
}

fn printer(d: &Device, says: Option<(&'static str, i64)>) -> Value {
    let what = says.map(|s| s.0);
    let label = d.name.starts_with("Label");
    let names: &[&str] = if label { &["Ribbon"] } else { &["Black toner", "Cyan toner", "Magenta toner", "Yellow toner"] };
    let supplies: Vec<Value> = (0..)
        .zip(names)
        .map(|(i, name)| json!({"name": name, "percent": if i == 0 && what == Some("no_toner") { 0 } else { 25 + (d.id * 17 + i * 31) % 70 }}))
        .collect();
    let paper = if what == Some("no_paper") { 0 } else { 30 + d.id * 13 % 65 };
    let notes = what.map_or(json!([]), |w| note(w, "", None, true));
    json!({"pages": 12_000 + d.id * 731, "supplies": supplies, "trays": [{"name": if label { "Label roll" } else { "Tray 1" }, "percent": paper}], "notes": notes})
}

fn ups(says: Option<(&'static str, i64)>, load: f64) -> Value {
    let (charge, minutes, notes) = match says {
        Some((what, gone)) => (100 - gone * 7, 42 - gone * 3, note(what, "", Some(42 - gone * 3), true)),
        None => (100, 42, json!([])),
    };
    json!({"ups": {"charge": charge, "minutes": minutes, "load": load.round() as i64, "battery": says.is_some(), "warm": 27}, "notes": notes})
}

fn storage(id: i64, says: Option<(&'static str, i64)>) -> Value {
    let (size, full) = (16_000_000_000_000_i64, if says.is_some() { 98 } else { 55 + id % 20 });
    let notes = says.map_or(json!([]), |(what, _)| note(what, "Volume 1", Some(full), true));
    json!({"volumes": [{"name": "Volume 1", "size": size, "used": size / 100 * full}, {"name": "Volume 2", "size": size / 2, "used": size / 200 * 41}], "notes": notes})
}

//! The story: what fails, for how long, who takes it, and what the makers would say about their devices meanwhile.

use crate::fill::usual;
use base::{
    MINUTE, Result, SECOND, Value, json,
    rusqlite::{Connection, OptionalExtension, params},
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

struct Device {
    id: i64,
    name: String,
    kind: String,
    address: String,
    place: String,
    new: bool,
}

/// What can go wrong, and how it shows.
#[derive(Clone, Copy, PartialEq)]
enum Wrong {
    /// It is silent, and so is everything behind it: the monitoring finds out and the incident follows.
    Silent,
    /// It answers, but its maker says this about it: somebody of its team opens the incident.
    Says(&'static str),
}

struct Story {
    device: &'static str,
    wrong: Wrong,
    what: &'static str,
    /// `{n}` stands for the number of devices behind.
    impact: &'static str,
    cause: &'static str,
    steps: [&'static str; 3],
}

const STORIES: [Story; 5] = [
    Story {
        device: "SW-N3",
        wrong: Wrong::Silent,
        what: "Switch SW-N3 is down",
        impact: "{n} devices on New floor 3 are cut off: Wi-Fi, cameras, doors, PLC gateways.",
        cause: "No power to the switch, or it has failed. The rack and the other switches answer.",
        steps: ["Check the two power leds on SW-N3, U37", "Move its power cord to a free UPS-E socket", "No led: swap in the spare switch"],
    },
    Story {
        device: "PRN-O2-01",
        wrong: Wrong::Says("no_toner"),
        what: "Printer is out of black toner",
        impact: "The open office on Old floor 2 cannot print.",
        cause: "The toner cartridge is empty.",
        steps: ["Take toner TN-B from the Floor 2 cabinet", "Fit it and close the front door", "Meanwhile print on PRN-O2-02"],
    },
    Story {
        device: "ERP-DB",
        wrong: Wrong::Silent,
        what: "ERP database disk is full",
        impact: "ERP cannot save orders or goods receipts.",
        cause: "The log file grew after the last log backup did not run.",
        steps: ["Run the log backup job on ERP-DB", "Check free space is above 15 %", "Fix the schedule of the log backup"],
    },
    Story {
        device: "UPS-C",
        wrong: Wrong::Says("on_battery"),
        what: "UPS is running on battery",
        impact: "31 minutes left. Then Old floors 1 and 2 lose the network.",
        cause: "Mains power to the comms room is off.",
        steps: ["Check the breaker for the comms room", "Call the electrician if it trips again", "Under 10 minutes left: shut down EDGE-01"],
    },
    Story {
        device: "AP-N2-01",
        wrong: Wrong::Silent,
        what: "Access point is down",
        impact: "Weak Wi-Fi in the corridor of New floor 2.",
        cause: "Its cable or switch port stopped giving power.",
        steps: ["Look at the light on the access point", "Restart its port on SW-N2", "Still dark: replace the access point"],
    },
];

/// How long after its end a story keeps its place, until the monitoring has heard the device again.
const LINGER: i64 = 30 * SECOND;

struct Scene {
    story: usize,
    device: i64,
    began: i64,
    until: i64,
    /// Its incident, once there is one.
    case: Option<i64>,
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
                Ok(Device { id: r.get(0)?, name: r.get(1)?, kind: r.get(2)?, address: r.get(3)?, new: site.starts_with("New"), place: format!("{site}, {zone}") })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let behind = db.prepare("SELECT id,behind FROM base_asset")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<std::result::Result<_, _>>()?;
        Ok(Play { dice: Dice::new(now), pretend: Pretend::start(db, now)?, devices, behind, scenes: vec![], next: now + 15 * SECOND, told: 0, asked: 0 })
    }

    pub fn step(&mut self, db: &mut Connection, now: i64) -> Result<()> {
        // A device that answers has no fault that ends by itself: its incident is closed when its story is over.
        for case in self.scenes.iter().filter(|s| now >= s.until && STORIES[s.story].wrong != Wrong::Silent).filter_map(|s| s.case) {
            db.execute("UPDATE incidents_case SET ended=?1,ended_by=opened_by WHERE id=?2 AND ended IS NULL", [now, case])?;
        }
        self.scenes.retain(|s| now < s.until + LINGER);
        if now >= self.next && self.scenes.len() < 3 {
            self.another(db, now)?;
        }
        let silent = self.silent(now);
        let usual: HashMap<i64, f64> = self.devices.iter().map(|d| (d.id, usual(&d.kind, d.id))).collect();
        let dice = &mut self.dice;
        self.pretend.step(db, now, |id| {
            let ms = usual.get(&id).copied().unwrap_or(1.0) * (0.85 + dice.below(40) as f64 / 100.0);
            (!silent.contains(&id)).then_some(ms)
        })?;
        self.name_faults(db, now)?;
        self.take(db, now)?;
        if now - self.asked >= 10 * SECOND {
            self.asked = now;
            self.makers(db, now, &silent)?;
        }
        Ok(())
    }

    /// The next of the stories goes on. After each round it stays calm for a while, so that the calm picture is seen too.
    fn another(&mut self, db: &mut Connection, now: i64) -> Result<()> {
        let busy: HashSet<i64> = self.scenes.iter().map(|s| s.device).collect();
        let found = (0..STORIES.len()).map(|i| (self.told + i) % STORIES.len()).find_map(|story| {
            let device = self.devices.iter().find(|d| d.name == STORIES[story].device && !busy.contains(&d.id))?;
            Some((story, device.id))
        });
        let Some((story, device)) = found else { return Ok(()) };
        let until = now + self.dice.between(90, 300) * SECOND;
        let mut case = None;
        if STORIES[story].wrong != Wrong::Silent {
            let tx = db.transaction()?;
            tx.execute(
                "INSERT INTO incidents_case(place,title,severity,began,opened_by) SELECT z.name||', '||s.name,?2,3,?3,a.owner FROM base_asset a JOIN base_zone z ON z.id=a.zone JOIN base_site s ON s.id=z.site WHERE a.id=?1",
                params![device, STORIES[story].what, now],
            )?;
            let id = tx.last_insert_rowid();
            tx.execute("INSERT INTO incidents_device(incident,asset) VALUES(?1,?2)", [id, device])?;
            self.notes(&tx, now, id, story, device)?;
            tx.commit()?;
            case = Some(id);
        }
        self.scenes.push(Scene { story, device, began: now, until, case });
        self.told += 1;
        self.next = if self.told.is_multiple_of(STORIES.len()) {
            self.scenes.iter().map(|s| s.until).max().unwrap_or(now) + self.dice.between(60, 150) * SECOND
        } else {
            now + self.dice.between(25, 120) * SECOND
        };
        Ok(())
    }

    /// What the people of its team wrote down: what it means, why, and what to do.
    fn notes(&self, db: &Connection, now: i64, case: i64, story: usize, device: i64) -> Result<()> {
        let story = &STORIES[story];
        let behind = self.devices.iter().filter(|d| base::asset::in_front(&self.behind, d.id).contains(&device)).count();
        for text in [
            format!("Impact: {}", story.impact.replace("{n}", &behind.to_string())),
            format!("Cause: {}", story.cause),
            format!("Steps: {}", story.steps.join("; ")),
        ] {
            db.execute(
                "INSERT INTO incidents_note(incident,at,who,kind,text) SELECT ?1,?2,owner,'note',?3 FROM base_asset WHERE id=?4",
                params![case, now, text, device],
            )?;
        }
        Ok(())
    }

    /// Gives the incident of a silent device the words of its story, as soon as the monitoring has made one.
    fn name_faults(&mut self, db: &mut Connection, now: i64) -> Result<()> {
        let mut found = vec![];
        for (n, scene) in self.scenes.iter().enumerate().filter(|(_, s)| s.case.is_none() && now < s.until) {
            let case: Option<i64> = db
                .query_row(
                    "SELECT k.id FROM monitor_loss l JOIN incidents_case k ON k.ref='fault:'||l.fault WHERE l.asset=?1 AND l.ended IS NULL AND k.ended IS NULL",
                    [scene.device],
                    |r| r.get(0),
                )
                .optional()?;
            found.extend(case.map(|c| (n, c)));
        }
        for (n, case) in found {
            let (story, device) = (self.scenes[n].story, self.scenes[n].device);
            let tx = db.transaction()?;
            tx.execute("UPDATE incidents_case SET title=?2 WHERE id=?1 AND title=''", params![case, STORIES[story].what])?;
            self.notes(&tx, now, case, story, device)?;
            tx.commit()?;
            self.scenes[n].case = Some(case);
        }
        Ok(())
    }

    fn silent(&self, now: i64) -> HashSet<i64> {
        let heads: HashSet<i64> = self.scenes.iter().filter(|s| STORIES[s.story].wrong == Wrong::Silent && now < s.until).map(|s| s.device).collect();
        self.devices
            .iter()
            .map(|d| d.id)
            .filter(|&id| heads.contains(&id) || base::asset::in_front(&self.behind, id).iter().any(|f| heads.contains(f)))
            .collect()
    }

    /// After a while the team of the device takes the incident; every fourth one stays open to be taken by hand.
    fn take(&mut self, db: &Connection, now: i64) -> Result<()> {
        for scene in &self.scenes {
            let Some(case) = scene.case else { continue };
            db.execute(
                "UPDATE incidents_case SET taken=?1,taken_by=(SELECT owner FROM base_asset WHERE id=?2) WHERE id=?3 AND taken IS NULL AND ended IS NULL AND id%4<>0 AND began<?1-?4-(id%5)*15000",
                params![now, scene.device, case, MINUTE],
            )?;
        }
        Ok(())
    }

    /// What the two Wi-Fi controllers, the devices with SNMP and the checks of services would say now.
    fn makers(&mut self, db: &mut Connection, now: i64, silent: &HashSet<i64>) -> Result<()> {
        for (kind, name, address, new) in [
            ("unifi", "Wi-Fi and switches, Old building", "198.51.100.241", Some(false)),
            ("unifi", "Wi-Fi and switches, New building", "198.51.100.242", Some(true)),
            ("snmp3", "Printers, UPS and storage", "192.0.2.0/24", None),
        ] {
            let things: Vec<Thing> = self
                .devices
                .iter()
                .filter(|d| match d.kind.as_str() {
                    "Access point" | "Switch" => new == Some(d.new),
                    "Printer" | "Label printer" | "UPS" | "Storage" => new.is_none(),
                    _ => false,
                })
                .map(|d| self.thing(d, now, silent.contains(&d.id)))
                .collect();
            let clients = new.map(|_| things.iter().filter_map(|t| t.detail.as_ref()?["clients"].as_i64()).sum());
            connect::pretend(db, now, kind, name, address, Seen { version: "demo".into(), clients, things, bare: vec![] })?;
        }
        for (name, kind, target, port, ms, cert_days) in [
            ("Intranet page", "web", "https://192.0.2.196/", 0, 40, Some(200)),
            ("Mail server", "port", "192.0.2.193", 25, 8, None),
            ("Booking page certificate", "cert", "192.0.2.196", 443, 30, Some(21)),
        ] {
            probe::pretend(db, now, name, kind, target, port, ms + self.dice.below(6) as i64, cert_days)?;
        }
        Ok(())
    }

    fn thing(&self, d: &Device, now: i64, off: bool) -> Thing {
        let scene = self.scenes.iter().find(|s| s.device == d.id && now < s.until);
        let says = scene.and_then(|s| if let Wrong::Says(what) = STORIES[s.story].wrong { Some((what, (now - s.began) / MINUTE)) } else { None });
        // It rises and falls slowly, for each device at another time.
        let wave = |from: f64, width: f64| from + width * (1.0 + ((now / 1000 + d.id * 977) as f64 / 400.0).sin()) / 2.0;
        let (kind, model, detail) = match d.kind.as_str() {
            "Access point" => ("ap", "Wi-Fi 6 access point", self.radios(d, off, wave(4.0, 26.0))),
            "Switch" => ("switch", "48 ports, PoE", self.cables(d, ports(d.id, off))),
            "Printer" => ("printer", "Colour laser printer", printer(d, says)),
            "Label printer" => ("printer", "Label printer", printer(d, says)),
            "UPS" => ("ups", "3000 VA", ups(says, wave(28.0, 16.0))),
            _ => ("storage", "8 disks", storage(d.id)),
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

    /// Each switch tells what hangs on it.
    fn cables(&self, d: &Device, mut detail: Value) -> Value {
        let on = self.devices.iter().filter(|x| self.behind.get(&x.id) == Some(&Some(d.id)));
        let near = (1..).zip(on).map(|(n, x)| json!({"port": n.to_string(), "name": x.name, "far": if x.kind == "Switch" { "48" } else { "" }, "mac": "", "address": x.address, "by": "LLDP"}));
        detail["near"] = near.take(46).collect();
        detail
    }

    fn radios(&self, d: &Device, off: bool, clients: f64) -> Value {
        let radios = if off { json!([]) } else { json!([{"band": "2.4", "retries": 6 + d.id % 9}, {"band": "5", "retries": 2 + d.id % 4}]) };
        json!({"ports": [], "radios": radios, "clients": if off { 0 } else { clients as i64 }, "notes": []})
    }
}

fn note(what: &str, n: Option<i64>) -> Value {
    json!([{"what": what, "name": "", "n": n, "bad": true}])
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
    let label = d.kind == "Label printer";
    let names: &[&str] = if label { &["Ribbon"] } else { &["Black toner", "Cyan toner", "Magenta toner", "Yellow toner"] };
    let supplies: Vec<Value> = (0..)
        .zip(names)
        .map(|(i, name)| json!({"name": name, "percent": if i == 0 && what == Some("no_toner") { 0 } else { 25 + (d.id * 17 + i * 31) % 70 }}))
        .collect();
    let paper = 30 + d.id * 13 % 65;
    let notes = what.map_or(json!([]), |w| note(w, None));
    json!({"pages": 12_000 + d.id * 731, "supplies": supplies, "trays": [{"name": if label { "Label roll" } else { "Tray 1" }, "percent": paper}], "notes": notes})
}

fn ups(says: Option<(&'static str, i64)>, load: f64) -> Value {
    let (charge, minutes, notes) = match says {
        Some((what, gone)) => (100 - gone * 7, 31 - gone * 3, note(what, Some(31 - gone * 3))),
        None => (100, 42, json!([])),
    };
    json!({"ups": {"charge": charge, "minutes": minutes, "load": load.round() as i64, "battery": says.is_some(), "warm": 27}, "notes": notes})
}

fn storage(id: i64) -> Value {
    let (size, full) = (16_000_000_000_000_i64, 55 + id % 20);
    json!({"volumes": [{"name": "Volume 1", "size": size, "used": size / 100 * full}, {"name": "Volume 2", "size": size / 2, "used": size / 200 * 41}], "notes": []})
}

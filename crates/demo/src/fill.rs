//! The two buildings as they are when the demo begins: devices and their places on the map, twenty days of history,
//! incidents, risks and one planned work.

use crate::play::Dice;
use base::{
    DAY, HOUR, MINUTE, Result, Value, asset, db, json,
    rusqlite::{Connection, params},
    serde_json,
    text::day,
};
use std::collections::HashMap;

/// The made-up plant: the map (`plan`) and the devices. Who has an address is measured, the rest is only entered.
const PLANT: &str = include_str!("../static/plant.json");
const NETWORK: &str = "Network on call";
const SERVERS: &str = "Server team";
const HELPDESK: &str = "IT helpdesk";
const FACILITIES: &str = "Facilities";
const TEAMS: [&str; 4] = [NETWORK, SERVERS, HELPDESK, FACILITIES];

/// How long a device of this kind takes to answer, in milliseconds.
pub fn usual(kind: &str, id: i64) -> f64 {
    let base = match kind {
        "Access point" | "Camera" => 2.4,
        "Printer" | "Label printer" => 4.0,
        "Virtual machine" | "Server" => 0.8,
        _ => 1.2,
    };
    base + (id % 7) as f64 * 0.15
}

/// For a type of the map: the word the other modules know it by, and the team that looks after it.
fn about(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "switch" => ("Switch", NETWORK),
        "router" => ("Router", NETWORK),
        "firewall" => ("Firewall", NETWORK),
        "patch" => ("Patch panel", NETWORK),
        "ap" => ("Access point", HELPDESK),
        "phone" => ("Desk phone", HELPDESK),
        "printer" => ("Printer", "Office services"),
        "label" => ("Label printer", "Office services"),
        "server" => ("Server", SERVERS),
        "blade" => ("Blade chassis", SERVERS),
        "vm" => ("Virtual machine", SERVERS),
        "storage" => ("Storage", SERVERS),
        "kvm" => ("Console", SERVERS),
        "ups" => ("UPS", FACILITIES),
        "pdu" => ("Power strip", FACILITIES),
        "rack" => ("Rack", FACILITIES),
        "camera" => ("Camera", FACILITIES),
        "nvr" => ("Camera recorder", FACILITIES),
        "door" => ("Door controller", FACILITIES),
        "plc" => ("PLC gateway", FACILITIES),
        "sensor" => ("Sensor", FACILITIES),
        _ => ("Device", SERVERS),
    }
}

fn text<'a>(of: &'a Value, key: &str) -> &'a str {
    of[key].as_str().unwrap_or("")
}

fn list<'a>(of: &'a Value, key: &str) -> &'a [Value] {
    of[key].as_array().map(Vec::as_slice).unwrap_or_default()
}

/// Building and area of the device with this key on the map: where it stands, or where its rack stands.
fn area<'a>(plan: &'a Value, key: &str) -> Option<(&'a str, String)> {
    let mut place = &plan["places"][key];
    if let Some(rack) = place["rack"].as_str() {
        place = &plan["places"][rack];
    }
    let (floor, x, y) = (place["floor"].as_str()?, place["x"].as_f64()?, place["y"].as_f64()?);
    list(plan, "buildings").iter().find_map(|b| {
        let f = list(b, "floors").iter().find(|f| f["id"] == floor)?;
        let inside = |r: &&Value| {
            let at = |k: &str| r[k].as_f64().unwrap_or(0.0);
            x >= at("x") && x <= at("x") + at("w") && y >= at("y") && y <= at("y") + at("d")
        };
        let shop = list(f, "rooms").iter().find(inside).is_some_and(|r| matches!(text(r, "kind"), "shop" | "storage"));
        Some((text(b, "name"), format!("{}, {}", text(f, "name"), if shop { "shopfloor" } else { "office" })))
    })
}

pub fn fill(c: &mut Connection, t: i64) -> Result<()> {
    let tx = c.transaction()?;
    db::set(&tx, "setup.done", &t.to_string())?;
    build(&tx, t)?;
    tx.execute("INSERT INTO monitor_run(began,ended) VALUES(?1,?2)", [t - 20 * DAY, t])?;
    past(&tx, t)?;
    register(&tx, t)?;
    let began = t + DAY - t.rem_euclid(HOUR);
    tx.execute(
        "INSERT INTO base_work(title,began,until,by,made) VALUES('New firmware for the switches of floor 4',?1,?2,?3,?4)",
        params![began, began + 2 * HOUR, NETWORK, t],
    )?;
    tx.execute("INSERT INTO base_work_asset(work,asset) SELECT last_insert_rowid(),id FROM base_asset WHERE name LIKE 'SW-_4'", [])?;
    // One that still waits for a second person, so that the calendar shows both.
    tx.execute(
        "INSERT INTO base_work(title,began,until,by,made,why,doer,risk,back,ok,changed_by)
         VALUES('Replace the power supply of a switch',?1,?2,?3,?4,'It is old','Network team','About ten minutes without network','Put the old one back',0,?3)",
        params![began + DAY, began + DAY + HOUR, NETWORK, t],
    )?;
    tx.execute("INSERT INTO base_work_asset(work,asset) SELECT last_insert_rowid(),id FROM base_asset WHERE name LIKE 'SW-_3'", [])?;
    Ok(tx.commit()?)
}

/// The devices, what the map knows about them beyond that, and the map itself as its first version.
fn build(tx: &Connection, t: i64) -> Result<()> {
    let plant: Value = serde_json::from_str(PLANT)?;
    let (plan, devices) = (&plant["plan"], list(&plant, "devices"));
    // From the key in the file to the id the map uses: "a<n>" is measured, "g<n>" is not.
    let mut ids: HashMap<&str, (String, Option<i64>)> = HashMap::new();
    for d in devices {
        let (key, name, address) = (text(d, "id"), text(d, "name"), text(d, "address"));
        let (kind, team) = about(text(d, "type"));
        let owner = if text(d, "note") == "Database" { "Database on call" } else { team };
        if address.is_empty() {
            // Two racks may bear one name on the floor; the register of the map takes each name once.
            let twice = devices.iter().filter(|o| text(o, "name") == name).count() > 1;
            let name = if twice { format!("{name} ({key})") } else { name.into() };
            tx.execute(
                "INSERT INTO plan_gear(name,type,height,units,owner,note,created) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                params![name, text(d, "type"), d["height"].as_i64().unwrap_or(0), d["units"].as_i64().unwrap_or(0), owner, text(d, "note"), t - 21 * DAY],
            )?;
            ids.insert(key, (format!("g{}", tx.last_insert_rowid()), None));
            continue;
        }
        // Where it stands; a virtual machine is where its host is; a spare is nowhere yet.
        let (site, zone) =
            area(plan, key).or_else(|| area(plan, text(d, "host"))).unwrap_or_else(|| (text(&plan["buildings"][0], "name"), "Not on the map".into()));
        let zone = asset::zone(tx, asset::site(tx, site)?, &zone)?;
        let id = asset::add(tx, t - 21 * DAY, zone, name, address)?;
        tx.execute(
            "UPDATE base_asset SET kind=?2,critical=?3,owner=?4,note=?5 WHERE id=?1",
            params![id, kind, d["critical"].as_bool().unwrap_or(false), owner, text(d, "note")],
        )?;
        ids.insert(key, (format!("a{id}"), Some(id)));
        history(tx, t, id, usual(kind, id))?;
    }
    let new = |key: &str| ids.get(key).map(|i| i.0.as_str()).unwrap_or("");
    for d in devices {
        let Some(&(_, Some(id))) = ids.get(text(d, "id")) else { continue };
        asset::set_behind(tx, id, ids.get(text(d, "parent")).and_then(|i| i.1))?;
        let port = d["port"].as_i64().map(|p| p.to_string()).unwrap_or_default();
        tx.execute(
            "INSERT INTO plan_more(asset,type,height,units,host,virt,parent_port) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![id, text(d, "type"), d["height"].as_i64().unwrap_or(0), d["units"].as_i64().unwrap_or(0), new(text(d, "host")), text(d, "virt"), port],
        )?;
    }
    let mut places = serde_json::Map::new();
    for (key, place) in plan["places"].as_object().into_iter().flatten() {
        let mut place = place.clone();
        if let Some(rack) = place["rack"].as_str().map(new) {
            place["rack"] = json!(rack);
        }
        places.insert(new(key).into(), place);
    }
    let mut doc = plan.clone();
    doc["places"] = Value::Object(places);
    tx.execute("INSERT INTO plan_version(at,who,note,doc) VALUES(?1,?2,'First survey',?3)", params![t - 21 * DAY, NETWORK, doc.to_string()])?;
    Ok(())
}

/// It answers since twenty days, and this is how fast it did.
fn history(tx: &Connection, t: i64, id: i64, ms: f64) -> Result<()> {
    tx.execute(
        "INSERT INTO monitor_state(asset,address,up,since,last_at,last_ms,first_up,usual_ms) SELECT id,address,1,?2,?3,?4,?2,?4 FROM base_asset WHERE id=?1",
        params![id, t - 20 * DAY, t, ms],
    )?;
    for (sql, unit, count, sent) in
        [("INSERT INTO monitor_minute VALUES(?1,?2,?3,0,?4,?5)", MINUTE, 90, 6), ("INSERT INTO monitor_hour VALUES(?1,?2,?3,0,?4,?5)", HOUR, 20 * 24, 360)]
    {
        let mut add = tx.prepare_cached(sql)?;
        for i in 1..=count {
            let wave = ms * (1.0 + ((i * 7 + id * 3) % 11) as f64 / 60.0);
            add.execute(params![t - t.rem_euclid(unit) - i * unit, id, sent, wave, wave * 1.6])?;
        }
    }
    Ok(())
}

/// Faults that are over, each with its incident.
fn past(tx: &Connection, t: i64) -> Result<()> {
    let mut dice = Dice::new(7);
    let heads: Vec<(i64, i64, String, String)> = tx
        .prepare("SELECT a.id,a.zone,z.name||', '||s.name,a.owner FROM base_asset a JOIN base_zone z ON z.id=a.zone JOIN base_site s ON s.id=z.site WHERE a.kind IN ('Switch','Access point','Printer','Camera','Server') AND a.behind IS NOT NULL ORDER BY a.id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<std::result::Result<_, _>>()?;
    for back in (0..34).rev() {
        let (head, zone, place, owner) = &heads[dice.below(heads.len())];
        let began = t - 2 * HOUR - back * 14 * HOUR - dice.below(180) as i64 * MINUTE;
        let ended = began + (4 + dice.below(40) as i64) * MINUTE;
        let lost: Vec<i64> = tx
            .prepare_cached("WITH RECURSIVE w(id) AS (SELECT ?1 UNION SELECT a.id FROM base_asset a JOIN w ON a.behind=w.id) SELECT id FROM w")?
            .query_map([head], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        let major = lost.len() > 6;
        tx.execute(
            "INSERT INTO monitor_fault(began,ended,front,major,place,devices) VALUES(?1,?2,?3,?4,?5,?6)",
            params![began, ended, (lost.len() > 1).then_some(head), major, place, lost.len() as i64],
        )?;
        let fault = tx.last_insert_rowid();
        tx.execute("INSERT INTO monitor_fault_zone VALUES(?1,?2)", [fault, *zone])?;
        for id in lost {
            tx.execute("INSERT INTO monitor_loss(asset,fault,began,ended) VALUES(?1,?2,?3,?4)", [id, fault, began, ended])?;
        }
        let (taken, told) = (began + (1 + dice.below(4) as i64) * MINUTE, major.then_some(began + 6 * MINUTE));
        tx.execute(
            "INSERT INTO incidents_case(ref,place,severity,began,ended,taken,taken_by,told,told_by) VALUES('fault:'||?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![fault, place, if major { 2 } else { 3 }, began, ended, taken, owner, told, told.map(|_| HELPDESK)],
        )?;
    }
    Ok(())
}

fn register(tx: &Connection, t: i64) -> Result<()> {
    // Title, group of the framework, likelihood and impact before and after the controls, the control, what is still to do.
    let risks = [
        (
            "Office and shopfloor networks are not separated",
            2,
            [4, 5, 2, 5],
            "Firewall rules between the networks",
            "Move the label printers to their own network",
        ),
        ("Restoring a backup was never tried", 5, [4, 4, 3, 4], "Nightly copy to a second place", "Restore the ERP database once"),
        ("Shared administrator account", 2, [4, 4, 3, 3], "Accounts by name for servers", "Close the shared account"),
        ("Virtual servers run a system without support", 1, [3, 4, 2, 4], "No Internet for these servers", "Plan the change of the system"),
        ("One Internet line without a second one", 1, [3, 4, 3, 2], "Mobile line for the office", "Order the second line"),
        ("UPS batteries of the server room are old", 2, [3, 4, 2, 3], "Self-test every month", "Replace the batteries"),
        ("Remote access of suppliers is not logged", 3, [3, 3, 2, 2], "Access only on request", ""),
        ("Laptops without disk encryption", 2, [3, 3, 1, 3], "Encryption for new laptops", ""),
    ];
    for (n, (title, group, [il, ii, rl, ri], control, todo)) in (1..).zip(risks) {
        tx.execute(
            "INSERT INTO risk_item(code,title,csf,owner,il,ii,rl,ri,identified,review) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                format!("R{n:03}"),
                title,
                group,
                TEAMS[n as usize % TEAMS.len()],
                il,
                ii,
                rl,
                ri,
                day(t - (200 - n * 12) * DAY),
                day(t + (10 + n * 9) * DAY)
            ],
        )?;
        let risk = tx.last_insert_rowid();
        tx.execute("INSERT INTO risk_control(code,risk,title,evidence) VALUES(?1,?2,?3,'report')", params![format!("C{n:03}"), risk, control])?;
        if !todo.is_empty() {
            tx.execute(
                "INSERT INTO risk_action(code,risk,title,assignee,due) VALUES(?1,?2,?3,?4,?5)",
                params![format!("A{n:03}"), risk, todo, TEAMS[n as usize % TEAMS.len()], day(t + (4 + n * 6) * DAY)],
            )?;
        }
    }
    Ok(())
}

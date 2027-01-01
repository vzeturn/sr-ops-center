//! Home Assistant by its official REST interface, with a long-lived access token. One connection shows the sensors, door contacts and
//! locks of every maker that it knows (Tuya, Shelly, Zigbee, Matter and so on). Who moves or is where is never kept.

use super::{By, Field, Kind, Seen, State, Thing, Tried, snmp::note, text};
use crate::reach::{Line, STRANGE, Trouble, other};
use base::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const KIND: Kind = Kind {
    id: "hass",
    name: "Home Assistant",
    by: By::Https,
    fields: &[Field { key: "token", name: ("Long-lived access token", "Long-lived access token"), secret: true, choice: &[] }],
    account: (
        "Trong Home Assistant: tạo một người dùng riêng không có quyền quản trị, đăng nhập bằng người đó, mở trang cá nhân > Security và tạo long-lived access token. Token này có mọi quyền của người dùng đó; phần mềm này chỉ đọc. Home Assistant phải mở bằng https.",
        "In Home Assistant: add a user of its own who is no administrator, sign in as that user, open the profile > Security and create a long-lived access token. The token may do what that user may; this program only reads. Home Assistant has to be reached by https.",
    ),
    sees: (
        "Cảm biến của mọi hãng mà Home Assistant nối được (Tuya, Shelly, Zigbee, Matter...): nhiệt độ, độ ẩm, CO2, bụi, nước, khói, khí gas, cửa, khóa và pin. Không lưu chuyển động, người và vị trí.",
        "Sensors of every maker that Home Assistant knows (Tuya, Shelly, Zigbee, Matter and so on): temperature, humidity, CO2, dust, water, smoke, gas, doors, locks and batteries. Movement, people and places are not kept.",
    ),
    tried: Tried::Sample,
};

const TOO_LARGE: &str = "the answer is too large or did not come whole";

/// Of a house with more, alarms are kept first.
const MOST: usize = 1000;

fn bad(status: u16, _: &Value) -> Trouble {
    match status {
        401 => Trouble::Denied("the access token is refused"),
        403 => Trouble::Denied("this server may not ask; Home Assistant may have blocked its address"),
        429 => Trouble::Slower,
        n => other(format!("it answers {n}")),
    }
}

/// The classes that are read, and how the name of an entity ends when it is one of several of a device.
const CLASSES: [(&str, &[&str]); 21] = [
    ("sensor.temperature", &["_temperature", "_temp"]),
    ("sensor.humidity", &["_humidity"]),
    ("sensor.battery", &["_battery_level", "_battery"]),
    ("sensor.carbon_dioxide", &["_carbon_dioxide", "_co2"]),
    ("sensor.pm25", &["_pm25", "_pm2_5"]),
    ("sensor.volatile_organic_compounds", &["_volatile_organic_compounds", "_voc", "_tvoc"]),
    ("sensor.sound_pressure", &["_sound_pressure", "_noise"]),
    ("binary_sensor.door", &["_door", "_contact", "_opening"]),
    ("binary_sensor.garage_door", &["_garage_door", "_door", "_contact", "_opening"]),
    ("binary_sensor.opening", &["_opening", "_contact"]),
    ("binary_sensor.window", &["_window", "_contact", "_opening"]),
    ("binary_sensor.moisture", &["_moisture", "_water_leak", "_leak"]),
    ("binary_sensor.smoke", &["_smoke"]),
    ("binary_sensor.gas", &["_gas"]),
    ("binary_sensor.carbon_monoxide", &["_carbon_monoxide", "_co"]),
    ("binary_sensor.safety", &["_safety"]),
    ("binary_sensor.problem", &["_problem"]),
    ("binary_sensor.tamper", &["_tamper", "_tampering"]),
    ("binary_sensor.battery", &["_battery_low", "_low_battery", "_battery"]),
    ("binary_sensor.connectivity", &["_connectivity", "_connection", "_status"]),
    ("lock.", &["_lock"]),
];

struct Entity<'a> {
    class: &'static str,
    /// Its id without the domain, and the same without what it measures.
    id: &'a str,
    stem: &'a str,
    v: &'a Value,
}

fn entity(v: &Value) -> Option<Entity<'_>> {
    let (domain, id) = v["entity_id"].as_str().filter(|t| t.len() <= 200)?.split_once('.')?;
    let class = if domain == "lock" { "" } else { v["attributes"]["device_class"].as_str()? };
    let (class, ends) = CLASSES.iter().find(|(c, _)| c.split_once('.') == Some((domain, class)))?;
    let stem = ends.iter().find_map(|e| id.strip_suffix(e)).filter(|t| !t.is_empty()).unwrap_or(id);
    Some(Entity { class, id, stem, v })
}

/// The name without the words that only this entity has.
fn name(e: &Entity, key: &str) -> String {
    let all = text(&e.v["attributes"]["friendly_name"]);
    let extra = e.id.strip_prefix(key).map_or(0, |t| t.matches('_').count());
    let words: Vec<&str> = all.split_whitespace().collect();
    let same = |(a, b): (&&str, &str)| a.to_lowercase().trim_end_matches(':') == b;
    let cut = extra > 0 && words.len() > extra && words.iter().rev().zip(e.id.rsplit('_')).take(extra).all(same);
    match (cut, all.is_empty()) {
        (true, _) => words[..words.len() - extra].join(" "),
        (_, true) => key.replace('_', " "),
        _ => all,
    }
}

/// Every note but a low battery is an alarm.
fn alarmed(notes: &[Value]) -> bool {
    notes.iter().any(|n| n["what"] != "battery_low")
}

fn thing(key: &str, all: &[&Entity]) -> Thing {
    let (mut sensor, mut notes) = (json!({}), Vec::new());
    let (mut silent, mut known, mut off, mut unsure, mut lock) = (0, 0, false, false, false);
    for e in all {
        let said = e.v["state"].as_str().unwrap_or("");
        match said {
            "unavailable" => silent += 1,
            "" | "unknown" => {}
            _ => known += 1,
        }
        let number = said.parse::<f64>().ok().filter(|n| n.is_finite());
        let on = match said {
            "on" => Some(true),
            "off" => Some(false),
            _ => None,
        };
        let mut alarm = |what: &str, bad: bool| {
            if on == Some(true) {
                notes.push(note(what, "", None, bad));
            }
            if on.is_some() {
                sensor["alarm"] = (sensor["alarm"] == true || on == Some(true)).into();
            }
        };
        // A detector that does not say is not known to be well.
        if on.is_none() && matches!(e.class, "binary_sensor.smoke" | "binary_sensor.gas" | "binary_sensor.carbon_monoxide" | "binary_sensor.moisture") {
            off |= said == "unavailable";
            unsure = true;
        }
        match e.class {
            "sensor.temperature" => {
                let n = if e.v["attributes"]["unit_of_measurement"] == "°F" { number.map(|n| (n - 32.0) / 1.8) } else { number };
                sensor["celsius"] = n.into();
            }
            "sensor.humidity" => sensor["humidity"] = number.into(),
            "sensor.carbon_dioxide" => sensor["co2"] = number.into(),
            "sensor.pm25" => sensor["pm25"] = number.into(),
            "sensor.volatile_organic_compounds" => sensor["tvoc"] = number.into(),
            "sensor.sound_pressure" => sensor["noise"] = number.into(),
            "sensor.battery" => {
                sensor["battery"] = number.into();
                if number.is_some_and(|n| n <= 10.0) {
                    notes.push(note("battery_low", "", None, false));
                }
            }
            "binary_sensor.battery" if on == Some(true) => notes.push(note("battery_low", "", None, false)),
            "binary_sensor.door" | "binary_sensor.garage_door" | "binary_sensor.opening" | "binary_sensor.window" => sensor["door"] = on.into(),
            "binary_sensor.moisture" => {
                sensor["water"] = on.into();
                if on == Some(true) {
                    notes.push(note("water", "", None, true));
                }
            }
            "binary_sensor.smoke" => alarm("smoke", true),
            "binary_sensor.gas" => alarm("gas", true),
            "binary_sensor.carbon_monoxide" => alarm("carbon_monoxide", true),
            "binary_sensor.safety" => alarm("unsafe", true),
            "binary_sensor.problem" => alarm("problem", false),
            "binary_sensor.tamper" => alarm("tamper", false),
            "binary_sensor.connectivity" => off |= on == Some(false),
            "lock." => {
                lock = true;
                if said == "jammed" {
                    notes.push(note("jam", "", None, true));
                }
                sensor["locked"] = match said {
                    "locked" => true.into(),
                    "unlocked" | "open" => false.into(),
                    _ => Value::Null,
                };
            }
            _ => {}
        }
    }
    let mut once = Vec::new();
    for n in notes {
        if !once.contains(&n) {
            once.push(n);
        }
    }
    // Only a device that is on has its notes named: an alarm counts more than a lost connection beside it.
    let state = match (off || silent == all.len(), unsure || known == 0) {
        _ if alarmed(&once) => State::On,
        (true, _) => State::Off,
        (_, true) => State::Unknown,
        _ => State::On,
    };
    Thing {
        key: key.to_string(),
        name: name(all[0], key),
        kind: if lock { "lock" } else { "sensor" },
        state,
        detail: Some(json!({"sensor": sensor, "notes": once})),
        ..Thing::default()
    }
}

/// Home Assistant names values, not devices: what has the same name before what it measures is one device.
fn things(all: &[Value]) -> Vec<Thing> {
    // What is named like a followed person or phone tells whose it is or whether it is there.
    let ids = all.iter().filter_map(|v| v["entity_id"].as_str()?.split_once('.'));
    let who: HashSet<&str> = ids.filter(|(domain, _)| matches!(*domain, "device_tracker" | "person")).map(|(_, id)| id).collect();
    let theirs = |id: &str| who.contains(id) || id.match_indices('_').any(|(at, _)| who.contains(&id[..at]));
    // No phone has these, and a person's life may depend on them.
    let alarm = |class: &str| matches!(class, "binary_sensor.smoke" | "binary_sensor.gas" | "binary_sensor.carbon_monoxide" | "binary_sensor.moisture");
    let all: Vec<Entity> = all.iter().filter_map(entity).filter(|e| alarm(e.class) || !theirs(e.id)).collect();
    let mut stems: HashMap<&str, usize> = HashMap::new();
    all.iter().filter(|e| e.stem != e.id).for_each(|e| *stems.entry(e.stem).or_default() += 1);
    let ids: HashMap<&str, ()> = all.iter().map(|e| (e.id, ())).collect();
    let mut by: BTreeMap<&str, Vec<&Entity>> = BTreeMap::new();
    for e in &all {
        let several = stems.get(e.stem).is_some_and(|n| *n > 1) || (e.stem != e.id && ids.contains_key(e.stem));
        let key = if stems.contains_key(e.id) || !several { e.id } else { e.stem };
        by.entry(key).or_default().push(e);
    }
    // A battery or a connection alone may be a phone, or a motion sensor: it measures nothing here.
    let beside = ["sensor.battery", "binary_sensor.battery", "binary_sensor.connectivity"];
    let measures = |e: &&Entity| !beside.contains(&e.class) && !["_battery_temperature", "_battery_temp"].iter().any(|end| e.id.ends_with(end));
    by.into_iter().filter(|(_, all)| all.iter().any(measures)).map(|(key, all)| thing(key, &all)).collect()
}

pub async fn read(line: &mut Line) -> Result<Seen, Trouble> {
    let about = line.json("/api/config", bad).await?;
    let version = text(&about["version"]);
    if version.is_empty() {
        return Err(other(STRANGE));
    }
    // While it starts nothing has a state yet, and that is no fault of the devices.
    if about["state"].as_str().is_some_and(|s| s != "RUNNING") {
        return Err(other("it is starting"));
    }
    // It has just answered as Home Assistant does, so a list that cannot be taken in is no other kind of device.
    let all = line.json("/api/states", bad).await.map_err(|e| if e == other(STRANGE) { other(TOO_LARGE) } else { e })?;
    let all = all.as_array().ok_or_else(|| other(STRANGE))?;
    let (mut version, mut things) = (version, things(all));
    if things.len() > MOST {
        // Alarms first, the rest stays in the order of the key.
        things.sort_by_key(|t| !t.detail.as_ref().and_then(|d| d["notes"].as_array()).is_some_and(|n| alarmed(n)));
        things.truncate(MOST);
        // A second line of the version is the note of a good reading on its connection.
        version += "\nmore devices than can be read";
    }
    Ok(Seen { version, things, ..Seen::default() })
}

#[test]
fn values_with_one_name_are_one_device() {
    let v =
        |id: &str, class: &str, name: &str, state: &str| json!({"entity_id": id, "state": state, "attributes": {"device_class": class, "friendly_name": name}});
    let mut all = vec![
        v("sensor.server_room_temperature", "temperature", "Server room Temperature", "24.5"),
        v("sensor.server_room_humidity", "humidity", "Server room Humidity", "41"),
        v("sensor.server_room_battery", "battery", "Server room Battery", "8"),
        v("binary_sensor.front_door", "door", "Front door", "off"),
        v("sensor.front_door_battery", "battery", "Front door Battery", "90"),
        v("sensor.garden_temperature", "temperature", "Garden temperature", "unavailable"),
        v("binary_sensor.kitchen_smoke", "smoke", "Kitchen smoke", "on"),
        v("binary_sensor.desk_motion", "motion", "Desk motion", "on"),
        json!({"entity_id": "person.somebody", "state": "home", "attributes": {}}),
        json!({"entity_id": "lock.store", "state": "jammed", "attributes": {"friendly_name": "Store"}}),
    ];
    all[5]["attributes"]["unit_of_measurement"] = "°F".into();
    let seen = things(&all);
    let short: Vec<String> = seen.iter().map(|t| format!("{} {} {} {}", t.key, t.name, t.kind, t.state.word())).collect();
    assert_eq!(
        short,
        [
            "front_door Front door sensor on",
            "garden_temperature Garden temperature sensor off",
            "kitchen_smoke Kitchen smoke sensor on",
            "server_room Server room sensor on",
            "store Store lock on",
        ]
    );
    let at = |n: usize| seen[n].detail.clone().unwrap();
    assert_eq!((&at(0)["sensor"]["door"], &at(0)["sensor"]["battery"]), (&json!(false), &json!(90.0)));
    assert_eq!((&at(2)["notes"][0]["what"], &at(2)["notes"][0]["bad"]), (&json!("smoke"), &json!(true)));
    assert_eq!((&at(3)["sensor"]["celsius"], &at(3)["notes"][0]["what"]), (&json!(24.5), &json!("battery_low")));
    assert_eq!(at(4)["notes"][0]["what"], "jam");
    all[0]["attributes"]["unit_of_measurement"] = "°F".into();
    all[0]["state"] = "212".into();
    assert_eq!(things(&all)[3].detail.as_ref().unwrap()["sensor"]["celsius"], 100.0);
}

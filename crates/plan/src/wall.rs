//! The map on a TV: everything answers, or the picture goes to the place of the fault.

use crate::{desk::shown, live, types::TYPES};
use base::{
    Ctx, Result, Value, db, json, say,
    wall::{Page, Part, Scene, Tone},
};
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
};

pub const PART: Part = Part {
    pages: &[
        Page { id: "map", name: ("Sơ đồ", "Map"), usual: true, build: |c| map(c, false) },
        Page { id: "map-names", name: ("Sơ đồ có tên thiết bị", "Map with the names of devices"), usual: false, build: |c| map(c, true) },
    ],
    // The scripts of the map run once, when the first map is shown.
    script: concat!(
        "function planParts(){",
        include_str!("../static/plan.js"),
        include_str!("../static/model.js"),
        include_str!("../static/map.js"),
        include_str!("../static/ui.js"),
        "}\n",
        include_str!("../static/tv.js")
    ),
    style: include_str!("../static/tv.css"),
    today: None,
    alarm: None,
    steps: None,
    seen: None,
};

/// What the drawing needs of a device. Addresses, owners and serial numbers never go to a TV.
const KEPT: [&str; 9] = ["id", "name", "type", "height", "units", "host", "virt", "parent", "maker"];

fn map(c: &Ctx, names: bool) -> Result<Vec<Scene>> {
    let place = say!(c, "Sơ đồ", "Map");
    let (version, doc, all) = shown(c.db)?;
    if doc.places.is_empty() {
        return Ok(vec![Scene::empty(
            &place,
            &say!(c, "Sơ đồ chưa có thiết bị", "No devices on the map yet"),
            &say!(c, "Đặt thiết bị lên sơ đồ ở trang làm việc.", "Place devices on the working page, Map."),
            "",
        )]);
    }
    let kinds: HashMap<&str, &str> = TYPES.iter().map(|t| (t.key, t.name)).collect();
    let of: HashMap<&str, &str> = all.iter().map(|d| (d.id.as_str(), kinds.get(d.r#type.as_str()).copied().unwrap_or("Device"))).collect();
    let devices: Vec<Value> = all
        .iter()
        .map(|d| {
            let mut d = json!(d);
            if let Some(fields) = d.as_object_mut() {
                fields.retain(|k, _| KEPT.contains(&k.as_str()));
            }
            if !names {
                d["name"] = json!(d["id"].as_str().and_then(|id| of.get(id)));
            }
            d
        })
        .collect();
    let on: HashMap<&str, bool> = ["monitor", "incidents"].into_iter().map(|id| Ok((id, db::module_on(c.db, id)?))).collect::<Result<_>>()?;
    let mut live = live::answer(c, &|id| on.get(id).copied().unwrap_or(false))?;
    let mut tone = Tone::Ok;
    let mut open = 0;
    for a in live["alarms"].as_array_mut().into_iter().flatten() {
        open += 1;
        tone = tone.max(if a["sev"] == "crit" { Tone::Bad } else { Tone::Warn });
        if let Some(a) = a.as_object_mut().filter(|_| !names) {
            // What people wrote may name devices and people, so only what is counted stays.
            let kind = a["device"].as_str().and_then(|id| of.get(id)).copied().unwrap_or("Device");
            let silent = a.contains_key("what");
            a.insert(
                "title".into(),
                json!(if silent { say!(c, "{kind} không trả lời", "{kind} does not answer") } else { say!(c, "{kind} cần xem", "{kind} needs a look") }),
            );
            a.retain(|k, _| !["where", "owner", "cause", "impact", "steps"].contains(&k.as_str()));
            if a.get("ack").is_some_and(|who| !who.is_null()) {
                a.insert("ack".into(), json!(say!(c, "Có người nhận", "Taken")));
            }
            if silent {
                a.insert("steps".into(), live::usual_steps(c, None).into_iter().map(|text| json!({"text": text})).collect());
            }
        }
    }
    let mut doc = json!(doc);
    for f in doc["buildings"].as_array_mut().into_iter().flatten().filter_map(|b| b["floors"].as_array_mut()).flatten() {
        // Pictures are only for people who signed in.
        if let Some(f) = f.as_object_mut() {
            f.remove("picture");
        }
    }
    let big = json!({"version": version, "doc": doc, "devices": devices, "types": TYPES});
    let mut hash = DefaultHasher::new();
    big.to_string().hash(&mut hash);
    Ok(vec![Scene {
        kind: "map",
        place,
        tone,
        say: if open == 0 { say!(c, "Không có cảnh báo", "No open alarm") } else { say!(c, "{open} cảnh báo đang mở", "Open alarms: {open}") },
        takes: true,
        d: json!({"key": format!("{:016x}", hash.finish()), "big": big, "live": live}),
        ..Scene::default()
    }])
}

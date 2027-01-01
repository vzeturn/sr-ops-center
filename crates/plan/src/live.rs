//! The state the map draws: a word for each device, and one alarm for each fault.

use crate::{
    desk::current,
    devices::{self, Device},
    doc::{Doc, Floor},
};
use base::{Ctx, Result, Value, asset::in_front, json, say, serde_json::Map};
use monitor::Mark;
use std::collections::{HashMap, HashSet};

/// The same answer for the working page and for a wall. `on`: whether a module is switched on.
pub fn answer(v: &Ctx, on: &dyn Fn(&str) -> bool) -> Result<Value> {
    let (mut states, mut alarms) = (Map::new(), Vec::new());
    if !on("monitor") {
        return Ok(json!({"at": v.now, "state": states, "alarms": alarms}));
    }
    let live = monitor::live(v)?;
    let behind: HashMap<i64, Option<i64>> = live.park.assets.iter().map(|a| (a.id, a.behind)).collect();
    let mut words: HashMap<i64, &str> = HashMap::new();
    for (id, (mark, _)) in &live.state {
        let word = match mark {
            Mark::Ok => "ok",
            Mark::Slow => "warn",
            Mark::Maint => "paused",
            // Nothing is known, so nothing is said.
            Mark::Wait => continue,
            Mark::Bad if in_front(&behind, *id).iter().any(|f| live.state.get(f).is_some_and(|s| s.0 == Mark::Bad)) => "lost",
            Mark::Bad => "crit",
        };
        words.insert(*id, word);
    }
    let all = devices::all(v.db)?;
    let by: HashMap<&str, &Device> = all.iter().map(|d| (d.id.as_str(), d)).collect();
    let (version, plan) = current(v.db)?;
    for f in &live.faults {
        let lost: HashSet<i64> = f.lost.iter().copied().collect();
        // The one at the front with the most behind it.
        let cut = |front: i64| lost.iter().filter(|id| in_front(&behind, **id).contains(&front)).count();
        let root = f.lost.iter().filter(|id| !in_front(&behind, **id).iter().any(|front| lost.contains(front))).max_by_key(|id| (cut(**id), -**id));
        let Some(&root) = root else { continue };
        let key = format!("a{root}");
        let Some(d) = by.get(key.as_str()) else { continue };
        let reference = format!("fault:{}", f.id);
        let (mut title, mut ack, mut steps, mut incident, mut sev) = (String::new(), None, Vec::new(), None, "crit");
        let mut card = incidents::Card::default();
        if on("incidents") {
            if let Some(case) = incidents::of_fault(v.db, &reference)? {
                card = incidents::card(v.db, case.id)?;
                (title, ack, incident) = (case.title, case.taken_by, Some(case.id));
                if case.level > 3 {
                    sev = "warn";
                }
            }
            steps = incidents::steps(v, &reference)?.into_iter().map(|s| json!({"text": s.text, "at": s.at, "state": s.state})).collect();
        }
        // What people wrote comes first, then what always helps, then how far the alert got.
        let front = behind.get(&root).copied().flatten().and_then(|f| by.get(format!("a{f}").as_str()).map(|d| d.name.clone()));
        let first = if card.steps.is_empty() { usual_steps(v, front.as_deref()) } else { std::mem::take(&mut card.steps) };
        let mut steps: Vec<Value> = first.into_iter().map(|text| json!({"text": text})).chain(steps).collect();
        steps.truncate(6);
        if ack.is_some() && words.get(&root) == Some(&"crit") {
            words.insert(root, "ack");
        }
        let mut alarm = Map::new();
        let mut put = |name: &str, value: Value| {
            alarm.insert(name.into(), value);
        };
        put("id", json!(reference));
        put("device", json!(key));
        put(
            "title",
            json!(if title.is_empty() {
                let name = &d.name;
                say!(v, "{name} không trả lời", "{name} does not answer")
            } else {
                title.clone()
            }),
        );
        put("what", json!(say!(v, "Không trả lời", "Does not answer")));
        put("since", json!(f.began));
        put("sev", json!(sev));
        put("incident", json!(incident));
        if let Some(spot) = spot(v, &plan, &by, &key) {
            put("where", json!(spot));
        }
        if lost.len() > 1 {
            put("lost", json!(f.lost.iter().filter(|id| **id != root).map(|id| format!("a{id}")).collect::<Vec<_>>()));
        }
        if !card.impact.is_empty() {
            put("impact", json!(card.impact));
        }
        if !card.cause.is_empty() {
            put("cause", json!(card.cause));
        } else if let Some((_, cause)) = live.state.get(&root).filter(|s| !s.1.is_empty()) {
            put("cause", json!(cause));
        }
        if !steps.is_empty() {
            put("steps", json!(steps));
        }
        if !d.owner.is_empty() {
            put("owner", json!(d.owner));
        }
        if let Some(who) = ack {
            put("ack", json!(who));
        }
        alarms.push(Value::Object(alarm));
    }
    if on("connect") {
        // It answers, but it says itself that something is wrong or soon will be.
        for id in connect::needs_a_look(v.db, v.now)? {
            if matches!(words.get(&id), None | Some(&"ok")) {
                words.insert(id, "warn");
            }
        }
    }
    for case in if on("incidents") { incidents::open(v.db)? } else { vec![] } {
        let Some((id, d)) = case.devices.iter().find_map(|id| by.get(format!("a{id}").as_str()).map(|d| (*id, *d))) else { continue };
        let sev = if case.level > 3 { "warn" } else { "crit" };
        for device in &case.devices {
            if matches!(words.get(device), None | Some(&"ok" | &"warn")) {
                words.insert(*device, if case.taken_by.is_some() { "ack" } else { sev });
            }
        }
        let card = incidents::card(v.db, case.id)?;
        let others: Vec<&str> = case.devices.iter().filter(|o| **o != id).filter_map(|o| by.get(format!("a{o}").as_str()).map(|d| d.name.as_str())).collect();
        let impact = match (card.impact.is_empty(), others.len()) {
            (false, _) => card.impact,
            (true, 0) => String::new(),
            (true, _) => {
                let others = others.join(", ");
                say!(v, "Cũng về: {others}", "Also about: {others}")
            }
        };
        let key = format!("a{id}");
        alarms.push(json!({
            "id": format!("case:{}", case.id), "incident": case.id, "device": key, "title": if case.title.is_empty() { &d.name } else { &case.title }, "since": case.began, "sev": sev,
            "where": spot(v, &plan, &by, &key), "impact": impact, "cause": card.cause, "steps": card.steps.iter().map(|s| json!({"text": s})).collect::<Vec<_>>(), "owner": d.owner, "ack": case.taken_by,
        }));
    }
    for (id, word) in words {
        states.insert(format!("a{id}"), json!(word));
    }
    let last = if on("incidents") { incidents::last_end(v.db)? } else { None };
    let read: Map<String, Value> = live.ms.iter().map(|(id, ms)| (format!("a{id}"), json!([["Answers in", format!("{ms:.0} ms")]]))).collect();
    Ok(json!({"at": v.now, "version": version, "count": all.len(), "state": states, "alarms": alarms, "read": read, "calm": last}))
}

/// What to do first when a device falls silent and nobody wrote down more.
pub fn usual_steps(v: &Ctx, front: Option<&str>) -> Vec<String> {
    vec![
        say!(v, "Xem thiết bị có điện không: đèn, ổ cắm, UPS", "Look whether it has power: lights, socket, UPS"),
        match front {
            Some(name) => say!(v, "Kiểm tra dây mạng và cổng của nó trên {name}", "Check its cable and its port on {name}"),
            None => say!(v, "Kiểm tra dây mạng ở cả hai đầu", "Check its cable at both ends"),
        },
        say!(v, "Khởi động lại nếu vẫn không trả lời", "Restart it if it still does not answer"),
    ]
}

fn inside(points: &[[f64; 2]], x: f64, y: f64) -> bool {
    let mut inside = false;
    let mut before = points.len().wrapping_sub(1);
    for (i, p) in points.iter().enumerate() {
        let q = points[before];
        if (p[1] > y) != (q[1] > y) && x < (q[0] - p[0]) * (y - p[1]) / (q[1] - p[1]) + p[0] {
            inside = !inside;
        }
        before = i;
    }
    inside
}

fn room(floor: &Floor, x: f64, y: f64) -> Option<&str> {
    let holds = floor.rooms.iter().rev().find(|r| match &r.pts {
        Some(points) => inside(points, x, y),
        None => x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.d,
    });
    holds.map(|r| r.name.as_str())
}

/// Where the published plan has a device; nothing when it is not on the map.
fn spot(v: &Ctx, plan: &Doc, by: &HashMap<&str, &Device>, id: &str) -> Option<String> {
    let place = plan.places.get(id)?;
    let (place, rack) = match &place.rack {
        Some(rack) => {
            let spot = match place.side.as_deref() {
                Some("left") => say!(v, "cạnh trái", "left side"),
                Some("right") => say!(v, "cạnh phải", "right side"),
                Some("rear") => format!("U{} {}", place.u?, say!(v, "phía sau", "rear")),
                _ => format!("U{}", place.u?),
            };
            (plan.places.get(rack)?, Some((by.get(rack.as_str())?.name.as_str(), spot)))
        }
        None => (place, None),
    };
    let floor_id = place.floor.as_deref()?;
    let (building, floor) = plan.buildings.iter().find_map(|b| Some((b, b.floors.iter().find(|f| f.id == floor_id)?)))?;
    let at = format!("{} {}", building.short, floor.short);
    Some(match rack {
        Some((name, spot)) => format!("{at} · {name} · {spot}"),
        None => {
            let room = room(floor, place.x?, place.y?).map_or_else(|| say!(v, "ngoài các phòng", "outside every room"), str::to_string);
            format!("{at} · {room}")
        }
    })
}

//! Buildings, floors, rooms and racks on the plan. A place of the file gets an id made from its code, so the same
//! file finds the same place again; one that was drawn by hand is taken over by its name.

use crate::book::{BUILDINGS, FLOORS, RACKS, ROOMS};
use crate::known::name_free;
use crate::run::{Put, Row, Run, outcome, same_name};
use base::{Result, desk::Fields, desk::refuse, say, text::within};
use plan::{Building, Floor, Place, Room};

const ROOM_KINDS: [&str; 7] = ["office", "shop", "server", "corridor", "meeting", "storage", "other"];
const FAR: f64 = 10_000.0;

/// A plan id from a code: the plan takes letters without marks, digits, "_" and "-", 40 at most.
fn id_of(prefix: &str, code: &str) -> String {
    let mut id = String::from(prefix);
    for c in code.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            id.push(c);
        } else {
            id.push_str(&format!("_{:x}", u32::from(c)));
        }
    }
    within(&id, 40)
}

/// Keeps a change of the plan only if the plan module accepts the whole of it.
pub(crate) fn change(run: &mut Run, edit: impl FnOnce(&mut plan::Doc)) -> Result<()> {
    let mut doc = run.doc.clone();
    edit(&mut doc);
    if doc != run.doc {
        run.doc = plan::check(doc, &run.known.specs)?;
    }
    Ok(())
}

fn set(to: &mut String, text: &str) {
    if !text.is_empty() {
        *to = text.to_string();
    }
}

fn set_number(to: &mut f64, n: Option<f64>) {
    if let Some(n) = n {
        *to = n;
    }
}

pub(crate) fn building(run: &mut Run, row: &Row) -> Result<Option<Put>> {
    let name = run.needed(row, "Tên")?;
    let (x, y) = (run.number(row, "X (m)", -FAR, FAR)?, run.number(row, "Y (m)", -FAR, FAR)?);
    let (w, d) = (run.number(row, "Rộng (m)", 0.1, 2000.0)?, run.number(row, "Sâu (m)", 0.1, 2000.0)?);
    let known = run.value(BUILDINGS, &row.code)?;
    let found = run
        .doc
        .buildings
        .iter()
        .find(|b| known.as_deref() == Some(&b.id))
        .or_else(|| run.doc.buildings.iter().find(|b| same_name(&b.name, name)))
        .map(|b| b.id.clone());
    let id = found.clone().unwrap_or_else(|| id_of("b-", &row.code));
    let registered = run.register(row)?;
    let before = run.doc.clone();
    change(run, |doc| {
        if found.is_none() {
            // Nobody said where: to the right of what is there.
            let x = doc.buildings.iter().map(|b| b.x + b.w + 10.0).fold(0.0, f64::max);
            let short = row.code.chars().take(80).collect();
            doc.buildings.push(Building { id: id.clone(), name: name.into(), short, x, y: 0.0, w: 60.0, d: 40.0, outline: None, floors: Vec::new() });
        }
        for b in doc.buildings.iter_mut().filter(|b| b.id == id) {
            set(&mut b.name, name);
            set(&mut b.short, row.get("Tên ngắn"));
            set_number(&mut b.x, x);
            set_number(&mut b.y, y);
            set_number(&mut b.w, w);
            set_number(&mut b.d, d);
        }
    })?;
    run.remember(BUILDINGS, &row.code, &id)?;
    // What was drawn by hand and is now found by its code is a change too: from here on the file leads it.
    Ok(Some(outcome(found.is_none(), known.as_deref() != Some(&id) || before != run.doc, registered)))
}

pub(crate) fn floor(run: &mut Run, row: &Row) -> Result<Option<Put>> {
    let name = run.needed(row, "Tên")?;
    run.needed(row, "Mã tòa nhà")?;
    let Some(building) = run.look(row, "Mã tòa nhà", BUILDINGS)? else { return Ok(None) };
    let level = run.number(row, "Mức", -20.0, 200.0)?.map(|n| n as i32);
    let Some(b) = run.doc.buildings.iter().find(|b| b.id == building) else {
        return Err(refuse(
            "Mã tòa nhà: tòa nhà này đã bị xóa khỏi sơ đồ. Hãy đưa cả trang Tòa nhà vào lần nhập.",
            "Mã tòa nhà: this building was removed from the plan. Import the buildings sheet with it.",
        ));
    };
    let next = b.floors.iter().map(|f| f.level + 1).max().unwrap_or(1);
    let known = run.value(FLOORS, &row.code)?;
    let all = || run.doc.buildings.iter().flat_map(|b| &b.floors);
    let found = all().find(|f| known.as_deref() == Some(&f.id)).or_else(|| b.floors.iter().find(|f| same_name(&f.name, name))).map(|f| f.id.clone());
    let id = found.clone().unwrap_or_else(|| id_of("f-", &row.code));
    let registered = run.register(row)?;
    let before = run.doc.clone();
    change(run, |doc| {
        // A floor whose building was changed in the file moves with its rooms.
        let mut floor = None;
        for b in &mut doc.buildings {
            if b.id != building
                && let Some(at) = b.floors.iter().position(|f| f.id == id)
            {
                floor = Some(b.floors.remove(at));
            }
        }
        let Some(b) = doc.buildings.iter_mut().find(|b| b.id == building) else { return };
        if let Some(floor) = floor {
            b.floors.push(floor);
        }
        if !b.floors.iter().any(|f| f.id == id) {
            let short = row.code.chars().take(80).collect();
            b.floors.push(Floor { id: id.clone(), name: name.into(), short, level: next, picture: None, rooms: Vec::new(), things: Vec::new() });
        }
        for f in b.floors.iter_mut().filter(|f| f.id == id) {
            set(&mut f.name, name);
            set(&mut f.short, row.get("Tên ngắn"));
            f.level = level.unwrap_or(f.level);
        }
    })?;
    run.remember(FLOORS, &row.code, &id)?;
    // What was drawn by hand and is now found by its code is a change too: from here on the file leads it.
    Ok(Some(outcome(found.is_none(), known.as_deref() != Some(&id) || before != run.doc, registered)))
}

/// The first spot of the building where a room of this size covers no other one.
fn free(building: &Building, floor: &str, w: f64, d: f64) -> (f64, f64) {
    let rooms: Vec<&Room> = building.floors.iter().filter(|f| f.id == floor).flat_map(|f| &f.rooms).collect();
    let (across, down) = ((building.w / w).floor().max(1.0) as usize, (building.d / d).floor().max(1.0) as usize);
    (0..across * down)
        .map(|n| ((n % across) as f64 * w, (n / across) as f64 * d))
        .find(|&(x, y)| !rooms.iter().any(|r| x < r.x + r.w && r.x < x + w && y < r.y + r.d && r.y < y + d))
        .unwrap_or((0.0, 0.0))
}

pub(crate) fn room(run: &mut Run, row: &Row) -> Result<Option<Put>> {
    let name = run.needed(row, "Tên")?;
    run.needed(row, "Mã tầng")?;
    let Some(floor) = run.look(row, "Mã tầng", FLOORS)? else { return Ok(None) };
    let kind = row.get("Loại phòng").to_lowercase();
    if !kind.is_empty() && !ROOM_KINDS.contains(&kind.as_str()) {
        let list = ROOM_KINDS.join(", ");
        return Err(refuse(format!("Loại phòng: chọn một trong {list}."), format!("Loại phòng: choose one of {list}.")));
    }
    let (x, y) = (run.number(row, "X (m)", -FAR, FAR)?, run.number(row, "Y (m)", -FAR, FAR)?);
    let (w, d) = (run.number(row, "Rộng (m)", 0.1, 2000.0)?, run.number(row, "Sâu (m)", 0.1, 2000.0)?);
    let Some(building) = run.doc.buildings.iter().find(|b| b.floors.iter().any(|f| f.id == floor)).cloned() else {
        return Err(refuse(
            "Mã tầng: tầng này đã bị xóa khỏi sơ đồ. Hãy đưa cả trang Tầng vào lần nhập.",
            "Mã tầng: this floor was removed from the plan. Import the floors sheet with it.",
        ));
    };
    let known = run.value(ROOMS, &row.code)?;
    let all = || run.doc.buildings.iter().flat_map(|b| &b.floors).flat_map(|f| &f.rooms);
    let here = || run.doc.buildings.iter().flat_map(|b| &b.floors).filter(|f| f.id == floor).flat_map(|f| &f.rooms);
    let found = all().find(|r| known.as_deref() == Some(&r.id)).or_else(|| here().find(|r| same_name(&r.name, name))).map(|r| r.id.clone());
    let id = found.clone().unwrap_or_else(|| id_of("r-", &row.code));
    let registered = run.register(row)?;
    let before = run.doc.clone();
    change(run, |doc| {
        let (nw, nd) = (w.unwrap_or(6.0_f64.min(building.w)), d.unwrap_or(5.0_f64.min(building.d)));
        let (fx, fy) = free(&building, &floor, nw, nd);
        let mut moved = None;
        for f in doc.buildings.iter_mut().flat_map(|b| &mut b.floors) {
            if f.id != floor
                && let Some(at) = f.rooms.iter().position(|r| r.id == id)
            {
                moved = Some(f.rooms.remove(at));
            }
        }
        let Some(f) = doc.buildings.iter_mut().flat_map(|b| &mut b.floors).find(|f| f.id == floor) else { return };
        if let Some(room) = moved {
            f.rooms.push(room);
        }
        if !f.rooms.iter().any(|r| r.id == id) {
            f.rooms.push(Room { id: id.clone(), name: name.into(), kind: "other".into(), x: fx, y: fy, w: nw, d: nd, pts: None });
        }
        for r in f.rooms.iter_mut().filter(|r| r.id == id) {
            set(&mut r.name, name);
            set(&mut r.kind, &kind);
            set_number(&mut r.x, x);
            set_number(&mut r.y, y);
            set_number(&mut r.w, w);
            set_number(&mut r.d, d);
        }
    })?;
    run.remember(ROOMS, &row.code, &id)?;
    // What was drawn by hand and is now found by its code is a change too: from here on the file leads it.
    Ok(Some(outcome(found.is_none(), known.as_deref() != Some(&id) || before != run.doc, registered)))
}

/// Where something stands on the floor of a room. Without X and Y it stays where it is on that floor, and comes
/// to the middle of the room otherwise. The flag says that the middle was taken.
pub(crate) fn stand(run: &Run, room: &str, now: Option<&Place>, x: Option<f64>, y: Option<f64>, turn: Option<f64>) -> Option<(Place, bool)> {
    let (floor, r) = run.doc.buildings.iter().flat_map(|b| &b.floors).find_map(|f| f.rooms.iter().find(|r| r.id == room).map(|r| (f.id.clone(), r)))?;
    let here = now.filter(|p| p.floor.as_deref() == Some(&floor));
    let (px, py) = (x.or(here.and_then(|p| p.x)), y.or(here.and_then(|p| p.y)));
    let middle = px.is_none() || py.is_none();
    let place = Place {
        floor: Some(floor),
        x: Some(px.unwrap_or(r.x + r.w / 2.0)),
        y: Some(py.unwrap_or(r.y + r.d / 2.0)),
        turn: turn.or(here.and_then(|p| p.turn)),
        ..Place::default()
    };
    Some((place, middle))
}

pub(crate) fn rack(run: &mut Run, row: &Row) -> Result<Option<Put>> {
    let name = run.needed(row, "Tên")?;
    let room = match row.get("Mã phòng") {
        "" => None,
        _ => match run.look(row, "Mã phòng", ROOMS)? {
            Some(room) => Some(room),
            None => return Ok(None),
        },
    };
    let (x, y) = (run.number(row, "X (m)", -FAR, FAR)?, run.number(row, "Y (m)", -FAR, FAR)?);
    let turn = run.number(row, "Hướng quay", -360.0, 360.0)?;
    run.number(row, "Số U", 1.0, 100.0)?;
    let known = run.value(RACKS, &row.code)?;
    let found = known.as_deref().and_then(|id| run.known.get(id)).or_else(|| run.known.named(name).find(|d| d.r#type == "rack")).cloned();
    if let Some(d) = &found
        && d.name != name
    {
        name_free(run, &d.id, name)?;
    }
    let mut fields = vec![("id", found.as_ref().map_or("", |d| &d.id)), ("name", name)];
    if found.is_none() {
        fields.push(("type", "rack"));
    }
    for (field, head) in [("units", "Số U"), ("maker", "Hãng"), ("model", "Model"), ("serial", "Số sê-ri")] {
        if !row.get(head).is_empty() {
            fields.push((field, row.get(head)));
        }
    }
    let sent = Fields(fields.into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
    let id = plan::save(run.v.db, run.v.now, &run.v.who.name, &sent)?;
    // The register names measured devices only, so what it is checked against does not change with a rack.
    run.known.read(run.v.db, &id)?;
    let text = |d: Option<&plan::Device>| d.map(|d| format!("{d:?}"));
    let differs = text(found.as_ref()) != text(run.known.get(&id));
    let mut moved = false;
    if let Some(room) = room {
        let now = run.doc.places.get(&id).cloned();
        if let Some((place, middle)) = stand(run, &room, now.as_ref(), x, y, turn) {
            if middle {
                let what = say!(
                    run.v,
                    "Không ghi X, Y: tủ được đặt tạm giữa phòng. Hãy kéo tủ về đúng chỗ trên Sơ đồ.",
                    "No X, Y: the rack stands in the middle of the room for now. Drag it into place on the plan."
                );
                run.warn(row, "X (m)", what);
            }
            moved = now.as_ref() != Some(&place);
            change(run, |doc| {
                doc.places.insert(id.clone(), place);
            })?;
        }
    }
    let registered = run.register(row)?;
    run.remember(RACKS, &row.code, &id)?;
    Ok(Some(outcome(found.is_none(), known.as_deref() != Some(&id) || differs || moved, registered)))
}

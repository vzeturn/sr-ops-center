//! The plan document and the rules it has to follow. No database here.

use crate::types;
use base::{Result, refuse, serde_json};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Bytes of a document.
pub const LARGEST: usize = 2 << 20;
pub const PICTURE: &str = "/plan/picture/";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Doc {
    pub v: u32,
    pub name: String,
    pub buildings: Vec<Building>,
    pub places: BTreeMap<String, Place>,
    /// Places [`check`] took out because their device or rack is not there any more.
    #[serde(skip)]
    pub dropped: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Building {
    pub id: String,
    pub name: String,
    pub short: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub d: f64,
    #[serde(default)]
    pub outline: Option<Vec<[f64; 2]>>,
    pub floors: Vec<Floor>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Floor {
    pub id: String,
    pub name: String,
    pub short: String,
    pub level: i32,
    #[serde(default)]
    pub picture: Option<Picture>,
    pub rooms: Vec<Room>,
    pub things: Vec<Thing>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Picture {
    pub src: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub d: f64,
    pub opacity: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Room {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub d: f64,
    #[serde(default)]
    pub pts: Option<Vec<[f64; 2]>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Thing {
    pub id: String,
    pub kind: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub d: f64,
    pub h: f64,
    #[serde(default)]
    pub turn: f64,
    #[serde(default)]
    pub text: String,
}

/// Either on a floor (`floor`, `x`, `y`; a rack also `turn`) or in a rack (`rack`, `u`, `side`).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Place {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rack: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub u: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<String>,
}

/// What the rules need to know about a device.
#[derive(Clone, Debug)]
pub struct Spec {
    pub name: String,
    pub kind: String,
    /// Rack units of its own; 0: those of its type.
    pub height: i64,
    /// Rack units of a rack; 0: 42.
    pub units: i64,
}

fn no<T>(vi: impl Into<String>, en: impl Into<String>) -> Result<T> {
    Err(refuse(vi, en))
}

pub fn parse(text: &str) -> Result<Doc> {
    if text.len() > LARGEST {
        return no("Sơ đồ lớn hơn 2 MB.", "The plan is larger than 2 MB.");
    }
    match serde_json::from_str(text) {
        Ok(doc) => Ok(doc),
        Err(e) => no(format!("Không đọc được sơ đồ: {e}."), format!("The plan cannot be read: {e}.")),
    }
}

struct Seen(HashSet<String>);

impl Seen {
    fn id(&mut self, id: &str) -> Result<()> {
        if id.is_empty() || id.len() > 40 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
            let id: String = id.chars().take(40).collect();
            return no(format!("Mã \"{id}\" không hợp lệ."), format!("The id \"{id}\" is not a valid one."));
        }
        if !self.0.insert(id.into()) {
            return no(format!("Mã \"{id}\" được dùng hai lần."), format!("The id \"{id}\" is used twice."));
        }
        Ok(())
    }
}

fn name(text: &str, of: &str, least: usize) -> Result<()> {
    let n = text.chars().count();
    if n < least || n > 80 || text.chars().any(char::is_control) || (least > 0 && text.trim().is_empty()) {
        return no(
            format!("Tên của {of} phải có {least} đến 80 ký tự, không có ký tự lạ."),
            format!("The name of {of} needs {least} to 80 characters and no control characters."),
        );
    }
    Ok(())
}

fn positions(all: &[f64], of: &str) -> Result<()> {
    if all.iter().any(|n| !n.is_finite() || n.abs() > 10_000.0) {
        return no(format!("Vị trí của {of} nằm ngoài sơ đồ."), format!("A position of {of} is not a number inside the plan."));
    }
    Ok(())
}

fn sizes(all: &[f64], of: &str) -> Result<()> {
    if all.iter().any(|n| !n.is_finite() || !(0.1..=2000.0).contains(n)) {
        return no(format!("Kích thước của {of} phải từ 0,1 đến 2000 m."), format!("A size of {of} is not between 0.1 and 2000 m."));
    }
    Ok(())
}

fn shape(points: Option<&Vec<[f64; 2]>>, of: &str) -> Result<()> {
    let Some(points) = points else { return Ok(()) };
    if !(3..=200).contains(&points.len()) {
        return no(format!("Hình của {of} cần từ 3 đến 200 điểm."), format!("The shape of {of} needs 3 to 200 points."));
    }
    positions(points.as_flattened(), of)
}

fn many(n: usize, most: usize, vi: &str, en: &str) -> Result<()> {
    if n > most {
        return no(format!("Nhiều hơn {most} {vi}."), format!("There are more than {most} {en}."));
    }
    Ok(())
}

fn floor(f: &Floor, seen: &mut Seen) -> Result<()> {
    seen.id(&f.id)?;
    name(&f.name, &format!("floor {}", f.id), 1)?;
    name(&f.short, &format!("floor {}", f.id), 1)?;
    let of = format!("floor \"{}\"", f.name);
    many(f.rooms.len(), 400, "phòng trên một tầng", &format!("rooms on {of}"))?;
    many(f.things.len(), 2000, "đồ vật trên một tầng", &format!("things on {of}"))?;
    if let Some(p) = &f.picture {
        let number = p.src.strip_prefix(PICTURE).unwrap_or("");
        if number.is_empty() || number.len() > 18 || !number.bytes().all(|b| b.is_ascii_digit()) {
            return no(
                format!("Ảnh của tầng \"{}\" không phải ảnh đã tải lên đây.", f.name),
                format!("The picture of {of} is not one that was uploaded here."),
            );
        }
        positions(&[p.x, p.y], &of)?;
        sizes(&[p.w, p.d], &of)?;
        if !(0.0..=1.0).contains(&p.opacity) {
            return no(format!("Độ mờ ảnh của tầng \"{}\" phải từ 0 đến 1.", f.name), format!("The opacity of the picture of {of} is not between 0 and 1."));
        }
    }
    for r in &f.rooms {
        seen.id(&r.id)?;
        name(&r.name, &format!("room {}", r.id), 1)?;
        let of = format!("room \"{}\"", r.name);
        if !["office", "shop", "server", "corridor", "meeting", "storage", "other"].contains(&r.kind.as_str()) {
            return no(format!("Loại của phòng \"{}\" không có.", r.name), format!("The kind of {of} is not known."));
        }
        positions(&[r.x, r.y], &of)?;
        sizes(&[r.w, r.d], &of)?;
        shape(r.pts.as_ref(), &of)?;
    }
    for t in &f.things {
        seen.id(&t.id)?;
        let of = format!("thing {}", t.id);
        if !["machine", "line", "shelf", "desk", "wall", "door", "stairs", "lift", "label"].contains(&t.kind.as_str()) {
            return no(format!("Loại của đồ vật {} không có.", t.id), format!("The kind of {of} is not known."));
        }
        name(&t.text, &of, 0)?;
        positions(&[t.x, t.y, t.turn], &of)?;
        sizes(&[t.w, t.d, t.h], &of)?;
    }
    Ok(())
}

fn buildings(doc: &Doc) -> Result<HashSet<&str>> {
    if doc.v != 1 {
        return no("Phiên bản định dạng sơ đồ này không đọc được.", "This form of a plan (v) is not known.");
    }
    name(&doc.name, "the plan", 1)?;
    if doc.buildings.is_empty() || doc.buildings.len() > 40 {
        return no("Sơ đồ cần từ 1 đến 40 tòa nhà.", "A plan needs 1 to 40 buildings.");
    }
    let mut seen = Seen(HashSet::new());
    let mut floors = HashSet::new();
    for b in &doc.buildings {
        seen.id(&b.id)?;
        name(&b.name, &format!("building {}", b.id), 1)?;
        name(&b.short, &format!("building {}", b.id), 1)?;
        let of = format!("building \"{}\"", b.name);
        positions(&[b.x, b.y], &of)?;
        sizes(&[b.w, b.d], &of)?;
        shape(b.outline.as_ref(), &of)?;
        many(b.floors.len(), 60, "tầng trong một tòa nhà", &format!("floors in {of}"))?;
        let mut levels = HashSet::new();
        for f in &b.floors {
            floor(f, &mut seen)?;
            if !levels.insert(f.level) {
                return no(format!("Tòa nhà \"{}\" có hai tầng ở mức {}.", b.name, f.level), format!("The {of} has two floors on level {}.", f.level));
            }
            floors.insert(f.id.as_str());
        }
    }
    Ok(floors)
}

/// Fills the front and the rear of a rack.
fn full(kind: &str) -> bool {
    matches!(kind, "server" | "storage" | "blade" | "ups" | "nvr")
}

fn rack_height(d: &Spec) -> i64 {
    if matches!(d.kind.as_str(), "pdu" | "rack") {
        return 0;
    }
    if d.height > 0 { d.height } else { types::of(&d.kind).map_or(1, |t| t.height.max(1)) }
}

struct Taken<'a> {
    rack: &'a str,
    side: &'a str,
    from: i64,
    to: i64,
    name: &'a str,
    full: bool,
}

/// `doc` as it may be kept. `devices` are all that exist, by their id in the document.
pub fn check(mut doc: Doc, devices: &HashMap<String, Spec>) -> Result<Doc> {
    let floors: HashSet<String> = buildings(&doc)?.into_iter().map(str::to_string).collect();
    let before = doc.places.len();
    doc.places.retain(|id, p| devices.contains_key(id) && p.rack.as_ref().is_none_or(|r| devices.contains_key(r)));
    doc.dropped = before - doc.places.len();
    let mut taken: Vec<Taken> = Vec::new();
    for (id, p) in &doc.places {
        let d = &devices[id];
        let n = d.name.as_str();
        if d.kind == "vm" {
            return no(format!("{n} là máy ảo nên không có chỗ trên sơ đồ."), format!("{n} is a virtual machine: it has no place on the map."));
        }
        match (&p.floor, &p.rack) {
            (Some(floor), None) if p.u.is_none() && p.side.is_none() => {
                let (Some(x), Some(y)) = (p.x, p.y) else {
                    return no(format!("Chỗ của {n} thiếu x hoặc y."), format!("The place of {n} has no x or y."));
                };
                positions(&[x, y, p.turn.unwrap_or(0.0)], n)?;
                if !floors.contains(floor.as_str()) {
                    return no(format!("{n} đứng trên một tầng không có."), format!("{n} stands on a floor that does not exist."));
                }
            }
            (None, Some(rack)) if p.x.is_none() && p.y.is_none() && p.turn.is_none() => {
                let r = &devices[rack];
                let rn = r.name.as_str();
                if d.kind == "rack" {
                    return no(format!("Không đặt tủ {n} vào trong tủ khác."), format!("A rack does not go inside a rack: {n}."));
                }
                if r.kind != "rack" {
                    return no(format!("{rn} không phải tủ rack."), format!("{rn} is not a rack, so {n} cannot be in it."));
                }
                if doc.places.get(rack).is_none_or(|q| q.floor.is_none()) {
                    return no(
                        format!("Tủ {rn} chưa đặt trên tầng nào, nên {n} không thể ở trong đó."),
                        format!("{rn} is not placed on a floor, so {n} cannot be in it."),
                    );
                }
                if !types::of(&d.kind).is_some_and(|t| t.rackable) {
                    return no(format!("{n} không đặt trong tủ rack."), format!("{n} does not go in a rack."));
                }
                let side = p.side.as_deref().unwrap_or("");
                if matches!(side, "left" | "right") {
                    if d.kind != "pdu" {
                        return no(format!("Chỉ thanh nguồn đặt ở cạnh tủ: {n}."), format!("Only power strips go on the sides, not {n}."));
                    }
                    if let Some(o) = taken.iter().find(|o| o.rack == rack && o.side == side) {
                        return no(
                            format!("Cạnh này của tủ {rn} đã có {}.", o.name),
                            format!("The {side} side of {rn} is taken by {}, so {n} does not fit.", o.name),
                        );
                    }
                    taken.push(Taken { rack, side, from: 0, to: -1, name: n, full: false });
                    continue;
                }
                if !matches!(side, "front" | "rear") {
                    return no(format!("Mặt tủ của {n} phải là front, rear, left hoặc right."), format!("The side of {n} is not front, rear, left or right."));
                }
                if d.kind == "pdu" {
                    return no(format!("Thanh nguồn {n} đặt ở cạnh trái hoặc phải."), format!("A power strip goes on the left or right side: {n}."));
                }
                let (u, h, units) = (p.u.unwrap_or(0), rack_height(d), if r.units > 0 { r.units } else { 42 });
                if u < 1 || u > units || u + h - 1 > units {
                    return no(
                        format!("{n} không vừa: {h} U từ U{u}, tủ {rn} có {units} U."),
                        format!("{n} does not fit: {h} U from U{u}, {rn} has {units} U."),
                    );
                }
                let to = u + h - 1;
                let hit = taken.iter().find(|o| o.rack == rack && o.from <= to && o.to >= u && (o.side == side || o.full || full(&d.kind)));
                if let Some(o) = hit {
                    let at = u.max(o.from);
                    return no(
                        format!("U{at} của tủ {rn} đã có {}, nên {n} không vừa.", o.name),
                        format!("U{at} of {rn} is taken by {}, so {n} does not fit.", o.name),
                    );
                }
                taken.push(Taken { rack, side, from: u, to, name: n, full: full(&d.kind) });
            }
            _ => return no(format!("Chỗ của {n} phải là trên một tầng hoặc trong một tủ."), format!("The place of {n} is neither on a floor nor in a rack.")),
        }
    }
    Ok(doc)
}

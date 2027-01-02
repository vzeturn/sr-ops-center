//! The devices of the plan: the measured ones of the base and the gear nobody measures.

use crate::{doc::Spec, types};
use base::{
    Result, Value, asset, db,
    desk::Fields,
    json, park, refuse,
    rusqlite::{Connection, OptionalExtension, Params, params},
    text::fold,
};
use serde::Serialize;
use std::collections::HashMap;

/// A device as the plan format names its fields.
#[derive(Debug, Default, Clone, Serialize)]
pub struct Device {
    /// "a<n>": measured, "g<n>": gear.
    pub id: String,
    pub name: String,
    pub r#type: String,
    pub maker: String,
    pub model: String,
    pub serial: String,
    pub address: String,
    pub how: &'static str,
    pub every: Option<i64>,
    pub height: i64,
    pub units: i64,
    pub host: Option<String>,
    pub virt: Option<String>,
    pub parent: Option<String>,
    pub port: Option<String>,
    pub critical: bool,
    pub owner: String,
    pub note: String,
}

/// What this module keeps of a device beside what the base keeps.
#[derive(Clone, Default)]
struct More {
    kind: String,
    maker: String,
    model: String,
    serial: String,
    height: i64,
    units: i64,
    host: String,
    virt: String,
    port: String,
}

const MORE: &str = "type,maker,model,serial,height,units,host,virt,parent_port";

fn more(r: &base::rusqlite::Row, at: usize) -> base::rusqlite::Result<More> {
    let text = |i: usize| r.get::<_, Option<String>>(at + i).map(Option::unwrap_or_default);
    let number = |i: usize| r.get::<_, Option<i64>>(at + i).map(Option::unwrap_or_default);
    Ok(More {
        kind: text(0)?,
        maker: text(1)?,
        model: text(2)?,
        serial: text(3)?,
        height: number(4)?,
        units: number(5)?,
        host: text(6)?,
        virt: text(7)?,
        port: text(8)?,
    })
}

impl More {
    fn fields(&self) -> [(&'static str, String); 9] {
        [
            ("type", self.kind.clone()),
            ("maker", self.maker.clone()),
            ("model", self.model.clone()),
            ("serial", self.serial.clone()),
            ("height", self.height.to_string()),
            ("units", self.units.to_string()),
            ("host", self.host.clone()),
            ("virt", self.virt.clone()),
            ("port", self.port.clone()),
        ]
    }
}

/// What the audit log says of a change: each field that is different, old and new.
fn changes(before: &[(&str, String)], after: &[(&str, String)]) -> String {
    let all = before.iter().zip(after).filter(|(a, b)| a.1 != b.1).map(|(a, b)| format!("{}: {} → {}", a.0, a.1, b.1));
    all.collect::<Vec<_>>().join("; ")
}

fn some(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

impl Device {
    fn with(id: String, name: String, m: More) -> Device {
        let units = if m.units == 0 && m.kind == "rack" { 42 } else { m.units };
        Device {
            id,
            name,
            r#type: m.kind,
            maker: m.maker,
            model: m.model,
            serial: m.serial,
            how: "none",
            height: m.height,
            units,
            host: some(m.host),
            virt: some(m.virt),
            port: some(m.port),
            ..Device::default()
        }
    }
}

/// The type of a measured device nobody chose one for, from the word the base has for it.
fn kind_of(word: &str) -> &'static str {
    let word = fold(word);
    types::TYPES.iter().find(|t| fold(t.key) == word || fold(t.name) == word).map_or("other", |t| t.key)
}

/// All devices that are not removed.
pub fn all(db: &Connection) -> Result<Vec<Device>> {
    let mut out = measured(db, "", [])?;
    out.extend(gear(db, "", [])?);
    Ok(out)
}

/// One of them, without reading the others.
pub fn device(db: &Connection, id: &str) -> Result<Option<Device>> {
    let found = match split(id) {
        Ok((true, n)) => gear(db, " AND id=?1", [n])?,
        Ok((false, n)) => measured(db, " AND a.id=?1", [n])?,
        Err(_) => return Ok(None),
    };
    Ok(found.into_iter().next().filter(|d| d.id == id))
}

fn measured(db: &Connection, only: &str, of: impl Params) -> Result<Vec<Device>> {
    let mut out = Vec::new();
    let mut query = db.prepare_cached(&format!(
        "SELECT a.id,a.name,a.kind,a.address,a.every,a.behind,a.critical,a.owner,a.note,{MORE}
         FROM base_asset a LEFT JOIN plan_more m ON m.asset=a.id WHERE a.removed IS NULL{only} ORDER BY a.name,a.id"
    ))?;
    let mut rows = query.query(of)?;
    while let Some(r) = rows.next()? {
        let mut m = more(r, 9)?;
        if m.kind.is_empty() {
            m.kind = kind_of(&r.get::<_, String>(2)?).into();
        }
        let address: String = r.get(3)?;
        let how = if address.starts_with("http://") || address.starts_with("https://") || address.starts_with("tcp://") { "Web page" } else { "Ping" };
        let behind: Option<i64> = r.get(5)?;
        out.push(Device {
            address,
            how,
            every: r.get(4)?,
            parent: behind.map(|n| format!("a{n}")),
            critical: r.get(6)?,
            owner: r.get(7)?,
            note: r.get(8)?,
            ..Device::with(format!("a{}", r.get::<_, i64>(0)?), r.get(1)?, m)
        });
    }
    Ok(out)
}

fn gear(db: &Connection, only: &str, of: impl Params) -> Result<Vec<Device>> {
    let mut out = Vec::new();
    let mut query = db.prepare_cached(&format!("SELECT id,name,owner,note,{MORE} FROM plan_gear WHERE removed IS NULL{only} ORDER BY name,id"))?;
    let mut rows = query.query(of)?;
    while let Some(r) = rows.next()? {
        out.push(Device { owner: r.get(2)?, note: r.get(3)?, ..Device::with(format!("g{}", r.get::<_, i64>(0)?), r.get(1)?, more(r, 4)?) });
    }
    Ok(out)
}

pub fn specs(all: &[Device]) -> HashMap<String, Spec> {
    all.iter().map(|d| (d.id.clone(), Spec { name: d.name.clone(), kind: d.r#type.clone(), height: d.height, units: d.units })).collect()
}

fn gone() -> base::Error {
    refuse("Thiết bị này không còn nữa.", "This device is not there any more.")
}

fn split(id: &str) -> Result<(bool, i64)> {
    let gear = id.starts_with('g');
    let number = id.strip_prefix(['a', 'g']).and_then(|n| n.parse().ok()).ok_or_else(gone)?;
    Ok((gear, number))
}

fn has(sent: &Fields, name: &str) -> bool {
    sent.0.iter().any(|(n, _)| n == name)
}

/// The value of a field that was sent, else what is there stays.
fn text(sent: &Fields, name: &str, most: usize, to: &mut String) -> Result<()> {
    if !has(sent, name) {
        return Ok(());
    }
    let value = sent.get(name);
    if value.chars().count() > most || value.chars().any(|c| c.is_control() && !(name == "note" && matches!(c, '\n' | '\r' | '\t'))) {
        return Err(refuse(
            format!("Ô \"{name}\" dài quá {most} ký tự hoặc có ký tự lạ."),
            format!("\"{name}\" is longer than {most} characters or has strange ones."),
        ));
    }
    *to = value.into();
    Ok(())
}

fn units(sent: &Fields, name: &str, to: &mut i64) -> Result<()> {
    if !has(sent, name) {
        return Ok(());
    }
    let value = sent.get(name);
    *to = match value.parse() {
        _ if value.is_empty() => 0,
        Ok(n) if (0..=100).contains(&n) => n,
        _ => return Err(refuse(format!("Ô \"{name}\" phải từ 0 đến 100."), format!("\"{name}\" is a number from 0 to 100."))),
    };
    Ok(())
}

fn change_more(db: &Connection, sent: &Fields, id: &str, m: &mut More) -> Result<()> {
    text(sent, "type", 20, &mut m.kind)?;
    if !m.kind.is_empty() && types::of(&m.kind).is_none() {
        return Err(refuse("Không có loại thiết bị này.", "There is no such type of device."));
    }
    text(sent, "maker", 80, &mut m.maker)?;
    text(sent, "model", 80, &mut m.model)?;
    text(sent, "serial", 80, &mut m.serial)?;
    text(sent, "port", 40, &mut m.port)?;
    units(sent, "height", &mut m.height)?;
    units(sent, "units", &mut m.units)?;
    text(sent, "virt", 10, &mut m.virt)?;
    if !["", "VMware", "Hyper-V", "Proxmox"].contains(&m.virt.as_str()) {
        return Err(refuse("Chỉ nhận VMware, Hyper-V hoặc Proxmox.", "Only VMware, Hyper-V or Proxmox."));
    }
    if has(sent, "host") {
        text(sent, "host", 24, &mut m.host)?;
        if !m.host.is_empty() && (m.host == id || device(db, &m.host)?.is_none()) {
            return Err(refuse("Máy chủ này không có.", "There is no such host."));
        }
    }
    Ok(())
}

fn gear_save(db: &Connection, now: i64, who: &str, sent: &Fields, id: Option<i64>) -> Result<String> {
    let (mut name, mut owner, mut note, mut m) = match id {
        Some(id) => db
            .query_row(&format!("SELECT name,owner,note,{MORE} FROM plan_gear WHERE id=?1 AND removed IS NULL"), [id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, more(r, 3)?))
            })
            .optional()?
            .ok_or_else(gone)?,
        None => (String::new(), String::new(), String::new(), More { kind: "other".into(), ..More::default() }),
    };
    let fields = |name: &String, owner: &String, note: &String, m: &More| {
        let mut all = vec![("name", name.clone()), ("owner", owner.clone()), ("note", note.clone())];
        all.extend(m.fields());
        all
    };
    let before = fields(&name, &owner, &note, &m);
    if !sent.get("address").is_empty() || !sent.get("parent").is_empty() {
        return Err(refuse(
            "Thiết bị không có địa chỉ thì không đo được. Muốn đo, hãy thêm thành thiết bị mới có địa chỉ.",
            "A device without an address is not measured and has no parent. To measure it, add it as a new device with an address.",
        ));
    }
    text(sent, "name", 120, &mut name)?;
    text(sent, "owner", 120, &mut owner)?;
    text(sent, "note", 2000, &mut note)?;
    change_more(db, sent, &id.map_or(String::new(), |n| format!("g{n}")), &mut m)?;
    if name.is_empty() {
        return Err(refuse("Thiếu tên.", "The name is missing."));
    }
    let same = id.is_some() && fold(&name) == fold(&before[0].1);
    if !same && named(db, id, &name)? {
        return Err(refuse(format!("Đã có thiết bị tên {name}."), format!("There is a device named {name} already.")));
    }
    let values = params![id, name, m.kind, m.maker, m.model, m.serial, m.height, m.units, m.host, m.virt, m.port, owner, note, now];
    db.execute(
        &format!(
            "INSERT INTO plan_gear(id,name,{MORE},owner,note,created) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)
             ON CONFLICT(id) DO UPDATE SET name=?2,type=?3,maker=?4,model=?5,serial=?6,height=?7,units=?8,host=?9,virt=?10,parent_port=?11,owner=?12,note=?13"
        ),
        values,
    )?;
    let number = id.unwrap_or_else(|| db.last_insert_rowid());
    let detail = if id.is_some() { changes(&before, &fields(&name, &owner, &note, &m)) } else { name.clone() };
    if !detail.is_empty() {
        db::audit(db, now, who, if id.is_some() { "device.change" } else { "device.add" }, &format!("gear:{number}"), &detail)?;
    }
    Ok(format!("g{number}"))
}

fn named(db: &Connection, but: Option<i64>, name: &str) -> Result<bool> {
    let name = fold(name);
    let mut query = db.prepare_cached("SELECT id,name FROM plan_gear WHERE removed IS NULL")?;
    let mut rows = query.query([])?;
    while let Some(r) = rows.next()? {
        if Some(r.get(0)?) != but && fold(r.get_ref(1)?.as_str()?) == name {
            return Ok(true);
        }
    }
    Ok(false)
}

struct Measured {
    name: String,
    address: String,
    owner: String,
    note: String,
}

fn taken(db: &Connection, but: Option<i64>, column: &str, value: &str) -> Result<bool> {
    let all: Vec<(i64, String)> = db
        .prepare(&format!("SELECT id,{column} FROM base_asset WHERE removed IS NULL"))?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let value = fold(value);
    Ok(all.iter().any(|(n, other)| Some(*n) != but && fold(other) == value))
}

/// A new measured device goes in the way a list of devices does.
fn park_new(db: &Connection, now: i64, who: &str, sent: &Fields) -> Result<i64> {
    let (name, address) = (sent.get("name"), sent.get("address"));
    asset::check(name, address)?;
    // The list would take one of these for the device that is there and change it.
    if taken(db, None, "name", name)? {
        return Err(refuse(format!("Đã có thiết bị tên {name}."), format!("There is a device named {name} already.")));
    }
    if taken(db, None, "address", address)? {
        return Err(refuse(format!("Đã có thiết bị ở địa chỉ {address}."), format!("There is a device at {address} already.")));
    }
    let optional = |field: &str| some(sent.get(field).to_string());
    let kind = types::of(sent.get("type")).unwrap_or(&types::TYPES[types::TYPES.len() - 1]);
    let row = park::Row {
        line: 1,
        name: name.into(),
        address: address.into(),
        site: optional("site"),
        zone: optional("area"),
        kind: Some(kind.name.into()),
        ..park::Row::default()
    };
    let out = park::take(db, now, who, park::List { rows: vec![row], ..park::List::default() })?;
    if let Some(left) = out.left.first() {
        return Err(refuse(left.why.0.clone(), left.why.1.clone()));
    }
    Ok(db.query_row("SELECT id FROM base_asset WHERE name=?1 AND removed IS NULL", [name], |r| r.get(0))?)
}

fn measured_save(db: &Connection, now: i64, who: &str, sent: &Fields, id: Option<i64>) -> Result<String> {
    let new = id.is_none();
    let id = match id {
        Some(id) => id,
        None => park_new(db, now, who, sent)?,
    };
    let d = db
        .query_row("SELECT name,address,owner,note FROM base_asset WHERE id=?1 AND removed IS NULL", [id], |r| {
            Ok(Measured { name: r.get(0)?, address: r.get(1)?, owner: r.get(2)?, note: r.get(3)? })
        })
        .optional()?
        .ok_or_else(gone)?;
    let (mut name, mut address, mut owner, mut note) = (d.name.clone(), d.address.clone(), d.owner.clone(), d.note.clone());
    text(sent, "name", 120, &mut name)?;
    text(sent, "address", 300, &mut address)?;
    text(sent, "owner", 120, &mut owner)?;
    text(sent, "note", 2000, &mut note)?;
    let base_changed = (&name, &address, &owner, &note) != (&d.name, &d.address, &d.owner, &d.note);
    if base_changed {
        asset::check(&name, &address)?;
        if fold(&name) != fold(&d.name) && taken(db, Some(id), "name", &name)? {
            return Err(refuse(format!("Đã có thiết bị tên {name}."), format!("There is a device named {name} already.")));
        }
        db.execute("UPDATE base_asset SET name=?2,address=?3,owner=?4,note=?5,version=version+1 WHERE id=?1", params![id, name, address, owner, note])?;
    }
    let rhythm = rhythm_save(db, id, sent)?;
    let mut m = db.query_row(&format!("SELECT {MORE} FROM plan_more WHERE asset=?1"), [id], |r| more(r, 0)).optional()?.unwrap_or_default();
    let before = m.clone();
    change_more(db, sent, &format!("a{id}"), &mut m)?;
    db.execute(
        &format!(
            "INSERT INTO plan_more(asset,{MORE}) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
             ON CONFLICT(asset) DO UPDATE SET type=?2,maker=?3,model=?4,serial=?5,height=?6,units=?7,host=?8,virt=?9,parent_port=?10"
        ),
        params![id, m.kind, m.maker, m.model, m.serial, m.height, m.units, m.host, m.virt, m.port],
    )?;
    let behind = |db: &Connection| -> Result<String> {
        let front: Option<i64> = db.query_row("SELECT behind FROM base_asset WHERE id=?1", [id], |r| r.get(0))?;
        Ok(front.map_or(String::new(), |n| format!("a{n}")))
    };
    let front_before = behind(db)?;
    // The one in front is kept by the base alone.
    if has(sent, "parent") {
        let front = match sent.get("parent") {
            "" => None,
            p => match split(p)? {
                (false, n) => Some(n),
                _ => return Err(refuse("Thiết bị phía trước phải là thiết bị được đo.", "The parent has to be a measured device.")),
            },
        };
        asset::set_behind(db, id, front)?;
    }
    let (mut old, mut kept) = rhythm;
    old.extend([("name", d.name), ("address", d.address), ("owner", d.owner), ("note", d.note), ("parent", front_before)]);
    old.extend(before.fields());
    kept.extend([("name", name), ("address", address), ("owner", owner), ("note", note), ("parent", behind(db)?)]);
    kept.extend(m.fields());
    let detail = changes(&old, &kept);
    // A new one stands in the log as added already.
    if !new && !detail.is_empty() {
        db::audit(db, now, who, "device.change", &format!("device:{id}"), &detail)?;
    }
    Ok(format!("a{id}"))
}

type Named = Vec<(&'static str, String)>;

/// How often a device is measured and whether it is critical; the values before and after.
fn rhythm_save(db: &Connection, id: i64, sent: &Fields) -> Result<(Named, Named)> {
    let (was, serious): (Option<i64>, bool) = db.query_row("SELECT every,critical FROM base_asset WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let (mut every, mut critical) = (was, serious);
    if has(sent, "every") {
        every = match sent.get("every") {
            "" => None,
            n => match n.parse() {
                Ok(n) if (10..=86400).contains(&n) => Some(n),
                _ => return Err(refuse("Đo mỗi 10 đến 86400 giây.", "Check every 10 to 86400 seconds.")),
            },
        };
    }
    if has(sent, "critical") {
        critical = !sent.get("critical").is_empty();
    }
    if (every, critical) != (was, serious) {
        db.execute("UPDATE base_asset SET every=?2,critical=?3,version=version+1 WHERE id=?1", params![id, every, critical])?;
    }
    let named = |every: Option<i64>, critical: bool| vec![("every", every.map_or(String::new(), |n| n.to_string())), ("critical", critical.to_string())];
    Ok((named(was, serious), named(every, critical)))
}

/// The value of a field as the page writes it.
fn word(value: &Value) -> String {
    match value {
        Value::Null | Value::Bool(false) => String::new(),
        Value::Bool(true) => "1".into(),
        Value::String(text) => text.clone(),
        other if other.as_i64() == Some(0) => String::new(),
        other => other.to_string(),
    }
}

/// Every field that is changed comes with what the page had read, as `was-name`. When somebody else changed it since,
/// nothing is written over it.
fn unchanged(db: &Connection, sent: &Fields, id: &str) -> Result<()> {
    if !sent.0.iter().any(|(n, _)| n.starts_with("was-")) {
        return Ok(());
    }
    let Some(there) = one(db, id)? else { return Err(gone()) };
    for (name, was) in &sent.0 {
        let Some(name) = name.strip_prefix("was-") else { continue };
        let now = word(&there[name]);
        if now != *was && now != sent.get(name) {
            return Err(refuse(
                format!("Người khác vừa sửa ô \"{name}\" của thiết bị này. Hãy tải lại trang rồi sửa."),
                format!("Somebody else changed \"{name}\" of this device. Load the page again, then change it."),
            ));
        }
    }
    Ok(())
}

/// One device as the page reads it.
pub fn one(db: &Connection, id: &str) -> Result<Option<Value>> {
    Ok(device(db, id)?.map(|d| json!(d)))
}

/// Without `id` a new device: measured when it has an address, gear when it has none. Run inside one transaction.
pub fn save(db: &Connection, now: i64, who: &str, sent: &Fields) -> Result<String> {
    if !sent.get("id").is_empty() {
        unchanged(db, sent, sent.get("id"))?;
    }
    match sent.get("id") {
        "" if sent.get("address").is_empty() => gear_save(db, now, who, sent, None),
        "" => measured_save(db, now, who, sent, None),
        id => match split(id)? {
            (true, n) => gear_save(db, now, who, sent, Some(n)),
            (false, n) => measured_save(db, now, who, sent, Some(n)),
        },
    }
}

pub fn remove(db: &Connection, now: i64, who: &str, id: &str) -> Result<()> {
    let (gear, n) = split(id)?;
    let table = if gear { "plan_gear" } else { "base_asset" };
    let name: String = db.query_row(&format!("SELECT name FROM {table} WHERE id=?1 AND removed IS NULL"), [n], |r| r.get(0)).optional()?.ok_or_else(gone)?;
    if !gear {
        db.execute("UPDATE base_asset SET behind=NULL,version=version+1 WHERE behind=?1", [n])?;
        db.execute("UPDATE base_asset SET version=version+1 WHERE id=?1", [n])?;
    }
    db.execute(&format!("UPDATE {table} SET removed=?2 WHERE id=?1"), params![n, now])?;
    db::audit(db, now, who, "device.out", &format!("{}:{n}", if gear { "gear" } else { "device" }), &name)?;
    Ok(())
}

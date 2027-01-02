//! The rows: writing, removing, and the references that lead nowhere.

use crate::{
    devices::Devices,
    kinds::{self, Field, KINDS, Kind, Type},
    value,
};
use base::{
    Result, db,
    desk::Visit,
    refuse,
    rusqlite::{Connection, OptionalExtension, params},
    say, serde_json,
    user::Role,
};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The key of a column and what is stored in it. An empty column is not there.
pub(crate) type Values = BTreeMap<String, String>;

pub(crate) struct Row {
    pub id: i64,
    pub kind: &'static Kind,
    pub code: String,
    pub values: Values,
    pub created: i64,
    pub changed: i64,
}

impl Row {
    pub fn get(&self, key: &str) -> &str {
        self.values.get(key).map_or("", String::as_str)
    }

    /// The devices this row is about, each once.
    pub fn devices(&self, devices: &Devices) -> Vec<i64> {
        devices_of(self.kind, &self.values, devices)
    }
}

fn devices_of(kind: &Kind, values: &Values, devices: &Devices) -> Vec<i64> {
    let named = kind.fields.iter().filter(|f| matches!(f.kind, Type::Device));
    let mut out: Vec<i64> = named.filter_map(|f| devices.resolve_field(kind, f, values.get(f.key).map_or("", String::as_str))).collect();
    out.dedup();
    out
}

impl Devices {
    fn resolve_field(&self, kind: &Kind, field: &Field, stored: &str) -> Option<i64> {
        match stored {
            "" => None,
            // The row of a device cannot name its device by its own code.
            _ if kind.id == "device" && field.key == "name" => self.direct(stored),
            _ => self.resolve(stored),
        }
    }
}

const SELECT: &str = "SELECT id,kind,code,data,created,changed FROM register_row WHERE removed IS NULL";

fn read(r: &base::rusqlite::Row) -> base::rusqlite::Result<(i64, String, String, String, i64, i64)> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
}

/// A row of a kind that this program does not know is left out.
fn made((id, kind, code, data, created, changed): (i64, String, String, String, i64, i64)) -> Result<Option<Row>> {
    let Some(kind) = KINDS.iter().find(|k| k.id == kind) else { return Ok(None) };
    Ok(Some(Row { id, kind, code, values: serde_json::from_str(&data)?, created, changed }))
}

/// The rows that are not removed, of one kind or of all, by code.
pub(crate) fn rows(db: &Connection, of: Option<&Kind>) -> Result<Vec<Row>> {
    let found: Vec<_> = db
        .prepare_cached(&format!("{SELECT} AND (?1 IS NULL OR kind=?1) ORDER BY kind,key"))?
        .query_map([of.map(|k| k.id)], read)?
        .collect::<std::result::Result<_, _>>()?;
    found.into_iter().filter_map(|x| made(x).transpose()).collect()
}

pub(crate) fn one(db: &Connection, id: i64) -> Result<Option<Row>> {
    let found = db.prepare_cached(&format!("{SELECT} AND id=?1"))?.query_row([id], read).optional()?;
    Ok(found.map(made).transpose()?.flatten())
}

/// All of `work` or nothing, inside a transaction of the caller or without one.
pub(crate) fn together<T>(db: &Connection, work: impl FnOnce() -> Result<T>) -> Result<T> {
    db.execute_batch("SAVEPOINT register")?;
    let done = work().and_then(|out| {
        db.execute_batch("RELEASE register")?;
        Ok(out)
    });
    if done.is_err() {
        db.execute_batch("ROLLBACK TO register; RELEASE register")?;
    }
    done
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Put {
    Added,
    Changed,
    Same,
}

/// For the importer. `kind` is the id or the name of the sheet, `values` are given by Vietnamese head. An empty value
/// keeps what is there. A refusal names the column. References are not checked here: see [`loose`].
pub fn put(db: &Connection, now: i64, who: &str, kind: &str, code: &str, values: &[(&str, &str)]) -> Result<Put> {
    Many::load(db)?.put(db, now, who, kind, code, values)
}

/// What a row is checked against, read once for many rows: for one transaction in which no device changes.
pub struct Many {
    devices: Devices,
    /// Per kind: the rows of each device, as key and code.
    held: HashMap<&'static str, HashMap<i64, Vec<(String, String)>>>,
    /// How many rows were written; a caller who takes some back loads anew.
    pub wrote: usize,
}

impl Many {
    pub fn load(db: &Connection) -> Result<Many> {
        Ok(Many { devices: Devices::load(db)?, held: HashMap::new(), wrote: 0 })
    }

    /// The row of `kind` with another code that is about this device.
    fn other(&mut self, db: &Connection, kind: &'static Kind, device: i64, key: &str) -> Result<Option<String>> {
        if !self.held.contains_key(kind.id) {
            let mut held: HashMap<i64, Vec<(String, String)>> = HashMap::new();
            for row in rows(db, Some(kind))? {
                for of in row.devices(&self.devices) {
                    held.entry(of).or_default().push((row.code.to_lowercase(), row.code.clone()));
                }
            }
            self.held.insert(kind.id, held);
        }
        Ok(self.held[kind.id].get(&device).and_then(|all| all.iter().find(|(k, _)| k != key)).map(|(_, code)| code.clone()))
    }

    fn written(&mut self, kind: &'static Kind, code: &str, before: Option<&Values>, after: &Values) {
        self.wrote += 1;
        let key = code.to_lowercase();
        if kind.id == "device" {
            self.devices.code(key.clone(), after.get("name").cloned().unwrap_or_default());
            // The rows of the other kinds may name their devices by this code.
            self.held.retain(|k, _| *k == kind.id);
        }
        let Some(held) = self.held.get_mut(kind.id) else { return };
        for of in before.map(|b| devices_of(kind, b, &self.devices)).unwrap_or_default() {
            if let Some(all) = held.get_mut(&of) {
                all.retain(|(k, _)| *k != key);
            }
        }
        for of in devices_of(kind, after, &self.devices) {
            held.entry(of).or_default().push((key.clone(), code.to_string()));
        }
    }

    /// As [`put`].
    pub fn put(&mut self, db: &Connection, now: i64, who: &str, kind: &str, code: &str, values: &[(&str, &str)]) -> Result<Put> {
        let kind = kinds::kind(kind).ok_or_else(|| refuse(format!("Không có loại \"{kind}\"."), format!("There is no kind \"{kind}\".")))?;
        let mut sent: Vec<(&Field, &str)> = Vec::new();
        for &(head, wrote) in values {
            let head = head.trim();
            if head == kind.code && kind.field("device").is_none() {
                let other = wrote.trim();
                if !other.is_empty() && other.to_lowercase() != code.trim().to_lowercase() {
                    return Err(refuse(format!("{head}: khác với mã của dòng."), format!("{head}: differs from the code of the row.")));
                }
                continue;
            }
            let field =
                kind.fields.iter().find(|f| f.vi == head).ok_or_else(|| {
                    refuse(format!("{head}: sổ không có cột này ở {}.", kind.vi), format!("{head}: {} has no such column in the register.", kind.en))
                })?;
            if sent.iter().any(|(f, _)| f.key == field.key) {
                return Err(refuse(format!("{head}: cột bị ghi hai lần."), format!("{head}: the column is given twice.")));
            }
            sent.push((field, wrote));
        }
        Ok(save(db, self, now, who, kind, code, &sent, true)?.1)
    }
}

pub(crate) fn clean_code(code: &str) -> Result<String> {
    let code = code.split_whitespace().collect::<Vec<_>>().join(" ");
    if code.is_empty() {
        return Err(refuse("Mã: hãy điền mã.", "Code: fill in a code."));
    }
    if code.chars().count() > 100 || code.starts_with('#') || code.chars().any(char::is_control) {
        return Err(refuse("Mã: tối đa 100 chữ và không bắt đầu bằng dấu #.", "Code: at most 100 characters and not beginning with #."));
    }
    Ok(code)
}

/// The id of the row and what happened. With `keeps`, an empty value leaves the column as it is; else it empties it.
pub(crate) fn save(
    db: &Connection,
    many: &mut Many,
    now: i64,
    who: &str,
    kind: &'static Kind,
    code: &str,
    sent: &[(&Field, &str)],
    keeps: bool,
) -> Result<(i64, Put)> {
    let code = clean_code(code)?;
    together(db, || {
        let found: Option<(i64, String, String, Option<i64>)> = db
            .prepare_cached("SELECT id,code,data,removed FROM register_row WHERE kind=?1 AND key=?2")?
            .query_row(params![kind.id, code.to_lowercase()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .optional()?;
        // What was removed counts as not there: nothing of it comes back unsaid.
        let before: Option<Values> = match &found {
            Some((_, _, data, None)) => Some(serde_json::from_str(data)?),
            _ => None,
        };
        let mut values = before.clone().unwrap_or_default();
        for (field, wrote) in sent {
            if !wrote.trim().is_empty() {
                values.insert(field.key.into(), value::stored(db, &many.devices, kind, field, wrote)?);
            } else if !keeps {
                values.remove(field.key);
            }
        }
        // A sheet of one kind of device names its rows with the code of the device.
        if let Some(field) = kind.field("device") {
            if !values.contains_key(field.key) {
                values.insert(field.key.into(), value::stored(db, &many.devices, kind, field, &code)?);
            }
            if let (Some(a), Some(b)) = (many.devices.resolve(&values[field.key]), many.devices.resolve(&code))
                && a != b
            {
                return Err(refuse(format!("{}: không khớp với mã của dòng.", field.vi), format!("{}: does not fit the code of the row.", field.en)));
            }
        }
        if let Some(f) = kind.fields.iter().find(|f| f.need && !values.contains_key(f.key)) {
            return Err(refuse(format!("{}: hãy điền cột này.", f.vi), format!("{}: fill in this column.", f.en)));
        }
        let main = kind.fields.iter().find(|f| matches!(f.kind, Type::Device));
        let device = main.and_then(|f| many.devices.resolve_field(kind, f, values.get(f.key).map_or("", String::as_str)));
        // One row for a device.
        if let (true, Some(device), Some(field)) = (kind.of_device() || kind.id == "device", device, main)
            && let Some(other) = many.other(db, kind, device, &code.to_lowercase())?
        {
            return Err(refuse(
                format!("{}: thiết bị này đã có dòng {other}. Hãy dùng mã {other}.", field.vi),
                format!("{}: this device has the row {other} already. Use the code {other}.", field.en),
            ));
        }
        if before.as_ref() == Some(&values) {
            return Ok((found.map_or(0, |f| f.0), Put::Same));
        }
        let data = serde_json::to_string(&values)?;
        let (id, action, put) = match (&found, &before) {
            (Some((id, ..)), Some(_)) => {
                db.execute("UPDATE register_row SET data=?2,device=?3,changed=?4 WHERE id=?1", params![id, data, device, now])?;
                (*id, "register.change", Put::Changed)
            }
            (Some((id, ..)), None) => {
                db.execute(
                    "UPDATE register_row SET code=?2,data=?3,device=?4,created=?5,changed=?5,removed=NULL WHERE id=?1",
                    params![id, code, data, device, now],
                )?;
                (*id, "register.back", Put::Added)
            }
            (None, _) => {
                db.execute(
                    "INSERT INTO register_row(kind,key,code,data,device,created,changed) VALUES(?1,?2,?3,?4,?5,?6,?6)",
                    params![kind.id, code.to_lowercase(), code, data, device, now],
                )?;
                (db.last_insert_rowid(), "register.add", Put::Added)
            }
        };
        db::audit(db, now, who, action, &format!("register:{id}"), &detail(kind, &many.devices, &code, before.as_ref(), &values))?;
        many.written(kind, &code, before.as_ref(), &values);
        Ok((id, put))
    })
}

/// How a person is reached: for those who work with the register, and never in the log, which everybody may read.
fn private(kind: &Kind, key: &str) -> bool {
    kind.id == "person" && matches!(key, "email" | "phone")
}

impl Row {
    /// Takes out what this visitor may not see.
    pub fn hide(&mut self, v: &Visit) {
        if !v.may(Role::Operator) {
            let hidden = say!(v, "(ẩn)", "(hidden)");
            self.values.iter_mut().filter(|(key, _)| private(self.kind, key)).for_each(|(_, value)| value.clone_from(&hidden));
        }
    }
}

/// The rows as this visitor may see them.
pub(crate) fn seen(v: &Visit, kind: Option<&Kind>) -> Result<Vec<Row>> {
    let mut all = rows(v.db, kind)?;
    all.iter_mut().for_each(|r| r.hide(v));
    Ok(all)
}

/// The kind, the code and, for a change, what each column was and is.
fn detail(kind: &Kind, devices: &Devices, code: &str, before: Option<&Values>, after: &Values) -> String {
    let mut out = format!("{} {code}", kind.vi);
    if let Some(before) = before {
        let show = |v: Option<&String>| v.map_or("—".to_string(), |v| devices.show(base::Lang::Vi, v));
        let changes: Vec<String> = kind
            .fields
            .iter()
            .filter(|f| before.get(f.key) != after.get(f.key))
            .map(|f| match private(kind, f.key) {
                true => format!("{}: đã đổi", f.vi),
                false => format!("{}: {} → {}", f.vi, show(before.get(f.key)), show(after.get(f.key))),
            })
            .collect();
        out = format!("{out}: {}", changes.join("; "));
    }
    out.chars().take(1000).collect()
}

/// The device of a row is kept beside it; it can become known after the row was written.
pub(crate) fn rehang(db: &Connection) -> Result<()> {
    let devices = Devices::load(db)?;
    for row in rows(db, None)? {
        if row.kind.fields.iter().any(|f| matches!(f.kind, Type::Device)) {
            db.execute("UPDATE register_row SET device=?2 WHERE id=?1 AND device IS NOT ?2", params![row.id, row.devices(&devices).first()])?;
        }
    }
    Ok(())
}

/// A mark; the row, its history and its restore tests stay.
pub(crate) fn remove(db: &Connection, now: i64, who: &str, id: i64) -> Result<&'static Kind> {
    together(db, || {
        let row = one(db, id)?.ok_or_else(gone)?;
        db.execute("UPDATE register_row SET removed=?2,changed=?2 WHERE id=?1", params![id, now])?;
        db::audit(db, now, who, "register.remove", &format!("register:{id}"), &format!("{} {}", row.kind.vi, row.code))?;
        Ok(row.kind)
    })
}

pub(crate) fn gone() -> base::Error {
    refuse("Dòng này không còn nữa.", "This row is no longer there.")
}

/// A reference to something that is not there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loose {
    /// The id of the kind.
    pub kind: &'static str,
    pub code: String,
    /// The Vietnamese head of the column.
    pub head: &'static str,
    pub value: String,
}

/// For a warning after an import.
pub fn loose(db: &Connection) -> Result<Vec<Loose>> {
    let devices = Devices::load(db)?;
    let all = rows(db, None)?;
    let there: HashSet<(&str, String)> = all.iter().map(|r| (r.kind.id, r.code.to_lowercase())).collect();
    let mut out = Vec::new();
    for row in &all {
        for field in row.kind.fields {
            let stored = row.get(field.key);
            let found = match field.kind {
                _ if stored.is_empty() => true,
                Type::Ref(to) => there.contains(&(to, stored.to_lowercase())),
                Type::Device => devices.resolve_field(row.kind, field, stored).and_then(|id| devices.get(id)).is_some_and(|d| d.live),
                _ => true,
            };
            if !found {
                out.push(Loose { kind: row.kind.id, code: row.code.clone(), head: field.vi, value: devices.show(base::Lang::Vi, stored) });
            }
        }
    }
    Ok(out)
}

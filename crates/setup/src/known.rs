//! The devices of the plan, read once for many rows and found by id, name and address.

use crate::book::{DEVICES, RACKS};
use crate::run::{Run, same_name};
use base::{
    Result,
    desk::refuse,
    rusqlite::{Connection, OptionalExtension},
    text::fold,
};
use plan::{Device, Spec};
use std::collections::HashMap;

pub(crate) struct Known {
    all: Vec<Device>,
    id: HashMap<String, usize>,
    /// Without marks and capitals. A name that was changed meanwhile may still lead here, so each one found is looked at.
    name: HashMap<String, Vec<usize>>,
    address: HashMap<String, Vec<usize>>,
    /// What the plan module needs of them to check the places.
    pub specs: HashMap<String, Spec>,
    /// How many were read again after a write.
    pub wrote: usize,
}

impl Known {
    pub fn load(db: &Connection) -> Result<Known> {
        let all = plan::all(db)?;
        let mut out = Known { specs: plan::specs(&all), all: Vec::new(), id: HashMap::new(), name: HashMap::new(), address: HashMap::new(), wrote: 0 };
        for device in all {
            out.put(device);
        }
        Ok(out)
    }

    fn put(&mut self, device: Device) {
        let at = match self.id.get(&device.id) {
            Some(&at) => at,
            None => self.all.len(),
        };
        self.id.insert(device.id.clone(), at);
        self.name.entry(fold(&device.name)).or_default().push(at);
        self.address.entry(device.address.to_ascii_lowercase()).or_default().push(at);
        if at < self.all.len() {
            self.all[at] = device;
        } else {
            self.all.push(device);
        }
    }

    /// Reads one device again, after it was written.
    pub fn read(&mut self, db: &Connection, id: &str) -> Result<()> {
        self.wrote += 1;
        if let Some(device) = plan::device(db, id)? {
            self.specs.extend(plan::specs(std::slice::from_ref(&device)));
            self.put(device);
        }
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&Device> {
        self.id.get(id).map(|&at| &self.all[at])
    }

    pub fn named<'k>(&'k self, name: &'k str) -> impl Iterator<Item = &'k Device> {
        self.name.get(&fold(name)).into_iter().flatten().map(|&at| &self.all[at]).filter(move |d| same_name(&d.name, name))
    }

    pub fn at<'k>(&'k self, address: &'k str) -> impl Iterator<Item = &'k Device> {
        let found = if address.is_empty() { None } else { self.address.get(&address.to_ascii_lowercase()) };
        found.into_iter().flatten().map(|&at| &self.all[at]).filter(move |d| d.address.eq_ignore_ascii_case(address))
    }

    /// Another device than `id` has this name.
    fn holder(&self, id: &str, name: &str) -> Option<&Device> {
        self.name.get(&fold(name)).into_iter().flatten().map(|&at| &self.all[at]).find(|d| d.id != id && fold(&d.name) == fold(name))
    }
}

/// A device gets a new name. When another one has it, somebody changed the codes of the file, or swaps the names of two devices:
/// says which, and what to do about it.
pub(crate) fn name_free(run: &Run, id: &str, name: &str) -> Result<()> {
    let Some(other) = run.known.holder(id, name) else { return Ok(()) };
    let code: Option<String> =
        run.v.db.query_row("SELECT code FROM setup_code WHERE sheet IN (?1,?2) AND value=?3", [DEVICES, RACKS, &other.id], |r| r.get(0)).optional()?;
    Err(match code {
        Some(code) => refuse(
            format!(
                "Tên: thiết bị có mã {code} đang mang tên {name}. Nếu mã trong tệp đã bị đổi hoặc tráo, hãy ghi lại mã cũ. Nếu muốn đổi tên hai thiết bị cho nhau: nhập một lần với tên tạm, rồi nhập lại với tên đúng."
            ),
            format!(
                "Tên: the device with the code {code} has the name {name}. If codes in the file were changed or swapped, write the old codes again. To swap the names of two devices: import once with a name for the time between, then again with the right names."
            ),
        ),
        None => refuse(
            format!("Tên: một thiết bị khác đang mang tên {name}. Hãy chọn tên khác, hoặc đổi tên thiết bị kia trước."),
            format!("Tên: another device has the name {name}. Choose another name, or rename that device first."),
        ),
    })
}

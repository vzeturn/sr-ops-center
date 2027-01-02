//! Every date that somebody has to act before: when it is due, and the one fault that says so.

use crate::{
    devices::Devices,
    restore,
    store::{self, Row},
};
use base::{
    Result, db, json, refuse,
    rusqlite::{Connection, OptionalExtension, TransactionBehavior, params},
    text,
};
use chrono::{Days, Months, NaiveDate};
use std::collections::HashMap;

pub(crate) const DAYS: &str = "register.days";
pub(crate) const RESTORE_DAYS: &str = "register.restore-days";
pub(crate) const USUAL_DAYS: i64 = 30;
pub(crate) const USUAL_RESTORE_DAYS: i64 = 180;

pub(crate) struct Due {
    pub row: Row,
    /// "end", "warranty", "battery" or "restore".
    pub what: &'static str,
    pub due: String,
    /// Days from today; negative when it is over.
    pub left: i64,
    /// So many days before it is told.
    pub lead: i64,
    pub who: String,
    pub title: String,
    pub device: Option<i64>,
    /// A person set the reminder of this date aside.
    pub aside: bool,
}

/// The name of the date and what to do first, each in Vietnamese and English.
pub(crate) fn words(what: &str) -> ((&'static str, &'static str), (&'static str, &'static str)) {
    match what {
        "warranty" => (("hết bảo hành", "warranty ends"), ("Gia hạn bảo hành hoặc tính thay máy.", "Extend the warranty or plan a new device.")),
        "battery" => (("đến hạn thay pin", "battery to be changed"), ("Thay pin, rồi ghi ngày thay pin.", "Change the battery, then write down the day.")),
        "restore" => (("đến hạn thử khôi phục", "restore test due"), ("Khôi phục thử và ghi lại kết quả.", "Try a restore and write down the result.")),
        _ => (("hết hạn", "expires"), ("Gia hạn hoặc thay, rồi sửa ngày trong Sổ hạ tầng.", "Renew or replace, then change the date in the register.")),
    }
}

impl Due {
    fn name(&self) -> String {
        let code = &self.row.code;
        if self.title.is_empty() || self.title == *code { code.clone() } else { format!("{code} ({})", self.title) }
    }
}

fn parse(day: &str) -> Option<NaiveDate> {
    day.parse().ok()
}

/// All deadlines of the rows that are there, the earliest first.
pub(crate) fn all(db: &Connection, now: i64) -> Result<Vec<Due>> {
    let days: i64 = db::setting_or(db, DAYS, USUAL_DAYS)?;
    let restore_days: u64 = db::setting_or(db, RESTORE_DAYS, USUAL_RESTORE_DAYS as u64)?;
    let devices = Devices::load(db)?;
    let rows = store::rows(db, None)?;
    let people: HashMap<String, String> = rows.iter().filter(|r| r.kind.id == "person").map(|r| (r.code.to_lowercase(), r.get("name").to_string())).collect();
    let tested = restore::newest(db)?;
    let aside: Vec<(i64, String, String)> = db
        .prepare_cached("SELECT row,what,due FROM register_alarm WHERE aside=1")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<std::result::Result<_, _>>()?;
    let mut out = Vec::new();
    for row in rows {
        let (what, day) = match row.kind.id {
            "contract" => ("end", parse(row.get("to"))),
            "licence" => ("end", parse(row.get("until"))),
            "domain" | "certificate" => ("end", parse(row.get("expiry"))),
            "device" => ("warranty", parse(row.get("warranty"))),
            "ups" => {
                let life: Option<u32> = row.get("life").parse().ok();
                ("battery", parse(row.get("battery")).zip(life).and_then(|(d, years)| d.checked_add_months(Months::new(12 * years))))
            }
            // Without a test the days count from what the workbook says, or from when the backup was written down.
            "backup" => {
                let after = |day: Option<NaiveDate>| day.and_then(|d| d.checked_add_days(Days::new(restore_days)));
                let day = match tested.get(&row.id) {
                    Some((day, true)) => after(parse(day)),
                    // A restore that did not work is to be tried again now.
                    Some((day, false)) => parse(day),
                    None => after(parse(row.get("tried")).or_else(|| parse(&text::day(row.created)))),
                };
                ("restore", day)
            }
            _ => continue,
        };
        let Some(due) = day.map(|d| d.to_string()) else { continue };
        let Some(left) = text::days_until(now, &due) else { continue };
        let device = matches!(what, "warranty" | "battery").then(|| row.devices(&devices).first().copied()).flatten();
        let found = device.and_then(|id| devices.get(id));
        // A device that was taken out needs no new battery and no warranty.
        if found.is_some_and(|d| !d.live) {
            continue;
        }
        let owner = row.get("owner");
        let who = match found {
            Some(d) => d.owner.clone(),
            None => people.get(&owner.to_lowercase()).cloned().unwrap_or_else(|| owner.to_string()),
        };
        let title = row.kind.field(row.kind.title).map_or(String::new(), |f| devices.show(base::Lang::Vi, row.get(f.key)));
        let lead = row.get("remind").parse().unwrap_or(days);
        let aside = aside.iter().any(|a| a.0 == row.id && a.1 == what && a.2 == due);
        out.push(Due { what, due, left, lead, who, title, device, aside, row });
    }
    out.sort_by(|a, b| (&a.due, &a.row.code).cmp(&(&b.due, &b.row.code)));
    Ok(out)
}

fn end(db: &Connection, now: i64, fault: &str) -> Result<()> {
    db::event(db, now, "fault.ended", fault, &json!({"ended": now, "back": 0, "aside": 0}))
}

fn begin(db: &Connection, now: i64, d: &Due) -> Result<String> {
    let fault = format!("register:{}:{}:{}:{now}", d.row.id, d.what, d.due);
    let (name, first) = words(d.what);
    let (row, due) = (d.name(), &d.due);
    let what = [format!("{} {row}: {} {due}", d.row.kind.vi, name.0), format!("{} {row}: {} {due}", d.row.kind.en, name.1)];
    let assets: Vec<i64> = d.device.into_iter().collect();
    let data = json!({"began": now, "place": "", "major": false, "everything": false, "low": true,
        "devices": assets.len(), "assets": assets, "what": what, "first": [first.0, first.1]});
    db::event(db, now, "fault.began", &fault, &data)?;
    Ok(fault)
}

/// Tells each deadline once when its day to remind has come, and ends what is over with: the date was moved, the row
/// removed, or the number of days lowered.
pub(crate) fn tick(db: &mut Connection, now: i64) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    store::rehang(&tx)?;
    let dues = all(&tx, now)?;
    let told: Vec<(i64, String, String, Option<String>, bool)> = tx
        .prepare_cached("SELECT row,what,due,fault,aside FROM register_alarm")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .collect::<std::result::Result<_, _>>()?;
    let mut kept = Vec::new();
    for (row, what, due, fault, aside) in told {
        if dues.iter().any(|d| d.row.id == row && d.what == what && d.due == due && (aside || d.left <= d.lead)) {
            kept.push((row, what));
            continue;
        }
        if let Some(fault) = fault {
            end(&tx, now, &fault)?;
        }
        tx.execute("DELETE FROM register_alarm WHERE row=?1 AND what=?2", params![row, what])?;
    }
    for d in dues.iter().filter(|d| d.left <= d.lead && !kept.iter().any(|k| k.0 == d.row.id && k.1 == d.what)) {
        let fault = begin(&tx, now, d)?;
        tx.execute("INSERT INTO register_alarm(row,what,due,fault) VALUES(?1,?2,?3,?4)", params![d.row.id, d.what, d.due, fault])?;
    }
    Ok(tx.commit()?)
}

/// A person says: no more reminder for this date. A new date is told again.
pub(crate) fn set_aside(db: &Connection, now: i64, who: &str, row: i64, what: &str, due: &str) -> Result<()> {
    store::together(db, || {
        let all = all(db, now)?;
        let d = all.iter().find(|d| d.row.id == row && d.what == what).ok_or_else(store::gone)?;
        if d.due != due {
            return Err(refuse("Ngày đã được đổi. Hãy mở lại trang.", "The date has been changed. Open the page again."));
        }
        if d.aside {
            return Ok(());
        }
        let fault: Option<String> =
            db.query_row("SELECT fault FROM register_alarm WHERE row=?1 AND what=?2", params![row, what], |r| r.get(0)).optional()?.flatten();
        if let Some(fault) = fault {
            end(db, now, &fault)?;
        }
        db.execute(
            "INSERT INTO register_alarm(row,what,due,aside) VALUES(?1,?2,?3,1)
             ON CONFLICT(row,what) DO UPDATE SET due=excluded.due,fault=NULL,aside=1",
            params![row, what, due],
        )?;
        db::audit(db, now, who, "register.aside", &format!("register:{row}"), &format!("{} {}: {due}", d.row.kind.vi, d.row.code))
    })
}

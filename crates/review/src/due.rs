//! What needs a person now: a review that is due, new members of high groups, machines over their days. Each is a fault,
//! ended when it no longer holds.

use crate::{
    patches::{self, State},
    rights,
};
use base::{
    DAY, Result, asset, db, json,
    rusqlite::{Connection, OptionalExtension, TransactionBehavior, params},
};

/// Days between two reviews of the rights.
pub const DAYS: &str = "review.days";
pub const USUAL_DAYS: i64 = 90;

/// When the next review has to be closed: so many days after the last one, or after the first list. None without a list.
pub fn due_at(db: &Connection) -> Result<Option<i64>> {
    let since: Option<i64> = db.query_row("SELECT coalesce((SELECT max(closed) FROM review_run),(SELECT min(at) FROM review_list))", [], |r| r.get(0))?;
    let days = db::setting_or(db, DAYS, USUAL_DAYS)?;
    Ok(since.map(|at| at + days * DAY))
}

#[allow(clippy::too_many_arguments)]
pub fn begin(db: &Connection, now: i64, kind: &str, about: &str, part: &str, what: [String; 2], first: [&str; 2], assets: &[i64], low: bool) -> Result<()> {
    let fault = format!("review:{kind}:{part}:{now}");
    db.execute("INSERT OR IGNORE INTO review_alarm(fault,kind,about) VALUES(?1,?2,?3)", params![fault, kind, about])?;
    let data = json!({"began": now, "place": "", "major": false, "everything": false, "low": low,
        "devices": assets.len(), "assets": assets, "what": what, "first": first});
    db::event(db, now, "fault.began", &fault, &data)
}

fn end(db: &Connection, now: i64, fault: &str, back: bool) -> Result<()> {
    db.execute("DELETE FROM review_alarm WHERE fault=?1", [fault])?;
    db::event(db, now, "fault.ended", fault, &json!({"ended": now, "back": i64::from(back), "aside": i64::from(!back)}))
}

/// The open faults of one kind: the fault and what it is about.
pub fn alarms(db: &Connection, kind: &str) -> Result<Vec<(String, String)>> {
    Ok(db
        .prepare_cached("SELECT fault,about FROM review_alarm WHERE kind=?1")?
        .query_map([kind], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<std::result::Result<_, _>>()?)
}

/// A closed review has answered every member, so also the new ones.
pub fn end_new(db: &Connection, now: i64) -> Result<()> {
    for (fault, _) in alarms(db, "new")? {
        end(db, now, &fault, true)?;
    }
    Ok(())
}

/// Brings the faults in line with what is true; the caller holds one transaction.
pub fn settle(db: &Connection, now: i64) -> Result<()> {
    overdue(db, now)?;
    let members = rights::current(db)?;
    for (fault, about) in alarms(db, "new")? {
        if !about.split('\n').any(|key| members.contains_key(key)) {
            end(db, now, &fault, true)?;
        }
    }
    patches_over(db, now)
}

fn overdue(db: &Connection, now: i64) -> Result<()> {
    let due = due_at(db)?.is_some_and(|at| now >= at);
    let open: Option<String> = db.query_row("SELECT fault FROM review_alarm WHERE kind='overdue'", [], |r| r.get(0)).optional()?;
    match (due, open) {
        (true, None) => {
            let what = ["Đến hạn rà soát quyền cao".into(), "The review of high rights is due".into()];
            let first =
                ["Lấy danh sách mới, mở đợt rà soát, trả lời từng dòng rồi đóng.", "Take in a new list, open a review, answer every line and close it."];
            begin(db, now, "overdue", "", "rights", what, first, &[], true)
        }
        (false, Some(fault)) => end(db, now, &fault, true),
        _ => Ok(()),
    }
}

fn patches_over(db: &Connection, now: i64) -> Result<()> {
    let open = alarms(db, "patch")?;
    let park = asset::Park::load(db)?;
    let lines = patches::lines(db, now)?;
    let over = |s: &State| matches!(s, State::Over(_) | State::OverUnknown);
    for (fault, about) in &open {
        match lines.iter().find(|l| l.asset.to_string() == *about) {
            // Only what is known to be good ends it; "not known" proves nothing.
            Some(l) if over(&l.state) || l.state == State::Unknown => {}
            Some(_) => end(db, now, fault, true)?,
            // The device was removed.
            None => end(db, now, fault, false)?,
        }
    }
    for l in lines.iter().filter(|l| over(&l.state) && !open.iter().any(|(_, a)| *a == l.asset.to_string())) {
        // Whoever works on a device may be patching it just now.
        if park.assets.iter().any(|a| a.id == l.asset && a.in_maintenance(now)) {
            continue;
        }
        let (name, n, limit) = (&l.name, l.row.as_ref().and_then(|r| r.missing).unwrap_or(0), l.limit);
        let what = [
            format!("{name}: thiếu {n} bản vá quan trọng, quá thời hạn {limit} ngày"),
            format!("{name}: {n} important update(s) missing, over the {limit} days allowed"),
        ];
        let first = [
            "Cài các bản vá còn thiếu, khởi động lại nếu cần, rồi lấy danh sách mới.",
            "Install the missing updates, restart if needed, then take in a new list.",
        ];
        begin(db, now, "patch", &l.asset.to_string(), &l.asset.to_string(), what, first, &[l.asset], !l.critical)?;
    }
    Ok(())
}

pub fn tick(db: &mut Connection, now: i64) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    settle(&tx, now)?;
    Ok(tx.commit()?)
}

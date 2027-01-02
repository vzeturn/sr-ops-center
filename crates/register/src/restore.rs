//! Restore tests: written down once, kept for ever.

use crate::{store, value};
use base::{
    Result, db, json, refuse,
    rusqlite::{Connection, params},
    text,
};
use std::collections::HashMap;

pub(crate) const RESULTS: [(&str, (&str, &str)); 3] =
    [("worked", ("được", "worked")), ("partly", ("được một phần", "worked partly")), ("failed", ("hỏng", "failed"))];

#[derive(Default)]
pub(crate) struct Proof {
    pub backup: i64,
    pub day: String,
    pub tester: String,
    pub result: String,
    pub restored: String,
    pub note: String,
    /// The code of a control of the risk register; may be empty.
    pub control: String,
    pub login: String,
    pub at: i64,
}

/// Newest day first; of one backup or of all.
pub(crate) fn tests(db: &Connection, backup: Option<i64>) -> Result<Vec<Proof>> {
    Ok(db
        .prepare_cached(
            "SELECT backup,day,tester,result,restored,note,control,login,at FROM register_proof
             WHERE ?1 IS NULL OR backup=?1 ORDER BY day DESC,id DESC",
        )?
        .query_map([backup], |r| {
            Ok(Proof {
                backup: r.get(0)?,
                day: r.get(1)?,
                tester: r.get(2)?,
                result: r.get(3)?,
                restored: r.get(4)?,
                note: r.get(5)?,
                control: r.get(6)?,
                login: r.get(7)?,
                at: r.get(8)?,
            })
        })?
        .collect::<std::result::Result<_, _>>()?)
}

/// The day of the newest test of each backup, and whether it worked. What was written before a removed backup came back is of the
/// one before.
pub(crate) fn newest(db: &Connection) -> Result<HashMap<i64, (String, bool)>> {
    Ok(db
        .prepare_cached(
            "SELECT p.backup,p.day,p.result='worked' FROM register_proof p JOIN register_row r ON r.id=p.backup AND p.at>=r.created ORDER BY p.day,p.id",
        )?
        .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
        .collect::<std::result::Result<_, _>>()?)
}

/// `test` as a person wrote it; `login`, `backup` and `at` are set here.
pub(crate) fn prove(db: &Connection, now: i64, login: &str, backup: i64, test: &Proof) -> Result<()> {
    let line = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let (day, tester, restored, note, control) = (test.day.trim(), line(&test.tester), line(&test.restored), test.note.trim(), line(&test.control));
    if !value::day(day) || text::days_until(now, day).is_none_or(|n| n > 0) {
        return Err(refuse(
            "Ngày thử: hãy ghi một ngày đã qua hoặc hôm nay, dạng năm-tháng-ngày.",
            "Day of the test: write today or a day that is over, as year-month-day.",
        ));
    }
    let Some((result, said)) = RESULTS.iter().find(|r| r.0 == test.result) else {
        return Err(refuse("Kết quả: hãy chọn một kết quả.", "Result: choose one."));
    };
    if tester.is_empty() || restored.is_empty() {
        return Err(refuse("Hãy ghi ai thử và đã khôi phục cái gì.", "Write who tested and what was restored."));
    }
    let long = |t: &str, most: usize| t.chars().count() > most;
    if long(&tester, 100) || long(&restored, 300) || long(note, 1000) || long(&control, 50) {
        return Err(refuse("Có ô ghi dài quá.", "A box holds too long a text."));
    }
    store::together(db, || {
        let row = store::one(db, backup)?.filter(|r| r.kind.id == "backup").ok_or_else(store::gone)?;
        let twice = db
            .prepare_cached("SELECT 1 FROM register_proof WHERE backup=?1 AND day=?2 AND tester=?3 AND result=?4 AND restored=?5 AND note=?6 AND control=?7")?
            .exists(params![backup, day, tester, result, restored, note, control])?;
        if twice {
            return Err(refuse("Lần thử này đã được ghi rồi.", "This test is written down already."));
        }
        db.execute(
            "INSERT INTO register_proof(backup,day,tester,result,restored,note,control,login,at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![backup, day, tester, result, restored, note, control, login, now],
        )?;
        let code = &row.code;
        db::audit(db, now, login, "register.proof", &format!("register:{backup}"), &format!("{code} {day}: {}", said.0))?;
        if control.is_empty() {
            return Ok(());
        }
        let mut words = format!("Thử khôi phục {code} ngày {day} ({tester}): {} / restore test {}. Đã khôi phục: {restored}.", said.0, said.1);
        if !note.is_empty() {
            words += &format!(" Ghi chú: {}", line(note));
        }
        db::event(db, now, "control.proof", &control, &json!({"control": control, "day": day, "who": tester, "result": result, "words": words}))
    })
}

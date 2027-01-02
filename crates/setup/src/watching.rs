//! What watches the place and who is called: checks of services, the duty rota, maintenance, the rules for
//! device messages and the settings. Each goes through the call or the act of the page that keeps it.

use crate::book::{Book, CHECKS, DEVICES, PEOPLE, ROTA, WORK, WORK_ON};
use crate::run::{Put, Row, Run, both, same_name};
use base::{
    Result,
    desk::Fields,
    desk::{Done, Visit, refuse},
    rusqlite::{OptionalExtension, params},
    say, text,
    user::Role,
};
use std::collections::BTreeSet;

fn no_module(column: &str) -> base::Error {
    refuse(
        format!("{column}: phần chương trình làm việc này đang tắt. Hãy bật nó ở trang Quản trị, hoặc bỏ dấu trang này."),
        format!("{column}: the part of the program that does this is switched off. Switch it on, or untick this sheet."),
    )
}

/// Does what the button of another module's page does, with the same checks.
fn press(run: &Run, module: &str, path: &str, send: Vec<(&str, String)>, column: &str) -> Result<Done> {
    let v = run.v;
    let act = v
        .modules
        .iter()
        .find(|m| m.id == module)
        .and_then(|m| m.desk.as_ref())
        .and_then(|d| d.acts.iter().find(|a| a.path == path))
        .ok_or_else(|| no_module(column))?;
    let sent = Fields(send.into_iter().map(|(k, v)| (k.to_string(), v)).collect());
    let visit = Visit {
        c: base::Ctx { db: v.db, now: v.now, lang: v.lang },
        who: v.who,
        me: v.me,
        id: None,
        sent: &sent,
        found: v.found,
        site: v.site,
        demo: v.demo,
        modules: v.modules,
        every: v.every,
    };
    (act.run)(&visit)
}

/// A device of the list of the base, by the code of the file. `None`: it has no address and is not in that list.
fn asset(run: &mut Run, row: &Row, column: &'static str) -> Result<Option<i64>> {
    Ok(run.look(row, column, DEVICES)?.and_then(|id| id.strip_prefix('a').and_then(|n| n.parse().ok())))
}

const PROBE_FIELDS: [(&str, &str); 7] = [
    ("name", "Tên"),
    ("kind", "Loại kiểm"),
    ("target", "Kiểm tra gì"),
    ("port", "Cổng"),
    ("expect", "Nội dung phải có"),
    ("status", "Mã HTTP"),
    ("server", "Máy chủ tên"),
];

pub(crate) fn check(run: &mut Run, row: &Row) -> Result<Option<Put>> {
    let name = run.needed(row, "Tên")?;
    let known: Option<i64> = run.value(CHECKS, &row.code)?.and_then(|id| id.parse().ok());
    let mut old: Vec<String> = Vec::new();
    let mut found = None;
    if run.v.modules.iter().any(|m| m.id == "probe") {
        // The whole form is sent, so what an empty cell leaves alone has to be filled from what is there.
        found = run
            .v
            .db
            .query_row(
                "SELECT id,name,kind,target,CASE WHEN port=0 THEN '' ELSE port END,expect,CASE WHEN status=0 THEN '' ELSE status END,server,record,own,COALESCE(asset,''),every,\"on\"
                 FROM probe_check WHERE id=?1 OR (?1 IS NULL AND name=?2)",
                params![known, name],
                |r| {
                    let cell = |i| {
                        r.get::<_, base::rusqlite::types::Value>(i).map(|v| match v {
                            base::rusqlite::types::Value::Integer(n) => n.to_string(),
                            base::rusqlite::types::Value::Text(t) => t,
                            _ => String::new(),
                        })
                    };
                    Ok((r.get::<_, i64>(0)?, (1..13).map(cell).collect::<base::rusqlite::Result<Vec<_>>>()?))
                },
            )
            .optional()?;
        if let Some((_, cells)) = &found {
            old = cells.clone();
        }
    }
    const KEYS: [&str; 12] = ["name", "kind", "target", "port", "expect", "status", "server", "record", "own", "asset", "every", "on"];
    let mut send: Vec<(&str, String)> = KEYS.iter().enumerate().map(|(i, k)| (*k, old.get(i).cloned().unwrap_or_default())).collect();
    if found.is_none() {
        send[11].1 = "1".into();
    }
    let mut set = |key: &str, value: String| {
        if !value.is_empty() {
            for s in send.iter_mut().filter(|s| s.0 == key) {
                s.1 = value.clone();
            }
        }
    };
    for (key, head) in PROBE_FIELDS {
        let value = row.get(head);
        set(key, if key == "kind" { value.to_lowercase() } else { value.to_string() });
    }
    set("record", row.get("Bản ghi").to_uppercase());
    set("every", row.get("Hỏi mỗi (giây)").to_string());
    if let Some(own) = run.yes(row, "Chứng chỉ nội bộ")? {
        set("own", if own { "1" } else { "0" }.into());
    }
    if let Some(on) = run.yes(row, "Bật")? {
        set("on", if on { "1" } else { "0" }.into());
    }
    if !row.get("Mã thiết bị").is_empty() {
        match asset(run, row, "Mã thiết bị")? {
            Some(id) => set("asset", id.to_string()),
            None => {
                let what = say!(
                    run.v,
                    "Thiết bị này không có địa chỉ, nên kiểm tra không gắn vào thiết bị.",
                    "This device has no address, so the check is not tied to a device."
                );
                run.warn(row, "Mã thiết bị", what);
            }
        }
    }
    // The page's form says "on" and "own" by "1" only.
    for s in send.iter_mut().filter(|s| (s.0 == "on" || s.0 == "own") && s.1 != "1") {
        s.1.clear();
    }
    let differs = found.as_ref().is_some_and(|_| send.iter().map(|s| &s.1).ne(old.iter().map(|o| if o == "0" { "" } else { o })));
    let id = match &found {
        Some((id, _)) => {
            if differs {
                send.push(("id", id.to_string()));
                press(run, "probe", "save", send, "Loại kiểm")?;
            }
            *id
        }
        None => {
            let Done::Go(to) = press(run, "probe", "add", send, "Loại kiểm")? else { return Err(no_module("Loại kiểm")) };
            to.rsplit('/').next().and_then(|n| n.parse().ok()).ok_or_else(|| no_module("Loại kiểm"))?
        }
    };
    run.remember(CHECKS, &row.code, &id.to_string())?;
    let registered = run.register(row)?;
    let put = match (&found, differs) {
        (None, _) => Put::Added,
        (_, true) => Put::Changed,
        _ => Put::Same,
    };
    Ok(Some(if found.is_none() { put } else { both(put, registered) }))
}

/// "08:00" as minutes; midnight at the end of a day is its beginning.
fn minute(row: &Row, column: &str, usual: i64) -> Result<i64> {
    let text = row.get(column);
    if text.is_empty() {
        return Ok(usual);
    }
    let at = text.split_once(':').and_then(|(h, m)| Some((h.parse::<i64>().ok()?, m.get(..2)?.parse::<i64>().ok()?)));
    match at {
        Some((24, 0)) => Ok(0),
        Some((h @ 0..24, m @ 0..60)) => Ok(h * 60 + m),
        _ => Err(refuse(format!("{column}: ghi giờ như 08:00."), format!("{column}: write a time as 08:00."))),
    }
}

pub(crate) fn rota(run: &mut Run, row: &Row) -> Result<Option<Put>> {
    let code = run.needed(row, "Mã người")?;
    let person = if run.value(PEOPLE, code)?.is_some() {
        run.person(code)?
    } else {
        let Some(name) = run.look(row, "Mã người", PEOPLE)? else { return Ok(None) };
        name
    };
    let (db, now, who) = (run.v.db, run.v.now, run.v.who.name.as_str());
    let person = match alert::people(db)?.into_iter().find(|p| same_name(&p.name, &person)) {
        Some(p) => p.id,
        None => alert::save_person(db, now, who, None, &person, "", "")?,
    };
    let days = match row.get("Thứ trong tuần") {
        "" => 127,
        text => alert::days(text).ok_or_else(|| {
            refuse("Thứ trong tuần: ghi 2 đến 7 và CN, như 2-6 hoặc 7,CN.", "Thứ trong tuần: write 2 to 7 and CN (Sunday), such as 2-6 or 7,CN.")
        })?,
    };
    let known: Option<i64> = run.value(ROTA, &row.code)?.and_then(|id| id.parse().ok());
    let known = match known {
        Some(id) => db.query_row("SELECT id FROM alert_rota WHERE id=?1", [id], |r| r.get(0)).optional()?,
        None => db.query_row("SELECT id FROM alert_rota WHERE name=?1", [&row.code], |r| r.get(0)).optional()?,
    };
    let rota = alert::Rota {
        name: row.code.clone(),
        people: vec![person],
        first: Some(row.get("Từ ngày")).filter(|d| !d.is_empty()).map_or_else(|| text::day(now), str::to_string),
        last: row.get("Đến ngày").to_string(),
        days,
        begin: minute(row, "Từ giờ", 0)?,
        finish: minute(row, "Đến giờ", 0)?,
        ..alert::Rota::default()
    };
    let id = alert::save_rota(db, now, who, known, &rota)?;
    run.remember(ROTA, &row.code, &id.to_string())?;
    Ok(Some(if known.is_some() { Put::Changed } else { Put::Added }))
}

/// A work and the devices it is for stand on two sheets and are written as one.
pub(crate) fn work(run: &mut Run, book: &Book) -> Result<()> {
    let links = book.tab(WORK_ON);
    let on = |code: &str| -> Vec<(usize, String)> {
        links.map_or_else(Vec::new, |t| {
            t.lines.iter().filter(|l| t.get(l, "Mã bảo trì").eq_ignore_ascii_case(code)).map(|l| (l.no, t.get(l, "Mã thiết bị").to_string())).collect()
        })
    };
    let mut done = BTreeSet::new();
    if let Some(tab) = book.tab(WORK) {
        for line in &tab.lines {
            let code = tab.get(line, "Mã").to_string();
            let mut devices = on(&code);
            done.extend(devices.iter().map(|d| d.0));
            devices.sort_by(|a, b| a.1.cmp(&b.1));
            let also: Vec<String> = devices.iter().map(|d| format!("on={}", d.1.to_uppercase())).collect();
            let Some(row) = run.gate(tab, line, &also)? else { continue };
            run.v.db.execute_batch("SAVEPOINT setup_row")?;
            let wrote = one_work(run, &row, &devices);
            let keep = matches!(wrote, Ok(Some(_)));
            run.v.db.execute_batch(if keep { "RELEASE setup_row" } else { "ROLLBACK TO setup_row; RELEASE setup_row" })?;
            match wrote {
                Ok(Some(put)) => run.settle(&row, put)?,
                Ok(None) => {}
                Err(e) => run.refused(&row, "Bắt đầu", e)?,
            }
        }
    }
    for line in links.iter().flat_map(|t| &t.lines).filter(|l| !done.contains(&l.no)) {
        let code = links.map_or("", |t| t.get(line, "Mã bảo trì"));
        if run.value(WORK, code)?.is_none() {
            let what = say!(
                run.v,
                "Không có mã {code} ở trang Bảo trì, cả trong tệp này lẫn ở lần nhập trước.",
                "There is no code {code} on the maintenance sheet, neither in this file nor imported before."
            );
            run.fault(WORK_ON, line.no, "Mã bảo trì", what);
        }
    }
    Ok(())
}

fn when(row: &Row, column: &str) -> Result<i64> {
    text::parse_local(&row.get(column).replacen(' ', "T", 1))
        .ok_or_else(|| refuse(format!("{column}: ghi ngày và giờ, như 2027-03-06 22:00."), format!("{column}: write day and time, such as 2027-03-06 22:00.")))
}

fn one_work(run: &mut Run, row: &Row, devices: &[(usize, String)]) -> Result<Option<Put>> {
    let title = run.needed(row, "Tên việc")?.to_string();
    let (mut from, mut until) = (when(row, "Bắt đầu")?, when(row, "Kết thúc")?);
    let every = match text::fold(row.get("Lặp lại")).as_str() {
        "" | "mot lan" | "once" => "",
        "hang ngay" | "day" => "day",
        "hang tuan" | "week" => "week",
        "hang thang" | "month" => "month",
        _ => {
            return Err(refuse(
                "Lặp lại: chọn một lần, hằng ngày, hằng tuần hoặc hằng tháng.",
                "Lặp lại: choose một lần (once), hằng ngày (daily), hằng tuần (weekly) or hằng tháng (monthly).",
            ));
        }
    };
    let mut ids = BTreeSet::new();
    let mut left = false;
    for (line, code) in devices {
        match run.value(DEVICES, code)? {
            Some(id) => match id.strip_prefix('a').and_then(|n| n.parse().ok()) {
                Some(id) => {
                    ids.insert(id);
                }
                None => {
                    let what = say!(
                        run.v,
                        "Thiết bị {code} không có địa chỉ nên không được hỏi; việc bảo trì không gắn vào nó.",
                        "Device {code} has no address and is not asked; the maintenance is not tied to it."
                    );
                    run.report.warnings.push(crate::run::Fault { sheet: WORK_ON.into(), row: *line, column: "Mã thiết bị".into(), what });
                }
            },
            None => {
                let what = say!(
                    run.v,
                    "Không có mã {code} ở trang Thiết bị, cả trong tệp này lẫn ở lần nhập trước.",
                    "There is no code {code} on the devices sheet, neither in this file nor imported before."
                );
                run.fault(WORK_ON, *line, "Mã thiết bị", what);
                left = true;
            }
        }
    }
    if left {
        return Ok(None);
    }
    if ids.is_empty() {
        return Err(refuse(
            "Mã: trang Bảo trì - thiết bị không có thiết bị nào được hỏi cho việc này. Hãy thêm ít nhất một.",
            "Mã: the sheet Bảo trì - thiết bị has no asked device for this work. Add at least one.",
        ));
    }
    if until <= run.v.now {
        if every.is_empty() {
            let what = say!(run.v, "Việc một lần này đã qua nên không được đặt.", "This one-time work is over and is not entered.");
            run.warn(row, "Kết thúc", what);
            return Ok(None);
        }
        let long = until - from;
        for _ in 0..10_000 {
            let Some(next) = base::work::later(from, every).filter(|_| until <= run.v.now) else { break };
            (from, until) = (next, next + long);
        }
    }
    let known: Option<i64> = run.value(WORK, &row.code)?.and_then(|id| id.parse().ok());
    let known = match known {
        Some(id) => run.v.db.query_row("SELECT id FROM base_work WHERE id=?1", [id], |r| r.get(0)).optional()?,
        None => None,
    };
    let plan = base::work::Plan {
        id: known,
        title,
        why: row.get("Ghi chú").to_string(),
        doer: run.person(row.get("Người làm"))?,
        risk: row.get("Ảnh hưởng").to_string(),
        back: String::new(),
        from,
        until,
        every: every.to_string(),
        devices: ids,
    };
    let id = base::work::write(run.v.db, run.v.now, &run.v.who.name, &plan)?;
    run.remember(WORK, &row.code, &id.to_string())?;
    Ok(Some(if known.is_some() { Put::Changed } else { Put::Added }))
}

pub(crate) fn rule(run: &mut Run, row: &Row) -> Result<Option<Put>> {
    let id = row.get("Mã luật").to_lowercase();
    let (on, threshold) = (run.yes(row, "Bật")?, run.number(row, "Số lần", 1.0, 10_000.0)?.map(|n| n as i64));
    if on.is_none() && threshold.is_none() {
        return Ok(None);
    }
    if !run.v.modules.iter().any(|m| m.id == "watch") {
        return Err(no_module("Mã luật"));
    }
    let set: Option<(bool, i64)> =
        run.v.db.query_row("SELECT active,threshold FROM watch_rule WHERE id=?1", [&id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let (Some(on), Some(threshold)) = (on.or(set.map(|s| s.0)), threshold.or(set.map(|s| s.1))) else {
        let what = say!(run.v, "Điền cả Bật lẫn Số lần; dòng này không dùng.", "Fill in both Bật (on) and Số lần (times); this row is not used.");
        run.warn(row, "Số lần", what);
        return Ok(None);
    };
    if set == Some((on, threshold)) {
        return Ok(Some(Put::Same));
    }
    let send = vec![("id", id), ("threshold", threshold.to_string()), ("on", if on { "1" } else { "0" }.to_string())];
    press(run, "watch", "rule", send, "Mã luật")?;
    Ok(Some(Put::Changed))
}

pub(crate) fn setting(run: &mut Run, row: &Row) -> Result<Option<Put>> {
    let value = row.get("Giá trị");
    if value.is_empty() {
        return Ok(None);
    }
    if !run.v.may(Role::Admin) {
        return Err(no_module("Khóa"));
    }
    if !base::desk::has_setting(run.v, row.get("Khóa")) {
        let what = say!(run.v, "Bản này không có thiết lập đó nên dòng này không dùng.", "This version has no such setting, so the row is not used.");
        run.warn(row, "Khóa", what);
        return Ok(None);
    }
    let changed = base::desk::set_setting(run.v, row.get("Khóa"), value)?;
    Ok(Some(if changed { Put::Changed } else { Put::Same }))
}

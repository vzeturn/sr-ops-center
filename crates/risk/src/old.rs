//! The register of grc-dashboard.

use crate::LEVELS;
use base::{
    Result, db,
    old::{self, Count, Old, Seen},
    rusqlite::{Connection, OptionalExtension, Row, params, types::ValueRef},
};
use std::collections::HashMap;

pub const GRC: Old = Old { product: "grc-dashboard", tables: &["risks", "actions", "controls", "users"], take };

/// In the order of the framework.
const CSF: [&str; 6] = ["Govern", "Identify", "Protect", "Detect", "Respond", "Recover"];

/// "" for a day that was not entered.
fn day(text: &str) -> Option<String> {
    let t = text.trim();
    (!t.is_empty()).then(|| t.to_string())
}

const CHANGED: &str = "changed in the old program since they were taken over, or of another old file. Compare them and change them here by hand";
const USED: &str = "something else has this number here. Add them by hand";
const ALONE: &str = "their risk was not taken over from this file";

/// The texts of one line, a number as a text.
fn line(r: &Row, columns: usize) -> base::rusqlite::Result<Vec<String>> {
    (0..columns)
        .map(|i| {
            Ok(match r.get_ref(i)? {
                ValueRef::Integer(n) => n.to_string(),
                _ => r.get(i)?,
            })
        })
        .collect()
}

/// Goes through one table. The first column is the number of the thing. `add` puts a new one in, or says why it stays.
/// Gives back which thing here each number stands for; one that changed since is not in it, nothing may hang on a guess.
fn each(
    db: &Connection,
    old: &Connection,
    now: i64,
    (what, table, columns): (&'static str, &str, &str),
    add: impl Fn(&[String]) -> Result<std::result::Result<i64, &'static str>>,
) -> Result<(Count, HashMap<String, i64>)> {
    let mut count = Count::of(what, old, what)?;
    let mut here = HashMap::new();
    let mut all = old.prepare(&format!("SELECT {columns} FROM {what} ORDER BY id"))?;
    let n = all.column_count();
    let mut all = all.query([])?;
    while let Some(r) = all.next()? {
        let cells = line(r, n)?;
        let content: Vec<&str> = cells.iter().map(String::as_str).collect();
        let code = cells[0].trim();
        let id = match old::seen(db, GRC.product, what, code, &content)? {
            Seen::Same(id) => {
                count.known += 1;
                id
            }
            Seen::Changed(_) => {
                count.leave_one(code, CHANGED);
                continue;
            }
            Seen::New => {
                let used = db.query_row(&format!("SELECT 1 FROM {table} WHERE code=?1"), [code], |_| Ok(())).optional()?.is_some();
                match if used { Err(USED) } else { add(&cells)? } {
                    Err(why) => {
                        count.leave_one(code, why);
                        continue;
                    }
                    Ok(id) => {
                        old::note(db, GRC.product, what, code, &content, id, now)?;
                        count.taken += 1;
                        id
                    }
                }
            }
        };
        here.insert(code.to_lowercase(), id);
    }
    Ok((count, here))
}

fn take(db: &Connection, old: &Connection, now: i64) -> Result<Vec<Count>> {
    let columns = "code,title,description,cause,consequence,domain,area,csf,owner,il,ii,rl,ri,treatment,status,identified,review,closed,ticket";
    let (risks, here) = each(db, old, now, ("risks", "risk_item", columns), |t| {
        let status = match t[14].as_str() {
            "Closed" => "closed",
            "In treatment" => "treatment",
            "Monitoring" => "watching",
            _ => "open",
        };
        db.execute(
            "INSERT INTO risk_item(code,title,description,cause,consequence,domain,area,csf,owner,il,ii,rl,ri,treatment,status,identified,review,closed,ticket)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)",
            params![
                t[0].trim(),
                t[1],
                t[2],
                t[3],
                t[4],
                t[5],
                t[6],
                CSF.iter().position(|c| *c == t[7]).map(|n| n as i64),
                t[8],
                t[9].parse::<i64>()?,
                t[10].parse::<i64>()?,
                t[11].parse::<i64>()?,
                t[12].parse::<i64>()?,
                t[13].to_lowercase(),
                status,
                t[15].trim(),
                day(&t[16]),
                day(&t[17]),
                t[18]
            ],
        )?;
        Ok(Ok(db.last_insert_rowid()))
    })?;
    // What belongs to a risk goes only to the very risk that came from the same file.
    let parent = |code: &str| here.get(&code.trim().to_lowercase()).copied();

    let (actions, _) = each(db, old, now, ("actions", "risk_action", "code,risk,title,assignee,due,progress,status,notes"), |t| {
        let Some(risk) = parent(&t[1]) else { return Ok(Err(ALONE)) };
        let status = match t[6].as_str() {
            "Done" => "done",
            "Cancelled" => "cancelled",
            "In progress" => "doing",
            _ => "open",
        };
        db.execute(
            "INSERT INTO risk_action(code,risk,title,assignee,due,progress,status,notes) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![t[0].trim(), risk, t[2], t[3], day(&t[4]), t[5].parse::<i64>()?.clamp(0, 100), status, t[7]],
        )?;
        Ok(Ok(db.last_insert_rowid()))
    })?;

    let (controls, _) = each(db, old, now, ("controls", "risk_control", "code,risk,title,kind,effectiveness,tested,evidence"), |t| {
        let Some(risk) = parent(&t[1]) else { return Ok(Err(ALONE)) };
        db.execute(
            "INSERT INTO risk_control(code,risk,title,kind,effectiveness,tested,evidence) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![t[0].trim(), risk, t[2], t[3].to_lowercase(), t[4].to_lowercase(), day(&t[5]), t[6]],
        )?;
        Ok(Ok(db.last_insert_rowid()))
    })?;

    let mut settings = Count::of("settings", old, "settings")?;
    let mut all = old.prepare("SELECT key,value FROM settings")?;
    let mut all = all.query([])?;
    while let Some(r) = all.next()? {
        let (key, value): (String, String) = (r.get(0)?, r.get(1)?);
        let level = LEVELS.iter().find(|(k, _)| k.strip_prefix("risk.") == Some(key.as_str())).filter(|_| value.trim().parse::<i64>().is_ok());
        match level {
            Some((k, _)) if db::setting(db, k)?.is_some_and(|v| v != value.trim()) => settings.leave_one(&key, "another value was entered here"),
            Some((k, _)) if db::setting(db, k)?.is_some() => settings.known += 1,
            Some((k, _)) => {
                db::set(db, k, value.trim())?;
                settings.taken += 1;
            }
            None => settings.leave(1, "the name of the site is given with the devices"),
        }
    }
    Ok(vec![
        risks,
        actions,
        controls,
        settings,
        Count::stay("accounts", old, "users", "people come in with their Windows account; give roles under \"Who may come in\"")?,
        Count::stay("audit log", old, "audit", "it stays complete in the kept copy")?,
    ])
}

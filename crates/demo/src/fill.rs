//! The two buildings as they are when the demo begins: devices, twenty days of history, incidents, risks and one planned work.

use crate::play::Dice;
use base::{
    DAY, HOUR, MINUTE, Result, asset, db,
    rusqlite::{Connection, params},
    text::day,
};
use std::collections::HashMap;

/// Building | area | name | kind | behind which device | ! if it is critical.
const INVENTORY: &str = include_str!("inventory.txt");
pub const TEAMS: [&str; 4] = ["Network team", "Server team", "IT support", "Night shift"];

/// How long a device of this kind takes to answer, in milliseconds.
pub fn usual(kind: &str, id: i64) -> f64 {
    let base = match kind {
        "Access point" | "Camera" => 2.4,
        "Printer" => 4.0,
        "Virtual machine" | "Server" => 0.8,
        _ => 1.2,
    };
    base + (id % 7) as f64 * 0.15
}

pub fn fill(c: &mut Connection, t: i64) -> Result<()> {
    let tx = c.transaction()?;
    db::set(&tx, "setup.done", &t.to_string())?;
    let mut ids = HashMap::new();
    for (n, line) in INVENTORY.lines().enumerate() {
        let of: Vec<&str> = line.split('|').collect();
        let &[site, zone, name, kind, behind, critical] = of.as_slice() else { base::bail!("line {n} of the demo") };
        let zone = asset::zone(&tx, asset::site(&tx, site)?, zone)?;
        // 192.0.2.0/24 is kept for examples: no network uses it.
        let id = asset::add(&tx, t - 21 * DAY, zone, name, &format!("192.0.2.{}", n + 1))?;
        tx.execute("UPDATE base_asset SET kind=?2,critical=?3 WHERE id=?1", params![id, kind, critical == "!"])?;
        asset::set_behind(&tx, id, ids.get(behind).copied())?;
        ids.insert(name, id);
        let ms = usual(kind, id);
        tx.execute(
            "INSERT INTO monitor_state(asset,address,up,since,last_at,last_ms,first_up,usual_ms) SELECT id,address,1,?2,?3,?4,?2,?4 FROM base_asset WHERE id=?1",
            params![id, t - 20 * DAY, t, ms],
        )?;
        for (table, unit, count, sent) in [("minute", MINUTE, 90, 6), ("hour", HOUR, 20 * 24, 360)] {
            let mut add = tx.prepare(&format!("INSERT INTO monitor_{table} VALUES(?1,?2,?3,0,?4,?5)"))?;
            for i in 1..=count {
                let wave = ms * (1.0 + ((i * 7 + id * 3) % 11) as f64 / 60.0);
                add.execute(params![t - t.rem_euclid(unit) - i * unit, id, sent, wave, wave * 1.6])?;
            }
        }
    }
    tx.execute("INSERT INTO monitor_run(began,ended) VALUES(?1,?2)", [t - 20 * DAY, t])?;
    past(&tx, t)?;
    register(&tx, t)?;
    let began = t + DAY - t.rem_euclid(HOUR);
    tx.execute(
        "INSERT INTO base_work(title,began,until,by,made) VALUES('New firmware for the switches of floor 4',?1,?2,?3,?4)",
        params![began, began + 2 * HOUR, TEAMS[0], t],
    )?;
    tx.execute("INSERT INTO base_work_asset(work,asset) SELECT last_insert_rowid(),id FROM base_asset WHERE name LIKE 'Switch % F4'", [])?;
    Ok(tx.commit()?)
}

/// Faults that are over, each with its incident.
fn past(tx: &Connection, t: i64) -> Result<()> {
    let mut dice = Dice::new(7);
    let heads: Vec<(i64, i64, String)> = tx
        .prepare("SELECT a.id,a.zone,z.name||', '||s.name FROM base_asset a JOIN base_zone z ON z.id=a.zone JOIN base_site s ON s.id=z.site WHERE a.kind IN ('Switch','Access point','Printer','Camera','Server') AND a.behind IS NOT NULL ORDER BY a.id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<std::result::Result<_, _>>()?;
    for back in (0..34).rev() {
        let (head, zone, place) = &heads[dice.below(heads.len())];
        let began = t - 2 * HOUR - back * 14 * HOUR - dice.below(180) as i64 * MINUTE;
        let ended = began + (4 + dice.below(40) as i64) * MINUTE;
        let lost: Vec<i64> = tx
            .prepare("WITH RECURSIVE w(id) AS (SELECT ?1 UNION SELECT a.id FROM base_asset a JOIN w ON a.behind=w.id) SELECT id FROM w")?
            .query_map([head], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        let major = lost.len() > 6;
        tx.execute(
            "INSERT INTO monitor_fault(began,ended,front,major,place,devices) VALUES(?1,?2,?3,?4,?5,?6)",
            params![began, ended, (lost.len() > 1).then_some(head), major, place, lost.len() as i64],
        )?;
        let fault = tx.last_insert_rowid();
        tx.execute("INSERT INTO monitor_fault_zone VALUES(?1,?2)", [fault, *zone])?;
        for id in lost {
            tx.execute("INSERT INTO monitor_loss(asset,fault,began,ended) VALUES(?1,?2,?3,?4)", [id, fault, began, ended])?;
        }
        let (taken, told) = (began + (1 + dice.below(4) as i64) * MINUTE, major.then_some(began + 6 * MINUTE));
        tx.execute(
            "INSERT INTO incidents_case(ref,place,severity,began,ended,taken,taken_by,told,told_by) VALUES('fault:'||?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![fault, place, if major { 2 } else { 3 }, began, ended, taken, TEAMS[dice.below(4)], told, told.map(|_| TEAMS[2])],
        )?;
    }
    Ok(())
}

fn register(tx: &Connection, t: i64) -> Result<()> {
    // Title, group of the framework, likelihood and impact before and after the controls, the control, what is still to do.
    let risks = [
        (
            "Office and shopfloor networks are not separated",
            2,
            [4, 5, 2, 5],
            "Firewall rules between the networks",
            "Move the label printers to their own network",
        ),
        ("Restoring a backup was never tried", 5, [4, 4, 3, 4], "Nightly copy to a second place", "Restore the ERP database once"),
        ("Shared administrator account", 2, [4, 4, 3, 3], "Accounts by name for servers", "Close the shared account"),
        ("Virtual servers run a system without support", 1, [3, 4, 2, 4], "No Internet for these servers", "Plan the change of the system"),
        ("One Internet line without a second one", 1, [3, 4, 3, 2], "Mobile line for the office", "Order the second line"),
        ("UPS batteries of the server room are old", 2, [3, 4, 2, 3], "Self-test every month", "Replace the batteries"),
        ("Remote access of suppliers is not logged", 3, [3, 3, 2, 2], "Access only on request", ""),
        ("Laptops without disk encryption", 2, [3, 3, 1, 3], "Encryption for new laptops", ""),
    ];
    for (n, (title, group, [il, ii, rl, ri], control, todo)) in (1..).zip(risks) {
        tx.execute(
            "INSERT INTO risk_item(code,title,csf,owner,il,ii,rl,ri,identified,review) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![format!("R{n:03}"), title, group, TEAMS[n as usize % 3], il, ii, rl, ri, day(t - (200 - n * 12) * DAY), day(t + (10 + n * 9) * DAY)],
        )?;
        let risk = tx.last_insert_rowid();
        tx.execute("INSERT INTO risk_control(code,risk,title,evidence) VALUES(?1,?2,?3,'report')", params![format!("C{n:03}"), risk, control])?;
        if !todo.is_empty() {
            tx.execute(
                "INSERT INTO risk_action(code,risk,title,assignee,due) VALUES(?1,?2,?3,?4,?5)",
                params![format!("A{n:03}"), risk, todo, TEAMS[n as usize % 3], day(t + (4 + n * 6) * DAY)],
            )?;
        }
    }
    Ok(())
}

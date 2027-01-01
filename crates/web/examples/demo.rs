//! Example data for pictures and for looking at a page on a PC: seventy devices in three buildings, one week. Only a device connection that somebody adds is really asked.
//! `cargo run -p sr-ops-web --example demo -- FOLDER STATE [SITES]` writes it and keeps it fresh until it is stopped.
//! STATE: ok, warn (a building is slow), one (one device is silent), fault, faults, all (nothing answers), order (ok with an entered order), first, nodata, stale.

use base::{DAY, HOUR, MINUTE, Result, SECOND, asset, db, now, rusqlite::params, screen, text::day_start};
use std::path::PathBuf;

type Device = (i64, usize, usize, i32);

/// Devices in each zone of each building.
const SIZES: [[i32; 3]; 5] = [[14, 8, 12], [10, 8, 2], [10, 8, 2], [6, 40, 3], [5, 4, 3]];

/// Buildings, devices, a week of history, incidents and the register, as `state` needs them. The tests of the web program use it too.
pub fn fill(c: &mut base::rusqlite::Connection, state: &str, many: usize, t: i64) -> Result<Vec<Device>> {
    let mut ids = Vec::new();
    if state != "first" {
        let tx = c.transaction()?;
        let names = ["Building A", "Building B", "Building C", "A branch with a very long name, to try it", "Building <i>E</i>"];
        for (s, zones) in SIZES.iter().enumerate().take(many) {
            let site = asset::site(&tx, names[s])?;
            for (z, count) in zones.iter().enumerate() {
                let zone = asset::zone(&tx, site, ["Office", "Warehouse", "Server room"][z])?;
                for i in 0..*count {
                    ids.push((asset::add(&tx, t - 20 * DAY, zone, &format!("SECRET-NAME-{s}{z}{i}"), &format!("10.99.{s}{z}.{i}"))?, s, z, i));
                }
            }
        }
        let find = |s: usize, z: usize, i: i32| ids.iter().find(|x| (x.1, x.2, x.3) == (s, z, i)).expect("device").0;
        if state != "nodata" {
            tx.execute("UPDATE base_asset SET maint_from=?2 WHERE id=?1", params![find(2.min(many - 1), 0, 1), t - HOUR])?;
            tx.execute("INSERT INTO monitor_run(began,ended) VALUES(?1,?2)", [t - 20 * DAY, t])?;
            history(&tx, &ids, t)?;
        }
        if matches!(state, "order" | "fault") {
            let (out, core) = (find(0, 2, 0), find(0, 2, 1));
            asset::set_behind(&tx, core, Some(out))?;
            for s in 0..many {
                let head = if s == 0 { find(0, 2, 2) } else { find(s, 1, 0) };
                asset::set_behind(&tx, head, Some(core))?;
                for &(id, at, _, _) in ids.iter().filter(|x| x.1 == s) {
                    if ![out, core, head].contains(&id) {
                        debug_assert_eq!(at, s);
                        asset::set_behind(&tx, id, Some(head))?;
                    }
                }
            }
        }
        let silent: Vec<i64> = match state {
            "fault" => ids.iter().filter(|x| x.1 == 1 && x.2 == 1 && x.3 < 6).map(|x| x.0).collect(),
            "faults" => ids.iter().filter(|x| (x.1, x.2) == (1, 1) || (x.1, x.2) == (2, 0)).map(|x| x.0).collect(),
            "one" => vec![find(0, 0, 3)],
            "all" => ids.iter().map(|x| x.0).collect(),
            _ => vec![],
        };
        let groups: Vec<Vec<i64>> = if state == "faults" {
            vec![silent[..8].to_vec(), silent[8..].to_vec()]
        } else if silent.is_empty() {
            vec![]
        } else {
            vec![silent.clone()]
        };
        for (g, some) in groups.iter().enumerate() {
            let began = t - 14 * MINUTE + g as i64 * 5 * MINUTE;
            let zone: (i64, String) = tx.query_row(
                "SELECT z.id, z.name||', '||s.name FROM base_asset a JOIN base_zone z ON z.id=a.zone JOIN base_site s ON s.id=z.site WHERE a.id=?1",
                [some[0]],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let front = (state == "fault").then(|| find(1, 1, 0));
            tx.execute(
                "INSERT INTO monitor_fault(began,front,major,place,devices) VALUES(?1,?2,?3,?4,?5)",
                params![began, front, state != "one", zone.1, some.len() as i64],
            )?;
            let id = tx.last_insert_rowid();
            tx.execute("INSERT INTO monitor_fault_zone VALUES(?1,?2)", [id, zone.0])?;
            for d in some {
                tx.execute("INSERT INTO monitor_loss(asset,fault,began) VALUES(?1,?2,?3)", [*d, id, began])?;
                tx.execute("UPDATE monitor_state SET up=0,since=?2,last_ms=NULL WHERE asset=?1", [*d, began])?;
            }
        }
        if state == "warn" {
            for x in ids.iter().filter(|x| x.1 == 0) {
                tx.execute("UPDATE monitor_state SET slow_since=?2 WHERE asset=?1", [x.0, t - 9 * MINUTE])?;
            }
        }
        if state != "nodata" {
            response(&tx, state, t)?;
        }
        register(&tx, state, t)?;
        tx.commit()?;
    }
    Ok(ids)
}

/// Two pages and a port among the devices of the server room, one of the pages with an error.
fn checks(c: &base::rusqlite::Connection) -> base::Result<()> {
    for (i, name, address, why) in [
        (5, "Intranet", "https://intranet.example/", ""),
        (6, "SQL Server", "tcp://sql-1.example:1433", ""),
        (7, "Meeting rooms", "https://rooms.example/health", "http 503"),
    ] {
        let id: i64 = c.query_row(
            "SELECT a.id FROM base_asset a JOIN base_zone z ON z.id=a.zone WHERE z.name='Server room' ORDER BY a.id LIMIT 1 OFFSET ?1",
            [i],
            |r| r.get(0),
        )?;
        c.execute("UPDATE base_asset SET name=?2,address=?3 WHERE id=?1", params![id, name, address])?;
        c.execute("UPDATE monitor_state SET address=?2,why=?3 WHERE asset=?1", params![id, address, why])?;
        if !why.is_empty() {
            c.execute("UPDATE monitor_state SET up=NULL,first_up=NULL,since=NULL,last_ms=NULL WHERE asset=?1", [id])?;
        }
    }
    c.execute("UPDATE monitor_state SET why='silent' WHERE up=0", [])?;
    Ok(())
}

/// The usual names say loudly when a wall shows one. For pictures of the working pages they look like those of a real team.
fn plain_names(c: &base::rusqlite::Connection) -> base::Result<()> {
    let number = |table: &str| format!("(SELECT COUNT(*) FROM {table} o WHERE o.id<{table}.id)");
    let pick = |n: &str, all: &[&str]| {
        let when: String = all.iter().enumerate().map(|(i, t)| format!(" WHEN {i} THEN '{t}'")).collect();
        format!("CASE {n}%{}{when} END", all.len())
    };
    let people = ["Ann Weber", "Ben Okafor", "Carla Rossi", "Dan Novak"];
    c.execute_batch(&format!(
        "UPDATE base_asset SET name=(SELECT CASE z.name WHEN 'Server room' THEN 'SRV-' WHEN 'Warehouse' THEN 'AP-' ELSE 'SW-' END||substr(s.name,-1) FROM base_zone z JOIN base_site s ON s.id=z.site WHERE z.id=base_asset.zone)
           ||printf('%02d',(SELECT COUNT(*) FROM base_asset o WHERE o.zone=base_asset.zone AND o.id<=base_asset.id));
         UPDATE monitor_fault SET place=COALESCE((SELECT z.name||', '||s.name FROM monitor_fault_zone f JOIN base_zone z ON z.id=f.zone JOIN base_site s ON s.id=z.site WHERE f.fault=monitor_fault.id LIMIT 1),place) WHERE place='-';
         UPDATE incidents_case SET place=COALESCE((SELECT place FROM monitor_fault f WHERE 'fault:'||f.id=ref),'Office, Building A') WHERE place='-';
         UPDATE incidents_case SET taken_by={taken} WHERE taken_by IS NOT NULL; UPDATE incidents_case SET told_by={told} WHERE told_by IS NOT NULL;
         UPDATE risk_item SET owner={owner},title={risk}; UPDATE risk_control SET title={control};
         UPDATE risk_action SET assignee={who},title={action}; UPDATE risk_proposal SET reason='Restored successfully twice';",
        taken = pick("id", &people),
        told = pick("id", &people),
        owner = pick("id", &people),
        who = pick("id", &people),
        risk = pick(
            &number("risk_item"),
            &[
                "Office and server networks are not separated",
                "Restoring a backup was never tried",
                "Shared administrator account",
                "Servers run a system without support",
                "One Internet line without a second one",
                "People who left still have accounts",
                "Batteries of the server room UPS are too old",
                "Forged mail asks for passwords",
                "Remote access of suppliers is not logged",
                "Laptops without disk encryption",
                "Wi-Fi uses one shared password",
                "No list of the software in use",
            ]
        ),
        control = pick(&number("risk_control"), &["Nightly copy to a second place", "Two-step sign-in", "Review of rights every quarter", "Monthly updates", "Filter for incoming mail"]),
        action = pick(&number("risk_action"), &["Separate the server network", "Try to restore one server", "Remove the shared account", "Replace the UPS batteries", "Switch on disk encryption"]),
    ))?;
    // Hours of the last weeks for the charts, slower while people work, and kinds of devices.
    c.execute(
        "INSERT OR IGNORE INTO monitor_hour WITH RECURSIVE h(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM h WHERE n<478)
         SELECT hour,id,360,0,ms,ms FROM (SELECT (SELECT MAX(ended) FROM monitor_run)/?1*?1-n*?1 AS hour,a.id AS id,
           3.0+a.id%6+((n*7919+a.id*104729)%97)/40.0+CASE WHEN n%24 BETWEEN 4 AND 13 THEN 2.5 ELSE 0 END AS ms FROM h,base_asset a)",
        [HOUR],
    )?;
    c.execute_batch(
        "UPDATE base_asset SET kind=CASE substr(name,1,2) WHEN 'SR' THEN 'Server' WHEN 'AP' THEN 'Access point' ELSE 'Switch' END;",
    )?;
    more(c, now())?;
    db::set(c, "setup.done", "1")
}

/// What people did in the example: planned work, a pause, incidents of every level, one of them handed on.
fn more(c: &base::rusqlite::Connection, t: i64) -> base::Result<()> {
    c.execute_batch(
        "INSERT OR IGNORE INTO incidents_device SELECT k.id,l.asset FROM incidents_case k JOIN monitor_loss l ON k.ref='fault:'||l.fault;
         UPDATE incidents_case SET low=1 WHERE severity=3 AND id%5=2;
         INSERT INTO incidents_note(incident,at,who,kind,text) SELECT id,began+20*60000,'Ann Weber','give',taken_by FROM incidents_case WHERE severity=2 AND taken_by<>'Ann Weber' AND ended IS NOT NULL LIMIT 2;
         UPDATE risk_item SET area=CASE id%3 WHEN 0 THEN 'Building A' WHEN 1 THEN 'Server room' ELSE '' END,domain=CASE id%4 WHEN 0 THEN 'Operations' WHEN 1 THEN '' ELSE 'IT / Cyber' END;
         UPDATE base_asset SET every=60,misses=5 WHERE id=(SELECT MAX(id) FROM base_asset WHERE kind='Access point');",
    )?;
    c.execute("UPDATE base_asset SET paused=?1 WHERE id=(SELECT MIN(id)+4 FROM base_asset WHERE kind='Switch')", [t - 3 * DAY])?;
    for (title, from, hours, kind) in [("Replace the switch on floor 2", 26, 3, "Switch"), ("Update the access points", 74, 2, "Access point")]
    {
        let began = t - t.rem_euclid(HOUR) + from * HOUR;
        c.execute("INSERT INTO base_work(title,began,until,by,made) VALUES(?1,?2,?3,'Ben Okafor',?4)", params![title, began, began + hours * HOUR, t - DAY])?;
        c.execute(
            "INSERT INTO base_work_asset(work,asset) SELECT ?1,id FROM base_asset WHERE kind=?2 ORDER BY id LIMIT 6",
            params![c.last_insert_rowid(), kind],
        )?;
    }
    Ok(())
}

fn new(c: &mut base::rusqlite::Connection, state: &str, many: usize, t: i64) -> Result<Vec<Device>> {
    let pages = std::env::var("DEMO_PAGES").unwrap_or_default();
    let pages: Vec<String> = pages.split(',').filter(|p| !p.is_empty()).map(String::from).collect();
    let (_, address) = screen::create(
        c,
        t,
        "demo",
        &screen::Wish { name: "Demo", lang: base::Lang::parse(&std::env::var("DEMO_LANG").unwrap_or_default()), pages: &pages, pin: None, seconds: 20 },
    )?;
    println!("/tv/{address}");
    let ids = fill(c, state, many, t)?;
    if std::env::var_os("DEMO_NAMES").is_some() {
        plain_names(c)?;
        checks(c)?;
    }
    Ok(ids)
}

/// The devices that `fill` made at the first start, in the same order.
fn again(many: usize) -> Vec<Device> {
    let zones = SIZES.iter().enumerate().take(many).flat_map(|(s, zones)| zones.iter().enumerate().map(move |(z, count)| (s, z, *count)));
    let all = zones.flat_map(|(s, z, count)| (0..count).map(move |i| (s, z, i)));
    all.zip(1..).map(|((s, z, i), id)| (id, s, z, i)).collect()
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let folder = PathBuf::from(&args[0]);
    let state = args.get(1).map_or("ok", String::as_str);
    let many: usize = args.get(2).map_or(Ok(3), |s| s.parse())?;
    std::fs::create_dir_all(&folder)?;
    let file = folder.join("sr-ops-center.db");
    // With DEMO_KEEP what somebody added stays, as a restart of the real programs would keep it.
    let keep = std::env::var_os("DEMO_KEEP").is_some() && file.is_file();
    if !keep {
        let _ = std::fs::remove_file(&file);
    }
    let mut c = db::open(&file)?;
    db::migrate(&mut c, &[monitor::MODULE, incidents::MODULE, alert::MODULE, connect::MODULE, risk::MODULE])?;
    let t = now();
    let ids = if keep { again(many) } else { new(&mut c, state, many, t)? };
    // Only the file: the real service goes on with it.
    if std::env::var_os("DEMO_ONCE").is_some() {
        return Ok(());
    }
    // Keeps the picture alive as the service would.
    let mut n = 0u64;
    loop {
        let at = now();
        if !(state == "stale" && n > 0) {
            c.execute("INSERT INTO base_job(name,ran) VALUES('service',?1),('incidents.read',?1) ON CONFLICT(name) DO UPDATE SET ran=excluded.ran", [at])?;
            if state != "nodata" {
                c.execute("UPDATE monitor_run SET ended=?1", [at])?;
            }
            let tx = c.transaction()?;
            for &(id, s, z, _) in &ids {
                n += 1;
                let ms = value(s, z, at / MINUTE, n) + if state == "warn" && s == 0 { 4.4 } else { 0.0 };
                if state != "nodata" {
                    tx.execute("UPDATE monitor_state SET last_at=?2,last_ms=CASE WHEN up=1 THEN ?3 END WHERE asset=?1", params![id, at, ms])?;
                }
                if state != "nodata" {
                    tx.execute(
                        "INSERT OR IGNORE INTO monitor_minute SELECT ?1,?2,6,0,?3,?3 FROM monitor_state WHERE asset=?2 AND up=1",
                        params![at - at.rem_euclid(MINUTE) - MINUTE, id, ms],
                    )?;
                }
            }
            tx.commit()?;
        }
        for j in connect::MODULE.jobs {
            if let base::job::Work::Short(run) = j.work {
                run(&mut c, at)?;
            }
        }
        n += 1;
        std::thread::sleep(std::time::Duration::from_millis(5 * SECOND as u64));
    }
}

/// A value that moves a little, the same for the same input.
fn value(s: usize, z: usize, minute: i64, n: u64) -> f64 {
    let base = [3.4, 5.2, 6.1, 22.0, 4.0][s];
    let noise = ((minute as u64 * 7919 + n * 104_729) % 97) as f64 / 97.0;
    (base + (minute as f64 / 6.0 + s as f64 * 2.0).sin() * 0.7 + (minute as f64 / 2.3).sin() * 0.35 + noise * 0.9 + (z as f64 - 1.0) * 0.5).max(0.3)
}

fn history(tx: &base::rusqlite::Connection, ids: &[(i64, usize, usize, i32)], t: i64) -> Result<()> {
    for &(id, s, z, _) in ids {
        tx.execute("INSERT INTO monitor_state(asset,address,up,since,last_at,last_ms,first_up,usual_ms) SELECT id,address,1,?2,?3,3.0,?2,3.0 FROM base_asset WHERE id=?1", params![id, t - 20 * DAY, t])?;
        for m in 1..=62 {
            let minute = t - t.rem_euclid(MINUTE) - m * MINUTE;
            tx.execute("INSERT INTO monitor_minute VALUES(?1,?2,6,0,?3,?3)", params![minute, id, value(s, z, minute / MINUTE, id as u64)])?;
        }
    }
    // Losses of a week: days back, building, area, hour, minutes, devices.
    for (back, s, z, hour, minutes, count) in [
        (6, 0, 0, 9, 11, 3),
        (5, 0, 0, 8, 7, 2),
        (5, 1, 2, 14, 31, 1),
        (4, 1, 0, 7, 9, 4),
        (4, 2, 0, 11, 16, 2),
        (2, 0, 1, 10, 12, 8),
        (1, 0, 1, 13, 23, 2),
        (1, 2, 1, 15, 9, 3),
        (1, 2, 0, 16, 5, 1),
        (0, 0, 0, 0, 14, 2),
    ] {
        let began = day_start(t, back) + hour * HOUR + 20 * MINUTE;
        let Some(some) =
            Some(ids.iter().filter(|x| (x.1, x.2) == (s, z)).take(count).collect::<Vec<_>>()).filter(|v| !v.is_empty() && began + minutes * MINUTE < t)
        else {
            continue;
        };
        let zone: i64 = tx.query_row("SELECT zone FROM base_asset WHERE id=?1", [some[0].0], |r| r.get(0))?;
        tx.execute(
            "INSERT INTO monitor_fault(began,ended,major,place,devices) VALUES(?1,?2,0,'-',?3)",
            params![began, began + minutes * MINUTE, some.len() as i64],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute("INSERT INTO monitor_fault_zone VALUES(?1,?2)", [id, zone])?;
        for x in some {
            tx.execute("INSERT INTO monitor_loss(asset,fault,began,ended) VALUES(?1,?2,?3,?4)", params![x.0, id, began, began + minutes * MINUTE])?;
        }
    }
    Ok(())
}

/// An incident for every fault of the history, taken after two minutes; in the state "warn" one is still open past its limit.
fn response(tx: &base::rusqlite::Connection, state: &str, t: i64) -> Result<()> {
    tx.execute(
        "INSERT INTO incidents_case(ref,place,severity,began,ended,taken,taken_by,told,told_by)
         SELECT 'fault:'||id,'-',CASE WHEN major OR devices>6 THEN 2 ELSE 3 END,began,ended,CASE WHEN ended IS NOT NULL OR ?1<>'faults' THEN began+(1+id%4)*60000 END,'SECRET-NAME',CASE WHEN major AND ?1<>'faults' THEN began+7*60000 END,'SECRET-NAME' FROM monitor_fault",
        [state],
    )?;
    if state == "warn" {
        tx.execute(
            "INSERT INTO incidents_case(ref,place,severity,began,taken,taken_by) VALUES('demo','-',3,?1,?1+180000,'SECRET-NAME')",
            [t - DAY - 25 * MINUTE],
        )?;
    }
    Ok(())
}

/// Thirty-six risks, of which twenty-three are open.
fn register(tx: &base::rusqlite::Connection, state: &str, t: i64) -> Result<()> {
    let day = |back: i64| base::text::day(t - back * DAY);
    let warn = state == "warn";
    // Likelihood and impact after and before controls, group of the framework, how many.
    let open = [
        (2, 5, 4, 5, 2, 1),
        (if warn { 4 } else { 3 }, if warn { 5 } else { 4 }, 5, 4, 2, 1),
        (3, 3, 4, 4, 2, 3),
        (2, 4, 4, 3, 1, 4),
        (3, 2, 3, 4, 0, 3),
        (1, 5, 3, 3, 5, 2),
        (2, 2, 3, 3, 3, 3),
        (1, 3, 2, 3, 1, 1),
        (2, 1, 2, 2, 4, 2),
        (1, 2, 2, 2, 2, 2),
        (1, 1, 2, 3, 0, 1),
    ];
    let mut n = 0;
    for (rl, ri, il, ii, csf, count) in open {
        for _ in 0..count {
            n += 1;
            let review = if warn && n == 5 { -4 } else { 16 + n * 9 };
            tx.execute(
                "INSERT INTO risk_item(code,title,csf,owner,il,ii,rl,ri,identified,review) VALUES(?1,?2,?3,'SECRET-NAME-owner',?4,?5,?6,?7,?8,?9)",
                params![format!("R{n:03}"), format!("SECRET-NAME-risk-{n}"), csf, il, ii, rl, ri, day(420 - n * 9), day(-review)],
            )?;
        }
    }
    for i in 0..13 {
        n += 1;
        tx.execute(
            "INSERT INTO risk_item(code,title,csf,il,ii,rl,ri,status,identified,closed) VALUES(?1,'SECRET-NAME-closed',2,3,3,1,1,'closed',?2,?3)",
            params![format!("R{n:03}"), day(500), day(340 - i * 24)],
        )?;
    }
    for i in 1..=21 {
        tx.execute(
            "INSERT INTO risk_control(code,risk,title,evidence) VALUES(?1,?2,'SECRET-NAME-control',?3)",
            params![format!("C{i:03}"), i, if i % 7 == 0 { "" } else { "report" }],
        )?;
    }
    for (i, due) in [if warn { -2 } else { 3 }, if warn { -1 } else { 6 }, 6, 13, 40].into_iter().enumerate() {
        tx.execute(
            "INSERT INTO risk_action(code,risk,title,assignee,due) VALUES(?1,?2,'SECRET-NAME-action','SECRET-NAME-person',?3)",
            params![format!("A{i:03}"), i as i64 + 1, day(-due)],
        )?;
    }
    if warn {
        tx.execute("INSERT INTO risk_proposal(risk,rl,ri,reason,at,by) VALUES(3,4,3,'SECRET-NAME-reason',?1,'demo')", [t])?;
    }
    Ok(())
}

//! The demo: two made-up buildings whose devices fail and come back all the time. It lives in a file of its own beside the
//! real data and uses the same rules for faults and incidents. It asks no device, and nothing of it is ever sent.

mod fill;
mod play;

use base::{
    DAY, HOUR, Module, Result, SECOND, db, demo,
    job::Work,
    now,
    rusqlite::{self, Connection},
};
use play::Play;
use std::path::{Path, PathBuf};
use tokio::{sync::watch, task::block_in_place};

/// All modules, for their tables.
const MODULES: [Module; 12] = [
    monitor::MODULE,
    plan::MODULE,
    probe::MODULE,
    incidents::MODULE,
    alert::MODULE,
    connect::MODULE,
    history::MODULE,
    ::watch::MODULE,
    register::MODULE,
    risk::MODULE,
    review::MODULE,
    setup::MODULE,
];
/// After this time it begins again, so that it does not grow for ever.
const LIFE: i64 = DAY;

/// One file of made-up data and the story that goes on in it.
struct Show {
    db: Connection,
    name: String,
    began: i64,
    play: Play,
    /// When the slow jobs ran last.
    slow: i64,
}

impl Show {
    fn begin(folder: &Path, at: i64) -> Result<Show> {
        let name = format!("demo-{at}.db");
        let mut db = db::open(&folder.join(&name))?;
        db::migrate(&mut db, &MODULES)?;
        fill::fill(&mut db, at)?;
        ::watch::pretend(&mut db, at)?;
        register::pretend(&mut db, at)?;
        review::demo::pretend(&mut db, at)?;
        alert::pretend(&mut db, at)?;
        incidents::pretend(&mut db, at)?;
        let play = Play::start(&db, at)?;
        let mut show = Show { db, name, began: at, play, slow: at };
        show.step(at)?;
        history::pretend(&mut show.db, at)?;
        Ok(show)
    }

    fn step(&mut self, at: i64) -> Result<()> {
        self.play.step(&mut self.db, at)?;
        // Only these: the jobs of the alerts and of the connections would reach out.
        for job in incidents::MODULE.jobs.iter().chain(history::MODULE.jobs).chain([demo::JOB]) {
            self.run(&job.work, at)?;
        }
        if at - self.slow >= HOUR {
            for job in monitor::MODULE.jobs {
                self.run(&job.work, at)?;
            }
            self.slow = at;
        }
        self.db.execute("INSERT INTO base_job(name,ran) VALUES('service',?1),('incidents.read',?1) ON CONFLICT(name) DO UPDATE SET ran=excluded.ran", [at])?;
        Ok(())
    }

    fn run(&mut self, work: &Work, at: i64) -> Result<()> {
        if let Work::Short(f) = work { f(&mut self.db, at) } else { Ok(()) }
    }
}

/// Deletes every file of a demo except one. A page that is just being shown may still hold one: then the next time.
fn sweep(folder: &Path, but: Option<&str>) -> Result<()> {
    for file in std::fs::read_dir(folder)?.flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        // Only the names made here: a file that a person put here stays.
        let time = name.strip_prefix("demo-").and_then(|n| n.split_once('.'));
        let old = time.is_some_and(|(t, end)| t.bytes().all(|b| b.is_ascii_digit()) && matches!(end, "db" | "db-wal" | "db-shm"));
        if old && !but.is_some_and(|b| name.starts_with(b)) {
            let _ = std::fs::remove_file(file.path());
        }
    }
    Ok(())
}

/// Looks at the switch and goes on with the story, or ends it.
fn turn(real: &Connection, folder: &Path, show: &mut Option<Show>, at: i64) -> Result<()> {
    if !demo::on(real)? {
        if show.take().is_some() || db::setting(real, demo::FILE)?.is_some_and(|f| !f.is_empty()) {
            db::set(real, demo::FILE, "")?;
        }
        return sweep(folder, None);
    }
    match show {
        Some(s) if (0..LIFE).contains(&(at - s.began)) => s.step(at),
        _ => {
            let new = Show::begin(folder, at)?;
            db::set(real, demo::FILE, &new.name)?;
            let name = new.name.clone();
            *show = Some(new);
            sweep(folder, Some(&name))
        }
    }
}

/// Clears up after an error, so that a half-made file does not take the room of the real work. A full disk ends the demo.
fn failed(real: &Connection, folder: &Path, e: &base::Error, at: i64) -> Result<()> {
    sweep(folder, None)?;
    let full = e.chain().filter_map(|c| c.downcast_ref::<rusqlite::Error>()).any(|c| c.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull));
    if full {
        db::set(real, demo::ON, "0")?;
        db::set(real, demo::FILE, "")?;
        db::audit(real, at, "service", "demo.off", "", "disk full")?;
    }
    Ok(())
}

/// Goes on beside the real work until `stop`. What goes wrong here never stops the real work.
pub async fn run(path: PathBuf, mut stop: watch::Receiver<bool>) {
    let folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut show = None;
    let mut real = None;
    while !*stop.borrow() {
        let done = block_in_place(|| {
            if real.is_none() {
                real = Some(db::open(&path)?);
            }
            turn(real.as_ref().expect("opened above"), &folder, &mut show, now())
        });
        let wait = match done {
            Ok(()) => SECOND,
            Err(e) => {
                eprintln!("demo: {e:#}");
                // The file is closed first, or its room is not given back.
                show = None;
                if let Some(Err(e)) = real.take().map(|r| block_in_place(|| failed(&r, &folder, &e, now()))) {
                    eprintln!("demo: {e:#}");
                }
                30 * SECOND
            }
        };
        let _ = tokio::time::timeout(std::time::Duration::from_millis(wait as u64), stop.wait_for(|s| *s)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::MINUTE;

    #[test]
    fn it_tells_its_story_in_its_own_file_and_leaves_nothing_behind() {
        let folder = std::env::temp_dir().join(format!("sr-ops-demo-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut real = db::open(&folder.join("sr-ops-center.db")).unwrap();
        db::migrate(&mut real, &MODULES).unwrap();
        let files = || std::fs::read_dir(&folder).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().starts_with("demo-")).count();
        // A fixed time, so that the same things happen in every run.
        let (mut show, t) = (None, 1_800_000_000_000);
        turn(&real, &folder, &mut show, t).unwrap();
        assert!(show.is_none() && files() == 0);

        db::set(&real, "demo.on", "1").unwrap();
        turn(&real, &folder, &mut show, t).unwrap();
        for s in 1..=20 * 60 {
            turn(&real, &folder, &mut show, t + s * SECOND).unwrap();
        }
        let count = |db: &Connection, sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        let made = &show.as_ref().unwrap().db;
        let since = t + MINUTE;
        assert!(count(made, &format!("SELECT COUNT(*) FROM incidents_case WHERE began>{since}")) > 2, "new incidents");
        assert!(count(made, &format!("SELECT COUNT(*) FROM incidents_case WHERE began>{since} AND ended IS NOT NULL")) > 0, "some of them over");
        assert!(count(made, "SELECT COUNT(*) FROM connect_thing WHERE detail LIKE '%\"supplies\"%'") > 5, "printers with toner");
        assert!(count(made, "SELECT COUNT(DISTINCT at) FROM history_day") >= 30, "a month of history");
        assert_eq!(count(made, "SELECT COUNT(*) FROM probe_state WHERE up"), 3, "checks of services");
        assert_eq!(count(made, "SELECT COUNT(DISTINCT title) FROM incidents_case WHERE title<>''"), 5, "all five stories were told");
        assert_eq!(count(made, "SELECT COUNT(*) FROM alert_message"), 0);
        for table in ["base_asset", "incidents_case", "connect_link", "probe_check", "base_audit"] {
            assert_eq!(count(&real, &format!("SELECT COUNT(*) FROM {table}")), 0, "{table}");
        }

        db::set(&real, "demo.on", "0").unwrap();
        turn(&real, &folder, &mut show, t + HOUR).unwrap();
        assert!(files() == 0 && db::setting(&real, demo::FILE).unwrap().unwrap().is_empty());
        drop(real);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_map_of_the_demo_is_the_whole_plant_and_shows_what_is_wrong() {
        use base::{
            Ctx, Lang, Value,
            desk::{Answer, Done, Fields, Visit},
            user::{Role, Way, Who},
        };
        let folder = std::env::temp_dir().join(format!("sr-ops-demo-map-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let t = 1_800_000_000_000;
        let mut show = Show::begin(&folder, t).unwrap();
        // Asks the map as its page does.
        let ask = |db: &Connection, now: i64, path: &str, sent: Vec<(String, String)>| -> Value {
            let (who, sent) = (Who { name: "admin".into(), role: Role::Admin, way: Way::Setup }, Fields(sent));
            let modules: Vec<&Module> = MODULES.iter().collect();
            let c = Ctx { db, now, lang: Lang::En };
            let v =
                Visit { c, who: &who, me: None, id: None, sent: &sent, found: &Ok(None), site: "", demo: demo::Demo::Off, modules: &modules, every: &MODULES };
            let desk = plan::MODULE.desk.as_ref().unwrap();
            if let Some(act) = desk.acts.iter().find(|a| a.path == path) {
                let Done::Json(x) = (act.run)(&v).unwrap() else { panic!("no answer from {path}") };
                return x;
            }
            let Answer::Json(x) = (desk.views.iter().find(|a| a.path == path).unwrap().build)(&v).unwrap() else { panic!("no answer from {path}") };
            x
        };
        let data = ask(&show.db, t, "data", vec![]);
        let buildings = data["doc"]["buildings"].as_array().unwrap();
        assert_eq!(buildings.len(), 2);
        assert_eq!(buildings.iter().map(|b| b["floors"].as_array().unwrap().len()).sum::<usize>(), 8);
        assert_eq!(data["devices"].as_array().unwrap().len(), 248);
        // The check of the map itself: nothing of the stored version is unknown to it or breaks a rule.
        let doc: String = show.db.query_row("SELECT doc FROM plan_version WHERE id=1", [], |r| r.get(0)).unwrap();
        let places = base::serde_json::from_str::<Value>(&doc).unwrap()["places"].as_object().unwrap().len();
        let published = ask(&show.db, t, "publish", vec![("base".into(), "1".into()), ("doc".into(), doc), ("note".into(), "again".into())]);
        assert_eq!((places, published["dropped"].as_i64()), (194, Some(0)));

        for s in 1..=90 {
            show.step(t + s * SECOND).unwrap();
        }
        let live = ask(&show.db, t + 90 * SECOND, "live", vec![]);
        let alarm = live["alarms"].as_array().unwrap().iter().find(|a| a["title"] == "Switch SW-N3 is down").unwrap_or_else(|| panic!("{live}"));
        assert!(!alarm["steps"].as_array().unwrap().is_empty() && alarm["impact"].to_string().contains("14"), "{alarm}");
        assert_eq!(alarm["owner"], "Network on call", "{alarm}");
        // The printer answers, so its incident is one that its team opened, with the words of the story.
        let toner = "SELECT COUNT(*) FROM incidents_note n JOIN incidents_case k ON k.id=n.incident WHERE k.opened_by='Office services' AND k.ended IS NULL";
        for s in 91..=180 {
            show.step(t + s * SECOND).unwrap();
        }
        assert_eq!(show.db.query_row(toner, [], |r| r.get::<_, i64>(0)).unwrap(), 3);
        drop(show);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// Every page of every part, with the story on it and without any data, in both languages.
    #[test]
    fn every_page_opens() {
        use base::{
            Ctx, Lang,
            desk::{Answer, Fields, Visit},
            user::{Role, Way, Who},
        };
        let folder = std::env::temp_dir().join(format!("sr-ops-demo-pages-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let t = 1_800_000_000_000;
        let mut show = Show::begin(&folder, t).unwrap();
        for s in 1..=90 {
            show.step(t + s * SECOND).unwrap();
        }
        let empty = db::for_test(&MODULES);
        // The lists of the register are asked for with their kind.
        let (who, sent) = (Who { name: "admin".into(), role: Role::Admin, way: Way::Setup }, Fields(vec![("kind".into(), "contract".into())]));
        let modules: Vec<&Module> = MODULES.iter().collect();
        let parts = MODULES.iter().filter_map(|m| Some((m.id, m.desk.as_ref()?))).chain([("base", base::web::base_part())]);
        let mut wrong = Vec::new();
        for (module, desk) in parts {
            for view in desk.views {
                for (db, lang, id) in [(&show.db, Lang::Vi, None), (&show.db, Lang::En, None), (&show.db, Lang::En, Some(1)), (&empty, Lang::En, None)] {
                    let c = Ctx { db, now: t + 90 * SECOND, lang };
                    let v = Visit {
                        c,
                        who: &who,
                        me: None,
                        id,
                        sent: &sent,
                        found: &Ok(None),
                        site: "",
                        demo: demo::Demo::Off,
                        modules: &modules,
                        every: &MODULES,
                    };
                    match (view.build)(&v) {
                        Ok(Answer::Missing) if view.menu.is_some() && id.is_none() => wrong.push(format!("/{module}/{}: missing", view.path)),
                        Err(e) => wrong.push(format!("/{module}/{} {id:?}: {e}", view.path)),
                        Ok(_) => {}
                    }
                }
            }
        }
        drop(show);
        let _ = std::fs::remove_dir_all(&folder);
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn a_device_without_sign_in_has_its_whole_ping_part_and_no_empty_place() {
        use base::{
            Ctx, Lang,
            desk::{Answer, Fields, Visit},
            user::{Role, Way, Who},
        };
        let folder = std::env::temp_dir().join(format!("sr-ops-demo-ping-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let t = 1_800_000_000_000;
        let mut show = Show::begin(&folder, t).unwrap();
        show.step(t + SECOND).unwrap();
        show.db.execute_batch("DELETE FROM connect_thing; DELETE FROM connect_link;").unwrap();
        let id: i64 = show.db.query_row("SELECT min(id) FROM base_asset WHERE removed IS NULL", [], |r| r.get(0)).unwrap();
        let (who, sent) = (Who { name: "reader".into(), role: Role::Reader, way: Way::Setup }, Fields(vec![]));
        let modules: Vec<&Module> = MODULES.iter().collect();
        let c = Ctx { db: &show.db, now: t + 2 * SECOND, lang: Lang::En };
        let v =
            Visit { c, who: &who, me: None, id: Some(id), sent: &sent, found: &Ok(None), site: "", demo: demo::Demo::Off, modules: &modules, every: &MODULES };
        let view = base::web::base_part().views.iter().find(|a| a.path == "device").unwrap();
        let Answer::Page(page) = (view.build)(&v).unwrap() else { panic!("no page") };
        let html = page.body.text().to_string();
        for part in ["Responds in", "of 30 days", "/monitor/device/", "192.0.2."] {
            assert!(html.contains(part), "{part}");
        }
        for empty in ["<td></td>", "<dd></dd>", "<section class=\"card\"></section>", "<tbody></tbody>", "</h2></section>"] {
            assert!(!html.contains(empty), "{empty}");
        }
        drop(show);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_security_team_sees_every_connection() {
        use base::{
            Ctx, Lang,
            desk::{Answer, Fields, Visit},
            user::{Role, Way, Who},
        };
        let (db, t) = (db::for_test(&MODULES), 1_800_000_000_000);
        let zone = base::asset::zone(&db, base::asset::site(&db, "Main").unwrap(), "Hall").unwrap();
        for (name, address) in [("Switch", "192.168.1.5"), ("Till", "tcp://192.168.1.6:8443"), ("Shop", "https://shop.example")] {
            base::asset::add(&db, t, zone, name, address).unwrap();
        }
        db.execute("INSERT INTO connect_link(kind,name,address,config,created) VALUES('snmp','Printers','192.168.1.31, 192.168.1.32:1161',x'',1)", []).unwrap();
        db.execute("INSERT INTO probe_check(name,kind,target,port,made_by,made_at) VALUES('Mail','port','192.168.1.7',587,'a',1)", []).unwrap();
        db::set(&db, "watch.syslog", "on").unwrap();
        let ask = |path: &str| {
            let (who, sent) = (Who { name: "admin".into(), role: Role::Admin, way: Way::Setup }, Fields(vec![]));
            let modules: Vec<&Module> = MODULES.iter().collect();
            let c = Ctx { db: &db, now: t, lang: Lang::En };
            let v =
                Visit { c, who: &who, me: None, id: None, sent: &sent, found: &Ok(None), site: "", demo: demo::Demo::Off, modules: &modules, every: &MODULES };
            let view = base::web::base_part().views.iter().find(|a| a.path == path).unwrap();
            assert!(view.need == Role::Admin, "addresses are for administrators");
            (view.build)(&v).unwrap()
        };
        let Answer::File { bytes, .. } = ask("traffic-file") else { panic!("no file") };
        let file = String::from_utf8(bytes).unwrap();
        for line in [
            "192.168.1.5,ICMP echo (ping),10 s",
            "tcp://192.168.1.6:8443,TCP 8443,10 s",
            "https://shop.example,\"HTTPS, TCP 443\",10 s",
            "192.168.1.31,\"SNMP, UDP 161\",5 min",
            "192.168.1.32,\"SNMP, UDP 1161\",5 min",
            "192.168.1.7,TCP 587,60 s",
            "\"Syslog, UDP/TCP 514\"",
        ] {
            assert!(file.contains(line), "{line} is missing in {file}");
        }
        assert!(!file.contains("9100"), "no range is asked as installed");
        let Answer::Page(page) = ask("traffic") else { panic!("no page") };
        assert!(page.body.text().contains("switched off") && page.body.text().contains("192.168.1.32"));
    }

    #[test]
    fn a_full_disk_ends_the_demo_and_gives_the_room_back() {
        let folder = std::env::temp_dir().join(format!("sr-ops-demo-full-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut real = db::open(&folder.join("sr-ops-center.db")).unwrap();
        db::migrate(&mut real, &MODULES).unwrap();
        db::set(&real, demo::ON, "1").unwrap();
        for name in ["demo-1.db", "demo-1.db-wal", "demo-person.db"] {
            std::fs::write(folder.join(name), "x").unwrap();
        }
        let busy = rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY), None);
        failed(&real, &folder, &busy.into(), 5).unwrap();
        assert!(demo::on(&real).unwrap() && !folder.join("demo-1.db").exists() && !folder.join("demo-1.db-wal").exists());
        assert!(folder.join("demo-person.db").exists());
        let full = rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL), None);
        failed(&real, &folder, &full.into(), 6).unwrap();
        assert!(!demo::on(&real).unwrap());
        drop(real);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}

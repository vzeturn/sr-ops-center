//! The demo: two made-up buildings whose devices fail and come back all the time. It lives in a file of its own beside the
//! real data and uses the same rules for faults and incidents. It asks no device, and nothing of it is ever sent.

mod fill;
mod play;

use base::{DAY, HOUR, Module, Result, SECOND, db, demo, job::Work, now, rusqlite::Connection};
use play::Play;
use std::path::{Path, PathBuf};
use tokio::{sync::watch, task::block_in_place};

/// All modules, for their tables.
const MODULES: [Module; 5] = [monitor::MODULE, incidents::MODULE, alert::MODULE, connect::MODULE, risk::MODULE];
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
        let play = Play::start(&db, at)?;
        let mut show = Show { db, name, began: at, play, slow: at };
        show.step(at)?;
        Ok(show)
    }

    fn step(&mut self, at: i64) -> Result<()> {
        self.play.step(&mut self.db, at)?;
        // Only these: the jobs of the alerts and of the connections would reach out.
        for job in incidents::MODULE.jobs.iter().chain([demo::JOB]) {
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
        let old = name.starts_with("demo-") && [".db", ".db-wal", ".db-shm"].iter().any(|end| name.ends_with(end));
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
                (show, real) = (None, None);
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
        assert_eq!(count(made, "SELECT COUNT(*) FROM alert_message"), 0);
        for table in ["base_asset", "incidents_case", "connect_link", "base_audit"] {
            assert_eq!(count(&real, &format!("SELECT COUNT(*) FROM {table}")), 0, "{table}");
        }

        db::set(&real, "demo.on", "0").unwrap();
        turn(&real, &folder, &mut show, t + HOUR).unwrap();
        assert!(files() == 0 && db::setting(&real, demo::FILE).unwrap().unwrap().is_empty());
        drop(real);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}

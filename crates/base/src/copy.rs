//! A copy of the data every night, checked before it counts, and the way back to one.

use crate::{DAY, Result, db, job, say, text};
use rusqlite::{Connection, OpenFlags};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

/// A second folder, on another machine or disk. Empty: only beside the data.
pub const SECOND: &str = "copy.second";
/// The copy is made at the first look after this hour.
pub const HOUR: (&str, i64) = ("copy.hour", 23);
/// The copies of so many days are kept in each folder.
pub const KEPT: usize = 30;
pub const JOB: job::Job = job::Job { name: "base.copy", every: 10 * crate::MINUTE, work: job::Work::Short(|db, now| run(db, now)) };

/// Folder of the data, from the open file.
fn home(db: &Connection) -> Option<PathBuf> {
    Path::new(db.path().filter(|p| !p.is_empty())?).parent().map(Path::to_path_buf)
}

fn name(now: i64) -> String {
    format!("sr-ops-center-{}.db", text::local(now).format("%Y%m%d-%H%M%S"))
}

/// Only what this program named itself is a copy; nothing else is ever counted or removed.
fn is_copy(name: &str) -> bool {
    let shape = |s: &str| s.len() == 15 && s.bytes().enumerate().all(|(i, b)| if i == 8 { b == b'-' } else { b.is_ascii_digit() });
    name.strip_prefix("sr-ops-center-").and_then(|n| n.strip_suffix(".db")).is_some_and(shape)
}

/// The copies in a folder, the newest first.
pub fn list(folder: &Path) -> Vec<String> {
    let mut all: Vec<String> =
        fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|f| f.file_name().into_string().ok()).filter(|n| is_copy(n)).collect();
    all.sort_unstable_by(|a, b| b.cmp(a));
    all
}

/// The newest copy. One that was named while the clock was ahead says nothing about the last night.
fn newest(all: &[String], now: i64) -> Option<&String> {
    let limit = name(now);
    all.iter().find(|n| **n <= limit)
}

pub fn folder(db: &Connection) -> Option<PathBuf> {
    home(db).map(|h| h.join("copies"))
}

/// Makes what is missing: the copy of the last night here, and the newest one in the second folder.
fn run(db: &Connection, now: i64) -> Result<()> {
    let Some(folder) = folder(db) else { return Ok(()) };
    let hour: i64 = db::setting_or(db, HOUR.0, HOUR.1)?;
    let mut due = text::day_start(now, 0) + hour * crate::HOUR;
    if due > now {
        due -= DAY;
    }
    if newest(&list(&folder), now).is_none_or(|n| *n < name(due)) {
        make(db, &folder, now)?;
    }
    let second = db::setting(db, SECOND)?.unwrap_or_default();
    if let (false, Some(newest)) = (second.is_empty(), newest(&list(&folder), now)) {
        let second = Path::new(&second);
        let to = second.join(newest);
        if !to.is_file() {
            let half = second.join(format!("{newest}.part"));
            let done = (|| {
                fs::copy(folder.join(newest), &half)?;
                fs::OpenOptions::new().write(true).open(&half)?.sync_all()?;
                whole(&half)?;
                anyhow::Ok(fs::rename(&half, &to)?)
            })();
            if let Err(e) = done {
                let _ = fs::remove_file(&half);
                anyhow::bail!("copy to {}: {e}", second.display());
            }
        }
        tidy(second, now);
    }
    Ok(())
}

/// One copy now. Half a copy never has the name of a whole one.
pub fn make(db: &Connection, folder: &Path, now: i64) -> Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let to = folder.join(name(now));
    let half = to.with_extension("part");
    let _ = fs::remove_file(&half);
    let done = (|| {
        db.execute("VACUUM INTO ?1", [half.to_str().ok_or_else(|| anyhow::anyhow!("the name of the folder cannot be used"))?])?;
        fs::OpenOptions::new().write(true).open(&half)?.sync_all()?;
        whole(&half)?;
        fs::rename(&half, &to)?;
        Ok(to)
    })();
    if done.is_err() {
        let _ = fs::remove_file(&half);
    } else {
        tidy(folder, now);
    }
    done
}

/// Counts days and not copies: many made by hand on one day do not push out those of the nights before.
/// Names from a clock that was ahead come last, otherwise they would stay for ever and the new ones would go.
fn tidy(folder: &Path, now: i64) {
    let (limit, mut days) = (name(now), HashSet::new());
    let (past, ahead): (Vec<String>, Vec<String>) = list(folder).into_iter().partition(|n| *n <= limit);
    for one in past.iter().chain(&ahead) {
        days.insert(&one[..one.len() - "-000000.db".len()]);
        if days.len() > KEPT {
            let _ = fs::remove_file(folder.join(one));
        }
    }
}

/// Opens a file only to read it and checks that it is whole and ours.
fn whole(path: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let said: String = db.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    anyhow::ensure!(said == "ok", "the copy is damaged: {said}");
    let ours: bool =
        db.query_row("SELECT COUNT(*)=3 FROM sqlite_schema WHERE type='table' AND name IN ('base_step','base_asset','base_audit')", [], |r| r.get(0))?;
    anyhow::ensure!(ours, "this is not a copy of the data of this product");
    Ok(db)
}

/// Keeps the files as they are, when what is in them cannot be read any more. Returns the first of them.
fn keep(db: &Connection, folder: &Path) -> Result<PathBuf> {
    let from = db.path().filter(|p| !p.is_empty()).ok_or_else(|| anyhow::anyhow!("no file"))?;
    fs::create_dir_all(folder)?;
    let to = folder.join("damaged.db");
    fs::copy(from, &to)?;
    let changes = format!("{from}-wal");
    if Path::new(&changes).is_file() {
        fs::copy(&changes, folder.join("damaged.db-wal"))?;
    }
    Ok(to)
}

/// Puts a copy in the place of the data. What was there is copied first; returns where.
pub fn back(db: &mut Connection, modules: &[crate::Module], from: &Path, now: i64) -> Result<PathBuf> {
    let source = whole(from)?;
    let steps: Vec<(String, i64)> =
        source.prepare("SELECT module,step FROM base_step")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    let known = db::known(modules);
    anyhow::ensure!(
        steps.iter().all(|(m, s)| known.iter().any(|(k, t)| k == m && s <= t)),
        "this copy is from a newer version of the product: install that version first"
    );
    let before = folder(db).ok_or_else(|| anyhow::anyhow!("no folder"))?.join(format!("before-going-back-{}", text::local(now).format("%Y%m%d-%H%M%S")));
    // The data may be damaged, and that is why somebody goes back.
    let before = make(db, &before, now)
        .or_else(|why| keep(db, &before).map_err(|e| anyhow::anyhow!("what is there now cannot be kept, so nothing was changed: {why}; {e}")))?;
    rusqlite::backup::Backup::new(&source, db)?.run_to_completion(1000, std::time::Duration::ZERO, None)?;
    db::migrate(db, modules)?;
    db::audit(db, now, "server console", "data.back", "base", &from.display().to_string())?;
    Ok(before)
}

/// What the page of the settings says about it.
pub fn state(v: &crate::desk::Visit) -> Result<(bool, String)> {
    let fault: Option<String> =
        rusqlite::OptionalExtension::optional(v.db.query_row("SELECT fault FROM base_job WHERE name=?1", [JOB.name], |r| r.get(0)))?.flatten();
    if let Some(why) = fault {
        return Ok((false, say!(v, "Lần sao lưu gần nhất không thành: {why}", "The last copy failed: {why}")));
    }
    let all = folder(v.db).map(|f| list(&f)).unwrap_or_default();
    let Some(newest) = newest(&all, v.now) else {
        return Ok((
            true,
            say!(
                v,
                "Chưa có bản sao nào. Dịch vụ sẽ tạo bản đầu tiên trong vài phút.",
                "There is no copy yet. The service makes the first one within minutes."
            ),
        ));
    };
    let (day, time) = newest["sr-ops-center-".len()..].split_at(8);
    let (y, m, d, h, min) = (&day[..4], &day[4..6], &day[6..], &time[1..3], &time[3..5]);
    let n = all.len();
    // A day and a half without a copy is too long, also when nothing reported an error.
    let fresh = *newest >= name(v.now - DAY - DAY / 2);
    Ok((fresh, say!(v, "Bản sao mới nhất: {d}/{m}/{y} {h}:{min}. Đang giữ {n} bản.", "Newest copy: {y}-{m}-{d} {h}:{min}. {n} are kept.")))
}

pub fn valid_hour(t: &str) -> bool {
    t.parse::<i64>().is_ok_and(|h| (0..=23).contains(&h))
}

/// A whole path, so that nobody has to guess from which folder it counts.
pub fn valid_second(t: &str) -> bool {
    t.is_empty() || t.starts_with("\\\\") || t.starts_with('/') || (t.len() > 2 && t.as_bytes()[0].is_ascii_alphabetic() && t[1..].starts_with(":\\"))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn place(name: &str) -> (Folder, Connection) {
        let f = std::env::temp_dir().join(format!("sr-ops-copy-{name}-{}", std::process::id()));
        fs::create_dir_all(f.join("second")).unwrap();
        let mut db = db::open(&f.join("sr-ops-center.db")).unwrap();
        db::migrate(&mut db, &[]).unwrap();
        (Folder(f), db)
    }

    #[test]
    fn one_copy_a_night_and_the_oldest_goes() {
        let (f, db) = place("night");
        let here = f.0.join("copies");
        let evening = text::day_start(crate::now(), 0) + 23 * crate::HOUR;
        run(&db, evening - 2 * crate::HOUR).unwrap();
        run(&db, evening - crate::HOUR).unwrap();
        assert_eq!(list(&here).len(), 1, "one at once, no second before the evening");
        run(&db, evening + crate::MINUTE).unwrap();
        run(&db, evening + 11 * crate::MINUTE).unwrap();
        assert_eq!(list(&here).len(), 2);
        fs::write(here.join("mine.db"), "x").unwrap();
        for day in 1..=KEPT as i64 + 3 {
            run(&db, evening + day * DAY + crate::MINUTE).unwrap();
        }
        assert_eq!(list(&here).len(), KEPT);
        assert!(here.join("mine.db").is_file(), "a file of somebody else stays");
        assert!(!fs::read_dir(&here).unwrap().any(|f| f.unwrap().file_name().to_string_lossy().ends_with(".part")));
    }

    #[test]
    fn a_clock_that_was_ahead_stops_no_copy() {
        let (f, db) = place("clock");
        let here = f.0.join("copies");
        let now = crate::now();
        for day in 40..44 {
            make(&db, &here, now + day * DAY).unwrap();
        }
        let ahead = list(&here);
        for day in 0..KEPT as i64 + 5 {
            run(&db, now + day * DAY).unwrap();
            assert_eq!(newest(&list(&here), now + day * DAY), Some(&name(now + day * DAY)), "night {day}");
        }
        let left = list(&here);
        assert!(left.len() == KEPT && !ahead.iter().any(|n| left.contains(n)), "the new ones stay, not the ones ahead: {left:?}");
    }

    #[test]
    fn copies_by_hand_push_out_no_night() {
        let (f, db) = place("hand");
        let here = f.0.join("copies");
        let noon = text::day_start(crate::now(), 0) + 12 * crate::HOUR;
        for day in 0..3 {
            make(&db, &here, noon + day * DAY).unwrap();
        }
        for n in 1..=KEPT as i64 + 2 {
            make(&db, &here, noon + 2 * DAY + n * 1000).unwrap();
        }
        assert_eq!(list(&here).len(), 3 + KEPT + 2);
    }

    #[test]
    fn back_from_damaged_data() {
        let (f, mut db) = place("damaged");
        let now = crate::now();
        let path = f.0.join("sr-ops-center.db");
        for n in 0..2000 {
            crate::asset::site(&db, &format!("building {n} {}", "x".repeat(200))).unwrap();
        }
        let copy = make(&db, &f.0.join("copies"), now).unwrap();
        db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).unwrap();
        drop(db);
        let mut bytes = fs::read(&path).unwrap();
        let half = bytes.len() / 8192 * 4096;
        bytes[half..half + 8 * 4096].fill(0xff);
        fs::write(&path, &bytes).unwrap();
        db = db::open(&path).unwrap();
        assert!(make(&db, &f.0.join("copies"), now + 1000).is_err(), "damaged data makes no copy");
        let before = back(&mut db, &[], &copy, now + 5000).unwrap();
        assert_eq!(fs::read(before).unwrap(), bytes, "the files are kept as they were");
        assert_eq!(db.query_row("SELECT COUNT(*) FROM base_site", [], |r| r.get::<_, i64>(0)).unwrap(), 2000);
        assert_eq!(db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0)).unwrap(), "ok");
    }

    #[test]
    fn the_second_folder_gets_it_as_soon_as_it_can() {
        let (f, db) = place("second");
        let second = f.0.join("second");
        db::set(&db, SECOND, f.0.join("not there").to_str().unwrap()).unwrap();
        let now = crate::now();
        assert!(run(&db, now).is_err(), "said, not hidden");
        assert_eq!(list(&f.0.join("copies")).len(), 1, "the one here is made all the same");
        db::set(&db, SECOND, second.to_str().unwrap()).unwrap();
        run(&db, now + 1000).unwrap();
        assert_eq!(list(&second), list(&f.0.join("copies")));
    }

    #[test]
    fn back_to_a_copy_and_back_again() {
        let (f, mut db) = place("back");
        let now = crate::now();
        let count = |db: &Connection| db.query_row("SELECT COUNT(*) FROM base_site", [], |r| r.get::<_, i64>(0)).unwrap();
        crate::asset::site(&db, "A").unwrap();
        let copy = make(&db, &f.0.join("copies"), now).unwrap();
        crate::asset::site(&db, "B").unwrap();
        // Another program has the data open, as the web program has.
        let other = db::open(&f.0.join("sr-ops-center.db")).unwrap();
        assert_eq!(count(&other), 2);
        let before = back(&mut db, &[], &copy, now + 5000).unwrap();
        assert_eq!((count(&db), count(&other)), (1, 1));
        back(&mut db, &[], &before, now + 9000).unwrap();
        assert_eq!(count(&other), 2);
        // What is no copy, or a cut one, changes nothing.
        fs::write(f.0.join("text.db"), "no data").unwrap();
        let bytes = fs::read(&copy).unwrap();
        fs::write(f.0.join("cut.db"), &bytes[..bytes.len() / 2]).unwrap();
        Connection::open(f.0.join("strange.db")).unwrap().execute_batch("CREATE TABLE a(b)").unwrap();
        for wrong in ["text.db", "cut.db", "strange.db", "none.db"] {
            assert!(back(&mut db, &[], &f.0.join(wrong), now + 12000).is_err(), "{wrong}");
        }
        let later = f.0.join("later.db");
        fs::copy(&copy, &later).unwrap();
        Connection::open(&later).unwrap().execute("UPDATE base_step SET step=step+1", []).unwrap();
        assert!(back(&mut db, &[], &later, now + 15000).is_err(), "of a newer version");
        assert_eq!(count(&other), 2);
    }

    #[test]
    fn the_second_folder_is_a_whole_path() {
        for good in ["", "\\\\nas\\share", "D:\\copies", "/srv/copies"] {
            assert!(valid_second(good), "{good}");
        }
        for bad in ["copies", "D:", "D:copies", "..\\x"] {
            assert!(!valid_second(bad), "{bad}");
        }
    }
}

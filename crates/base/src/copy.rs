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

/// Puts a copy in the place of the data in this file. When it is damaged so much that it cannot even be opened, its files are set
/// aside as they are and the data is made anew.
pub fn back_at(file: &Path, modules: &[crate::Module], from: &Path, now: i64) -> Result<PathBuf> {
    // First of all: is the copy good?
    drop(source(modules, from)?);
    let why = match db::open(file) {
        Ok(mut db) => return back(&mut db, modules, from, now),
        Err(why) => why,
    };
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
    let damaged =
        why.downcast_ref::<rusqlite::Error>().and_then(rusqlite::Error::sqlite_error_code).is_some_and(|c| matches!(c, DatabaseCorrupt | NotADatabase));
    anyhow::ensure!(damaged, "{} cannot be opened: {why:#}", file.display());
    let before = before(file.parent().ok_or_else(|| anyhow::anyhow!("no folder"))?, now);
    let beside = |end: &str| PathBuf::from(format!("{}{end}", file.display()));
    // The new data is made beside the damaged one. Until it is complete nothing is moved.
    let fresh = [beside(".new-wal"), beside(".new-shm"), beside(".new")];
    let clear = || fresh.iter().filter(|f| f.is_file()).try_for_each(fs::remove_file);
    clear()?;
    let made = db::open(&fresh[2]).and_then(|mut db| {
        put(&mut db, modules, &source(modules, from)?, from, now)?;
        // One file, without a journal beside it.
        db.pragma_update_and_check(None, "journal_mode", "DELETE", |_| Ok(()))?;
        Ok(())
    });
    if let Err(e) = made {
        let _ = clear();
        return Err(e);
    }
    // A folder that is there belongs to an earlier way back.
    let folder = fs::create_dir_all(before.parent().unwrap_or(&before)).and_then(|()| fs::create_dir(&before));
    if let Err(e) = folder {
        let _ = clear();
        anyhow::bail!("{} cannot be made, start this again: {e}", before.display());
    }
    let parts = ["-wal", "-shm", ""].map(|end| (beside(end), before.join(format!("damaged.db{end}"))));
    let bring_back = |why: String| {
        let _ = clear();
        match parts.iter().filter(|(_, there)| there.is_file()).try_for_each(|(here, there)| fs::rename(there, here)) {
            Ok(()) => anyhow::anyhow!("{why}"),
            Err(e) => anyhow::anyhow!("{why}. The damaged files are in {} and could not be put back: {e}", before.display()),
        }
    };
    for (here, there) in parts.iter().filter(|(here, _)| here.is_file()) {
        if let Err(e) = fs::rename(here, there) {
            return Err(bring_back(format!("{} is in use. Stop the service and the application pool and start this again: {e}", here.display())));
        }
    }
    if let Err(e) = fs::rename(&fresh[2], file) {
        return Err(bring_back(format!("the new data cannot be put in its place: {e}")));
    }
    Ok(before.join("damaged.db"))
}

fn before(folder: &Path, now: i64) -> PathBuf {
    folder.join("copies").join(format!("before-going-back-{}", text::local(now).format("%Y%m%d-%H%M%S")))
}

/// `back` for a caller that does not have the list of modules: only a copy made by this same version.
pub fn back_same(db: &mut Connection, from: &Path, now: i64) -> Result<PathBuf> {
    let source = whole(from)?;
    let same = steps(&source)? == steps(db)?;
    anyhow::ensure!(same, "the program was updated since this copy was made");
    let before = before(&home(db).ok_or_else(|| anyhow::anyhow!("no folder"))?, now);
    let before = make(db, &before, now)?;
    rusqlite::backup::Backup::new(&source, db)?.run_to_completion(1000, std::time::Duration::ZERO, None)?;
    db::audit(db, now, "service", "data.back", "base", &from.display().to_string())?;
    Ok(before)
}

fn steps(db: &Connection) -> Result<Vec<(String, i64)>> {
    Ok(db.prepare("SELECT module,step FROM base_step ORDER BY module")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?)
}

/// A copy that is whole and that this version can read.
fn source(modules: &[crate::Module], from: &Path) -> Result<Connection> {
    let source = whole(from)?;
    let steps = steps(&source)?;
    let known = db::known(modules);
    anyhow::ensure!(
        steps.iter().all(|(m, s)| known.iter().any(|(k, t)| k == m && s <= t)),
        "this copy is from a newer version of the product: install that version first"
    );
    Ok(source)
}

/// Puts a copy in the place of the data. What was there is copied first; returns where.
pub fn back(db: &mut Connection, modules: &[crate::Module], from: &Path, now: i64) -> Result<PathBuf> {
    let source = source(modules, from)?;
    let before = before(&home(db).ok_or_else(|| anyhow::anyhow!("no folder"))?, now);
    // The data may be damaged, and that is why somebody goes back.
    let before = make(db, &before, now)
        .or_else(|why| keep(db, &before).map_err(|e| anyhow::anyhow!("what is there now cannot be kept, so nothing was changed: {why}; {e}")))?;
    put(db, modules, &source, from, now)?;
    Ok(before)
}

fn put(db: &mut Connection, modules: &[crate::Module], source: &Connection, from: &Path, now: i64) -> Result<()> {
    rusqlite::backup::Backup::new(source, db)?.run_to_completion(1000, std::time::Duration::ZERO, None)?;
    db::migrate(db, modules)?;
    db::audit(db, now, "server console", "data.back", "base", &from.display().to_string())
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
}

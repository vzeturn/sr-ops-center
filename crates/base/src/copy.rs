//! A copy of the data every night, checked before it counts. The way back to one is in `back`.

use crate::{DAY, Result, db, job, say, text};
use rusqlite::{Connection, OpenFlags};
use std::{
    collections::HashSet,
    fs,
    io::ErrorKind,
    ops::{Deref, DerefMut},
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
pub(crate) fn home(db: &Connection) -> Option<PathBuf> {
    Path::new(db.path().filter(|p| !p.is_empty())?).parent().map(Path::to_path_buf)
}

pub(crate) fn time(now: i64) -> String {
    text::local(now).format("%Y%m%d-%H%M%S").to_string()
}

pub(crate) fn is_time(s: &str) -> bool {
    s.len() == 15 && s.bytes().enumerate().all(|(i, b)| if i == 8 { b == b'-' } else { b.is_ascii_digit() })
}

/// "20270102-230000", and the number of a copy that is not the first one of its second.
/// Only what this program named itself is a copy; nothing else is ever counted or removed.
fn stamp(name: &str) -> Option<(&str, u32)> {
    let (at, more) = name.strip_prefix("sr-ops-center-")?.strip_suffix(".db")?.split_at_checked(15)?;
    let number = if more.is_empty() { 1 } else { more.strip_prefix('-')?.parse().ok().filter(|n| *n > 1)? };
    is_time(at).then_some((at, number))
}

/// The time in the name of a copy.
fn of(name: &str) -> &str {
    stamp(name).map_or("", |s| s.0)
}

pub(crate) fn names(folder: &Path) -> impl Iterator<Item = String> {
    fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|f| f.file_name().into_string().ok())
}

/// The copies in a folder, the newest first.
pub fn list(folder: &Path) -> Vec<String> {
    let mut all: Vec<String> = names(folder).filter(|n| stamp(n).is_some()).collect();
    all.sort_unstable_by(|a, b| stamp(b).cmp(&stamp(a)));
    all
}

/// The newest copy. One that was named while the clock was ahead says nothing about the last night.
fn newest(all: &[String], now: i64) -> Option<&String> {
    let limit = time(now);
    all.iter().find(|n| *of(n) <= *limit)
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
    if newest(&list(&folder), now).is_none_or(|n| *of(n) < *time(due)) {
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

/// One copy now. Half a copy never has the name of a whole one, and no copy takes the place of another one.
pub fn make(db: &Connection, folder: &Path, now: i64) -> Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let (to, half) = free(folder, now)?;
    let done = (|| {
        into(db, &half)?;
        fs::OpenOptions::new().write(true).open(&half)?.sync_all()?;
        whole(&half)?;
        anyhow::Ok(fs::rename(&half, &to)?)
    })();
    if let Err(e) = done {
        let _ = fs::remove_file(&half);
        return Err(e);
    }
    tidy(folder, now);
    Ok(to)
}

/// The first free name of this second, held by its half file: two that are made at once do not meet.
fn free(folder: &Path, now: i64) -> Result<(PathBuf, PathBuf)> {
    for n in 1..1000 {
        let more = if n == 1 { String::new() } else { format!("-{n}") };
        let to = folder.join(format!("sr-ops-center-{}{more}.db", time(now)));
        let half = to.with_extension("part");
        if fresh(&half)? {
            if !to.exists() {
                return Ok((to, half));
            }
            fs::remove_file(&half)?;
        }
    }
    anyhow::bail!("there is no free name for a copy in {}", folder.display())
}

/// Makes an empty file, unless there is one.
fn fresh(path: &Path) -> Result<bool> {
    match fs::OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Everything as it is in this moment. Whoever writes meanwhile does not wait.
fn into(db: &Connection, file: &Path) -> Result<()> {
    db.execute("VACUUM INTO ?1", [file.to_str().ok_or_else(|| anyhow::anyhow!("the name of the folder cannot be used"))?])?;
    Ok(())
}

/// Counts days and not copies: many made by hand on one day do not push out those of the nights before.
/// Names from a clock that was ahead come last, otherwise they would stay for ever and the new ones would go.
fn tidy(folder: &Path, now: i64) {
    let (limit, mut days) = (time(now), HashSet::new());
    let (past, ahead): (Vec<String>, Vec<String>) = list(folder).into_iter().partition(|n| *of(n) <= *limit);
    for one in past.iter().chain(&ahead) {
        days.insert(&of(one)[..8]);
        if days.len() > KEPT {
            let _ = fs::remove_file(folder.join(one));
        }
    }
    // Half files of a program that was killed.
    let old = time(now - DAY);
    for half in names(folder) {
        let of_ours = half.strip_suffix(".part").and_then(|n| stamp(&format!("{n}.db")).map(|s| *s.0 < *old));
        if of_ours == Some(true) {
            let _ = fs::remove_file(folder.join(half));
        }
    }
}

/// A file of its own to try something on, with the only connection to it. It goes when this value goes; what a program that was
/// killed left behind goes at the next start with `sweep`.
pub struct Trial {
    db: Option<Connection>,
    path: PathBuf,
}

/// What is tried in the web, and what is made ready before somebody goes back: each program sweeps only its own.
pub const TRIAL: &str = "trial-";
pub const READY: &str = "ready-";

impl Trial {
    /// The data of now. Whoever works on the real one does not wait.
    pub fn of(db: &Connection) -> Result<Trial> {
        let mut trial = Trial::named(&folder(db).ok_or_else(|| anyhow::anyhow!("no file"))?, TRIAL)?;
        into(db, &trial.path)?;
        trial.open()?;
        Ok(trial)
    }

    pub(crate) fn empty(folder: &Path) -> Result<Trial> {
        let mut trial = Trial::named(folder, READY)?;
        trial.open()?;
        Ok(trial)
    }

    fn named(folder: &Path, kind: &str) -> Result<Trial> {
        fs::create_dir_all(folder)?;
        for n in 1..1000 {
            let path = folder.join(format!("{kind}{n}.db"));
            if fresh(&path)? {
                return Ok(Trial { db: None, path });
            }
        }
        anyhow::bail!("there is no free name for a trial in {}", folder.display())
    }

    /// After a crash nobody needs this file, so nothing waits until it is on the disk.
    fn open(&mut self) -> Result<()> {
        let db = Connection::open(&self.path)?;
        db.execute_batch("PRAGMA journal_mode=MEMORY; PRAGMA synchronous=OFF; PRAGMA foreign_keys=ON; PRAGMA temp_store=MEMORY;")?;
        self.db = Some(db);
        Ok(())
    }
}

impl Deref for Trial {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        self.db.as_ref().expect("open until it is dropped")
    }
}

impl DerefMut for Trial {
    fn deref_mut(&mut self) -> &mut Connection {
        self.db.as_mut().expect("open until it is dropped")
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        // Windows does not remove a file that is still open.
        drop(self.db.take());
        if let Err(e) = fs::remove_file(&self.path) {
            eprintln!("{}: {e}", self.path.display());
        }
    }
}

/// Removes what a program that was killed left behind.
pub fn sweep(db: &Connection, kind: &str) {
    let Some(folder) = folder(db) else { return };
    let number = |n: &str| n.strip_prefix(kind)?.strip_suffix(".db")?.parse::<u32>().ok();
    for one in names(&folder).filter(|n| number(n).is_some()) {
        let _ = fs::remove_file(folder.join(one));
    }
}

/// Opens a file only to read it and checks that it is whole and ours.
pub(crate) fn whole(path: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let said: String = db.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    anyhow::ensure!(said == "ok", "the copy is damaged: {said}");
    let ours: bool =
        db.query_row("SELECT COUNT(*)=3 FROM sqlite_schema WHERE type='table' AND name IN ('base_step','base_asset','base_audit')", [], |r| r.get(0))?;
    anyhow::ensure!(ours, "this is not a copy of the data of this product");
    Ok(db)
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
    let (day, time_of) = of(newest).split_at(8);
    let (y, m, d, h, min) = (&day[..4], &day[4..6], &day[6..], &time_of[1..3], &time_of[3..5]);
    let n = all.len();
    // A day and a half without a copy is too long, also when nothing reported an error.
    let fresh = *of(newest) >= *time(v.now - DAY - DAY / 2);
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

    #[test]
    fn a_copy_never_takes_the_place_of_another_one() {
        let folder = std::env::temp_dir().join(format!("sr-ops-copy-names-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let mut db = db::open(&folder.join("t.db")).unwrap();
        db::migrate(&mut db, &[]).unwrap();
        let (now, copies) = (crate::now(), folder.join("copies"));
        let first = make(&db, &copies, now).unwrap();
        let bytes = fs::read(&first).unwrap();
        db::set(&db, "one.more", "1").unwrap();
        let both = std::thread::scope(|all| {
            let more = [1, 2].map(|_| all.spawn(|| make(&db::open(&folder.join("t.db")).unwrap(), &copies, now).unwrap()));
            more.map(|m| m.join().unwrap())
        });
        assert_ne!(both[0], both[1], "two at once have two names");
        assert_eq!(fs::read(&first).unwrap(), bytes, "the first one is what it was");
        let all = list(&copies);
        assert_eq!(all.len(), 3);
        assert!(all[0].ends_with("-3.db") && all[1].ends_with("-2.db"), "{all:?}");
        assert_eq!(copies.join(&all[2]), first);
        assert!(newest(&all, now).is_some() && newest(&all, now - DAY).is_none());
        // What a killed program left behind goes: the trial at the next start, the half copy after a day.
        drop(Trial::of(&db).unwrap());
        for left in ["trial-1.db", "ready-1.db", "trial-of mine.db", "sr-ops-center-20200101-000000.part"] {
            fs::write(copies.join(left), "x").unwrap();
        }
        sweep(&db, TRIAL);
        make(&db, &copies, now).unwrap();
        let left = |n: &str| copies.join(n).exists();
        assert!(!left("trial-1.db") && left("ready-1.db") && left("trial-of mine.db") && !left("sr-ops-center-20200101-000000.part"));
        drop(db);
        fs::remove_dir_all(folder).unwrap();
    }
}

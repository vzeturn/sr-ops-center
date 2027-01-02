//! Going back to a copy: from damaged data, while somebody writes, and what is kept of the time before.

use base::{back, copy, db, now, rusqlite::Connection};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn place(name: &str) -> (Folder, PathBuf, Connection) {
    let folder = std::env::temp_dir().join(format!("sr-ops-back-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("sr-ops-center.db");
    let mut db = db::open(&path).unwrap();
    db::migrate(&mut db, &[]).unwrap();
    (Folder(folder), path, db)
}

fn one(db: &Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn back_from_damaged_data() {
    let (f, path, db) = place("damaged");
    let now = now();
    for n in 0..2000 {
        base::asset::site(&db, &format!("building {n} {}", "x".repeat(200))).unwrap();
    }
    let made = copy::make(&db, &f.0.join("copies"), now).unwrap();
    db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).unwrap();
    drop(db);
    let mut bytes = fs::read(&path).unwrap();
    let half = bytes.len() / 8192 * 4096;
    bytes[half..half + 8 * 4096].fill(0xff);
    fs::write(&path, &bytes).unwrap();
    assert!(copy::make(&db::open(&path).unwrap(), &f.0.join("copies"), now + 1000).is_err(), "damaged data makes no copy");
    // The page does not go back when the rights and keys of now cannot be carried over; the command line does, and says so.
    assert!(back::back(&mut db::open(&path).unwrap(), &[], &made, "admin", now + 3000, &|_, _| Ok(())).is_err());
    let (before, carried) = back::back_at(&path, &[], &made, now + 5000).unwrap();
    assert!(!carried);
    assert_eq!(fs::read(before).unwrap(), bytes, "the files are kept as they were");
    let db = db::open(&path).unwrap();
    assert_eq!(one(&db, "SELECT COUNT(*) FROM base_site"), 2000);
    assert_eq!(db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0)).unwrap(), "ok");
}

#[test]
fn nothing_that_is_written_while_somebody_goes_back_is_lost_without_a_word() {
    let (f, path, mut db) = place("writer");
    let now = now();
    let made = copy::make(&db, &f.0.join("copies"), now).unwrap();
    for (turn, count) in [(1, 30), (2, 2000)] {
        let (stop, began) = (std::sync::atomic::AtomicBool::new(false), std::sync::Barrier::new(2));
        let (written, done) = std::thread::scope(|all| {
            let writer = all.spawn(|| {
                let db = db::open(&path).unwrap();
                let mut written = Vec::new();
                began.wait();
                for n in 0..count {
                    if stop.load(std::sync::atomic::Ordering::Relaxed) {
                        break;
                    }
                    let name = format!("{turn}-{n}");
                    db::set(&db, &name, "1").unwrap();
                    written.push(name);
                    std::thread::sleep(Duration::from_millis(3));
                }
                written
            });
            began.wait();
            let done = back::back(&mut db, &[], &made, "admin", now + turn * 10_000, &|_, _| Ok(()));
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            (writer.join().unwrap(), done)
        });
        let kept = done.as_ref().ok().map(|kept| db::open(kept).unwrap());
        for name in written {
            let there = |db: &Connection| db::setting(db, &name).unwrap().is_some();
            assert!(there(&db) || kept.as_ref().is_some_and(there), "{name} is gone; {done:?}");
        }
        if let Err(e) = done {
            assert!(e.downcast_ref::<base::desk::Refused>().is_some(), "{e:#}");
        }
    }
    back::back(&mut db, &[], &made, "admin", now + 60_000, &|_, _| Ok(())).unwrap();
}

#[test]
fn the_data_from_before_the_last_three_ways_back_is_kept() {
    let (f, _, mut db) = place("three");
    let (now, copies) = (now(), f.0.join("copies"));
    let made = copy::make(&db, &copies, now).unwrap();
    let kept: Vec<PathBuf> = (1..=5).map(|n| back::back(&mut db, &[], &made, "admin", now + n * 1000, &|_, _| Ok(())).unwrap()).collect();
    assert_eq!(kept.iter().map(|k| k.is_file()).collect::<Vec<_>>(), [false, false, true, true, true]);
    let folders = fs::read_dir(&copies).unwrap().flatten().filter(|e| e.path().is_dir()).count();
    assert_eq!(folders, 3);
    assert!(Path::new(&made).is_file(), "the copy itself stays");
}

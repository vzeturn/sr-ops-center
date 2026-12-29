//! Takes over the data of a product that this one replaces. The file of the old product is copied first and never changed.

use crate::{Module, Result, asset, bail, db};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    ffi::OsString,
    fmt::Write,
    fs::{self, File},
    io::{self, BufReader, ErrorKind, Read},
    path::{Path, PathBuf},
    time::Duration,
};

/// What a module takes over from one old product.
pub struct Old {
    /// Name of the old product; several modules may name the same one.
    pub product: &'static str,
    /// Tables that only this product has.
    pub tables: &'static [&'static str],
    pub take: fn(&Connection, &Connection, i64) -> Result<Vec<Count>>,
}

/// One kind of thing in the old data. Every single one is taken, was taken before, or is left with a reason.
#[derive(Debug, Default)]
pub struct Count {
    pub what: &'static str,
    pub there: i64,
    pub taken: i64,
    pub known: i64,
    pub left: Vec<Left>,
}

#[derive(Debug, Default)]
pub struct Left {
    pub n: i64,
    pub why: String,
    /// Their names in the old product, as far as somebody has to look at them.
    pub which: Vec<String>,
}

impl Count {
    pub fn of(what: &'static str, old: &Connection, table: &str) -> Result<Count> {
        Ok(Count { what, there: rows(old, table)?, ..Count::default() })
    }
    /// All of them stay in the old file.
    pub fn stay(what: &'static str, old: &Connection, table: &str, why: &str) -> Result<Count> {
        let mut c = Count::of(what, old, table)?;
        c.leave(c.there, why);
        Ok(c)
    }
    pub fn leave(&mut self, n: i64, why: impl Into<String>) {
        let why = why.into();
        if n > 0 {
            match self.left.iter_mut().find(|l| l.why == why) {
                Some(l) => l.n += n,
                None => self.left.push(Left { n, why, which: Vec::new() }),
            }
        }
    }
    /// One that somebody has to look at.
    pub fn leave_one(&mut self, name: &str, why: &str) {
        self.leave(1, why);
        if let Some(l) = self.left.iter_mut().find(|l| l.why == why) {
            l.which.push(name.to_string());
        }
    }
    fn adds_up(&self) -> bool {
        self.there == self.taken + self.known + self.left.iter().map(|l| l.n).sum::<i64>()
    }
}

/// Whether one thing of the old data was taken over by an earlier run, and as what. Only what is written down counts:
/// both programs give the same numbers to different things, so a number alone says nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seen {
    New,
    Same(i64),
    /// Taken over before, but the old data says something else now.
    Changed(i64),
}

fn digest(content: &[&str]) -> Vec<u8> {
    let mut d = Sha256::new();
    for part in content {
        d.update((part.len() as u64).to_le_bytes());
        d.update(part);
    }
    d.finalize().to_vec()
}

pub fn seen(db: &Connection, product: &str, kind: &str, key: &str, content: &[&str]) -> Result<Seen> {
    let was: Option<(i64, Vec<u8>)> = db
        .prepare_cached("SELECT item,content FROM base_taken WHERE product=?1 AND kind=?2 AND key=?3")?
        .query_row([product, kind, key], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    Ok(match was {
        None => Seen::New,
        Some((item, c)) if c == digest(content) => Seen::Same(item),
        Some((item, _)) => Seen::Changed(item),
    })
}

/// Writes down that this thing is `item` here, with what the old data says about it now.
pub fn note(db: &Connection, product: &str, kind: &str, key: &str, content: &[&str], item: i64, now: i64) -> Result<()> {
    db.prepare_cached(
        "INSERT INTO base_taken(product,kind,key,item,content,at) VALUES(?1,?2,?3,?4,?5,?6)
         ON CONFLICT(product,kind,key) DO UPDATE SET item=excluded.item,content=excluded.content,at=excluded.at",
    )?
    .execute(params![product, kind, key, item, digest(content), now])?;
    Ok(())
}

fn rows(c: &Connection, table: &str) -> Result<i64> {
    Ok(c.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?)
}

fn has(c: &Connection, table: &str) -> Result<bool> {
    Ok(c.query_row("SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?1", [table], |_| Ok(())).optional()?.is_some())
}

const KUMA: Old = Old { product: "kuma-dash", tables: &["incidents", "samples", "latency"], take: order };

/// Reads `file`, and with `go` keeps what it takes. Says in words what was there and what became of it.
pub fn take(db: &mut Connection, modules: &[Module], file: &Path, folder: &Path, now: i64, go: bool) -> Result<String> {
    if !file.is_file() {
        bail!("there is no file {}", file.display());
    }
    // The copy is what is read. It stays in the data folder, because not everything of the old product has a place here.
    let kept = folder.join("old");
    fs::create_dir_all(&kept)?;
    let name = file.file_stem().map_or_else(|| "old".into(), |n| n.to_string_lossy().into_owned());
    let copy = kept.join(format!("{name}-{now}.db"));
    if copy.exists() {
        bail!("{} is there already. Run this again in a second", copy.display());
    }
    let done = copy_whole(file, &copy, Duration::from_millis(400)).and_then(|()| read(db, modules, &copy, now, go));
    if !go || done.is_err() {
        for end in ["", "-wal", "-journal", "-shm"] {
            let _ = fs::remove_file(beside(&copy, end));
        }
        // Goes only when nothing of an earlier run is in it.
        let _ = fs::remove_dir(&kept);
    }
    let mut text = done?;
    if go {
        let _ = writeln!(text, "Taken over. A copy of the old file is kept: {}", copy.display());
    } else {
        text.push_str("Only looked, nothing was changed. The same command with \"go\" at the end takes it over.\n");
    }
    Ok(text)
}

fn beside(p: &Path, end: &str) -> PathBuf {
    let mut name = OsString::from(p);
    name.push(end);
    name.into()
}

fn open(p: &Path) -> Result<Option<BufReader<File>>> {
    match File::open(p) {
        Ok(f) => Ok(Some(BufReader::with_capacity(1 << 20, f))),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn alike(a: &Path, b: &Path) -> Result<bool> {
    let (mut a, mut b) = match (open(a)?, open(b)?) {
        (Some(a), Some(b)) => (a, b),
        (a, b) => return Ok(a.is_none() && b.is_none()),
    };
    let (mut x, mut y) = (vec![0; 1 << 16], vec![0; 1 << 16]);
    loop {
        let n = a.read(&mut x)?;
        if n == 0 {
            return Ok(b.read(&mut y)? == 0);
        }
        if b.read_exact(&mut y[..n]).is_err() || x[..n] != y[..n] {
            return Ok(false);
        }
    }
}

/// Copies the file with the changes that stand beside it. The old program may be writing meanwhile, so all of them are
/// compared once more after the last one was copied: only when nothing moved are they from one and the same moment.
fn copy_whole(from: &Path, to: &Path, wait: Duration) -> Result<()> {
    const ENDS: [&str; 3] = ["", "-wal", "-journal"];
    for turn in 0..5 {
        if turn > 0 {
            std::thread::sleep(wait);
        }
        for end in ENDS {
            let (from, to) = (beside(from, end), beside(to, end));
            // Opened like any reader, so the old program can go on writing meanwhile; the copy function of Windows would keep it out.
            match File::open(&from) {
                Ok(mut from) => drop(io::copy(&mut from, &mut File::create(&to)?)?),
                Err(e) if e.kind() == ErrorKind::NotFound && !end.is_empty() => {
                    if to.exists() {
                        fs::remove_file(&to)?;
                    }
                }
                Err(e) => return Err(e.into()),
            }
        }
        if ENDS.iter().map(|end| alike(&beside(from, end), &beside(to, end))).collect::<Result<Vec<_>>>()?.into_iter().all(|same| same) {
            return Ok(());
        }
    }
    bail!("the old program is writing without a pause. Stop it for a moment and run this again")
}

fn read(db: &mut Connection, modules: &[Module], copy: &Path, now: i64, go: bool) -> Result<String> {
    let old = Connection::open(copy)?;
    // Changes that the old program had not yet put into its file are put there now.
    let sound: String = old
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .map_err(|e| crate::anyhow!("this is not a database, or it was copied while the old program was writing: {e}"))?;
    if sound != "ok" {
        bail!("the file is damaged, or it was copied while the old program was writing. Stop the old program and copy it again");
    }
    old.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA query_only=ON;")?;
    let mut all = Vec::new();
    for o in std::iter::once(&KUMA).chain(modules.iter().flat_map(|m| m.old)) {
        let mut missing = Vec::new();
        for t in o.tables {
            if !has(&old, t)? {
                missing.push(*t);
            }
        }
        all.push((o, missing));
    }
    let Some(product) = all.iter().find(|(_, missing)| missing.is_empty()).map(|(o, _)| o.product) else {
        bail!("this is not the database of a product that can be taken over (kuma-dash or grc-dashboard)");
    };
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    let mut text = format!("Data of {product}\n{:<24}{:>8}{:>8}{:>10}{:>8}\n", "", "there", "taken", "had it", "left");
    let mut detail = String::new();
    for (o, missing) in all.iter().filter(|(o, _)| o.product == product) {
        if !missing.is_empty() {
            let tables = o.tables.join(", ");
            writeln!(text, "NOT READ: {tables}\n    this file has no table {}, so nothing of this part was taken", missing.join(", "))?;
            write!(detail, "not read: {tables} ")?;
            continue;
        }
        for c in (o.take)(&tx, &old, now)? {
            if !c.adds_up() {
                bail!("the numbers of \"{}\" do not add up, so nothing was taken: {c:?}", c.what);
            }
            let left: i64 = c.left.iter().map(|l| l.n).sum();
            writeln!(text, "{:<24}{:>8}{:>8}{:>10}{:>8}", c.what, c.there, c.taken, c.known, left)?;
            for l in &c.left {
                writeln!(text, "    {} left: {}", l.n, l.why)?;
                for some in l.which.chunks(12) {
                    writeln!(text, "      {}", some.join(", "))?;
                }
            }
            write!(detail, "{} {}/{} ", c.what, c.taken, c.there)?;
        }
    }
    if go {
        db::audit(&tx, now, "server console", "old.take", product, detail.trim())?;
        tx.commit()?;
    }
    Ok(text)
}

/// Which device stood behind which, by their names, and what has no place here.
fn order(db: &Connection, old: &Connection, _now: i64) -> Result<Vec<Count>> {
    let text: Option<String> = old.query_row("SELECT v FROM settings WHERE k='TOPOLOGY'", [], |r| r.get(0)).optional()?;
    let uplinks: HashMap<String, String> = text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let mut lines = Count { what: "devices behind others", there: uplinks.len() as i64, ..Count::default() };
    let find = |name: &str| -> Result<Option<(i64, Option<i64>)>> {
        let all: Vec<(i64, Option<i64>)> = db
            .prepare_cached("SELECT id,behind FROM base_asset WHERE removed IS NULL AND name=?1 COLLATE NOCASE LIMIT 2")?
            .query_map([name.trim()], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(if let [one] = all[..] { Some(one) } else { None })
    };
    let mut names: Vec<_> = uplinks.iter().collect();
    names.sort();
    for (name, front) in names {
        if front.trim().is_empty() {
            lines.leave(1, "nothing stands in front of it");
            continue;
        }
        match (find(name)?, find(front)?) {
            (Some((_, Some(now))), Some((f, _))) if now == f => lines.known += 1,
            (Some((_, Some(_))), Some(_)) => lines.leave(1, "another order was entered here already"),
            (Some((id, None)), Some((f, _))) => match asset::set_behind(db, id, Some(f)) {
                Ok(()) => lines.taken += 1,
                Err(_) => lines.leave(1, "would be a circle"),
            },
            _ => lines.leave(1, "the device is not here. Take over the devices from Uptime Kuma first, then run this again"),
        }
    }
    let own = "the measurements of the old program stay in the kept copy; here they begin anew";
    let mut settings = Count::of("settings", old, "settings")?;
    settings.leave(settings.there, "accounts, passwords, limits and connections are entered anew under Settings");
    Ok(vec![
        lines,
        Count::stay("samples", old, "samples", own)?,
        Count::stay("response times", old, "latency", own)?,
        settings,
        Count::stay("audit log", old, "audit", "it stays complete in the kept copy")?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn a_copy_of_a_file_in_use_is_of_one_moment() {
        let folder = std::env::temp_dir().join(format!("sr-ops-whole-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (from, to) = (folder.join("a.db"), folder.join("b.db"));
        let number = |p: &Path, end: &str| u64::from_le_bytes(fs::read(beside(p, end)).unwrap()[..].try_into().unwrap());
        let put = |end: &str, n: u64| {
            use std::io::Write;
            fs::OpenOptions::new().create(true).truncate(false).write(true).open(beside(&from, end)).unwrap().write_all(&n.to_le_bytes()).unwrap();
        };
        put("", 0);
        put("-wal", 0);
        let stop = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                for n in 1.. {
                    put("-wal", n);
                    put("", n);
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                }
            });
            for _ in 0..200 {
                if copy_whole(&from, &to, Duration::ZERO).is_ok() {
                    let (file, wal) = (number(&to, ""), number(&to, "-wal"));
                    assert!(wal == file || wal == file + 1, "the file is of {file} and its changes are of {wal}");
                }
            }
            stop.store(true, Ordering::Relaxed);
        });
        copy_whole(&from, &to, Duration::ZERO).unwrap();
        assert_eq!(number(&from, ""), number(&to, ""));
        // What stood beside it is gone, so nothing old may stay beside the copy.
        fs::remove_file(beside(&from, "-wal")).unwrap();
        fs::write(beside(&from, "-journal"), "x").unwrap();
        copy_whole(&from, &to, Duration::ZERO).unwrap();
        assert!(!beside(&to, "-wal").exists() && beside(&to, "-journal").exists());
        fs::remove_dir_all(folder).unwrap();
    }
}

//! Takes over the data of a product that this one replaces. The file of the old product is copied first and never changed.

use crate::{Module, Result, asset, bail, db};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use std::{collections::HashMap, fmt::Write, path::Path};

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
    pub left: Vec<(i64, String)>,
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
            match self.left.iter_mut().find(|l| l.1 == why) {
                Some(l) => l.0 += n,
                None => self.left.push((n, why)),
            }
        }
    }
    fn adds_up(&self) -> bool {
        self.there == self.taken + self.known + self.left.iter().map(|l| l.0).sum::<i64>()
    }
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
    std::fs::create_dir_all(&kept)?;
    let name = file.file_stem().map_or_else(|| "old".into(), |n| n.to_string_lossy().into_owned());
    let copy = kept.join(format!("{name}-{now}.db"));
    let beside = |p: &Path, end: &str| {
        let mut name = p.as_os_str().to_owned();
        name.push(end);
        std::path::PathBuf::from(name)
    };
    std::fs::copy(file, &copy)?;
    if beside(file, "-wal").is_file() {
        std::fs::copy(beside(file, "-wal"), beside(&copy, "-wal"))?;
    }
    let done = read(db, modules, &copy, now, go);
    if !go || done.is_err() {
        for end in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(beside(&copy, end));
        }
    }
    let mut text = done?;
    if go {
        let _ = writeln!(text, "Taken over. A copy of the old file is kept: {}", copy.display());
    } else {
        text.push_str("Only looked, nothing was changed. The same command with \"go\" at the end takes it over.\n");
    }
    Ok(text)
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
    let mut fits = Vec::new();
    for o in std::iter::once(&KUMA).chain(modules.iter().flat_map(|m| m.old)) {
        if o.tables.iter().map(|t| has(&old, t)).collect::<Result<Vec<_>>>()?.into_iter().all(|there| there) {
            fits.push(o);
        }
    }
    let Some(product) = fits.first().map(|o| o.product) else {
        bail!("this is not the database of a product that can be taken over (kuma-dash or grc-dashboard)");
    };
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    let mut text = format!("Data of {product}\n{:<24}{:>8}{:>8}{:>10}{:>8}\n", "", "there", "taken", "had it", "left");
    let mut detail = String::new();
    for o in fits.iter().filter(|o| o.product == product) {
        for c in (o.take)(&tx, &old, now)? {
            if !c.adds_up() {
                bail!("the numbers of \"{}\" do not add up, so nothing was taken: {c:?}", c.what);
            }
            let left: i64 = c.left.iter().map(|l| l.0).sum();
            writeln!(text, "{:<24}{:>8}{:>8}{:>10}{:>8}", c.what, c.there, c.taken, c.known, left)?;
            for (n, why) in &c.left {
                writeln!(text, "    {n} left: {why}")?;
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
        Count::stay("changes of state", old, "events", own)?,
        Count::stay("samples", old, "samples", own)?,
        Count::stay("response times", old, "latency", own)?,
        settings,
        Count::stay("audit log", old, "audit", "it stays complete in the kept copy")?,
    ])
}

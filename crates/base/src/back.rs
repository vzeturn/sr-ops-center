//! The way back to a copy. What a person took away since the copy was made does not come back with it: before the copy is used,
//! the base and every module carry over who may come in, what is switched off, and the keys of now.

use crate::{
    Module, Result,
    copy::{self, Trial, home, make, names, whole},
    db, net, refuse,
};
use rusqlite::{
    Connection, TransactionBehavior,
    backup::{Backup, StepResult},
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    thread::sleep,
    time::{Duration, Instant},
};

/// So often is kept anew what is there now, when somebody wrote meanwhile.
const TRIES: u32 = 5;
/// The data from before so many ways back stay; each may be as large as everything.
const KEPT: usize = 3;
const BEFORE: &str = "before-going-back-";

/// Writes the last words into the copy before it is used: what came of the wish. It is told where the data of now is kept.
pub type Last<'a> = &'a dyn Fn(&Connection, &Path) -> Result<()>;

/// Keeps the files as they are, when what is in them cannot be read any more. Returns the first of them.
fn keep(db: &Connection, folder: &Path) -> Result<PathBuf> {
    let from = db.path().filter(|p| !p.is_empty()).ok_or_else(|| anyhow::anyhow!("no file"))?;
    fs::create_dir_all(folder)?;
    let to = folder.join("damaged.db");
    anyhow::ensure!(!to.exists(), "{} is there already", to.display());
    fs::copy(from, &to)?;
    let changes = format!("{from}-wal");
    if Path::new(&changes).is_file() {
        fs::copy(&changes, folder.join("damaged.db-wal"))?;
    }
    Ok(to)
}

/// For the command line, where somebody goes back also because the data of now is damaged. When it cannot even be opened, its files
/// are set aside as they are and the data is made anew. Returns where the data of now is kept, and whether the keys and the rights
/// of now were carried over.
pub fn back_at(file: &Path, modules: &[Module], from: &Path, now: i64) -> Result<(PathBuf, bool)> {
    // First of all: is the copy good?
    drop(source(modules, from)?);
    let why = match db::open(file) {
        Ok(mut db) => return swap(&mut db, modules, from, "server console", now, false, &|_, _| Ok(())),
        Err(why) => why,
    };
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
    let damaged =
        why.downcast_ref::<rusqlite::Error>().and_then(rusqlite::Error::sqlite_error_code).is_some_and(|c| matches!(c, DatabaseCorrupt | NotADatabase));
    anyhow::ensure!(damaged, "{} cannot be opened: {why:#}", file.display());
    let folder = file.parent().ok_or_else(|| anyhow::anyhow!("no folder"))?;
    let before = before(folder, now);
    let beside = |end: &str| PathBuf::from(format!("{}{end}", file.display()));
    // The new data is made beside the damaged one. Until it is complete nothing is moved.
    let fresh = [beside(".new-wal"), beside(".new-shm"), beside(".new")];
    let clear = || fresh.iter().filter(|f| f.is_file()).try_for_each(fs::remove_file);
    clear()?;
    let made = db::open(&fresh[2]).and_then(|mut db| {
        let ready = ready(&folder.join("copies"), modules, from, None, "server console", now, &|_| Ok(()))?;
        Backup::new(&ready, &mut db)?.run_to_completion(1000, Duration::ZERO, None)?;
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
    tidy(&before);
    Ok((before.join("damaged.db"), false))
}

fn before(folder: &Path, now: i64) -> PathBuf {
    folder.join("copies").join(format!("{BEFORE}{}", copy::time(now)))
}

/// Keeps the newest; the one just made always.
fn tidy(made: &Path) {
    let Some(folder) = made.parent() else { return };
    let mut all: Vec<String> = names(folder).filter(|n| n.strip_prefix(BEFORE).is_some_and(copy::is_time)).collect();
    all.sort_unstable_by(|a, b| b.cmp(a));
    all.retain(|n| folder.join(n) != made);
    for old in all.iter().skip(KEPT - 1) {
        if let Err(e) = fs::remove_dir_all(folder.join(old)) {
            eprintln!("{old}: {e}");
        }
    }
}

/// How far the structure of a file goes.
fn steps(db: &Connection) -> Result<BTreeMap<String, i64>> {
    Ok(db.prepare("SELECT module,step FROM base_step")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?)
}

/// A copy that is whole and that this version can read.
fn source(modules: &[Module], from: &Path) -> Result<Connection> {
    let source = whole(from)?;
    let known = db::known(modules);
    anyhow::ensure!(
        steps(&source)?.iter().all(|(m, s)| known.iter().any(|(k, t)| k == m && s <= t)),
        "this copy is from a newer version of the product: install that version first"
    );
    Ok(source)
}

/// Puts a copy in the place of the data. What was there is kept first; returns where. Nothing that was written is lost without a
/// word: it is in what was kept, or nothing was changed.
pub fn back(db: &mut Connection, modules: &[Module], from: &Path, who: &str, now: i64, last: Last) -> Result<PathBuf> {
    Ok(swap(db, modules, from, who, now, true, last)?.0)
}

/// `must`: only when the keys and the rights of now can be carried over.
fn swap(db: &mut Connection, modules: &[Module], from: &Path, who: &str, now: i64, must: bool, last: Last) -> Result<(PathBuf, bool)> {
    let home = home(db).ok_or_else(|| anyhow::anyhow!("no folder"))?;
    let (before, copies) = (before(&home, now), home.join("copies"));
    // Another connection sees what anybody writes, also while this one holds the lock.
    let look = Connection::open(db.path().unwrap_or_default())?;
    look.busy_timeout(db::PATIENCE)?;
    let version = || look.query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0)).ok();
    for turn in 0..TRIES {
        sleep(Duration::from_millis(200) * turn);
        let seen = version();
        let mut readable = true;
        let kept = match make(db, &before, now) {
            Ok(kept) => kept,
            Err(why) if must => return Err(why),
            Err(why) => {
                readable = false;
                keep(db, &before).map_err(|e| anyhow::anyhow!("what is there now cannot be kept, so nothing was changed: {why}; {e}"))?
            }
        };
        let forget = |kept: &Path| {
            let _ = fs::remove_file(kept);
            let _ = fs::remove_file(kept.with_extension("db-wal"));
            // Only when nothing else is in it.
            let _ = fs::remove_dir(&before);
        };
        let done = (|| {
            let same = readable && whole(&kept).and_then(|k| steps(&k))?.iter().map(|(m, s)| (m.as_str(), *s)).eq(known(modules));
            if must && !same {
                return Err(refuse(
                    "Phần mềm đã được cập nhật nửa chừng. Hãy khởi động lại dịch vụ.",
                    "The program was updated half way. Restart the service.",
                ));
            }
            let ready = ready(&copies, modules, from, same.then_some(kept.as_path()), who, now, &|tx| last(tx, &kept))?;
            let swap = Backup::new(&ready, db)?;
            // Takes the lock without writing. From here on nobody writes until the swap is done.
            let began = Instant::now();
            while matches!(swap.step(0)?, StepResult::Busy | StepResult::Locked) {
                anyhow::ensure!(began.elapsed() < db::PATIENCE, "somebody else holds the data");
                sleep(Duration::from_millis(20));
            }
            if version() != seen {
                return Ok(None);
            }
            swap.run_to_completion(1000, Duration::ZERO, None)?;
            Ok(Some(same))
        })();
        match done {
            Ok(Some(carried)) => {
                tidy(&before);
                return Ok((kept, carried));
            }
            Ok(None) => forget(&kept),
            Err(e) => {
                forget(&kept);
                return Err(e);
            }
        }
    }
    Err(refuse(
        "Có người hoặc chương trình đang ghi liên tục nên chưa quay lại, chưa đổi gì. Hãy thử lại khi vắng người.",
        "Somebody or something keeps writing, so nothing was changed. Try again when nobody works on it.",
    ))
}

fn known(modules: &[Module]) -> impl Iterator<Item = (&str, i64)> {
    db::known(modules).into_iter().collect::<BTreeMap<_, _>>().into_iter()
}

/// The copy in a file of its own, as it will be used. The copy itself stays what it is.
fn ready(
    folder: &Path,
    modules: &[Module],
    from: &Path,
    present: Option<&Path>,
    who: &str,
    now: i64,
    last: &dyn Fn(&Connection) -> Result<()>,
) -> Result<Trial> {
    let mut db = Trial::empty(folder)?;
    Backup::new(&source(modules, from)?, &mut db)?.run_to_completion(1000, Duration::ZERO, None)?;
    db::migrate(&mut db, modules)?;
    // What is carried over is checked at the end and not row by row.
    db.pragma_update(None, "foreign_keys", false)?;
    if let Some(present) = present {
        db.execute("ATTACH ?1 AS present", [present.to_str().ok_or_else(|| anyhow::anyhow!("the name of the folder cannot be used"))?])?;
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let loose = || tx.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| r.get::<_, i64>(0));
    let before = loose()?;
    if present.is_some() {
        for module in modules {
            if let Some(carry) = module.carry {
                carry(&tx, now)?;
            }
        }
        carry(&tx)?;
        anyhow::ensure!(loose()? <= before, "what is carried over does not fit the copy");
    }
    tx.execute("DELETE FROM base_session", [])?;
    db::audit(&tx, now, who, "data.back", "base", &from.display().to_string())?;
    last(&tx)?;
    tx.commit()?;
    if present.is_some() {
        db.execute("DETACH present", [])?;
    }
    Ok(db)
}

/// A setting as it is now.
pub fn setting(db: &Connection, key: &str) -> Result<()> {
    db.execute("DELETE FROM main.base_setting WHERE key=?1", [key])?;
    db.execute("INSERT INTO main.base_setting SELECT * FROM present.base_setting WHERE key=?1", [key])?;
    Ok(())
}

/// Who may come in, the keys, the screens and which networks count as ours are those of now. The log keeps every line.
fn carry(db: &Connection) -> Result<()> {
    db.execute_batch(
        "DELETE FROM main.base_grant; INSERT INTO main.base_grant SELECT * FROM present.base_grant;
         DELETE FROM main.base_key; INSERT INTO main.base_key SELECT * FROM present.base_key;
         DELETE FROM main.base_key_next; INSERT INTO main.base_key_next SELECT * FROM present.base_key_next;
         DELETE FROM main.base_screen; INSERT INTO main.base_screen SELECT * FROM present.base_screen;
         INSERT INTO main.base_audit(at,who,action,ref,detail) SELECT at,who,action,ref,detail FROM present.base_audit p
           WHERE NOT EXISTS(SELECT 1 FROM main.base_audit m WHERE m.id=p.id AND (m.at,m.who,m.action,m.ref,m.detail)=(p.at,p.who,p.action,p.ref,p.detail))
           ORDER BY p.id;",
    )?;
    // Without the first one the setup would be open to anybody again, when the copy is from before it.
    ["setup.done", "net.internal", net::RANGES].into_iter().try_for_each(|key| setting(db, key))
}

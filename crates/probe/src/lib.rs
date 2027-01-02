//! Checks of services. Ping tells only that a machine is on; these ask whether the web page, the port of a program
//! or the name answers, and when a certificate runs out. The service does all the asking; the pages only read what
//! it wrote. A failed check is told to the incidents and the alerts as a trouble like any other.

mod desk;
mod dns;
mod reach;

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use base::rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use base::{
    DAY, HOUR, Module, Result, SECOND, Value, db,
    job::{Job, Work},
    json, now,
};
use tokio::sync::watch;
use tokio::task::{JoinSet, block_in_place};

pub use reach::{Ask, Heard, Why};

pub const MODULE: Module = Module {
    id: "probe",
    name: ("Dịch vụ", "Services"),
    migrations: &[TABLES],
    wall: None,
    jobs: &[Job { name: "probe.run", every: 0, work: Work::Always(|path, stop| Box::pin(run(path, stop))) }],
    desk: Some(desk::DESK),
    old: &[],
    carry: None,
};

const TABLES: &str = r#"
CREATE TABLE probe_check(
  id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE, kind TEXT NOT NULL, target TEXT NOT NULL,
  port INTEGER NOT NULL DEFAULT 0, expect TEXT NOT NULL DEFAULT '', status INTEGER NOT NULL DEFAULT 0,
  server TEXT NOT NULL DEFAULT '', record TEXT NOT NULL DEFAULT 'A', own INTEGER NOT NULL DEFAULT 0,
  asset INTEGER REFERENCES base_asset(id) ON DELETE SET NULL, every INTEGER NOT NULL DEFAULT 60,
  "on" INTEGER NOT NULL DEFAULT 1, next INTEGER NOT NULL DEFAULT 0, rev INTEGER NOT NULL DEFAULT 0,
  made_by TEXT NOT NULL, made_at INTEGER NOT NULL) STRICT;
CREATE TABLE probe_state(
  check_id INTEGER PRIMARY KEY REFERENCES probe_check(id) ON DELETE CASCADE, up INTEGER, since INTEGER,
  first_fail INTEGER, last_at INTEGER, last_ms INTEGER, note TEXT NOT NULL DEFAULT '', cert_ends INTEGER,
  fails INTEGER NOT NULL DEFAULT 0, fault TEXT) STRICT;
CREATE TABLE probe_hour(
  check_id INTEGER NOT NULL REFERENCES probe_check(id) ON DELETE CASCADE, hour INTEGER NOT NULL,
  sent INTEGER NOT NULL, lost INTEGER NOT NULL, avg_ms REAL, max_ms REAL, PRIMARY KEY(check_id, hour)) STRICT, WITHOUT ROWID;
"#;

/// Checks under way at one time.
const AT_ONCE: usize = 32;
/// Failures in a row before a service counts as down, and how soon the second look comes.
const FAILS: i64 = 2;
const SECOND_LOOK: i64 = 10 * SECOND;
const KEPT: i64 = 396 * DAY;

struct Due {
    id: i64,
    rev: i64,
    ask: Ask,
}

/// Takes what is due and writes down at once when it is due again, so that a service that stops half way does not
/// ask the same again and again.
fn take(db: &mut Connection, now: i64, busy: &HashSet<i64>) -> Result<Vec<Due>> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut due: Vec<(Due, i64)> = {
        // Also what lies further ahead than its own time: the clock was set back.
        let mut read = tx.prepare(
            "SELECT id,rev,kind,target,port,expect,status,server,record,own,every FROM probe_check
             WHERE \"on\"=1 AND (next<=?1 OR next>?1+every*1000) ORDER BY next LIMIT ?2",
        )?;
        let rows = read.query_map(params![now, 2 * AT_ONCE as i64], |r| {
            let ask = Ask {
                kind: r.get(2)?,
                target: r.get(3)?,
                port: r.get(4)?,
                expect: r.get(5)?,
                status: r.get(6)?,
                server: r.get(7)?,
                record: r.get(8)?,
                own: r.get(9)?,
            };
            Ok((Due { id: r.get(0)?, rev: r.get(1)?, ask }, r.get(10)?))
        })?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    due.retain(|(d, _)| !busy.contains(&d.id));
    due.truncate(AT_ONCE.saturating_sub(busy.len()));
    for (d, every) in &due {
        tx.execute("UPDATE probe_check SET next=?2 WHERE id=?1", params![d.id, now + every * SECOND])?;
    }
    tx.commit()?;
    Ok(due.into_iter().map(|(d, _)| d).collect())
}

async fn run(path: PathBuf, mut stop: watch::Receiver<bool>) -> Result<()> {
    let mut db = db::open(&path)?;
    let mut work = JoinSet::new();
    let mut busy = HashSet::new();
    let mut pruned = 0;
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    while !*stop.borrow() {
        tokio::select! {
            _ = tick.tick() => {
                let at = now();
                if at / HOUR != pruned {
                    block_in_place(|| db.execute("DELETE FROM probe_hour WHERE hour<?1", [at - KEPT]))?;
                    pruned = at / HOUR;
                }
                for due in block_in_place(|| take(&mut db, at, &busy))? {
                    busy.insert(due.id);
                    work.spawn(async move { (due.id, due.rev, reach::look(&due.ask).await) });
                }
            }
            Some(done) = work.join_next() => {
                let (id, rev, heard) = done?;
                busy.remove(&id);
                block_in_place(|| -> Result<()> {
                    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
                    store(&tx, now(), id, rev, &heard)?;
                    Ok(tx.commit()?)
                })?;
            }
            changed = stop.changed() => if changed.is_err() { break },
        }
    }
    Ok(())
}

/// What to do first.
fn advice(kind: &str) -> Why {
    let (vi, en) = match kind {
        "web" => (
            "Tự mở trang đó; nếu bạn cũng không mở được thì xem chương trình web trên máy.",
            "Open the page yourself; if it is down for you too, look at the web server program on the machine.",
        ),
        "port" => {
            ("Xem chương trình nghe ở cổng đó có đang chạy trên máy không.", "Look whether the program that listens on that port is running on the machine.")
        }
        "dns" => (
            "Hỏi tên đó từ một máy khác; nếu cũng sai thì xem máy chủ tên (DNS).",
            "Ask for the name from another computer; if it is wrong there too, look at the name server.",
        ),
        _ => ("Gia hạn hoặc thay chứng chỉ trên máy chủ, rồi bấm Thử ngay.", "Renew or replace the certificate on the server, then press Test now."),
    };
    reach::why(vi, en)
}

/// Writes what one look found, opening or ending the trouble with it. Nothing when the check was changed, switched
/// off or removed in the meantime: what a person did is newer than this answer.
fn store(db: &Connection, now: i64, id: i64, rev: i64, heard: &Heard) -> Result<()> {
    let sql = "SELECT name,kind,asset FROM probe_check WHERE id=?1 AND rev=?2 AND \"on\"=1";
    let found: Option<(String, String, Option<i64>)> = db.query_row(sql, [id, rev], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
    let Some((name, kind, asset)) = found else { return Ok(()) };
    db.execute("INSERT OR IGNORE INTO probe_state(check_id) VALUES(?1)", [id])?;
    let (up, fails, first_fail, fault): (Option<bool>, i64, Option<i64>, Option<String>) =
        db.query_row("SELECT up,fails,first_fail,fault FROM probe_state WHERE check_id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
    let good = heard.ok.is_ok();
    db.execute(
        "INSERT INTO probe_hour(check_id,hour,sent,lost,avg_ms,max_ms) VALUES(?1,?2,1,?3,?4,?4)
         ON CONFLICT(check_id,hour) DO UPDATE SET
           avg_ms=CASE WHEN excluded.avg_ms IS NULL THEN avg_ms
                  ELSE (COALESCE(avg_ms,0)*(sent-lost)+excluded.avg_ms)/(sent-lost+1) END,
           max_ms=CASE WHEN excluded.max_ms IS NULL THEN max_ms ELSE MAX(COALESCE(max_ms,0),excluded.max_ms) END,
           sent=sent+1, lost=lost+excluded.lost",
        params![id, now - now % HOUR, i64::from(!good), good.then_some(heard.ms as f64)],
    )?;
    let note = heard.ok.as_ref().err().map(|(vi, en)| json!([vi, en]).to_string()).unwrap_or_default();
    let fails = if good { 0 } else { fails + 1 };
    let first_fail = if good { None } else { first_fail.or(Some(now)) };
    db.execute(
        "UPDATE probe_state SET fails=?2,first_fail=?3,last_at=?4,last_ms=?5,note=?6,cert_ends=COALESCE(?7,cert_ends) WHERE check_id=?1",
        params![id, fails, first_fail, now, good.then_some(heard.ms), note, heard.cert_ends],
    )?;
    match &heard.ok {
        Ok(()) => {
            if up != Some(true) {
                db.execute("UPDATE probe_state SET up=1,since=?2 WHERE check_id=?1", [id, now])?;
            }
            if let Some(fault) = fault {
                db::event(db, now, "fault.ended", &fault, &json!({"ended": now, "back": 1, "aside": 0}))?;
                db.execute("UPDATE probe_state SET fault=NULL WHERE check_id=?1", [id])?;
            }
        }
        Err((vi, en)) if fails >= FAILS && up != Some(false) => {
            let began = first_fail.unwrap_or(now);
            let reference = format!("probe:{id}:{now}");
            let first = advice(&kind);
            let assets: Vec<i64> = asset.into_iter().collect();
            let data: Value = json!({
                "began": began, "place": name, "major": false, "everything": false, "devices": assets.len(), "assets": assets,
                "what": [format!("{name}: {vi}"), format!("{name}: {en}")], "first": [first.0, first.1],
            });
            db::event(db, now, "fault.began", &reference, &data)?;
            db.execute("UPDATE probe_state SET up=0,since=?2,fault=?3 WHERE check_id=?1", params![id, began, reference])?;
        }
        Err(_) => {
            if up != Some(false) {
                db.execute("UPDATE probe_check SET next=?2 WHERE id=?1", [id, now + SECOND_LOOK])?;
            }
        }
    }
    Ok(())
}

/// Forgets what was found out, before a check is changed or removed. An open trouble ends as no longer watched,
/// so that no incident stays open for ever.
fn forget(db: &Connection, now: i64, id: i64) -> Result<()> {
    let fault: Option<String> = db.query_row("SELECT fault FROM probe_state WHERE check_id=?1", [id], |r| r.get(0)).optional()?.flatten();
    if let Some(fault) = fault {
        db::event(db, now, "fault.ended", &fault, &json!({"ended": now, "back": 0, "aside": 1}))?;
    }
    db.execute("DELETE FROM probe_state WHERE check_id=?1", [id])?;
    Ok(())
}

/// A made-up check of the demo: nothing is asked, it is written as if it had been. A check that a person made is
/// left alone.
// One made-up check is said in one line of the story, so it has no struct of its own.
#[allow(clippy::too_many_arguments)]
pub fn pretend(db: &Connection, now: i64, name: &str, kind: &str, target: &str, port: u16, ms: i64, cert_days: Option<i64>) -> Result<()> {
    db.execute(
        "INSERT OR IGNORE INTO probe_check(name,kind,target,port,made_by,made_at) VALUES(?1,?2,?3,?4,'demo',?5)",
        params![name, kind, target, port, now],
    )?;
    let sql = "SELECT id,rev FROM probe_check WHERE name=?1 AND made_by='demo'";
    let Some((id, rev)) = db.query_row(sql, [name], |r| Ok((r.get(0)?, r.get(1)?))).optional()? else { return Ok(()) };
    store(db, now, id, rev, &Heard { ok: Ok(()), ms, cert_ends: cert_days.map(|d| now + d * DAY + HOUR) })
}

#[cfg(test)]
mod tests;

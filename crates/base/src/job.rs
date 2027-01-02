//! Work in the background: short jobs that repeat, and tasks that run all the time.
//! A failure stops only the one concerned; it is tried again with growing pauses and its reason is kept.

use crate::{Module, Result, SECOND, db, now};
use rusqlite::{Connection, OptionalExtension, params};
use std::{collections::HashMap, future::Future, path::PathBuf, pin::Pin, sync::Arc, time::Duration};
use tokio::{
    sync::{mpsc, watch},
    task::JoinHandle,
    time::{Instant, timeout},
};

pub struct Job {
    /// Starts with the name of its module.
    pub name: &'static str,
    pub every: i64,
    pub work: Work,
}

pub type Running = Pin<Box<dyn Future<Output = Result<()>> + Send>>;

pub enum Work {
    Short(fn(&mut Connection, i64) -> Result<()>),
    /// Runs until the watch says stop.
    Always(fn(PathBuf, watch::Receiver<bool>) -> Running),
    /// Takes the whole data: when `due` says yes, every other job ends first, and all begin anew afterwards, so that nothing
    /// they hold in memory is older than the data.
    Alone {
        due: fn(&Connection, i64) -> Result<bool>,
        work: fn(&mut Connection, &[Module], i64) -> Result<()>,
    },
}

/// How often the service says that it is alive.
pub const BEAT: i64 = 5 * SECOND;
const LONGEST_PAUSE: i64 = 60 * SECOND;
/// A job has so long to end before the one that works alone is put off.
const QUIET: Duration = Duration::from_secs(60);

type Tasks = HashMap<&'static str, JoinHandle<()>>;

/// Runs the jobs of all modules until `stop` changes to true.
pub async fn run_all(path: PathBuf, modules: Arc<Vec<Module>>, mut stop: watch::Receiver<bool>) -> Result<()> {
    let mut db = db::open(&path)?;
    crate::copy::sweep(&db, crate::copy::READY);
    let mut rest = 0;
    let mut late = Tasks::new();
    while !*stop.borrow() {
        let (halt, halted) = watch::channel(false);
        let (ask, mut asked) = mpsc::channel(1);
        let own = [&crate::copy::JOB, &crate::work::JOB].map(|job| ("base", job));
        let mut all = Tasks::new();
        for (id, job) in modules.iter().flat_map(|m| m.jobs.iter().map(|j| (m.id, j))).chain(own) {
            let (before, work) = (late.remove(job.name), keep(path.clone(), id, job, halted.clone(), ask.clone(), rest));
            all.insert(
                job.name,
                tokio::spawn(async move {
                    // The one that did not end in time must not run twice.
                    if let Some(before) = before {
                        let _ = before.await;
                    }
                    work.await;
                }),
            );
        }
        let alone = loop {
            beat(&db);
            tokio::select! {
                job = asked.recv() => break job,
                () = pause(&mut stop, BEAT) => if *stop.borrow() { break None },
            }
        };
        let _ = halt.send(true);
        let Some(job) = alone else {
            end(&mut all, Duration::from_secs(10), &mut db).await;
            break;
        };
        end(&mut all, QUIET, &mut db).await;
        let ended = match all.keys().next() {
            Some(name) => Err(anyhow::anyhow!("{name} does not end")),
            None => {
                let (path, modules) = (path.clone(), modules.clone());
                let Work::Alone { work, .. } = job.work else { continue };
                tokio::task::spawn_blocking(move || work(&mut db::open(&path)?, &modules, now())).await.unwrap_or_else(|e| Err(anyhow::anyhow!("{e}")))
            }
        };
        rest = if ended.is_ok() { 0 } else { LONGEST_PAUSE };
        if let Err(e) = &ended {
            eprintln!("{}: {e:#}", job.name);
        }
        note(&path, job.name, ended.err().map(|e| format!("{e:#}")), 1);
        late = all;
    }
    Ok(())
}

/// A locked or full disk must not end the service: the next beat tries again.
fn beat(db: &Connection) {
    if let Err(e) = db.execute("INSERT INTO base_job(name,ran) VALUES('service',?1) ON CONFLICT(name) DO UPDATE SET ran=excluded.ran", [now()]) {
        eprintln!("beat: {e}");
    }
}

/// Waits for all of them together so long; those that did not end stay in the list.
async fn end(all: &mut Tasks, most: Duration, db: &mut Connection) {
    let until = Instant::now() + most;
    while let (Some((name, task)), true) = (all.iter_mut().next().map(|(n, t)| (*n, t)), Instant::now() < until) {
        if timeout((until - Instant::now()).min(Duration::from_millis(BEAT as u64)), task).await.is_ok() {
            all.remove(name);
        } else {
            beat(db);
        }
    }
    all.retain(|_, task| !task.is_finished());
}

async fn pause(stop: &mut watch::Receiver<bool>, ms: i64) {
    let _ = timeout(Duration::from_millis(ms.max(1) as u64), stop.wait_for(|s| *s)).await;
}

async fn keep(path: PathBuf, id: &'static str, job: &'static Job, mut stop: watch::Receiver<bool>, alone: mpsc::Sender<&'static Job>, rest: i64) {
    let mut tries = 0u32;
    if matches!(job.work, Work::Alone { .. }) && rest > 0 {
        pause(&mut stop, rest).await;
    }
    while !*stop.borrow() {
        if !switched_on(&path, id) {
            pause(&mut stop, 2 * SECOND).await;
            continue;
        }
        let ended: Result<()> = match job.work {
            Work::Short(work) => {
                let path = path.clone();
                tokio::task::spawn_blocking(move || work(&mut db::open(&path)?, now())).await.unwrap_or_else(|e| Err(anyhow::anyhow!("{e}")))
            }
            Work::Alone { due, .. } => {
                let path = path.clone();
                let due = tokio::task::spawn_blocking(move || due(&db::open(&path)?, now())).await;
                due.unwrap_or_else(|e| Err(anyhow::anyhow!("{e}"))).map(|yes| {
                    if yes {
                        // Full: another one is asked for already.
                        let _ = alone.try_send(job);
                    }
                })
            }
            Work::Always(start) => {
                // Its own stop, so that switching the module off ends it as well.
                let (halt, halted) = watch::channel(false);
                let mut task = tokio::spawn(start(path.clone(), halted));
                let done = loop {
                    tokio::select! {
                        done = &mut task => break done,
                        () = pause(&mut stop, 2 * SECOND) => if *stop.borrow() || !switched_on(&path, id) {
                            let _ = halt.send(true);
                            break task.await;
                        }
                    }
                };
                done.unwrap_or_else(|e| Err(anyhow::anyhow!("{e}")))
            }
        };
        let wait = match &ended {
            Ok(()) => {
                tries = 0;
                job.every
            }
            Err(e) => {
                tries += 1;
                eprintln!("{}: {e:#}", job.name);
                (SECOND << tries.min(9)).min(LONGEST_PAUSE)
            }
        };
        if ended.is_err() || matches!(job.work, Work::Short(_)) {
            note(&path, job.name, ended.err().map(|e| format!("{e:#}")), tries);
        }
        pause(&mut stop, wait).await;
    }
}

fn switched_on(path: &std::path::Path, id: &str) -> bool {
    db::open(path).and_then(|c| db::module_on(&c, id)).unwrap_or(true)
}

fn note(path: &std::path::Path, name: &str, fault: Option<String>, tries: u32) {
    let done = db::open(path).and_then(|c| {
        Ok(c.execute(
            "INSERT INTO base_job(name,ran,fault,tries) VALUES(?1,?2,?3,?4) ON CONFLICT(name) DO UPDATE SET ran=CASE WHEN ?3 IS NULL THEN excluded.ran ELSE ran END, fault=excluded.fault, tries=excluded.tries",
            params![name, now(), fault, tries],
        )?)
    });
    if let Err(e) = done {
        eprintln!("{name}: {e:#}");
    }
}

/// Why a module does not keep up although the service runs: a job that should run at least once a minute has not ended well
/// for a while. What such a module knows is old, however good it looks.
pub fn behind(db: &Connection, module: &Module, beat: i64) -> Result<Option<String>> {
    for job in module.jobs.iter().filter(|j| matches!(j.work, Work::Short(_)) && j.every <= 60 * SECOND) {
        let row: Option<(Option<i64>, Option<String>)> =
            db.query_row("SELECT ran,fault FROM base_job WHERE name=?1", [job.name], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        let (ran, fault) = row.unwrap_or_default();
        if ran.is_none_or(|at| (beat - at).abs() > 3 * job.every + 30 * SECOND) {
            return Ok(Some(format!("{} has not run: {}", job.name, fault.unwrap_or_else(|| "no reason known".into()))));
        }
    }
    Ok(None)
}

pub fn last_beat(db: &Connection) -> Result<Option<i64>> {
    Ok(db.query_row("SELECT ran FROM base_job WHERE name='service'", [], |r| r.get(0)).optional()?.flatten())
}

pub struct Event {
    pub at: i64,
    pub kind: String,
    pub reference: String,
    pub data: crate::Value,
}

/// Hands every event to `each` exactly once, in order, together with what `each` writes.
pub fn events(db: &mut Connection, reader: &str, mut each: impl FnMut(&Connection, &Event) -> Result<()>) -> Result<()> {
    loop {
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let from: i64 = tx.query_row("SELECT cursor FROM base_job WHERE name=?1", [reader], |r| r.get(0)).optional()?.unwrap_or(0);
        let batch: Vec<(i64, Event)> = tx
            .prepare_cached("SELECT id,at,kind,ref,data FROM base_event WHERE id>?1 ORDER BY id LIMIT 200")?
            .query_map([from], |r| {
                Ok((
                    r.get(0)?,
                    Event { at: r.get(1)?, kind: r.get(2)?, reference: r.get(3)?, data: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default() },
                ))
            })?
            .collect::<Result<_, _>>()?;
        let Some((last, _)) = batch.last() else { return Ok(()) };
        for (_, e) in &batch {
            each(&tx, e)?;
        }
        tx.execute("INSERT INTO base_job(name,cursor) VALUES(?1,?2) ON CONFLICT(name) DO UPDATE SET cursor=excluded.cursor", params![reader, last])?;
        tx.commit()?;
    }
}

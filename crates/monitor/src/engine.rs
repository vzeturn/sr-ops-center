//! Asks every device in turn, day and night, and writes down what it hears.

use crate::{
    EVERY,
    check::{self, Checker, Heard},
    fault,
    track::{Minute, Track},
};
use base::{
    MINUTE, Result, SECOND,
    asset::{Park, Way, way},
    db, now,
    rusqlite::{Connection, params},
};
use std::{
    collections::{HashMap, HashSet},
    net::IpAddr,
    path::PathBuf,
    sync::{Arc, LazyLock},
    time::Duration,
};
use tokio::{
    sync::{Semaphore, mpsc, watch},
    task::block_in_place,
};

/// While an answer is missing the device is asked again after this time.
const DOUBT: i64 = 2 * SECOND;
/// Devices, areas and settings are read again so often.
const REREAD: i64 = 3 * SECOND;
/// After such a silence of the program itself the time counts as not measured.
const GAP: i64 = MINUTE;
/// So many minutes wait at most for a database that takes nothing: a day of 700 devices.
const KEPT: usize = 1_000_000;

struct Device {
    track: Track,
    address: String,
    ip: Option<Found>,
    next: i64,
    /// Time between two questions.
    every: i64,
    /// Nobody asks it now.
    paused: bool,
    asked: bool,
    /// Why the last look brought no answer.
    why: String,
    dirty: bool,
}

/// The last known addresses of a name, and when it was looked up.
type Found = (Vec<IpAddr>, i64);

/// A device to ask: its number, its address as entered, and what is known of the name.
type Ask = (i64, String, Option<Found>);

pub struct Keeper {
    pub park: Park,
    devices: HashMap<i64, Device>,
    every: i64,
    run: i64,
    /// When something was written last, and when it was last tried.
    alive: i64,
    turn: i64,
    recheck: bool,
    /// When to look at the faults again although no answer changes.
    look: Option<i64>,
    /// Devices whose time is not measured now, because of maintenance or a pause.
    resting: HashSet<i64>,
    /// Minutes that are over and not written yet: a busy database takes them at a later turn.
    kept: Vec<(i64, Minute)>,
    /// When the devices were read, when the last turn was, and whether the clock was set back and that is not served yet.
    read_at: i64,
    last: i64,
    back: bool,
}

impl Keeper {
    /// Begins with what was stored. The clock may have been set back since then: nothing that is still open begins in the future.
    pub fn start(db: &Connection, now: i64) -> Result<Keeper> {
        // All of it or nothing, also when the database is busy: what was begun is then given up.
        let tx = db.unchecked_transaction()?;
        tx.execute_batch(&format!(
            "UPDATE monitor_state SET since=MIN(since,{now}),first_up=MIN(first_up,{now}),slow_since=MIN(slow_since,{now}) WHERE MAX(COALESCE(since,0),COALESCE(first_up,0),COALESCE(slow_since,0))>{now};
             UPDATE monitor_fault SET began=MIN(began,{now}),ended=MIN(ended,{now}) WHERE MAX(began,COALESCE(ended,0))>{now};
             UPDATE monitor_loss SET began=MIN(began,{now}),ended=MIN(ended,{now}) WHERE MAX(began,COALESCE(ended,0))>{now};
             UPDATE OR REPLACE monitor_rest SET began=MIN(began,{now}),ended=MIN(ended,{now}) WHERE MAX(began,COALESCE(ended,0))>{now};"
        ))?;
        tx.commit()?;
        let mut k = Keeper {
            park: Park::default(),
            devices: HashMap::new(),
            every: 0,
            run: 0,
            alive: 0,
            turn: 0,
            recheck: true,
            look: None,
            resting: HashSet::new(),
            kept: Vec::new(),
            read_at: now,
            last: now,
            back: false,
        };
        k.resting = db.prepare("SELECT asset FROM monitor_rest WHERE ended IS NULL")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
        k.reread(db, now)?;
        Ok(k)
    }

    /// Takes in new, changed and removed devices.
    pub fn reread(&mut self, db: &Connection, now: i64) -> Result<()> {
        self.every = db::setting_or(db, EVERY.0, EVERY.1)?.clamp(5, 300) * SECOND;
        // What a device stands behind, where it is and its maintenance decide about faults, without any answer changing.
        let order = |p: &Park| p.assets.iter().map(|a| (a.id, a.zone, a.behind, a.critical, a.maint, a.paused)).collect::<Vec<_>>();
        let park = Park::load(db)?;
        self.recheck |= order(&park) != order(&self.park);
        self.park = park;
        let ids: HashSet<i64> = self.park.assets.iter().map(|a| a.id).collect();
        let before = self.devices.len();
        self.devices.retain(|id, _| ids.contains(id));
        self.recheck |= self.devices.len() != before;
        for (i, a) in self.park.assets.iter().enumerate() {
            let every = a.every.map_or(self.every, |s| s.clamp(5, 3600) * SECOND);
            if let Some(d) = self.devices.get_mut(&a.id).filter(|d| d.address == a.address) {
                if d.paused && a.paused.is_none() {
                    d.track.resume(now);
                    (d.dirty, d.next) = (true, now);
                }
                (d.every, d.paused, d.track.misses) = (every, a.paused.is_some(), a.misses);
                continue;
            }
            // Another address is another device to ask: what was known about the old one does not hold.
            let mut track = db
                .prepare_cached("SELECT up,since,first_up,usual_ms,slow_since FROM monitor_state WHERE asset=?1 AND address=?2")?
                .query_row(params![a.id, a.address], |r| {
                    Ok(Track::restored(r.get(0)?, r.get::<_, Option<i64>>(1)?.unwrap_or(0), r.get(2)?, r.get(3)?, r.get(4)?))
                })
                .unwrap_or_default();
            track.misses = a.misses;
            // Its rest ended while the program did not run.
            if self.resting.contains(&a.id) && !a.in_maintenance(now) {
                track.resume(now);
            }
            // Spread over the round, so that not all are asked in the same moment.
            let next = now + self.every * (i as i64 % 50) / 50;
            let (address, paused) = (a.address.clone(), a.paused.is_some());
            self.devices.insert(a.id, Device { track, address, ip: None, next, every, paused, asked: false, why: String::new(), dirty: true });
            self.recheck = true;
        }
        for (id, usual) in db
            .prepare_cached("SELECT asset,usual_ms FROM monitor_state")?
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?
        {
            if let Some(d) = self.devices.get_mut(&id) {
                d.track.usual = usual;
            }
        }
        Ok(())
    }

    /// Which devices are to be asked now.
    fn due(&mut self, now: i64) -> Vec<Ask> {
        self.devices
            .iter_mut()
            .filter(|(_, d)| !d.asked && !d.paused && (d.next <= now || d.next > now + d.every))
            .map(|(id, d)| {
                d.asked = true;
                (*id, d.address.clone(), d.ip.clone())
            })
            .collect()
    }

    pub fn answer(&mut self, id: i64, address: &str, at: i64, heard: Heard) {
        let Some(d) = self.devices.get_mut(&id).filter(|d| d.address == address) else { return };
        if d.paused {
            d.asked = false;
            return;
        }
        self.recheck |= d.track.answer(at, heard.as_ref().ok().copied());
        d.why = heard.err().unwrap_or_default();
        d.asked = false;
        d.dirty = true;
        d.next = at + if d.track.in_doubt() { DOUBT.min(d.every) } else { d.every };
    }

    /// One turn at the database. What is over is put aside before the first thing that can fail, so a turn that the
    /// database refuses loses nothing.
    fn turn(&mut self, db: &mut Connection, now: i64) -> Result<()> {
        if now + SECOND < self.last {
            eprintln!("monitor: the clock was set back by {} seconds", (self.last - now) / SECOND);
            self.back = true;
        }
        self.last = now;
        if self.back {
            let mut anew = Keeper::start(db, now)?;
            anew.kept = self.kept.drain(..).filter(|(_, m)| m.start <= now).collect();
            *self = anew;
        }
        self.over(now);
        if now - self.read_at >= REREAD || now < self.read_at {
            self.reread(db, now)?;
            self.read_at = now;
        }
        self.store(db, now)
    }

    /// Puts aside the minutes that are over.
    fn over(&mut self, now: i64) {
        for (id, d) in &mut self.devices {
            if let Some(m) = d.track.minute_over(now) {
                self.kept.push((*id, m));
                d.dirty = true;
            }
        }
        let many = self.kept.len().saturating_sub(KEPT);
        self.kept.drain(..many);
    }

    /// Writes everything that changed, in one piece. When that fails, all of it is still to be written.
    pub fn store(&mut self, db: &mut Connection, now: i64) -> Result<()> {
        self.over(now);
        // A busy database is no silence of the program: the turns count, not what could be written.
        if now - self.turn > GAP || now < self.turn {
            self.run = 0;
        }
        self.turn = now;
        let tx = db.transaction_with_behavior(base::rusqlite::TransactionBehavior::Immediate)?;
        let (mut run, mut look) = (self.run, self.look);
        if run == 0 {
            // After the clock was set back, what is written down must not reach into the future.
            tx.execute("UPDATE monitor_run SET began=MIN(began,?1), ended=?1 WHERE ended>?1", [now])?;
            tx.execute("INSERT INTO monitor_run(began,ended) VALUES(?1,?1)", [now])?;
            run = tx.last_insert_rowid();
            self.recheck = true;
        } else {
            tx.execute("UPDATE monitor_run SET ended=?2 WHERE id=?1", [run, now])?;
        }
        let resting: HashSet<i64> = self.park.assets.iter().filter(|a| a.in_maintenance(now)).map(|a| a.id).collect();
        for id in self.resting.difference(&resting) {
            tx.execute("UPDATE monitor_rest SET ended=MAX(began,?2) WHERE asset=?1 AND ended IS NULL", [*id, now])?;
        }
        for id in resting.difference(&self.resting) {
            tx.execute("INSERT OR REPLACE INTO monitor_rest(asset,began) VALUES(?1,?2)", [*id, now])?;
        }
        for (id, m) in &self.kept {
            tx.prepare_cached("INSERT INTO monitor_minute VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT DO UPDATE SET sent=sent+excluded.sent, lost=lost+excluded.lost, avg_ms=COALESCE((avg_ms+excluded.avg_ms)/2,avg_ms,excluded.avg_ms), max_ms=MAX(COALESCE(max_ms,0),COALESCE(excluded.max_ms,0))")?
                .execute(params![m.start, id, m.sent, m.lost, m.avg(), m.avg().map(|_| m.max)])?;
        }
        for (id, d) in &self.devices {
            if d.dirty {
                let t = &d.track;
                tx.prepare_cached("INSERT INTO monitor_state(asset,address,up,since,last_at,last_ms,first_up,slow_since,why) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9) ON CONFLICT DO UPDATE SET usual_ms=CASE WHEN address=excluded.address THEN usual_ms END, address=excluded.address, up=excluded.up, since=excluded.since, last_at=excluded.last_at, last_ms=excluded.last_ms, first_up=excluded.first_up, slow_since=excluded.slow_since, why=excluded.why")?
                    .execute(params![id, d.address, t.up, t.up.map(|_| t.since), (t.last_at > 0).then_some(t.last_at), t.last_ms, t.first_up, t.slow_since, d.why])?;
            }
        }
        // A maintenance may begin or end without any answer changing.
        let maint = self.park.assets.iter().filter_map(|a| a.maint).any(|(a, b)| [a, b].iter().any(|t| (self.alive..=now).contains(t)));
        if self.recheck || maint || self.look.is_some_and(|at| at <= now) {
            look = self.faults(&tx, now)?;
        }
        tx.commit()?;
        self.kept.clear();
        (self.run, self.look) = (run, look);
        self.devices.values_mut().for_each(|d| d.dirty = false);
        self.resting = resting;
        (self.recheck, self.alive) = (false, now);
        Ok(())
    }

    fn faults(&self, db: &Connection, now: i64) -> Result<Option<i64>> {
        let (mut silent, mut answered) = (HashMap::new(), HashSet::new());
        for a in &self.park.assets {
            let Some(d) = self.devices.get(&a.id) else { continue };
            if a.in_maintenance(now) || d.track.up.is_none() {
                continue;
            }
            answered.insert(a.id);
            if d.track.up == Some(false) {
                let from = a.maint.filter(|m| m.1 <= now).map_or(d.track.since, |m| m.1.max(d.track.since));
                silent.insert(a.id, from);
            }
        }
        fault::record(db, now, &self.park, &silent, &answered, |id| self.devices.get(&id).filter(|d| d.track.up == Some(true)).map(|d| d.track.since))
    }
}

/// The same work with made-up answers, for the demo. No device is asked.
pub struct Pretend(Keeper);

impl Pretend {
    pub fn start(db: &Connection, now: i64) -> Result<Pretend> {
        Keeper::start(db, now).map(Pretend)
    }

    /// `answer` says for the number of a device after how many milliseconds it answers, or nothing when it is silent.
    pub fn step(&mut self, db: &mut Connection, now: i64, mut answer: impl FnMut(i64) -> Option<f64>) -> Result<()> {
        self.0.reread(db, now)?;
        for (id, address, _) in self.0.due(now) {
            self.0.answer(id, &address, now, answer(id).ok_or_else(|| check::SILENT.to_string()));
        }
        self.0.store(db, now)
    }
}

/// A database that is busy or full for a while does not end the work: its next turn writes what this one could not.
fn patient(done: Result<()>, refused: &mut bool) -> Result<()> {
    use base::rusqlite::{Error, ErrorCode};
    let Err(e) = done else {
        *refused = false;
        return Ok(());
    };
    match e.downcast_ref::<Error>().and_then(Error::sqlite_error_code) {
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked | ErrorCode::DiskFull) => {
            if !std::mem::replace(refused, true) {
                eprintln!("monitor: the database takes nothing now, the minutes are kept: {e}");
            }
            Ok(())
        }
        _ => Err(e),
    }
}

pub async fn run(path: PathBuf, stop: watch::Receiver<bool>) -> Result<()> {
    let mut db = db::open(&path)?;
    let checker = Arc::new(Checker::new()?);
    let mut keeper = Keeper::start(&db, now())?;
    let (tell, mut told) = mpsc::unbounded_channel();
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let (mut own_fault, mut refused) = (String::new(), false);
    while !*stop.borrow() {
        tokio::select! {
            _ = tick.tick() => {
                let at = now();
                block_in_place(|| patient(keeper.turn(&mut db, at), &mut refused))?;
                for (id, address, known) in keeper.due(at) {
                    let (checker, tell) = (checker.clone(), tell.clone());
                    tokio::spawn(async move {
                        let way = way(&address).unwrap_or(Way::Ping(&address));
                        let (Way::Ping(host) | Way::Port { host, .. } | Way::Web { host, .. }) = way;
                        let ip = resolve(host, known, at).await;
                        let heard = checker.ask(way, ip.as_ref().map_or(&[], |(all, _)| all)).await;
                        // A name that does not answer may have moved.
                        let ip = ip.map(|(all, looked)| (all, if matches!(heard, Ok(Err(_))) { 0 } else { looked }));
                        let _ = tell.send((id, address, ip, now(), heard));
                    });
                }
            }
            Some((id, address, ip, at, heard)) = told.recv() => {
                match heard {
                    Ok(heard) => keeper.answer(id, &address, at, heard),
                    // Not the device but this computer could not ask. It says nothing about the device.
                    Err(e) => {
                        let text = e.to_string();
                        if text != own_fault { eprintln!("monitor: this computer cannot ask: {text}"); own_fault = text; }
                        if let Some(d) = keeper.devices.get_mut(&id) { d.asked = false; d.next = at + DOUBT; }
                    }
                }
                if let Some(d) = keeper.devices.get_mut(&id).filter(|d| d.address == address) { d.ip = ip; }
            }
        }
    }
    // What waits is written before the work rests.
    if !keeper.kept.is_empty() {
        block_in_place(|| patient(keeper.store(&mut db, now()), &mut refused))?;
    }
    Ok(())
}

/// A name is looked up every five minutes; while that fails the last known address is used.
async fn resolve(address: &str, known: Option<Found>, at: i64) -> Option<Found> {
    if let Ok(ip) = address.parse() {
        return Some((vec![ip], at));
    }
    if let Some((_, looked)) = &known
        && (0..5 * MINUTE).contains(&(at - looked))
    {
        return known;
    }
    // Names with a known address have turns of their own: one that moved is not kept waiting by names that nobody knows.
    static NEW: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(48)));
    static KNOWN: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(16)));
    let turns = if known.is_some() { &*KNOWN } else { &*NEW };
    let name = address.to_string();
    look_up(known, at, turns.clone(), async move { Ok(tokio::net::lookup_host((name, 0)).await?.map(|a| a.ip()).collect()) }).await
}

/// Looking up holds a thread until the system gives up, also when nobody waits any more. Some hundred names without an answer
/// must not take the threads that ping needs, so a lookup keeps its turn until its end. Waiting for a turn says nothing about
/// the name: without a known address the time runs only from the turn on, and with one that address is used meanwhile.
async fn look_up(
    known: Option<Found>,
    at: i64,
    turns: Arc<Semaphore>,
    lookup: impl Future<Output = std::io::Result<Vec<IpAddr>>> + Send + 'static,
) -> Option<Found> {
    let turn = match &known {
        None => turns.acquire_owned().await.ok()?,
        Some(_) => match turns.try_acquire_owned() {
            Ok(turn) => turn,
            Err(_) => return known,
        },
    };
    let found = tokio::spawn(async move {
        let _turn = turn;
        lookup.await
    });
    match tokio::time::timeout(Duration::from_secs(3), found).await {
        Ok(Ok(Ok(mut all))) => {
            // In a local network the older kind is the one that every service listens on.
            all.sort_by_key(IpAddr::is_ipv6);
            all.dedup();
            // Of many, the first ones and one of the newer kind.
            if all.len() > 4 {
                all.drain(3..all.len() - 1);
            }
            if all.is_empty() { known } else { Some((all, at)) }
        }
        _ => known,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: i64 = 1_000 * MINUTE;

    fn file(name: &str) -> (PathBuf, Connection) {
        let folder = std::env::temp_dir().join(format!("sr-ops-engine-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mut db = db::open(&folder.join("a.db")).unwrap();
        db::migrate(&mut db, &[crate::MODULE]).unwrap();
        db.execute_batch(
            "INSERT INTO base_site(id,name) VALUES(1,'A'); INSERT INTO base_zone(id,site,name) VALUES(1,1,'x');
             INSERT INTO base_asset(id,zone,name,address,created) VALUES(1,1,'a','192.0.2.1',0);",
        )
        .unwrap();
        db.busy_timeout(Duration::from_millis(20)).unwrap();
        (folder, db)
    }

    fn minutes(db: &Connection) -> Vec<(i64, i64, i64)> {
        db.prepare("SELECT minute,sent,lost FROM monitor_minute ORDER BY minute")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    #[test]
    fn a_busy_database_ends_nothing_and_loses_no_minute() {
        let (folder, mut db) = file("busy");
        let other = db::open(&folder.join("a.db")).unwrap();
        let (mut keeper, mut refused) = (Keeper::start(&db, START).unwrap(), false);
        keeper.turn(&mut db, START).unwrap();
        keeper.answer(1, "192.0.2.1", START + SECOND, Ok(2.0));
        keeper.answer(1, "192.0.2.1", START + 2 * SECOND, Err("silent".into()));
        // Another one holds the lock for three minutes. The turns go on and say so once.
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        for n in 1..=3 {
            patient(keeper.turn(&mut db, START + n * MINUTE), &mut refused).unwrap();
            assert!(refused);
            keeper.answer(1, "192.0.2.1", START + n * MINUTE + SECOND, Ok(3.0));
        }
        other.execute_batch("ROLLBACK").unwrap();
        assert_eq!(minutes(&db), []);
        patient(keeper.turn(&mut db, START + 4 * MINUTE), &mut refused).unwrap();
        assert!(!refused);
        let all = vec![(START, 2, 1), (START + MINUTE, 1, 0), (START + 2 * MINUTE, 1, 0), (START + 3 * MINUTE, 1, 0)];
        assert_eq!(minutes(&db), all);
        // Written once only, and the time counts as measured: the program was never silent.
        keeper.turn(&mut db, START + 4 * MINUTE + SECOND).unwrap();
        assert_eq!(minutes(&db), all);
        assert_eq!(db.query_row("SELECT COUNT(*),MAX(ended-began) FROM monitor_run", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap(), (1, 4 * MINUTE + SECOND));
        // Anything else still ends the work, so that it starts anew and says why.
        assert!(patient(Err(base::anyhow!("broken")), &mut refused).is_err());
        drop((db, other));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_clock_set_back_while_the_database_is_busy_is_served_later() {
        let (folder, mut db) = file("clock");
        let other = db::open(&folder.join("a.db")).unwrap();
        let (mut keeper, mut refused) = (Keeper::start(&db, START).unwrap(), false);
        keeper.turn(&mut db, START).unwrap();
        keeper.answer(1, "192.0.2.1", START + SECOND, Ok(2.0));
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        patient(keeper.turn(&mut db, START + MINUTE), &mut refused).unwrap();
        let back = START + 10 * SECOND;
        patient(keeper.turn(&mut db, back), &mut refused).unwrap();
        other.execute_batch("ROLLBACK").unwrap();
        patient(keeper.turn(&mut db, back + SECOND), &mut refused).unwrap();
        assert_eq!(minutes(&db), vec![(START, 1, 0)]);
        drop((db, other));
        std::fs::remove_dir_all(folder).unwrap();
    }
}

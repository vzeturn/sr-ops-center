//! Asks every device in turn, day and night, and writes down what it hears.

use crate::{
    EVERY,
    check::{Checker, Heard},
    fault,
    track::Track,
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
    alive: i64,
    recheck: bool,
    /// When to look at the faults again although no answer changes.
    look: Option<i64>,
    /// Devices whose time is not measured now, because of maintenance or a pause.
    resting: HashSet<i64>,
}

impl Keeper {
    /// Begins with what was stored. The clock may have been set back since then: nothing that is still open begins in the future.
    pub fn start(db: &Connection, now: i64) -> Result<Keeper> {
        db.execute_batch(&format!(
            "SAVEPOINT cut;
             UPDATE monitor_state SET since=MIN(since,{now}),first_up=MIN(first_up,{now}),slow_since=MIN(slow_since,{now}) WHERE MAX(COALESCE(since,0),COALESCE(first_up,0),COALESCE(slow_since,0))>{now};
             UPDATE monitor_fault SET began=MIN(began,{now}),ended=MIN(ended,{now}) WHERE MAX(began,COALESCE(ended,0))>{now};
             UPDATE monitor_loss SET began=MIN(began,{now}),ended=MIN(ended,{now}) WHERE MAX(began,COALESCE(ended,0))>{now};
             UPDATE OR REPLACE monitor_rest SET began=MIN(began,{now}),ended=MIN(ended,{now}) WHERE MAX(began,COALESCE(ended,0))>{now};
             RELEASE cut;"
        ))?;
        let mut k = Keeper { park: Park::default(), devices: HashMap::new(), every: 0, run: 0, alive: 0, recheck: true, look: None, resting: HashSet::new() };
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

    /// Writes everything that changed, in one piece.
    pub fn store(&mut self, db: &mut Connection, now: i64) -> Result<()> {
        let tx = db.transaction_with_behavior(base::rusqlite::TransactionBehavior::Immediate)?;
        if self.run == 0 || now - self.alive > GAP || now < self.alive {
            // After the clock was set back, what is written down must not reach into the future.
            tx.execute("UPDATE monitor_run SET began=MIN(began,?1), ended=?1 WHERE ended>?1", [now])?;
            tx.execute("INSERT INTO monitor_run(began,ended) VALUES(?1,?1)", [now])?;
            self.run = tx.last_insert_rowid();
            self.recheck = true;
        } else {
            tx.execute("UPDATE monitor_run SET ended=?2 WHERE id=?1", [self.run, now])?;
        }
        let resting: HashSet<i64> = self.park.assets.iter().filter(|a| a.in_maintenance(now)).map(|a| a.id).collect();
        for id in self.resting.difference(&resting) {
            tx.execute("UPDATE monitor_rest SET ended=MAX(began,?2) WHERE asset=?1 AND ended IS NULL", [*id, now])?;
        }
        for id in resting.difference(&self.resting) {
            tx.execute("INSERT OR REPLACE INTO monitor_rest(asset,began) VALUES(?1,?2)", [*id, now])?;
        }
        for (id, d) in &mut self.devices {
            if let Some(m) = d.track.minute_over(now) {
                tx.prepare_cached("INSERT INTO monitor_minute VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT DO UPDATE SET sent=sent+excluded.sent, lost=lost+excluded.lost, avg_ms=COALESCE((avg_ms+excluded.avg_ms)/2,avg_ms,excluded.avg_ms), max_ms=MAX(COALESCE(max_ms,0),COALESCE(excluded.max_ms,0))")?
                    .execute(params![m.start, id, m.sent, m.lost, m.avg(), m.avg().map(|_| m.max)])?;
                d.dirty = true;
            }
            if d.dirty {
                let t = &d.track;
                tx.prepare_cached("INSERT INTO monitor_state(asset,address,up,since,last_at,last_ms,first_up,slow_since,why) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9) ON CONFLICT DO UPDATE SET usual_ms=CASE WHEN address=excluded.address THEN usual_ms END, address=excluded.address, up=excluded.up, since=excluded.since, last_at=excluded.last_at, last_ms=excluded.last_ms, first_up=excluded.first_up, slow_since=excluded.slow_since, why=excluded.why")?
                    .execute(params![id, d.address, t.up, t.up.map(|_| t.since), (t.last_at > 0).then_some(t.last_at), t.last_ms, t.first_up, t.slow_since, d.why])?;
            }
        }
        // A maintenance may begin or end without any answer changing.
        let maint = self.park.assets.iter().filter_map(|a| a.maint).any(|(a, b)| [a, b].iter().any(|t| (self.alive..=now).contains(t)));
        if self.recheck || maint || self.look.is_some_and(|at| at <= now) {
            self.look = self.faults(&tx, now)?;
        }
        tx.commit()?;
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

pub async fn run(path: PathBuf, stop: watch::Receiver<bool>) -> Result<()> {
    let mut db = db::open(&path)?;
    let checker = Arc::new(Checker::new()?);
    let mut keeper = Keeper::start(&db, now())?;
    let (tell, mut told) = mpsc::unbounded_channel();
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut read_at = now();
    let mut last = read_at;
    let mut own_fault = String::new();
    while !*stop.borrow() {
        tokio::select! {
            _ = tick.tick() => {
                let at = now();
                if at + SECOND < last {
                    eprintln!("monitor: the clock was set back by {} seconds", (last - at) / SECOND);
                    keeper = block_in_place(|| Keeper::start(&db, at))?;
                }
                last = at;
                if at - read_at >= REREAD || at < read_at {
                    block_in_place(|| keeper.reread(&db, at))?;
                    read_at = at;
                }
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
                block_in_place(|| keeper.store(&mut db, at))?;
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
    use base::{DAY, HOUR, asset};

    #[tokio::test]
    async fn a_name_that_waits_for_its_turn_is_not_a_name_without_an_address() {
        let turns = Arc::new(Semaphore::new(1));
        let ip: IpAddr = [10, 0, 0, 1].into();
        let hangs = async {
            tokio::time::sleep(Duration::from_millis(3500)).await;
            Ok(Vec::new())
        };
        let dead = tokio::spawn(look_up(None, 7, turns.clone(), hangs));
        tokio::time::sleep(Duration::from_millis(50)).await;
        let healthy = tokio::spawn(look_up(None, 7, turns.clone(), async move { Ok(vec![ip]) }));
        let old: IpAddr = [10, 0, 0, 2].into();
        let known = tokio::time::timeout(Duration::from_millis(500), look_up(Some((vec![old], 1)), 7, turns.clone(), async move { Ok(vec![ip]) }));
        assert_eq!(known.await.expect("the known address is used at once"), Some((vec![old], 1)));
        assert_eq!(dead.await.unwrap(), None);
        assert_eq!(turns.available_permits(), 0, "the lookup still holds its thread and its turn");
        assert_eq!(healthy.await.unwrap(), Some((vec![ip], 7)));
    }

    fn world(zones: &[(&str, &str, usize)]) -> (Connection, Vec<Vec<i64>>) {
        let db = db::for_test(&[crate::MODULE]);
        let mut n = 0;
        let ids = zones
            .iter()
            .map(|(s, z, count)| {
                let zone = asset::zone(&db, asset::site(&db, s).unwrap(), z).unwrap();
                (0..*count)
                    .map(|_| {
                        n += 1;
                        asset::add(&db, 0, zone, &format!("d{n}"), &format!("10.0.0.{n}")).unwrap()
                    })
                    .collect()
            })
            .collect();
        (db, ids)
    }

    /// Feeds one answer of every device per 10 seconds, from `from` to `until`.
    fn feed(k: &mut Keeper, db: &mut Connection, from: i64, until: i64, silent: impl Fn(i64, i64) -> bool) {
        let mut at = from;
        while at < until {
            k.reread(db, at).unwrap();
            for a in k.park.assets.clone() {
                k.answer(a.id, &a.address, at, if silent(a.id, at) { Err("silent".into()) } else { Ok(1.0) });
            }
            k.store(db, at).unwrap();
            at += 10_000;
        }
    }

    fn faults(db: &Connection) -> Vec<(i64, i64, Option<i64>, bool, String, i64)> {
        db.prepare("SELECT id,began,ended,major,place,devices FROM monitor_fault ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    const T: i64 = 1_800_000_000_000;

    #[test]
    fn a_whole_area_without_an_order_is_one_fault() {
        let (mut db, ids) = world(&[("A", "x", 4), ("A", "y", 3), ("B", "z", 3)]);
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, T + 60_000, |_, _| false);
        let gone = ids[0].clone();
        feed(&mut k, &mut db, T + 60_000, T + 180_000, |id, _| gone.contains(&id));
        assert_eq!(faults(&db), [(1, T + 60_000, None, true, "x, A".into(), 4)]);
        feed(&mut k, &mut db, T + 180_000, T + 240_000, |_, _| false);
        assert_eq!(faults(&db)[0].2, Some(T + 180_000));
        let events: Vec<String> =
            db.prepare("SELECT kind FROM base_event ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(events, ["fault.began", "fault.ended"]);
    }

    #[test]
    fn one_device_is_a_small_fault_and_a_critical_one_a_large_one() {
        let (mut db, ids) = world(&[("A", "x", 4)]);
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, T + 60_000, |_, _| false);
        let one = ids[0][0];
        feed(&mut k, &mut db, T + 60_000, T + 120_000, |id, _| id == one);
        assert!(!faults(&db)[0].3);
        feed(&mut k, &mut db, T + 120_000, T + 180_000, |_, _| false);
        db.execute("UPDATE base_asset SET critical=1 WHERE id=?1", [one]).unwrap();
        feed(&mut k, &mut db, T + 180_000, T + 240_000, |id, _| id == one);
        assert!(faults(&db)[1].3);
    }

    #[test]
    fn a_device_and_those_behind_it_are_one_fault() {
        let (mut db, ids) = world(&[("A", "x", 3), ("B", "y", 5)]);
        // The second area hangs on the first device of the first; one of its devices stays in reach.
        for id in &ids[1] {
            asset::set_behind(&db, *id, Some(ids[0][0])).unwrap();
        }
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, T + 60_000, |_, _| false);
        let gone = [ids[0][0], ids[1][0], ids[1][1], ids[1][2]];
        feed(&mut k, &mut db, T + 60_000, T + 120_000, |id, _| gone.contains(&id));
        let f = faults(&db);
        assert_eq!((f.len(), f[0].3, f[0].5, f[0].4.as_str()), (1, true, 4, "A, B"));
        let front: i64 = db.query_row("SELECT front FROM monitor_fault", [], |r| r.get(0)).unwrap();
        assert_eq!(front, ids[0][0]);
    }

    #[test]
    fn later_devices_join_and_two_faults_become_one() {
        let (mut db, ids) = world(&[("A", "x", 3), ("A", "y", 3), ("B", "z", 2)]);
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, T + 60_000, |_, _| false);
        let (a, b) = (ids[0].clone(), ids[1].clone());
        feed(&mut k, &mut db, T + 60_000, T + 120_000, |id, _| a[..2].contains(&id));
        assert_eq!(faults(&db).len(), 2, "two devices that have nothing to do with each other");
        // The rest of both areas follows: the whole building is away.
        feed(&mut k, &mut db, T + 120_000, T + 180_000, |id, _| a.contains(&id) || b.contains(&id));
        let f = faults(&db);
        assert_eq!((f.len(), f[0].1, f[0].3, f[0].4.as_str(), f[0].5), (1, T + 60_000, true, "A", 6));
        // Half of it comes back: still the same fault, until the last one is back.
        feed(&mut k, &mut db, T + 180_000, T + 240_000, |id, _| b.contains(&id));
        assert_eq!((faults(&db).len(), faults(&db)[0].2), (1, None));
        feed(&mut k, &mut db, T + 240_000, T + 300_000, |_, _| false);
        assert_eq!(faults(&db)[0].2, Some(T + 240_000));
        let open: i64 = db.query_row("SELECT COUNT(*) FROM monitor_loss WHERE ended IS NULL", [], |r| r.get(0)).unwrap();
        assert_eq!(open, 0);
    }

    #[test]
    fn a_restart_during_a_fault_keeps_the_fault() {
        let (mut db, ids) = world(&[("A", "x", 3), ("B", "z", 2)]);
        let gone = ids[0].clone();
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, T + 60_000, |_, _| false);
        feed(&mut k, &mut db, T + 60_000, T + 120_000, |id, _| gone.contains(&id));
        drop(k);
        let mut k = Keeper::start(&db, T + HOUR).unwrap();
        feed(&mut k, &mut db, T + HOUR, T + HOUR + 60_000, |id, _| gone.contains(&id));
        assert_eq!(faults(&db), [(1, T + 60_000, None, true, "x, A".into(), 3)]);
        let runs: i64 = db.query_row("SELECT COUNT(*) FROM monitor_run", [], |r| r.get(0)).unwrap();
        assert_eq!(runs, 2);
    }

    #[test]
    fn a_clock_that_is_set_back_hides_no_loss() {
        let (mut db, ids) = world(&[("A", "x", 3), ("B", "z", 3)]);
        let gone = ids[0].clone();
        let mut k = Keeper::start(&db, T + HOUR).unwrap();
        feed(&mut k, &mut db, T + HOUR, T + HOUR + 60_000, |_, _| false);
        assert_eq!(k.due(T).len(), 6, "nobody waits an hour for the next question");
        let mut k = Keeper::start(&db, T).unwrap();
        assert_eq!(k.due(T + k.every).len(), 6);
        feed(&mut k, &mut db, T, T + 60_000, |id, _| gone.contains(&id));
        assert_eq!(faults(&db), [(1, T, None, true, "x, A".into(), 3)]);
        let late: i64 = db.query_row("SELECT COUNT(*) FROM monitor_run WHERE began>?1 OR ended>?1", [T + 60_000], |r| r.get(0)).unwrap();
        assert_eq!(late, 0);
    }

    #[test]
    fn maintenance_opens_no_fault_and_its_end_does() {
        let (mut db, ids) = world(&[("A", "x", 3), ("B", "z", 3)]);
        let one = ids[0][0];
        db.execute("UPDATE base_asset SET maint_from=?2, maint_until=?3 WHERE id=?1", params![one, T, T + 120_000]).unwrap();
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, T + 30_000, |_, _| false);
        feed(&mut k, &mut db, T + 30_000, T + 120_000, |id, _| id == one);
        assert!(faults(&db).is_empty());
        feed(&mut k, &mut db, T + 120_000, T + 150_000, |id, _| id == one);
        assert_eq!((faults(&db).len(), faults(&db)[0].1), (1, T + 120_000));
        // Maintenance that begins during a loss ends the loss.
        db.execute("UPDATE base_asset SET maint_from=?2, maint_until=NULL WHERE id=?1", params![one, T + 160_000]).unwrap();
        feed(&mut k, &mut db, T + 150_000, T + 200_000, |id, _| id == one);
        assert_eq!(faults(&db)[0].2, Some(T + 160_000));
    }

    #[test]
    fn time_in_maintenance_or_pause_is_not_measured() {
        let (mut db, ids) = world(&[("A", "x", 3), ("B", "z", 3)]);
        let (rests, paused) = (ids[0][0], ids[1][0]);
        db.execute("UPDATE base_asset SET maint_from=?2, maint_until=?3 WHERE id=?1", params![rests, T + 60_000, T + 120_000]).unwrap();
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, T + 60_000, |_, _| false);
        db.execute("UPDATE base_asset SET paused=?2 WHERE id=?1", params![paused, T + 60_000]).unwrap();
        k.reread(&db, T + 60_000).unwrap();
        assert!(!k.due(T + 90_000).iter().any(|a| a.0 == paused), "nobody asks it");
        k.devices.values_mut().for_each(|d| d.asked = false);
        feed(&mut k, &mut db, T + 60_000, T + 180_000, |id, _| id == paused);
        assert!(faults(&db).is_empty());
        // The program is started again: what rested goes on resting, once.
        let mut k = Keeper::start(&db, T + 180_000).unwrap();
        db.execute("UPDATE base_asset SET paused=NULL WHERE id=?1", [paused]).unwrap();
        k.reread(&db, T + 180_000).unwrap();
        feed(&mut k, &mut db, T + 180_000, T + 240_000, |_, _| false);
        let r = crate::figures::reach(&db, T, T + 240_000).unwrap();
        let near = |id: i64, want: i64| assert!((r[&id].measured - want).abs() <= 2_000, "{id}: {:?}", r[&id]);
        let whole = r[&ids[0][1]].measured;
        near(rests, whole - 60_000);
        // The ten seconds between the two runs were not measured for anybody.
        near(paused, whole - 110_000);
        assert_eq!((r[&rests].lost, r[&paused].lost), (0, 0));
        assert_eq!(db.query_row("SELECT COUNT(*) FROM monitor_rest WHERE ended IS NULL", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    #[test]
    fn a_loss_before_a_pause_does_not_go_on_after_it() {
        for stopped in [false, true] {
            let (mut db, ids) = world(&[("A", "x", 3), ("B", "z", 3)]);
            let one = ids[0][0];
            let mut k = Keeper::start(&db, T).unwrap();
            feed(&mut k, &mut db, T, T + 60_000, |_, _| false);
            feed(&mut k, &mut db, T + 60_000, T + 120_000, |id, _| id == one);
            assert_eq!(faults(&db).len(), 1);
            db.execute("UPDATE base_asset SET paused=?2 WHERE id=?1", params![one, T + 120_000]).unwrap();
            feed(&mut k, &mut db, T + 120_000, T + 180_000, |id, _| id == one);
            assert_eq!(faults(&db)[0].2, Some(T + 120_000), "a pause ends the fault");
            db.execute("UPDATE base_asset SET paused=NULL WHERE id=?1", [one]).unwrap();
            if stopped {
                k = Keeper::start(&db, T + 180_000).unwrap();
            }
            // It has come back in the meantime.
            feed(&mut k, &mut db, T + 180_000, T + 240_000, |_, _| false);
            assert_eq!(faults(&db).len(), 1, "stopped {stopped}");
            // And one that has not is lost from now on, not from before the pause.
            feed(&mut k, &mut db, T + 240_000, T + 300_000, |id, _| id == one);
            assert_eq!(faults(&db)[1].1, T + 240_000);
        }
    }

    #[test]
    fn a_device_with_its_own_pace_and_patience() {
        let (mut db, ids) = world(&[("A", "x", 2)]);
        let own = ids[0][0];
        db.execute("UPDATE base_asset SET every=60, misses=5 WHERE id=?1", [own]).unwrap();
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, T + 5_000, |_, _| false);
        let d = &k.devices[&own];
        assert_eq!((d.every, d.track.misses), (60 * SECOND, Some(5)));
        assert!(!k.due(T + 30_000).iter().any(|a| a.0 == own), "its next question is a minute later");
        let mut t = Track::default();
        t.misses = Some(5);
        t.answer(1, Some(1.0));
        assert_eq!((2..=6).map(|at| t.answer(at, None)).collect::<Vec<_>>(), [false, false, false, false, true]);
    }

    #[test]
    fn maintenance_entered_during_a_fault_ends_it() {
        let (mut db, ids) = world(&[("A", "x", 3)]);
        let one = ids[0][0];
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, T + 60_000, |_, _| false);
        feed(&mut k, &mut db, T + 60_000, T + 120_000, |id, _| id == one);
        assert_eq!(faults(&db)[0].2, None);
        // It began an hour ago: somebody writes it down later.
        db.execute("UPDATE base_asset SET maint_from=?2,maint_until=?3 WHERE id=?1", [one, T - HOUR, T + HOUR]).unwrap();
        feed(&mut k, &mut db, T + 120_000, T + 150_000, |id, _| id == one);
        assert!(faults(&db)[0].2.is_some());
    }

    #[test]
    fn a_fault_says_how_many_of_its_devices_never_came_back() {
        let aside = |db: &Connection| -> Vec<i64> {
            db.prepare("SELECT data->>'aside' FROM base_event WHERE kind='fault.ended' ORDER BY rowid")
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect()
        };
        for (n, away) in [
            "UPDATE base_asset SET paused=1 WHERE id=?1",
            "UPDATE base_asset SET maint_from=1 WHERE id=?1",
            "UPDATE base_asset SET removed=1 WHERE id=?1",
            "UPDATE base_asset SET address='10.0.9.9' WHERE id=?1",
        ]
        .into_iter()
        .enumerate()
        {
            let (mut db, ids) = world(&[("A", "x", 2), ("A", "y", 3)]);
            let zone = ids[0].clone();
            let mut k = Keeper::start(&db, T).unwrap();
            feed(&mut k, &mut db, T, T + 60_000, |_, _| false);
            feed(&mut k, &mut db, T + 60_000, T + 180_000, |id, _| zone.contains(&id));
            assert_eq!(faults(&db).len(), 1);
            // One is taken aside first, the other one answers again later.
            db.execute(away, [zone[0]]).unwrap();
            feed(&mut k, &mut db, T + 180_000, T + 240_000, |id, _| zone.contains(&id));
            assert_eq!(aside(&db).len(), 0, "the other one is still away");
            feed(&mut k, &mut db, T + 240_000, T + 300_000, |id, _| id == zone[0]);
            assert_eq!(aside(&db).first(), Some(&1), "{n}");
        }
        let (mut db, ids) = world(&[("A", "x", 2), ("A", "y", 3)]);
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, T + 60_000, |_, _| false);
        feed(&mut k, &mut db, T + 60_000, T + 180_000, |id, _| ids[0].contains(&id));
        feed(&mut k, &mut db, T + 180_000, T + 240_000, |_, _| false);
        assert_eq!(aside(&db), [0]);
        // The large fault is over and the one that is still silent has its own: the others are still not back.
        let (mut db, ids) = world(&[("A", "x", 6), ("A", "y", 3)]);
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, T + 60_000, |_, _| false);
        feed(&mut k, &mut db, T + 60_000, T + 180_000, |id, _| ids[0].contains(&id));
        for id in &ids[0][..4] {
            db.execute("UPDATE base_asset SET paused=1 WHERE id=?1", [id]).unwrap();
        }
        feed(&mut k, &mut db, T + 180_000, T + 600_000, |id, _| ids[0][..5].contains(&id));
        let ended: String =
            db.query_row("SELECT group_concat((data->>'back')||'/'||(data->>'aside')) FROM base_event WHERE kind='fault.ended'", [], |r| r.get(0)).unwrap();
        assert_eq!((ended.as_str(), faults(&db).len()), ("1/4", 2));
        assert!(faults(&db)[1].2.is_none());
    }

    #[test]
    fn a_fault_that_was_open_when_the_clock_was_set_back_does_not_begin_tomorrow() {
        let (mut db, ids) = world(&[("A", "x", 3)]);
        let one = ids[0][0];
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, T + 60_000, |_, _| false);
        feed(&mut k, &mut db, T + 60_000, T + 120_000, |id, _| id == one);
        let back = T - DAY;
        let mut k = Keeper::start(&db, back).unwrap();
        feed(&mut k, &mut db, back, back + 60_000, |id, _| id == one);
        assert_eq!((faults(&db)[0].1, faults(&db)[0].2), (back, None));
        feed(&mut k, &mut db, back + 60_000, back + 120_000, |_, _| false);
        assert_eq!(faults(&db)[0].2, Some(back + 60_000));
        let future: i64 = db
            .query_row(
                "SELECT (SELECT COUNT(*) FROM monitor_loss WHERE MAX(began,ended)>?1)+(SELECT COUNT(*) FROM monitor_state WHERE since>?1)",
                [back + 120_000],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(future, 0);
    }

    #[test]
    fn a_device_dead_for_days_has_no_part_in_the_fault_of_today() {
        let (mut db, ids) = world(&[("A", "x", 4), ("B", "z", 3)]);
        let old = ids[0][0];
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, T + 60_000, |_, _| false);
        feed(&mut k, &mut db, T + 60_000, T + 40 * MINUTE, |id, _| id == old);
        assert_eq!(faults(&db), [(1, T + 60_000, None, false, "x, A".into(), 1)]);
        // Twice everything goes away and comes back, all but the old one.
        for n in 1..=2 {
            let at = T + n * 40 * MINUTE;
            feed(&mut k, &mut db, at, at + 5 * MINUTE, |_, _| true);
            let f = faults(&db);
            assert_eq!((f.len() as i64, f[n as usize].clone()), (n + 1, (n + 1, at, None, true, "A, B".into(), 6)));
            feed(&mut k, &mut db, at + 5 * MINUTE, at + 40 * MINUTE, |id, _| id == old);
            assert_eq!(faults(&db)[n as usize].2, Some(at + 5 * MINUTE));
        }
        assert_eq!(faults(&db)[0], (1, T + 60_000, None, false, "x, A".into(), 1), "it is what it was");
    }

    fn told(db: &Connection, kind: &str) -> i64 {
        db.query_row("SELECT COUNT(*) FROM base_event WHERE kind=?1", [kind], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_device_that_comes_and_goes_does_not_end_and_begin_a_large_fault() {
        // Ten are dead, and one of them answers for three of every six minutes.
        let (mut db, ids) = world(&[("A", "x", 10), ("B", "z", 3)]);
        let (dead, one) = (ids[0].clone(), ids[0][4]);
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, T + MINUTE, |_, _| false);
        let on = |at: i64| (at / MINUTE) % 6 >= 3;
        feed(&mut k, &mut db, T + MINUTE, T + 61 * MINUTE, |id, at| dead.contains(&id) && !(id == one && on(at)));
        assert_eq!(faults(&db), [(1, T + MINUTE, None, true, "x, A".into(), 10)]);
        assert_eq!((told(&db, "fault.began"), told(&db, "fault.ended"), told(&db, "fault.major")), (1, 0, 0));
        // It works for a long time and goes again: one more single device, and not a large fault.
        feed(&mut k, &mut db, T + 61 * MINUTE, T + 100 * MINUTE, |id, _| dead.contains(&id) && id != one);
        feed(&mut k, &mut db, T + 100 * MINUTE, T + 110 * MINUTE, |id, _| dead.contains(&id));
        assert_eq!(faults(&db), [(1, T + MINUTE, None, true, "x, A".into(), 10), (2, T + 100 * MINUTE, None, false, "x, A".into(), 1)]);
        feed(&mut k, &mut db, T + 110 * MINUTE, T + 111 * MINUTE, |_, _| false);
        assert!(faults(&db).iter().all(|f| f.2 == Some(T + 110 * MINUTE)));
    }

    #[test]
    fn a_large_fault_with_less_than_half_of_it_left_is_over_also_with_an_important_device() {
        let (mut db, ids) = world(&[("A", "x", 4), ("B", "z", 3)]);
        let one = ids[0][0];
        db.execute("UPDATE base_asset SET critical=1 WHERE id=?1", [one]).unwrap();
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, T + MINUTE, |_, _| false);
        feed(&mut k, &mut db, T + MINUTE, T + 5 * MINUTE, |_, _| true);
        feed(&mut k, &mut db, T + 5 * MINUTE, T + 60 * MINUTE, |id, _| id == one);
        assert_eq!(
            faults(&db),
            [(1, T + MINUTE, Some(T + 5 * MINUTE), true, "A, B".into(), 7), (2, T + MINUTE, None, true, "x, A".into(), 1)],
            "the whole network is back, the important device is not"
        );
    }

    #[test]
    fn a_fault_that_goes_into_another_one_leaves_no_part_behind() {
        // One device is lost, then a switch with one behind it in the same area and one in another; the switch comes back.
        let (mut db, ids) = world(&[("A", "x", 3), ("B", "y", 2), ("C", "z", 2)]);
        let (a, near, c, far, switch) = (ids[0][0], ids[0][1], ids[0][2], ids[1][0], ids[2][0]);
        db.execute("UPDATE base_asset SET behind=?1 WHERE id IN (?2,?3)", [switch, near, far]).unwrap();
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, T + MINUTE, |_, _| false);
        feed(&mut k, &mut db, T + MINUTE, T + 2 * MINUTE, |id, _| id == a);
        feed(&mut k, &mut db, T + 2 * MINUTE, T + 3 * MINUTE, |id, _| [a, near, far, switch].contains(&id));
        assert_eq!(faults(&db).len(), 2);
        feed(&mut k, &mut db, T + 3 * MINUTE, T + 4 * MINUTE, |id, _| [a, near, far].contains(&id));
        feed(&mut k, &mut db, T + 4 * MINUTE, T + 8 * MINUTE, |id, _| [a, near, c, far].contains(&id));
        assert_eq!((faults(&db).len(), faults(&db)[0].2, faults(&db)[0].3), (1, None, true));
        feed(&mut k, &mut db, T + 8 * MINUTE, T + 12 * MINUTE, |id, _| id == far);
        let left: Vec<(i64, i64)> = db
            .prepare("SELECT asset,fault FROM monitor_loss WHERE ended IS NULL")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(left, [(far, 2.max(faults(&db).last().unwrap().0))]);
        feed(&mut k, &mut db, T + 12 * MINUTE, T + 13 * MINUTE, |_, _| false);
        assert!(faults(&db).iter().all(|f| f.2.is_some()));
        // The number of the one that is gone is not given to another fault, also after an update from the first version.
        let numbers = |db: &Connection| -> Vec<String> {
            db.prepare("SELECT ref FROM base_event WHERE kind='fault.began'").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
        };
        // Also when the first version ran again in between and left an old number behind.
        for (again, left) in ["DELETE FROM base_setting WHERE key=?1", "SELECT ?1", "UPDATE base_setting SET value='1' WHERE key=?1"].into_iter().enumerate() {
            let _ = db.execute(left, ["monitor.last_fault"]);
            let again = again as i64;
            db.execute_batch("DELETE FROM monitor_loss; DELETE FROM monitor_fault;").unwrap();
            let at = T + (20 + again * 10) * MINUTE;
            feed(&mut k, &mut db, at, at + MINUTE, |id, _| id == a);
            feed(&mut k, &mut db, at + MINUTE, at + 2 * MINUTE, |_, _| false);
        }
        let all = numbers(&db);
        assert_eq!(all.iter().collect::<HashSet<_>>().len(), all.len(), "{all:?}");
    }

    #[test]
    fn several_that_leave_nothing_standing_are_a_large_fault_and_one_is_not() {
        let (mut db, ids) = world(&[("A", "x", 10), ("B", "z", 3)]);
        let (first, rest) = (ids[0][..6].to_vec(), ids[0][6..].to_vec());
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, T + MINUTE, |_, _| false);
        feed(&mut k, &mut db, T + MINUTE, T + 30 * MINUTE, |id, _| first.contains(&id));
        feed(&mut k, &mut db, T + 30 * MINUTE, T + 35 * MINUTE, |id, _| first.contains(&id) || rest.contains(&id));
        assert_eq!(faults(&db).iter().filter(|f| f.3).map(|f| (f.1, f.5)).collect::<Vec<_>>(), [(T + 30 * MINUTE, 4)]);
    }

    #[test]
    fn an_important_device_stays_one_fault_when_the_one_behind_it_is_back() {
        let (mut db, ids) = world(&[("A", "x", 4), ("B", "z", 3)]);
        let (switch, behind) = (ids[0][0], ids[0][1]);
        db.execute("UPDATE base_asset SET critical=1 WHERE id=?1", [switch]).unwrap();
        db.execute("UPDATE base_asset SET behind=?1 WHERE id=?2", [switch, behind]).unwrap();
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, T + MINUTE, |_, _| false);
        feed(&mut k, &mut db, T + MINUTE, T + 5 * MINUTE, |id, _| id == switch || id == behind);
        feed(&mut k, &mut db, T + 5 * MINUTE, T + 20 * MINUTE, |id, _| id == switch);
        assert_eq!((faults(&db).len(), faults(&db)[0].2, told(&db, "fault.ended")), (1, None, 0));
    }

    #[test]
    fn what_stays_away_after_a_large_fault_is_a_fault_of_its_own() {
        let (mut db, ids) = world(&[("A", "x", 4), ("B", "z", 3)]);
        let stays = [ids[0][0], ids[1][1]];
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, T + 60_000, |_, _| false);
        let gone = T + 60_000;
        feed(&mut k, &mut db, gone, gone + 5 * MINUTE, |_, _| true);
        let back = gone + 5 * MINUTE;
        feed(&mut k, &mut db, back, back + MINUTE, |id, _| stays.contains(&id));
        assert_eq!(faults(&db).len(), 1, "others may still be coming back");
        feed(&mut k, &mut db, back + MINUTE, back + 10 * MINUTE, |id, _| stays.contains(&id));
        let single = |id, place: &str| (id, gone, None, false, place.to_string(), 1);
        assert_eq!(faults(&db), [(1, gone, Some(back), true, "A, B".into(), 7), single(2, "x, A"), single(3, "z, B")]);
        let of = |asset: i64| -> Vec<(i64, Option<i64>)> {
            db.prepare("SELECT fault,ended FROM monitor_loss WHERE asset=?1")
                .unwrap()
                .query_map([asset], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .map(Result::unwrap)
                .collect()
        };
        assert_eq!((of(stays[0]), of(stays[1]), of(ids[0][1])), (vec![(2, None)], vec![(3, None)], vec![(1, Some(back))]));
        feed(&mut k, &mut db, back + 10 * MINUTE, back + 11 * MINUTE, |_, _| false);
        assert!(faults(&db).iter().all(|f| f.2.is_some()));
        // A program that starts in between comes to the same.
        let (mut db, ids) = world(&[("A", "x", 4), ("B", "z", 3)]);
        let one = ids[0][0];
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, gone, |_, _| false);
        feed(&mut k, &mut db, gone, back, |_, _| true);
        feed(&mut k, &mut db, back, back + MINUTE, |id, _| id == one);
        let mut k = Keeper::start(&db, back + MINUTE).unwrap();
        feed(&mut k, &mut db, back + MINUTE, back + 10 * MINUTE, |id, _| id == one);
        assert_eq!(faults(&db), [(1, gone, Some(back), true, "A, B".into(), 7), (2, gone, None, false, "x, A".into(), 1)]);
    }

    #[test]
    fn a_removed_or_changed_device_leaves_nothing_open() {
        for change in ["UPDATE base_asset SET removed=1 WHERE id=?1", "UPDATE base_asset SET address='10.9.9.9' WHERE id=?1"] {
            let (mut db, ids) = world(&[("A", "x", 3)]);
            let one = ids[0][0];
            let mut k = Keeper::start(&db, T).unwrap();
            feed(&mut k, &mut db, T, T + 60_000, |_, _| false);
            feed(&mut k, &mut db, T + 60_000, T + 120_000, |id, _| id == one);
            assert_eq!(faults(&db)[0].2, None);
            db.execute(change, [one]).unwrap();
            feed(&mut k, &mut db, T + 120_000, T + 150_000, |id, _| id == one);
            assert_eq!(faults(&db)[0].2, Some(T + 120_000), "{change}");
        }
    }

    #[test]
    fn everything_silent_is_one_fault() {
        let (mut db, _) = world(&[("A", "x", 3), ("B", "z", 2), ("C", "z", 1)]);
        let mut k = Keeper::start(&db, T).unwrap();
        feed(&mut k, &mut db, T, T + 60_000, |_, _| false);
        feed(&mut k, &mut db, T + 60_000, T + 120_000, |_, _| true);
        let f = faults(&db);
        assert_eq!((f.len(), f[0].3, f[0].5, f[0].4.as_str()), (1, true, 6, "A, B (+1)"));
    }

    #[test]
    fn a_silent_device_is_asked_again_soon() {
        let (db, ids) = world(&[("A", "x", 1)]);
        let mut k = Keeper::start(&db, T).unwrap();
        assert_eq!(k.due(T + 10_000).len(), 1);
        assert!(k.due(T + 10_000).is_empty(), "not twice at the same time");
        k.answer(ids[0][0], "10.0.0.1", T, Ok(1.0));
        assert!(k.due(T + 9_999).is_empty());
        assert_eq!(k.due(T + 10_000).len(), 1);
        k.answer(ids[0][0], "10.0.0.1", T + 10_000, Err("silent".into()));
        assert_eq!(k.due(T + 12_000).len(), 1);
    }
}

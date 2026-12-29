//! Figures for the pages, from what the engine wrote down.

use base::{
    Ctx, DAY, HOUR, MINUTE, Result, SECOND,
    asset::{Asset, Park},
    rusqlite::{Connection, OptionalExtension, params},
};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
    Ok,
    Wait,
    Maint,
    Slow,
    Bad,
}

impl Mark {
    pub fn class(self) -> &'static str {
        match self {
            Mark::Ok => "",
            Mark::Wait => "wait",
            Mark::Maint => "mnt",
            Mark::Slow => "warn",
            Mark::Bad => "bad",
        }
    }
}

pub struct State {
    pub mark: Mark,
    pub ms: Option<f64>,
    pub slow_since: Option<i64>,
    /// Why there is no answer, if there is none.
    pub why: String,
}

/// All devices and their state at this moment.
pub struct Now {
    pub park: Park,
    pub state: HashMap<i64, State>,
}

impl Now {
    pub fn load(c: &Ctx) -> Result<Now> {
        let park = Park::load(c.db)?;
        type Row = (Option<bool>, Option<f64>, Option<i64>, Option<i64>, String);
        let mut rows: HashMap<i64, Row> =
            c.db.prepare_cached(
                "SELECT s.asset,s.up,s.last_ms,s.slow_since,s.last_at,s.why FROM monitor_state s JOIN base_asset a ON a.id=s.asset AND a.address=s.address AND a.removed IS NULL",
            )?
            .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))))?
            .collect::<Result<_, _>>()?;
        // A device that was left out while the others were measured is not known any more. One that was silent stays silent.
        let since = rows.values().filter_map(|r| r.3).filter(|at| *at <= c.now + 10 * SECOND).max().unwrap_or(0) - crate::pages::patience(c)?;
        let state = park
            .assets
            .iter()
            .map(|a| {
                let (up, ms, slow_since, _, why) = rows
                    .remove(&a.id)
                    .filter(|r| r.0 == Some(false) || r.3.is_none_or(|at| at >= since - a.every.map_or(0, |s| 3 * s * SECOND)))
                    .unwrap_or_default();
                let mark = match up {
                    _ if a.in_maintenance(c.now) => Mark::Maint,
                    None => Mark::Wait,
                    Some(false) => Mark::Bad,
                    Some(true) if slow_since.is_some() => Mark::Slow,
                    Some(true) => Mark::Ok,
                };
                (a.id, State { mark, ms: ms.filter(|_| up == Some(true)), slow_since, why: if up == Some(true) { String::new() } else { why } })
            })
            .collect();
        Ok(Now { park, state })
    }

    pub fn mark(&self, a: &Asset) -> Mark {
        self.state[&a.id].mark
    }

    pub fn count(&self, mark: Mark) -> usize {
        self.state.values().filter(|s| s.mark == mark).count()
    }

    pub fn measured(&self) -> bool {
        self.state.values().any(|s| !matches!(s.mark, Mark::Wait))
    }

    /// Middle of the answer times now.
    pub fn ms<'a>(&self, of: impl Iterator<Item = &'a Asset>) -> Option<f64> {
        median(of.filter_map(|a| self.state[&a.id].ms).collect())
    }

    /// Since when an area is slow: a critical device, or at least half of its devices. One ordinary device alone,
    /// a printer that sleeps, would keep the wall yellow for days and nobody would look at it any more.
    pub fn zone_slow(&self, zone: i64) -> Option<i64> {
        let known: Vec<_> = self.park.assets.iter().filter(|a| a.zone == zone && matches!(self.mark(a), Mark::Ok | Mark::Slow)).collect();
        let mut slow: Vec<i64> = known.iter().filter_map(|a| self.state[&a.id].slow_since).collect();
        slow.sort_unstable();
        let critical = known.iter().any(|a| a.critical && self.state[&a.id].slow_since.is_some());
        let half = known.len() > 1 && slow.len() * 2 >= known.len();
        if critical {
            slow.first().copied()
        } else if half {
            slow.get((known.len() - 1) / 2).copied()
        } else {
            None
        }
    }
}

pub fn median(mut v: Vec<f64>) -> Option<f64> {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    match n {
        0 => None,
        _ if n % 2 == 1 => Some(v[n / 2]),
        _ => Some((v[n / 2 - 1] + v[n / 2]) / 2.0),
    }
}

/// Answer times of a building for the last hour, one middle value a minute; nothing where nothing was measured.
pub fn curves(c: &Ctx, points: i64) -> Result<HashMap<i64, Vec<Option<f64>>>> {
    let end = c.now - c.now.rem_euclid(MINUTE);
    let from = end - points * MINUTE;
    let mut by: HashMap<(i64, i64), Vec<f64>> = HashMap::new();
    let mut query = c.db.prepare_cached("SELECT z.site,m.minute,m.avg_ms FROM monitor_minute m JOIN base_asset a ON a.id=m.asset AND a.removed IS NULL JOIN base_zone z ON z.id=a.zone WHERE m.minute>=?1 AND m.minute<?2 AND m.avg_ms IS NOT NULL")?;
    for row in query.query_map([from, end], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))? {
        let (site, minute, ms): (i64, i64, f64) = row?;
        by.entry((site, (minute - from) / MINUTE)).or_default().push(ms);
    }
    let mut out: HashMap<i64, Vec<Option<f64>>> = HashMap::new();
    for ((site, i), values) in by {
        out.entry(site).or_insert_with(|| vec![None; points as usize])[i as usize] = median(values);
    }
    Ok(out)
}

/// Times in which the program was measuring.
pub fn runs(db: &Connection, from: i64, until: i64) -> Result<Vec<(i64, i64)>> {
    Ok(db
        .prepare_cached("SELECT MAX(began,?1),MIN(ended,?2) FROM monitor_run WHERE ended>?1 AND began<?2 ORDER BY began")?
        .query_map([from, until], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?)
}

fn common(runs: &[(i64, i64)], from: i64, until: i64) -> i64 {
    runs.iter().map(|&(a, b)| (b.min(until) - a.max(from)).max(0)).sum()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reach {
    pub measured: i64,
    pub lost: i64,
}

impl Reach {
    pub fn share(self) -> Option<f64> {
        (self.measured > 0).then_some(1.0 - self.lost as f64 / self.measured as f64)
    }
    pub fn add(self, o: Reach) -> Reach {
        Reach { measured: self.measured + o.measured, lost: self.lost + o.lost }
    }
}

/// How long each device was measured and how long it did not answer, between two moments.
/// The time before its first answer and the time in which the program stood still count as neither.
pub fn reach(db: &Connection, from: i64, until: i64) -> Result<HashMap<i64, Reach>> {
    let runs = runs(db, from, until)?;
    let mut out: HashMap<i64, Reach> = db
        .prepare_cached("SELECT s.asset,s.first_up FROM monitor_state s JOIN base_asset a ON a.id=s.asset AND a.removed IS NULL WHERE s.first_up IS NOT NULL")?
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?
        .map(|row| row.map(|(id, first)| (id, Reach { measured: common(&runs, first.max(from), until), lost: 0 })))
        .collect::<Result<_, _>>()?;
    let mut query = db.prepare_cached("SELECT asset,began,COALESCE(ended,?2) FROM monitor_loss WHERE began<?2 AND (ended IS NULL OR ended>?1)")?;
    for row in query.query_map([from, until], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))? {
        let (id, a, b) = row?;
        if let Some(r) = out.get_mut(&id) {
            r.lost = (r.lost + common(&runs, a.max(from), b.min(until))).min(r.measured);
        }
    }
    let mut rests = db.prepare_cached(
        "SELECT r.asset,MAX(r.began,s.first_up),COALESCE(r.ended,?2) FROM monitor_rest r JOIN monitor_state s ON s.asset=r.asset WHERE r.began<?2 AND (r.ended IS NULL OR r.ended>?1)",
    )?;
    for row in rests.query_map([from, until], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?, r.get::<_, i64>(2)?)))? {
        let (id, a, b) = row?;
        if let (Some(r), Some(a)) = (out.get_mut(&id), a) {
            r.measured = (r.measured - common(&runs, a.max(from), b.min(until))).max(0);
            r.lost = r.lost.min(r.measured);
        }
    }
    Ok(out)
}

/// What a report says about one device.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Month {
    pub measured: i64,
    pub lost: i64,
    pub losses: i64,
}

impl Month {
    pub fn share(self) -> Option<f64> {
        Reach { measured: self.measured, lost: self.lost }.share()
    }
    pub fn add(self, o: Month) -> Month {
        Month { measured: self.measured + o.measured, lost: self.lost + o.lost, losses: self.losses + o.losses }
    }
}

/// Every device that was measured between the two moments, by this program or, before its first answer here, by the one it replaced.
pub fn month(db: &Connection, from: i64, until: i64) -> Result<HashMap<i64, Month>> {
    let mut out: HashMap<i64, Month> = reach(db, from, until)?
        .into_iter()
        .filter(|(_, r)| r.measured > 0)
        .map(|(id, r)| (id, Month { measured: r.measured, lost: r.lost, losses: 0 }))
        .collect();
    let mut own = db.prepare_cached("SELECT asset,COUNT(*) FROM monitor_loss WHERE began>=?1 AND began<?2 GROUP BY asset")?;
    for row in own.query_map([from, until], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
        let (id, n) = row?;
        if let Some(m) = out.get_mut(&id) {
            m.losses = n;
        }
    }
    let mut past = db.prepare_cached(
        "SELECT p.asset,p.status,MAX(p.began,?1),MIN(p.ended,?2,COALESCE(s.first_up,?2)),p.began>=?1 FROM monitor_past p
         JOIN base_asset a ON a.id=p.asset AND a.removed IS NULL LEFT JOIN monitor_state s ON s.asset=p.asset
         WHERE p.status IN (0,1) AND p.ended>?1 AND p.began<MIN(?2,COALESCE(s.first_up,?2))",
    )?;
    for row in
        past.query_map([from, until], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, bool>(4)?)))?
    {
        let (id, status, a, b, inside) = row?;
        let (span, down) = ((b - a).max(0), status == crate::old::DOWN);
        if span > 0 {
            let more = Month { measured: span, lost: if down { span } else { 0 }, losses: i64::from(down && inside) };
            let m = out.entry(id).or_default();
            *m = m.add(more);
        }
    }
    Ok(out)
}

pub struct Fault {
    pub id: i64,
    pub began: i64,
    pub ended: Option<i64>,
    pub major: bool,
    pub place: String,
    pub devices: i64,
    pub zones: Vec<i64>,
}

/// Faults that began between two moments, oldest first.
pub fn faults(db: &Connection, from: i64, until: i64) -> Result<Vec<Fault>> {
    let mut query = db.prepare_cached("SELECT f.id,f.began,f.ended,f.major,f.place,f.devices,(SELECT group_concat(zone) FROM monitor_fault_zone z WHERE z.fault=f.id) FROM monitor_fault f WHERE f.began>=?1 AND f.began<?2 ORDER BY f.began,f.id")?;
    Ok(query.query_map([from, until], fault)?.collect::<Result<_, _>>()?)
}

pub fn open_faults(db: &Connection) -> Result<Vec<Fault>> {
    let mut query = db.prepare_cached("SELECT f.id,f.began,f.ended,f.major,f.place,(SELECT COUNT(*) FROM monitor_loss l WHERE l.fault=f.id AND l.ended IS NULL),(SELECT group_concat(zone) FROM monitor_fault_zone z WHERE z.fault=f.id) FROM monitor_fault f WHERE f.ended IS NULL ORDER BY f.began,f.id")?;
    Ok(query.query_map([], fault)?.collect::<Result<_, _>>()?)
}

fn fault(r: &base::rusqlite::Row) -> base::rusqlite::Result<Fault> {
    let zones: Option<String> = r.get(6)?;
    Ok(Fault {
        id: r.get(0)?,
        began: r.get(1)?,
        ended: r.get(2)?,
        major: r.get(3)?,
        place: r.get(4)?,
        devices: r.get(5)?,
        zones: zones.unwrap_or_default().split(',').filter_map(|z| z.parse().ok()).collect(),
    })
}

/// When measuring began, and since when there has been no large fault.
pub fn quiet_since(db: &Connection, now: i64) -> Result<Option<i64>> {
    let began: Option<i64> = db.query_row("SELECT MIN(began) FROM monitor_run", [], |r| r.get(0)).optional()?.flatten();
    let last: Option<i64> = db.query_row("SELECT MAX(COALESCE(ended,?1)) FROM monitor_fault WHERE major=1", [now], |r| r.get(0)).optional()?.flatten();
    Ok(last.or(began))
}

/// The usual answer time of every device: the middle of its hours in the last seven days, or of its last minutes while it is new.
pub fn learn_usual(db: &mut Connection, now: i64) -> Result<()> {
    let tx = db.transaction_with_behavior(base::rusqlite::TransactionBehavior::Immediate)?;
    // Hours that are over get their one row; the last two are written again in case a minute came late.
    let hour = now - now.rem_euclid(HOUR);
    tx.execute(
        "INSERT INTO monitor_hour SELECT minute-minute%?1,asset,SUM(sent),SUM(lost),SUM(avg_ms*(sent-lost))/NULLIF(SUM(CASE WHEN avg_ms IS NULL THEN 0 ELSE sent-lost END),0),MAX(max_ms) FROM monitor_minute WHERE minute>=?2 AND minute<?3 GROUP BY 1,2
         ON CONFLICT DO UPDATE SET sent=excluded.sent,lost=excluded.lost,avg_ms=excluded.avg_ms,max_ms=excluded.max_ms",
        params![HOUR, tx.query_row("SELECT COALESCE(MAX(hour),0) FROM monitor_hour", [], |r| r.get::<_, i64>(0))?.min(hour - 2 * HOUR), hour],
    )?;
    let ids: Vec<i64> = tx.prepare("SELECT asset FROM monitor_state WHERE first_up IS NOT NULL")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    for id in ids {
        let read = |sql: &str, from: i64| -> Result<Vec<f64>> { Ok(tx.prepare_cached(sql)?.query_map([id, from], |r| r.get(0))?.collect::<Result<_, _>>()?) };
        let first: i64 = tx.query_row("SELECT first_up FROM monitor_state WHERE asset=?1", [id], |r| r.get(0))?;
        let mut values = read("SELECT avg_ms FROM monitor_hour WHERE asset=?1 AND hour>=?2 AND avg_ms IS NOT NULL", (now - 7 * DAY).max(first))?;
        if values.len() < 6 {
            values = read("SELECT avg_ms FROM monitor_minute WHERE asset=?1 AND minute>=?2 AND avg_ms IS NOT NULL", (now - 6 * HOUR).max(first))?;
            if values.len() < 60 {
                continue;
            }
        }
        tx.execute("UPDATE monitor_state SET usual_ms=?2 WHERE asset=?1", params![id, median(values)])?;
    }
    tx.commit()?;
    Ok(())
}

/// Minutes are kept for 14 days, hours for 13 months, faults for good.
pub fn tidy(db: &mut Connection, now: i64) -> Result<()> {
    db.execute("DELETE FROM monitor_minute WHERE minute<?1", [now - 14 * DAY])?;
    db.execute("DELETE FROM monitor_hour WHERE hour<?1", [now - 396 * DAY])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn availability_equals_the_calculation_by_hand() {
        let db = base::db::for_test(&[crate::MODULE]);
        db.execute_batch(
            "
            INSERT INTO base_site(id,name) VALUES(1,'A'); INSERT INTO base_zone(id,site,name) VALUES(1,1,'x');
            INSERT INTO base_asset(id,zone,name,address,created) VALUES(1,1,'a','10.0.0.1',0),(2,1,'b','10.0.0.2',0),(3,1,'c','10.0.0.3',0);
            INSERT INTO monitor_state(asset,address,up,first_up) VALUES(1,'10.0.0.1',0,0),(2,'10.0.0.2',1,500),(3,'10.0.0.3',NULL,NULL);
            INSERT INTO monitor_run(began,ended) VALUES(0,400),(600,1000);
            INSERT INTO monitor_fault(id,began,place,devices) VALUES(1,300,'x',1);
            INSERT INTO monitor_loss(asset,fault,began,ended) VALUES(1,1,100,150),(1,1,300,650),(1,1,900,NULL);",
        )
        .unwrap();
        let r = reach(&db, 0, 1000).unwrap();
        // Measured 400 + 400. Lost 50, then 100 before and 50 after the gap, then 100 that is still open.
        assert_eq!(r[&1], Reach { measured: 800, lost: 300 });
        // Answered first at 500, inside the gap: only what was measured afterwards counts.
        assert_eq!(r[&2], Reach { measured: 400, lost: 0 });
        assert!(!r.contains_key(&3));
        assert_eq!(reach(&db, 640, 920).unwrap()[&1], Reach { measured: 280, lost: 30 });
        assert_eq!(r[&1].share(), Some(0.625));
        assert_eq!(Reach::default().share(), None);
    }

    #[test]
    fn the_usual_time_needs_history_and_ignores_a_peak() {
        let mut db = base::db::for_test(&[crate::MODULE]);
        let now = 100 * DAY;
        db.execute("INSERT INTO monitor_state(asset,address,first_up) VALUES(1,'10.0.0.1',0)", []).unwrap();
        let minute = |db: &Connection, i: i64, ms: f64| {
            db.execute("INSERT INTO monitor_minute VALUES(?1,1,6,0,?2,?2)", params![now - i * MINUTE, ms]).unwrap();
        };
        for i in 1..50 {
            minute(&db, i, 2.0);
        }
        let usual = |db: &Connection| -> Option<f64> { db.query_row("SELECT usual_ms FROM monitor_state", [], |r| r.get(0)).unwrap() };
        learn_usual(&mut db, now).unwrap();
        assert_eq!(usual(&db), None);
        for i in 50..80 {
            minute(&db, i, 300.0);
        }
        learn_usual(&mut db, now).unwrap();
        assert_eq!(usual(&db), Some(2.0));
        let hour: (i64, f64) = db.query_row("SELECT sent,avg_ms FROM monitor_hour WHERE hour=?1", [now - HOUR], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((hour.0, (hour.1 * 100.0).round()), (59 * 6 + 6, ((49.0 * 2.0 + 11.0 * 300.0) / 60.0 * 100.0_f64).round()));
    }
}

//! What plain answers tell about one device: lost packets, delay, drops, and what goes down together with it.

use base::{Ctx, DAY, HOUR, Result, rusqlite::params};
use std::collections::HashMap;

/// One hour of the last day.
#[derive(Clone, Copy, Default)]
pub struct Hour {
    pub sent: i64,
    pub lost: i64,
    /// Time of an answer in milliseconds.
    pub ms: Option<f64>,
}

pub struct Signals {
    /// The last 24 hours, oldest first.
    pub hours: Vec<Hour>,
    pub usual_ms: Option<f64>,
    /// How often it went away in the last day, and in the last 7 days.
    pub day: i64,
    pub week: i64,
    /// The last time it was away; no end while it still is.
    pub last: Option<(i64, Option<i64>)>,
    /// Devices that were away in the same faults at least twice in 90 days, and how often.
    pub with: Vec<(i64, i64)>,
}

pub fn signals(v: &Ctx, asset: i64) -> Result<Signals> {
    let from = v.now - v.now.rem_euclid(HOUR) - 23 * HOUR;
    // The hours are added up now and then, so the last two are read minute by minute.
    let mut query = v.db.prepare_cached(
        "SELECT (at-?2)/?3,SUM(sent),SUM(lost),SUM(ms*(sent-lost))/NULLIF(SUM(CASE WHEN ms IS NULL THEN 0 ELSE sent-lost END),0) FROM ( \
         SELECT hour AS at,sent,lost,avg_ms AS ms FROM monitor_hour WHERE asset=?1 AND hour>=?2 AND hour<?2+22*?3 \
         UNION ALL SELECT minute,sent,lost,avg_ms FROM monitor_minute WHERE asset=?1 AND minute>=?2+22*?3) GROUP BY 1",
    )?;
    let by: HashMap<i64, Hour> = query
        .query_map(params![asset, from, HOUR], |r| Ok((r.get(0)?, Hour { sent: r.get(1)?, lost: r.get(2)?, ms: r.get(3)? })))?
        .collect::<Result<_, _>>()?;
    let drops = |since: i64| v.db.query_row("SELECT COUNT(*) FROM monitor_loss WHERE asset=?1 AND began>=?2", [asset, since], |r| r.get(0));
    let usual_ms = v.db.prepare_cached("SELECT usual_ms FROM monitor_state WHERE asset=?1")?.query_map([asset], |r| r.get(0))?.next().transpose()?.flatten();
    let last =
        v.db.prepare_cached("SELECT began,ended FROM monitor_loss WHERE asset=?1 ORDER BY began DESC LIMIT 1")?
            .query_map([asset], |r| Ok((r.get(0)?, r.get(1)?)))?
            .next()
            .transpose()?;
    let with =
        v.db.prepare_cached(
            "SELECT b.asset,COUNT(DISTINCT b.fault) FROM monitor_loss a JOIN monitor_loss b ON b.fault=a.fault AND b.asset<>a.asset \
             WHERE a.asset=?1 AND a.began>=?2 GROUP BY 1 HAVING COUNT(DISTINCT b.fault)>1 ORDER BY 2 DESC,1 LIMIT 8",
        )?
        .query_map([asset, v.now - 90 * DAY], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    Ok(Signals {
        hours: (0..24).map(|n| by.get(&n).copied().unwrap_or_default()).collect(),
        usual_ms,
        day: drops(from)?,
        week: drops(v.now - 7 * DAY)?,
        last,
        with,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::{Lang, rusqlite::Connection};

    #[test]
    fn plain_answers_tell_loss_drops_and_company() {
        let mut db = Connection::open_in_memory().unwrap();
        base::db::migrate(&mut db, &[crate::MODULE]).unwrap();
        let now = 1_800_000_000_000 + HOUR / 2;
        db.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
        for (fault, began) in [(1, now - 2 * DAY), (2, now - HOUR)] {
            db.execute("INSERT INTO monitor_fault(id,began,ended,place,devices) VALUES(?1,?2,?2,'',2)", [fault, began]).unwrap();
            for asset in [7, 8] {
                db.execute("INSERT INTO monitor_loss(asset,fault,began,ended) VALUES(?1,?2,?3,?3+1000)", [asset, fault, began]).unwrap();
            }
        }
        db.execute("INSERT INTO monitor_loss(asset,fault,began,ended) VALUES(9,2,?1,?1+1000)", [now - HOUR]).unwrap();
        for (n, lost, ms) in [(1, 0, Some(4.0)), (2, 30, Some(8.0)), (3, 60, None)] {
            db.execute("INSERT INTO monitor_minute VALUES(?1,7,60,?2,?3,?3)", params![now - n * 60_000, lost, ms]).unwrap();
        }
        for hours in [1, 5] {
            db.execute("INSERT INTO monitor_hour VALUES(?1,7,3600,36,5.0,9.0)", [now - HOUR / 2 - hours * HOUR]).unwrap();
        }
        let s = signals(&Ctx { db: &db, now, lang: Lang::En }, 7).unwrap();
        assert_eq!((s.day, s.week, s.with.as_slice()), (1, 2, [(8, 2)].as_slice()));
        assert_eq!((s.hours[23].sent, s.hours[23].lost), (180, 90));
        assert!((s.hours[23].ms.unwrap() - 480.0 / 90.0).abs() < 0.01);
        assert_eq!((s.hours[18].sent, s.hours[18].lost, s.hours[18].ms, s.hours[22].sent), (3600, 36, Some(5.0), 0));
        assert_eq!(s.last, Some((now - HOUR, Some(now - HOUR + 1000))));
    }
}

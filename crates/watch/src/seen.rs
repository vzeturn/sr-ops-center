//! Devices that nobody entered: once an hour the ranges that an administrator wrote down are looked through, in the same
//! way as "Find devices". What answers and is in no list is new.

use crate::store::end_fault;
use base::{
    DAY, HOUR, Result,
    asset::Park,
    db, json, now, park,
    rusqlite::{Connection, TransactionBehavior, params},
};
use monitor::Present;
use std::{
    collections::{BTreeSet, HashSet},
    net::Ipv4Addr,
    path::PathBuf,
    time::Duration,
};
use tokio::{sync::watch, task::block_in_place, time::timeout};

pub const ON: &str = "watch.scan";
pub const RANGES: &str = "watch.ranges";
const LAST: &str = "watch.scanned";
/// So many are kept, however many answer.
const MOST: i64 = 2000;
/// A new device that was not seen for this long no longer holds its fault open.
const GONE: i64 = DAY;

/// The addresses of all ranges that were written down, each once. Wrong ones are refused.
pub fn hosts(text: &str) -> Result<Vec<Ipv4Addr>> {
    let mut all = BTreeSet::new();
    for one in text.split([',', ';']).map(str::trim).filter(|t| !t.is_empty()) {
        all.extend(monitor::range(one)?);
        if all.len() > 4096 {
            return Err(base::refuse("Tổng cộng tối đa 4096 địa chỉ.", "At most 4096 addresses in all."));
        }
    }
    Ok(all.into_iter().collect())
}

/// Every address and name under which something is already listed. `more` holds what listed names stand for.
pub(crate) fn listed(db: &Connection, more: &[String]) -> Result<HashSet<String>> {
    let mut all: HashSet<String> = Park::load(db)?.assets.iter().map(|a| park::host(&a.address)).collect();
    let mut told = db.prepare_cached("SELECT address FROM connect_thing WHERE address<>''")?;
    for a in told.query_map([], |r| r.get::<_, String>(0))? {
        all.insert(park::host(&a?));
    }
    all.extend(more.iter().cloned());
    Ok(all)
}

/// Writes down a round of looking. One low fault stands for all that are new in it.
pub(crate) fn keep(db: &mut Connection, now: i64, found: &[Present], more: &[String]) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let listed = listed(&tx, more)?;
    let mut new = Vec::new();
    for f in found {
        let ip = f.ip.to_string();
        if listed.contains(&ip) || !f.name.is_empty() && listed.contains(&park::host(&f.name)) {
            tx.execute("DELETE FROM watch_new WHERE ip=?1", [&ip])?;
            continue;
        }
        let ports = f.ports.iter().map(u16::to_string).collect::<Vec<_>>().join(", ");
        let seen = tx.execute("UPDATE watch_new SET name=?2,ports=?3,kind=?4,last=?5 WHERE ip=?1", params![ip, f.name, ports, f.kind, now])?;
        let room: bool = tx.query_row("SELECT count(*)<?1 FROM watch_new", [MOST], |r| r.get(0))?;
        if seen == 0 && room {
            tx.execute("INSERT INTO watch_new(ip,name,ports,kind,first,last) VALUES(?1,?2,?3,?4,?5,?5)", params![ip, f.name, ports, f.kind, now])?;
            new.push(ip);
        }
    }
    if !new.is_empty() {
        let (n, mut names) = (new.len(), new.iter().take(3).cloned().collect::<Vec<_>>().join(", "));
        if n > 3 {
            names.push_str(", …");
        }
        let reference = format!("watch:new:{now}");
        let data = json!({
            "began": now, "place": "", "major": false, "everything": false, "low": true, "devices": n, "assets": [],
            "what": [format!("{n} thiết bị mới trên mạng: {names}"), format!("{n} new on the network: {names}")],
            "first": ["Mở trang Mới trên mạng: đăng ký thiết bị của mình, tìm và rút máy lạ.", "Open New on the network: register what is yours, find and unplug what is not."],
        });
        db::event(&tx, now, "fault.began", &reference, &data)?;
        for ip in new {
            tx.execute("UPDATE watch_new SET fault=?2 WHERE ip=?1", [&ip, &reference])?;
        }
    }
    Ok(tx.commit()?)
}

/// Ends the faults of rounds whose devices a person has dealt with, or that are not there any more.
pub(crate) fn settle(db: &Connection, now: i64) -> Result<()> {
    if !db.query_row("SELECT EXISTS(SELECT 1 FROM watch_new WHERE fault IS NOT NULL)", [], |r| r.get(0))? {
        return Ok(());
    }
    let listed = listed(db, &[])?;
    let all: Vec<(String, String, bool)> = db
        .prepare_cached("SELECT ip,fault,state=0 AND last>?1 FROM watch_new WHERE fault IS NOT NULL")?
        .query_map([now - GONE], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<std::result::Result<_, _>>()?;
    let waiting: HashSet<&str> = all.iter().filter(|(ip, _, open)| *open && !listed.contains(ip)).map(|a| a.1.as_str()).collect();
    for fault in all.iter().map(|a| a.1.as_str()).collect::<HashSet<_>>() {
        if !waiting.contains(fault) {
            end_fault(db, now, fault, false)?;
            db.execute("UPDATE watch_new SET fault=NULL WHERE fault=?1", [fault])?;
        }
    }
    Ok(())
}

/// The ranges to look through, if it is time.
pub(crate) fn due(db: &Connection, now: i64) -> Result<Option<Vec<Ipv4Addr>>> {
    if db::setting(db, ON)?.as_deref() != Some("on") || !base::net::ranges_on(db)? || now - db::setting_or(db, LAST, 0i64)? < HOUR {
        return Ok(None);
    }
    let all = hosts(&db::setting(db, RANGES)?.unwrap_or_default())?;
    if all.is_empty() {
        return Ok(None);
    }
    db::set(db, LAST, &now.to_string())?;
    Ok(Some(all))
}

/// The names under which devices are listed.
fn names(db: &Connection) -> Result<Vec<String>> {
    let hosts = Park::load(db)?.assets.into_iter().map(|a| park::host(&a.address));
    Ok(hosts.filter(|h| !h.is_empty() && h.parse::<std::net::IpAddr>().is_err()).collect())
}

/// What these names stand for now.
async fn resolved(names: Vec<String>) -> Vec<String> {
    let mut all = Vec::new();
    for name in names {
        if let Ok(Ok(found)) = timeout(Duration::from_secs(1), tokio::net::lookup_host((name.as_str(), 0))).await {
            all.extend(found.map(|a| a.ip().to_canonical().to_string()));
        }
    }
    all
}

pub async fn run(path: PathBuf, mut stop: watch::Receiver<bool>) -> Result<()> {
    let mut db = db::open(&path)?;
    while !*stop.borrow() {
        if let Some(hosts) = block_in_place(|| due(&db, now()))? {
            let found = tokio::select! {
                found = monitor::sweep(hosts) => found,
                () = async { let _ = stop.wait_for(|s| *s).await; } => break,
            };
            let listed = block_in_place(|| names(&db))?;
            let more = resolved(listed).await;
            block_in_place(|| keep(&mut db, now(), &found, &more))?;
        }
        let _ = timeout(Duration::from_secs(10), stop.wait_for(|s| *s)).await;
    }
    Ok(())
}

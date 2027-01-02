//! What the makers of network equipment know about their devices, read with an account that a person added. It only reads, stops
//! after one refused sign-in, and sends the account only to the certificate that a person confirmed.

mod cable;
mod carry;
mod desk;
mod figures;
mod make;
mod reach;
mod talk;
#[cfg(test)]
mod tests;
mod worry;

use base::{MINUTE, Module, Result, SECOND, job::Job, job::Work, rusqlite::Connection, rusqlite::params, secret, serde_json};
pub use cable::{Cable, End, cables};
pub use figures::{Figure, figures, thing};
pub use make::{Bare, Seen, State, Thing};
use make::{By, Config, Known};
use reach::{Line, Trouble, other};
use std::{sync::Mutex, time::Duration};
pub use worry::needs_a_look;

pub const MODULE: Module = Module {
    id: "connect",
    name: ("Kết nối thiết bị", "Device connections"),
    migrations: &[TABLES, worry::TABLE, worry::KINDS],
    wall: None,
    jobs: &[Job { name: "connect.read", every: 5 * SECOND, work: Work::Short(|db, now| round(db, now, false, &MISSED)) }],
    desk: Some(desk::DESK),
    old: &[],
    carry: Some(carry::carry),
};

const TABLES: &str = "
CREATE TABLE connect_link(
  id INTEGER PRIMARY KEY AUTOINCREMENT, kind TEXT NOT NULL, name TEXT NOT NULL UNIQUE, address TEXT NOT NULL, config BLOB NOT NULL,
  pin TEXT, offered TEXT, rev INTEGER NOT NULL DEFAULT 0, active INTEGER NOT NULL DEFAULT 1, next INTEGER NOT NULL DEFAULT 0,
  ran INTEGER, failed INTEGER, why TEXT, stopped INTEGER, version TEXT NOT NULL DEFAULT '', clients INTEGER, created INTEGER NOT NULL) STRICT;
CREATE TABLE connect_thing(
  id INTEGER PRIMARY KEY, link INTEGER NOT NULL REFERENCES connect_link(id) ON DELETE CASCADE, key TEXT NOT NULL,
  name TEXT NOT NULL, kind TEXT NOT NULL, model TEXT NOT NULL, address TEXT NOT NULL, version TEXT NOT NULL, place TEXT NOT NULL,
  state TEXT NOT NULL, since INTEGER NOT NULL, cpu REAL, memory REAL, uptime INTEGER, newer INTEGER NOT NULL, detail TEXT, detailed INTEGER,
  UNIQUE(link,key)) STRICT;
CREATE INDEX connect_thing_address ON connect_thing(address);
";

/// Between two readings of one connection.
const EVERY: i64 = 5 * MINUTE;
/// After the device said that it is asked too often.
const REST: i64 = 30 * MINUTE;
/// What was read is old after this time.
const OLD: i64 = 3 * EVERY;
/// One reading takes no longer, whatever the device does.
const MOST: Duration = Duration::from_secs(40);
/// So many are read side by side.
const MANY: i64 = 20;

const CERTIFICATE: &str = "the certificate waits for a person";
const UNREADABLE: &str = "this server cannot read what was typed in: type it in again";

/// Refusals that could not be written down yet: who refused is not asked again meanwhile.
type Missed = Mutex<Vec<(i64, i64, Trouble)>>;
static MISSED: Missed = Mutex::new(Vec::new());

struct Due {
    id: i64,
    rev: i64,
    kind: String,
    address: String,
    config: Vec<u8>,
    pin: Option<String>,
}

fn open(sealed: &[u8]) -> Result<Config> {
    Ok(Config(serde_json::from_str(&secret::open(sealed)?)?))
}

/// The host and the port, if it is a place that can be asked.
fn place(address: &str) -> Option<(&str, u16)> {
    match base::asset::way(address)? {
        base::asset::Way::Web { tls: true, host, port, path: "" | "/" } => Some((host, port)),
        _ => None,
    }
}

async fn ask(d: &Due, known: &Known, own: bool) -> std::result::Result<Seen, Trouble> {
    let config = open(&d.config).map_err(|_| Trouble::Denied(UNREADABLE))?;
    if make::kind(&d.kind).is_some_and(|k| k.by == By::Snmp) {
        return reach::within(MOST, make::snmp::read(&d.kind, &d.address, &config, known, own)).await;
    }
    let (host, port) = place(&d.address).ok_or_else(|| other(reach::NO_NAME))?;
    let cloud = match make::kind(&d.kind).map(|k| k.by) {
        // Checked when it was saved, and once more before the key goes out.
        Some(By::Cloud(all)) if !own && !all.contains(&d.address.as_str()) => return Err(other(reach::NO_NAME)),
        Some(By::Cloud(_)) => true,
        _ => false,
    };
    // Only a test has a cloud with a certificate of its own.
    let mut line = if cloud && !(own && d.pin.is_some()) { Line::public(host, port, own) } else { Line::new(host, port, d.pin.clone(), own) };
    reach::within(MOST, make::read(&d.kind, &mut line, &config, known)).await
}

/// Reads every connection that is due, side by side, and holds no lock on the data meanwhile.
fn round(db: &mut Connection, now: i64, own: bool, missed: &Missed) -> Result<()> {
    let mut missed = missed.lock().unwrap_or_else(|e| e.into_inner());
    let mut wrong = None;
    for (id, rev, e) in std::mem::take(&mut *missed) {
        store(db, now, (id, rev), Err(e), &mut missed, &mut wrong);
    }
    let mut due = db
        .prepare_cached("SELECT id,rev,kind,address,config,pin FROM connect_link WHERE active AND stopped IS NULL AND next<=?1 ORDER BY next LIMIT ?2")?
        .query_map([now, MANY], |r| Ok(Due { id: r.get(0)?, rev: r.get(1)?, kind: r.get(2)?, address: r.get(3)?, config: r.get(4)?, pin: r.get(5)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    due.retain(|d| !missed.iter().any(|(id, rev, _)| (*id, *rev) == (d.id, d.rev)));
    if due.is_empty() {
        return wrong.map_or(Ok(()), Err);
    }
    let ranges = base::net::ranges_on(db)?;
    let mut asked = Vec::new();
    for d in due {
        // Written first: a stop of this program in between does not make it ask again and again.
        db.execute("UPDATE connect_link SET next=?2 WHERE id=?1", [d.id, now + EVERY])?;
        let mut known = Known { ranges, ..Known::default() };
        let mut had = db.prepare_cached(
            "SELECT key,detailed,state='refused',detailed IS NOT NULL OR state IN ('on','off'),CASE WHEN ?2='redfish' THEN detail END
                 FROM connect_thing WHERE link=?1",
        )?;
        let mut had = had.query(params![d.id, d.kind])?;
        while let Some(r) = had.next()? {
            let key: String = r.get(0)?;
            if let Some(at) = r.get(1)? {
                known.detailed.insert(key.clone(), at);
                if now - at < OLD {
                    known.fresh.insert(key.clone());
                }
            }
            if let Some(text) = r.get(4)? {
                known.earlier.insert(key.clone(), text);
            }
            if r.get(3)? {
                known.met.insert(key.clone());
            }
            if r.get(2)? {
                known.refused.insert(key);
            }
        }
        asked.push((d, known));
    }
    let work = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    work.block_on(async {
        let mut all = tokio::task::JoinSet::new();
        for (d, known) in asked {
            all.spawn(async move {
                let seen = ask(&d, &known, own).await;
                ((d.id, d.rev), seen)
            });
        }
        // Each answer is written when it comes: a slow device does not hold back that another one refused.
        while let Some(done) = all.join_next().await {
            match done {
                Ok((which, seen)) => store(db, now, which, seen, &mut missed, &mut wrong),
                Err(e) => wrong = Some(e.into()),
            }
        }
    });
    // A search for a name that hangs is not waited for.
    work.shutdown_background();
    wrong.map_or(Ok(()), Err)
}

type Heard = std::result::Result<Seen, Trouble>;

/// For the demo: writes down what a connection would have read. Nothing is asked.
pub fn pretend(db: &mut Connection, now: i64, kind: &str, name: &str, address: &str, seen: Seen) -> Result<()> {
    db.execute("INSERT OR IGNORE INTO connect_link(kind,name,address,config,created) VALUES(?1,?2,?3,x'',?4)", params![kind, name, address, now])?;
    let link = db.query_row("SELECT id,rev FROM connect_link WHERE name=?1", [name], |r| Ok((r.get(0)?, r.get(1)?)))?;
    keep(db, now, link, &Ok(seen), false)
}

fn store(db: &mut Connection, now: i64, (id, rev): (i64, i64), seen: Heard, missed: &mut Vec<(i64, i64, Trouble)>, wrong: &mut Option<base::Error>) {
    if let Err(e) = keep(db, now, (id, rev), &seen, true) {
        *wrong = Some(e);
        if let Err(e @ (Trouble::Denied(_) | Trouble::Certificate(_))) = seen {
            missed.push((id, rev, e));
        }
    }
}

/// `tells`: what the devices say is wrong becomes a fault.
fn keep(db: &mut Connection, now: i64, (id, rev): (i64, i64), seen: &Heard, tells: bool) -> Result<()> {
    let tx = db.transaction_with_behavior(base::rusqlite::TransactionBehavior::Immediate)?;
    // What a person changed in between is newer than this answer.
    if !tx.query_row("SELECT EXISTS(SELECT 1 FROM connect_link WHERE id=?1 AND rev=?2)", [id, rev], |r| r.get::<_, bool>(0))? {
        return Ok(());
    }
    let seen = match seen {
        Ok(seen) => seen,
        Err(e) => {
            let (why, stopped, offered, next) = match e {
                Trouble::Denied(why) => (why.to_string(), Some(now), None, now),
                Trouble::Certificate(print) => (CERTIFICATE.to_string(), Some(now), Some(print.clone()), now),
                Trouble::Slower => ("it is asked too often".to_string(), None, None, now + REST),
                Trouble::Other(why) => (why.clone(), None, None, now + EVERY),
            };
            tx.execute(
                "UPDATE connect_link SET why=?2,stopped=?3,offered=?4,next=?5,failed=COALESCE(failed,?6) WHERE id=?1",
                params![id, why, stopped, offered, next, now],
            )?;
            return Ok(tx.commit()?);
        }
    };
    tx.execute(
        "UPDATE connect_link SET why=NULL,stopped=NULL,offered=NULL,failed=NULL,ran=?2,next=?3,version=?4,clients=?5 WHERE id=?1",
        params![id, now, now + EVERY, seen.version, seen.clients],
    )?;
    for t in &seen.things {
        let detail = t.detail.as_ref().map(ToString::to_string);
        tx.prepare_cached(
            "INSERT INTO connect_thing(link,key,name,kind,model,address,version,place,state,since,cpu,memory,uptime,newer,detail,detailed)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,CASE WHEN ?15 IS NULL THEN NULL ELSE ?10 END)
             ON CONFLICT(link,key) DO UPDATE SET name=excluded.name,kind=excluded.kind,model=excluded.model,address=excluded.address,version=excluded.version,
               place=excluded.place,since=CASE WHEN state=excluded.state THEN since ELSE excluded.since END,state=excluded.state,newer=excluded.newer,
               cpu=CASE WHEN excluded.detail IS NULL THEN cpu ELSE excluded.cpu END,memory=CASE WHEN excluded.detail IS NULL THEN memory ELSE excluded.memory END,
               uptime=CASE WHEN excluded.detail IS NULL THEN uptime ELSE excluded.uptime END,
               detailed=COALESCE(excluded.detailed,detailed),detail=COALESCE(excluded.detail,detail)",
        )?
        .execute(params![
            id, t.key, t.name, t.kind, t.model, t.address, t.version, t.place, t.state.word(), now, t.cpu, t.memory, t.uptime, t.newer, detail
        ])?;
    }
    for b in &seen.bare {
        tx.prepare_cached(
            "INSERT INTO connect_thing(link,key,name,kind,model,address,version,place,state,since,newer) VALUES(?1,?2,?2,'device','','','','',?3,?4,0)
             ON CONFLICT(link,key) DO UPDATE SET since=CASE WHEN state=excluded.state THEN since ELSE excluded.since END,state=excluded.state",
        )?
        .execute(params![id, b.key, b.state.word(), now])?;
    }
    let keys = serde_json::to_string(&seen.things.iter().map(|t| &t.key).chain(seen.bare.iter().map(|b| &b.key)).collect::<Vec<_>>())?;
    tx.execute("DELETE FROM connect_thing WHERE link=?1 AND key NOT IN (SELECT value FROM json_each(?2))", params![id, keys])?;
    if tells {
        worry::follow(&tx, now, id)?;
    }
    Ok(tx.commit()?)
}

//! Asks just the addresses that an administrator wrote down, one after the other with a pause between: an echo, and a
//! connection to the ports written beside the address. No other port is tried, nothing is sent to a port, nobody signs in.

use crate::{
    find::{Found, name_of, write},
    ping::Pinger,
};
use base::{
    Result,
    desk::refuse,
    park::{self, List, Row},
    rusqlite::{Connection, OptionalExtension, params},
};
use std::{
    net::{IpAddr, Ipv4Addr},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{net::TcpStream, sync::watch, task::block_in_place, time::timeout};

/// Between two addresses.
pub const PAUSE: Duration = Duration::from_secs(1);
/// A device far away may take its time.
const CONNECT: Duration = Duration::from_secs(2);
/// More ports than this beside one address would be a search for open ports.
const PORTS: usize = 10;
const MOST: usize = 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub ip: Ipv4Addr,
    pub ports: Vec<u16>,
    /// The name the person wrote, or nothing.
    pub name: String,
}

/// One address on each line, then its ports, then its name: "192.168.1.5 22, 443 Core switch".
pub fn list(text: &str) -> Result<Vec<Target>> {
    let mut all: Vec<Target> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let n = i + 1;
        let mut words = line.split([' ', '\t', ',', ';']).filter(|w| !w.is_empty()).peekable();
        let Some(first) = words.next() else { continue };
        let (ip, beside) = first.split_once(':').map_or((first, None), |(ip, p)| (ip, Some(p)));
        // Tests ask this computer; the product never does.
        let ip: Ipv4Addr = ip.parse().ok().filter(|ip: &Ipv4Addr| ip.is_private() || cfg!(test) && ip.is_loopback()).ok_or_else(|| {
            refuse(
                format!(
                    "Dòng {n}: \"{first}\" không phải một địa chỉ IP trong mạng nội bộ (10.x, 172.16–31.x, 192.168.x). Mỗi dòng một địa chỉ, không ghi dải."
                ),
                format!("Line {n}: \"{first}\" is not one address of a private network (10.x, 172.16–31.x, 192.168.x). One address on each line, no range."),
            )
        })?;
        let mut ports = Vec::new();
        let digits = |w: &&str| w.bytes().all(|b| b.is_ascii_digit());
        for word in beside.into_iter().chain(std::iter::from_fn(|| words.next_if(digits))) {
            let port = word.parse::<u16>().ok().filter(|p| *p > 0);
            ports.push(port.ok_or_else(|| refuse(format!("Dòng {n}: \"{word}\" không phải một cổng."), format!("Line {n}: \"{word}\" is not a port.")))?);
        }
        let name: String = words.collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(100).collect();
        let at = all.iter().position(|t| t.ip == ip).unwrap_or_else(|| {
            all.push(Target { ip, ports: Vec::new(), name: String::new() });
            all.len() - 1
        });
        let t = &mut all[at];
        t.ports.extend(ports);
        t.ports.sort_unstable();
        t.ports.dedup();
        if t.name.is_empty() {
            t.name = name;
        }
        if t.ports.len() > PORTS {
            return Err(refuse(format!("Dòng {n}: tối đa {PORTS} cổng cho một địa chỉ."), format!("Line {n}: at most {PORTS} ports for one address.")));
        }
        if all.len() > MOST {
            return Err(refuse(format!("Tối đa {MOST} địa chỉ một lần."), format!("At most {MOST} addresses at a time.")));
        }
    }
    if all.is_empty() {
        return Err(refuse("Hãy ghi ít nhất một địa chỉ.", "Write at least one address."));
    }
    Ok(all)
}

/// The list as [`list`] reads it again.
pub fn text(all: &[Target]) -> String {
    let line = |t: &Target| {
        let ports: String = t.ports.iter().map(|p| format!(" {p}")).collect();
        format!("{}{ports} {}", t.ip, t.name).trim_end().to_string()
    };
    all.iter().map(line).collect::<Vec<_>>().join("\n")
}

/// One address. Nothing if neither the echo nor a port brought an answer.
async fn one(t: &Target, pinger: Option<&Pinger>) -> Option<Found> {
    let mut ms = None;
    if let Some(p) = pinger {
        for _ in 0..2 {
            if let Ok(Some(echo)) = p.ask(IpAddr::V4(t.ip)).await {
                ms = Some(echo);
                break;
            }
        }
    }
    let mut ports = Vec::new();
    for &port in &t.ports {
        let at = Instant::now();
        if let Ok(Ok(_)) = timeout(CONNECT, TcpStream::connect((t.ip, port))).await {
            ms = ms.or(Some(at.elapsed().as_secs_f64() * 1000.0));
            ports.push(port);
        }
    }
    let ms = ms?;
    let name = if t.name.is_empty() { name_of(t.ip).await } else { t.name.clone() };
    Some(Found { ip: t.ip, name, ms, ports })
}

/// Does one list until it is over, ended by a person, or the service stops.
pub async fn each(db: &mut Connection, id: i64, all: &[Target], pause: Duration, stop: &mut watch::Receiver<bool>) -> Result<()> {
    let pinger = Pinger::new().map(Arc::new).map_err(|e| eprintln!("monitor.find: no echo from this computer: {e}")).ok();
    let mut fresh = Vec::new();
    for (i, t) in all.iter().enumerate() {
        let halted = tokio::select! {
            f = one(t, pinger.as_deref()) => { fresh.extend(f); false }
            () = async { let _ = stop.wait_for(|s| *s).await; } => true,
        };
        if halted {
            block_in_place(|| write(db, id, i, &mut fresh, Some("cut")))?;
            return Ok(());
        }
        let over = (i + 1 == all.len()).then_some(if pinger.is_some() { "" } else { "noping" });
        if !block_in_place(|| write(db, id, i + 1, &mut fresh, over))? || over.is_some() {
            return Ok(());
        }
        let _ = timeout(pause, stop.wait_for(|s| *s)).await;
    }
    Ok(())
}

/// What an answer adds to a device that is in the list: a name where its address stood for one, a kind where there was
/// none, and the open ports as a note where there was no note. What a person wrote is never changed.
#[derive(Debug, Default, PartialEq)]
pub struct Gain {
    pub name: Option<String>,
    pub kind: Option<&'static str>,
    pub note: Option<String>,
}

impl Gain {
    pub fn is_none(&self) -> bool {
        *self == Gain::default()
    }
}

/// A device of the list as far as [`gain`] asks.
pub struct Listed {
    pub id: i64,
    pub name: String,
    pub address: String,
    pub kind: String,
    pub note: String,
}

pub fn listed(db: &Connection) -> Result<Vec<Listed>> {
    Ok(db
        .prepare_cached("SELECT id,name,address,kind,note FROM base_asset WHERE removed IS NULL ORDER BY id")?
        .query_map([], |r| Ok(Listed { id: r.get(0)?, name: r.get(1)?, address: r.get(2)?, kind: r.get(3)?, note: r.get(4)? }))?
        .collect::<base::rusqlite::Result<_>>()?)
}

pub fn gain(a: &Listed, ip: &str, name: &str, kind: &str, ports: &str) -> Gain {
    let kind = crate::find::kind_in_list(kind);
    Gain {
        name: (!name.is_empty() && name != ip && a.name == ip).then(|| name.to_string()),
        kind: (kind != "device" && a.kind == "device").then_some(kind),
        note: (!ports.is_empty() && a.note.is_empty()).then(|| format!("TCP: {ports}")),
    }
}

/// Writes what the ticked answers of a list add to the devices that are there now.
pub fn fill(db: &Connection, now: i64, who: &str, id: i64, ips: &[&str]) -> Result<park::Outcome> {
    let all = listed(db)?;
    let mut list = List::default();
    for (i, ip) in ips.iter().enumerate() {
        let found: Option<(String, String, String)> = db
            .query_row("SELECT name,kind,ports FROM monitor_found WHERE find=?1 AND ip=?2", params![id, ip], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        let (Some((name, kind, ports)), Some(a)) = (found, all.iter().find(|a| park::host(&a.address) == *ip)) else { continue };
        let g = gain(a, ip, &name, &kind, &ports);
        if !g.is_none() {
            let name = g.name.unwrap_or_else(|| a.name.clone());
            list.rows.push(Row { line: i + 1, name, address: a.address.clone(), kind: g.kind.map(Into::into), note: g.note, ..Row::default() });
        }
    }
    park::take(db, now, who, list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::{db, now};

    #[test]
    fn a_list_holds_single_addresses_with_their_ports_and_names() {
        let all = list("10.0.0.5 22, 443 Core switch\n\n192.168.1.9:9100;Printer 2\r\n10.0.0.5\t80\n172.16.3.4").unwrap();
        let of = |ip: [u8; 4], ports: &[u16], name: &str| Target { ip: ip.into(), ports: ports.to_vec(), name: name.into() };
        assert_eq!(all, [of([10, 0, 0, 5], &[22, 80, 443], "Core switch"), of([192, 168, 1, 9], &[9100], "Printer 2"), of([172, 16, 3, 4], &[], "")]);
        assert_eq!(list(&text(&all)).unwrap(), all, "what is written down reads the same");
        for (bad, line) in [
            ("10.0.0.0/24", "1"),
            ("10.0.0.1\n10.0.0.1-9", "2"),
            ("192.0.2.5", "1"),
            ("10.0.0.1 70000", "1"),
            ("10.0.0.1 0", "1"),
            ("10.0.0.1 1 2 3 4 5 6 7 8 9 10 11", "1"),
        ] {
            let why = list(bad).unwrap_err().to_string();
            assert!(why.contains(line), "{bad}: {why}");
        }
        assert!(list(" \n").is_err());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_list_asks_its_own_ports_only_and_fills_what_was_empty() {
        let path = std::env::temp_dir().join(format!("sr-ops-ask-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut db = db::open(&path).unwrap();
        db::migrate(&mut db, &[crate::MODULE]).unwrap();
        let (said, silent) = (std::net::TcpListener::bind("127.0.0.1:0").unwrap(), std::net::TcpListener::bind("127.0.0.1:0").unwrap());
        silent.set_nonblocking(true).unwrap();
        let port = said.local_addr().unwrap().port();

        let id = crate::find::ask_list(&db, now(), "admin", &format!("127.0.0.1 {port}")).unwrap();
        let wanted = crate::find::claim(&db, now()).unwrap().unwrap();
        let all = list(&wanted.targets).unwrap();
        let (_halt, mut stop) = watch::channel(false);
        each(&mut db, id, &all, Duration::ZERO, &mut stop).await.unwrap();
        let (ports, over): (String, bool) = db
            .query_row("SELECT ports,(SELECT ended IS NOT NULL FROM monitor_find WHERE id=?1) FROM monitor_found WHERE find=?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert!(over && ports == port.to_string());
        assert!(silent.accept().is_err(), "a port that is not in the list was asked");

        // A device that stands there with its address for a name gets what was empty; what a person wrote stays.
        db.execute("UPDATE monitor_found SET name='core',kind='printer' WHERE find=?1", [id]).unwrap();
        park::add(&db, now(), "admin", &[("127.0.0.1".into(), "127.0.0.1".into(), "device".into())]).unwrap();
        assert_eq!(fill(&db, now(), "admin", id, &["127.0.0.1"]).unwrap().changed.len(), 1);
        let read = |db: &Connection| db.query_row("SELECT name||'|'||kind||'|'||note FROM base_asset", [], |r| r.get::<_, String>(0)).unwrap();
        assert_eq!(read(&db), format!("core|Printer|TCP: {port}"));
        db.execute("UPDATE base_asset SET name='Mine',kind='Server',note='mine'", []).unwrap();
        assert!(fill(&db, now(), "admin", id, &["127.0.0.1"]).unwrap().changed.is_empty());
        assert_eq!(read(&db), "Mine|Server|mine");
        drop(db);
        let _ = std::fs::remove_file(&path);
    }
}

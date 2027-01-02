//! The receiver of syslog, in the service only. Off until an administrator switches it on. It keeps messages only from the
//! addresses of listed devices, and everything here has a fixed size.

use crate::{
    parse::{self, Framer},
    store::{self, Heard},
};
use base::{Result, asset::Park, db, now, park, rusqlite::Connection};
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr},
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tokio::{
    io::AsyncReadExt,
    net::{TcpListener, TcpStream, UdpSocket},
    sync::{OwnedSemaphorePermit, Semaphore, mpsc, watch},
    task::{JoinSet, block_in_place},
    time::{MissedTickBehavior, timeout},
};

pub const ON: &str = "watch.syslog";
pub const PORT: &str = "watch.syslog_port";
pub const USUAL_PORT: &str = "514";

/// Messages a second from one sender, and from all together.
pub(crate) const PER_SENDER: u32 = 50;
pub(crate) const IN_TOTAL: u32 = 500;
/// So many wait to be written.
const QUEUE: usize = 5000;
/// So often in a row writing may fail, half a second each.
const TRIES: u32 = 60;
const CONNECTIONS: usize = 64;
const PER_ADDRESS: usize = 4;
/// A connection that says nothing for this long is closed.
const IDLE: Duration = Duration::from_secs(300);
/// So many strange addresses are counted between two writings.
const STRANGE: usize = 256;

/// Who may speak, how much, and what was turned away since the last writing.
#[derive(Default)]
pub(crate) struct Gate {
    pub allowed: HashMap<IpAddr, i64>,
    second: i64,
    all: u32,
    each: HashMap<IpAddr, u32>,
    open: HashMap<IpAddr, usize>,
    pub strange: HashMap<IpAddr, u64>,
    pub over_limit: u64,
    pub no_room: u64,
    pub too_long: u64,
}

impl Gate {
    fn listed(&mut self, ip: IpAddr) -> Option<i64> {
        let found = self.allowed.get(&ip).copied();
        if found.is_none() && (self.strange.len() < STRANGE || self.strange.contains_key(&ip)) {
            *self.strange.entry(ip).or_default() += 1;
        }
        found
    }

    /// The device that sent, if its message is to be kept.
    pub fn take(&mut self, ip: IpAddr, now: i64) -> Option<i64> {
        let asset = self.listed(ip)?;
        if now / 1000 != self.second {
            (self.second, self.all) = (now / 1000, 0);
            self.each.clear();
        }
        let one = self.each.entry(ip).or_default();
        if *one >= PER_SENDER || self.all >= IN_TOTAL {
            self.over_limit += 1;
            return None;
        }
        *one += 1;
        self.all += 1;
        Some(asset)
    }
}

type Shared = Arc<Mutex<Gate>>;

fn locked(gate: &Shared) -> MutexGuard<'_, Gate> {
    gate.lock().unwrap_or_else(|e| e.into_inner())
}

/// Host and id of every listed device.
fn hosts(db: &Connection) -> Result<Vec<(String, i64)>> {
    Ok(block_in_place(|| Park::load(db))?.assets.iter().map(|a| (park::host(&a.address), a.id)).collect())
}

/// The addresses of the listed devices. A device that is listed by a name is known by what the name stood for last.
fn allowed(listed: &[(String, i64)], names: &HashMap<String, Vec<IpAddr>>) -> HashMap<IpAddr, i64> {
    let mut all = HashMap::new();
    for (host, id) in listed {
        if let Ok(ip) = host.parse::<IpAddr>() {
            all.entry(ip.to_canonical()).or_insert(*id);
        }
    }
    for (host, id) in listed {
        for ip in names.get(host).into_iter().flatten() {
            all.entry(*ip).or_insert(*id);
        }
    }
    all
}

/// Asks what the names stand for, beside the writing. A name that is not answered for now keeps its last address.
async fn look_up(gate: Shared, mut list: watch::Receiver<Vec<(String, i64)>>) {
    let mut names: HashMap<String, Vec<IpAddr>> = HashMap::new();
    loop {
        let listed = list.borrow_and_update().clone();
        locked(&gate).allowed = allowed(&listed, &names);
        names.retain(|host, _| listed.iter().any(|l| l.0 == *host));
        for (host, _) in listed.iter().filter(|l| !l.0.is_empty() && l.0.parse::<IpAddr>().is_err()) {
            if let Ok(Ok(found)) = timeout(Duration::from_secs(1), tokio::net::lookup_host((host.as_str(), 0))).await {
                let found: Vec<IpAddr> = found.map(|a| a.ip().to_canonical()).collect();
                if !found.is_empty() {
                    names.insert(host.clone(), found);
                }
            }
        }
        locked(&gate).allowed = allowed(&listed, &names);
        if list.changed().await.is_err() {
            return;
        }
    }
}

fn hand_on(gate: &Shared, queue: &mpsc::Sender<Heard>, ip: IpAddr, bytes: &[u8]) {
    let at = now();
    let Some(asset) = locked(gate).take(ip, at) else { return };
    let Some(message) = parse::read(bytes) else { return };
    if queue.try_send(Heard { at, ip: ip.to_string(), asset, message, event: None }).is_err() {
        locked(gate).no_room += 1;
    }
}

async fn udp(socket: UdpSocket, gate: Shared, queue: mpsc::Sender<Heard>) {
    // Large enough for any datagram: Windows refuses one that does not fit.
    let mut buffer = vec![0u8; 65536];
    loop {
        match socket.recv_from(&mut buffer).await {
            Ok((n, from)) => {
                if n > parse::LONGEST {
                    locked(&gate).too_long += 1;
                }
                hand_on(&gate, &queue, from.ip().to_canonical(), &buffer[..n]);
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }
}

async fn connection(mut stream: TcpStream, ip: IpAddr, gate: Shared, queue: mpsc::Sender<Heard>, _turn: OwnedSemaphorePermit) {
    let (mut framer, mut buffer, mut out) = (Framer::default(), vec![0u8; 4096], Vec::new());
    loop {
        let Ok(Ok(n @ 1..)) = timeout(IDLE, stream.read(&mut buffer)).await else { break };
        let long = framer.long;
        framer.push(&buffer[..n], &mut out);
        locked(&gate).too_long += framer.long - long;
        for message in out.drain(..) {
            hand_on(&gate, &queue, ip, &message);
        }
    }
    if let Some(last) = framer.rest() {
        hand_on(&gate, &queue, ip, &last);
    }
    let mut gate = locked(&gate);
    if let Some(n) = gate.open.get_mut(&ip) {
        *n -= 1;
        if *n == 0 {
            gate.open.remove(&ip);
        }
    }
}

async fn tcp(listener: TcpListener, gate: Shared, queue: mpsc::Sender<Heard>) {
    let turns = Arc::new(Semaphore::new(CONNECTIONS));
    let mut open = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let Ok((stream, from)) = accepted else {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                };
                let ip = from.ip().to_canonical();
                let Ok(turn) = turns.clone().try_acquire_owned() else { continue };
                {
                    let mut g = locked(&gate);
                    if g.listed(ip).is_none() || g.open.get(&ip).is_some_and(|n| *n >= PER_ADDRESS) {
                        continue;
                    }
                    *g.open.entry(ip).or_default() += 1;
                }
                open.spawn(connection(stream, ip, gate.clone(), queue.clone(), turn));
            }
            Some(_) = open.join_next() => {}
        }
    }
}

/// Writes what waits and what was turned away. What could not be written stays in the batch.
fn flush(db: &mut Connection, gate: &Shared, queue: &mut mpsc::Receiver<Heard>, batch: &mut Vec<Heard>) -> Result<()> {
    while batch.len() < 1000
        && let Ok(h) = queue.try_recv()
    {
        batch.push(h);
    }
    if !batch.is_empty() {
        store::write(db, batch)?;
        batch.clear();
    }
    let (strange, dropped) = {
        let mut g = locked(gate);
        let strange: Vec<(String, u64)> = g.strange.drain().map(|(ip, n)| (ip.to_string(), n)).collect();
        let dropped = [("limit", std::mem::take(&mut g.over_limit)), ("queue", std::mem::take(&mut g.no_room)), ("long", std::mem::take(&mut g.too_long))];
        (strange, dropped)
    };
    if !strange.is_empty() || dropped.iter().any(|d| d.1 > 0) {
        store::counted(db, now(), &strange, &dropped)?;
    }
    Ok(())
}

/// The port to listen on, if the receiver is switched on.
pub(crate) fn wanted(db: &Connection) -> Result<Option<u16>> {
    if db::setting(db, ON)?.as_deref() != Some("on") {
        return Ok(None);
    }
    Ok(Some(db::setting_or(db, PORT, 514)?))
}

/// Listens on one port until the settings change or the service stops.
async fn serve(db: &mut Connection, port: u16, stop: &mut watch::Receiver<bool>) -> Result<()> {
    let gate = Shared::default();
    let listed = hosts(db)?;
    locked(&gate).allowed = allowed(&listed, &HashMap::new());
    let (list, lists) = watch::channel(listed);
    let at = (Ipv4Addr::UNSPECIFIED, port);
    let (socket, listener) = (UdpSocket::bind(at).await?, TcpListener::bind(at).await?);
    let (send, mut queue) = mpsc::channel(QUEUE);
    // Both end when this set is dropped, and with them their connections.
    let mut hearing = JoinSet::new();
    hearing.spawn(udp(socket, gate.clone(), send.clone()));
    hearing.spawn(tcp(listener, gate.clone(), send));
    hearing.spawn(look_up(gate.clone(), lists));
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let (mut beat, mut failed, mut batch) = (0u32, 0, Vec::new());
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            () = async { let _ = stop.wait_for(|s| *s).await; } => break,
        }
        // A busy file is tried again; the queue holds what comes meanwhile, and counts what it has no room for.
        match block_in_place(|| flush(db, &gate, &mut queue, &mut batch)) {
            Ok(()) => failed = 0,
            Err(e) if failed >= TRIES => return Err(e),
            Err(e) => {
                eprintln!("watch.syslog: {} messages wait to be written: {e}", batch.len());
                failed += 1;
            }
        }
        beat += 1;
        if beat.is_multiple_of(4) && block_in_place(|| wanted(db))? != Some(port) {
            break;
        }
        if beat.is_multiple_of(60) {
            list.send_replace(hosts(db)?);
        }
    }
    drop(hearing);
    block_in_place(|| flush(db, &gate, &mut queue, &mut batch))
}

pub async fn run(path: PathBuf, mut stop: watch::Receiver<bool>) -> Result<()> {
    let mut db = db::open(&path)?;
    while !*stop.borrow() {
        if let Some(port) = block_in_place(|| wanted(&db))? {
            serve(&mut db, port, &mut stop).await?;
        }
        let _ = timeout(Duration::from_secs(2), stop.wait_for(|s| *s)).await;
    }
    Ok(())
}

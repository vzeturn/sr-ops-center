//! Looks through a range of addresses for devices that are not in the list yet. A look is asked for on a page and done here,
//! by the service: an echo, then a connection to a few ports. Nothing is sent to a port and no sign-in is tried.

use crate::ping::Pinger;
use base::{
    MINUTE, Result, db,
    desk::refuse,
    net, now, park,
    rusqlite::{Connection, OptionalExtension, TransactionBehavior, params},
};
use std::{
    net::{IpAddr, Ipv4Addr},
    path::PathBuf,
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};
use tokio::{
    net::TcpStream,
    sync::{Semaphore, watch},
    task::{JoinSet, block_in_place},
    time::{MissedTickBehavior, timeout},
};

/// What a look tries to connect to.
pub const PORTS: [u16; 19] = [22, 23, 53, 80, 443, 445, 515, 554, 631, 1433, 3306, 3389, 5060, 5432, 8006, 8080, 8291, 8443, 9100];
/// So many addresses are looked at side by side.
const AT_ONCE: usize = 64;
/// A connection in a local network is there at once or not at all.
const CONNECT: Duration = Duration::from_millis(400);
/// So many connections are open at once: some systems give a program only a few hundred.
const SOCKETS: usize = 200;
/// A look that the service did not take up in this time is not started any more: nobody expects it then.
const LATE: i64 = 5 * MINUTE;
/// So many looks are kept.
const KEPT: i64 = 20;
/// A /22.
const MOST: u32 = 1024;

/// The addresses of "a.b.c.5", "a.b.c.10-50" or "a.b.c.0/24", if the range is one that may be looked at.
pub(crate) fn range(text: &str) -> Result<Vec<Ipv4Addr>> {
    let refused = || {
        refuse(
            "Chỉ xem được một dải trong mạng nội bộ (10.x, 172.16–31.x, 192.168.x), tối đa 1024 địa chỉ, ghi theo dạng a.b.c.5, a.b.c.10-50 hoặc a.b.c.0/24 (từ /22 đến /32).",
            "Only a range of a private network (10.x, 172.16–31.x, 192.168.x) with at most 1024 addresses can be looked at, written as a.b.c.5, a.b.c.10-50 or a.b.c.0/24 (/22 to /32).",
        )
    };
    let text = text.trim();
    let address = |t: &str| t.parse::<Ipv4Addr>().map_err(|_| refused());
    let digits = |t: &str| if !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()) { t.parse::<u32>().ok() } else { None };
    let (first, last) = if let Some((ip, bits)) = text.split_once('/') {
        let bits = digits(bits).filter(|b| (32 - MOST.ilog2()..=32).contains(b)).ok_or_else(refused)?;
        let size = 1u32 << (32 - bits);
        let net = u32::from(address(ip)?) & !(size - 1);
        // The first and the last address of a network are no device.
        if size > 2 { (net + 1, net + size - 2) } else { (net, net + size - 1) }
    } else if let Ok(one) = address(text) {
        (u32::from(one), u32::from(one))
    } else {
        let (ip, end) = text.split_once('-').ok_or_else(refused)?;
        let first = address(ip)?;
        let end = digits(end).and_then(|e| u8::try_from(e).ok()).filter(|e| *e >= first.octets()[3]).ok_or_else(refused)?;
        let [a, b, c, _] = first.octets();
        (u32::from(first), u32::from(Ipv4Addr::new(a, b, c, end)))
    };
    let all: Vec<Ipv4Addr> = (first..=last).map(Ipv4Addr::from).collect();
    // Tests look at this computer; the product never does.
    if all.iter().all(|ip| ip.is_private() || cfg!(test) && ip.is_loopback()) { Ok(all) } else { Err(refused()) }
}

/// Writes down that a look is wanted; the service takes it up. Runs inside a transaction of the caller.
pub fn ask(db: &Connection, now: i64, who: &str, text: &str) -> Result<i64> {
    if !net::ranges_on(db)? {
        return Err(refuse(
            "Việc hỏi cả dải đang tắt. Hãy gửi danh sách địa chỉ, hoặc để quản trị viên bật trong Thiết lập > Mạng.",
            "Asking whole ranges is switched off. Use a list of addresses, or switch it on in Settings > Network.",
        ));
    }
    let text = text.trim();
    put(db, now, who, text, "", range(text)?.len())
}

/// The same for a list of addresses, which may always be asked.
pub fn ask_list(db: &Connection, now: i64, who: &str, text: &str) -> Result<i64> {
    let all = crate::ask::list(text)?;
    put(db, now, who, &all[0].ip.to_string(), &crate::ask::text(&all), all.len())
}

fn put(db: &Connection, now: i64, who: &str, range: &str, targets: &str, total: usize) -> Result<i64> {
    if db.query_row("SELECT EXISTS(SELECT 1 FROM monitor_find WHERE ended IS NULL)", [], |r| r.get(0))? {
        return Err(refuse("Đang có một lần tìm chưa xong. Hãy chờ hoặc bấm dừng lần đó.", "A look is not over yet. Wait for it or stop it."));
    }
    db.execute("INSERT INTO monitor_find(began_by,range,asked_at,total,targets) VALUES(?1,?2,?3,?4,?5)", params![who, range, now, total as i64, targets])?;
    let id = db.last_insert_rowid();
    db.execute("DELETE FROM monitor_find WHERE id NOT IN (SELECT id FROM monitor_find ORDER BY id DESC LIMIT ?1)", [KEPT])?;
    db::audit(db, now, who, "monitor.find", &id.to_string(), if targets.is_empty() { range } else { targets })?;
    Ok(id)
}

/// Ends a look on the word of a person. The service sees it within a second.
pub fn end(db: &Connection, now: i64, who: &str, id: i64) -> Result<()> {
    if db.execute("UPDATE monitor_find SET ended=?2, fault='stopped' WHERE id=?1 AND ended IS NULL", [id, now])? > 0 {
        db::audit(db, now, who, "monitor.find-stop", &id.to_string(), "")?;
    }
    Ok(())
}

/// Takes the ticked addresses of a look into the list of devices. Only what the look found can be taken.
pub fn take_in(db: &Connection, now: i64, who: &str, id: i64, ips: &[&str]) -> Result<park::Outcome> {
    let mut found = Vec::new();
    for ip in ips {
        let row: Option<(String, String)> =
            db.query_row("SELECT name,kind FROM monitor_found WHERE find=?1 AND ip=?2", params![id, ip], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        if let Some((name, kind)) = row {
            let name = if name.is_empty() { ip.to_string() } else { name };
            found.push((name, ip.to_string(), kind_in_list(&kind).to_string()));
        }
    }
    let out = park::add(db, now, who, &found)?;
    for (_, ip, _) in &found {
        db.execute(
            "UPDATE monitor_found SET asset=(SELECT id FROM base_asset WHERE address=?2 AND removed IS NULL LIMIT 1) WHERE find=?1 AND ip=?2",
            params![id, ip],
        )?;
    }
    Ok(out)
}

/// What a device looks like, from the ports that are open: a guess, and the page says so.
pub(crate) fn guess(ports: &[u16]) -> &'static str {
    let has = |any: &[u16]| any.iter().any(|p| ports.contains(p));
    if has(&[9100, 515, 631]) {
        "printer"
    } else if has(&[8291]) {
        "router"
    } else if has(&[554]) {
        "camera"
    } else if has(&[5060]) {
        "phone"
    } else if has(&[3389, 445]) {
        "windows"
    } else if has(&[8006]) {
        "proxmox"
    } else if has(&[1433, 3306, 5432]) {
        "database"
    } else if ports == [22] {
        "ssh"
    } else {
        ""
    }
}

/// The kind of the list of devices for a guess; where the list has no word for it, it stays a device.
pub(crate) fn kind_in_list(guess: &str) -> &'static str {
    match guess {
        "printer" => "Printer",
        "router" => "Router",
        "camera" => "Camera",
        "phone" => "Phone system",
        "proxmox" | "database" => "Server",
        _ => "device",
    }
}

pub(crate) struct Found {
    pub ip: Ipv4Addr,
    pub name: String,
    pub ms: f64,
    pub ports: Vec<u16>,
}

/// A look that somebody wants.
pub(crate) struct Wanted {
    id: i64,
    range: String,
    /// The list, if it is one.
    pub targets: String,
}

/// One address: two echoes, then the ports. Nothing if neither brought an answer.
async fn one(ip: Ipv4Addr, ports: Arc<[u16]>, pinger: Option<Arc<Pinger>>, sockets: Arc<Semaphore>) -> Option<Found> {
    let mut echo = None;
    if let Some(p) = &pinger {
        for _ in 0..2 {
            if let Ok(Some(ms)) = p.ask(IpAddr::V4(ip)).await {
                echo = Some(ms);
                break;
            }
        }
    }
    let mut asked = JoinSet::new();
    for &port in ports.iter() {
        let sockets = sockets.clone();
        asked.spawn(async move {
            let _turn = sockets.acquire_owned().await.ok()?;
            let at = Instant::now();
            timeout(CONNECT, TcpStream::connect((ip, port))).await.ok()?.ok()?;
            Some((port, at.elapsed().as_secs_f64() * 1000.0))
        });
    }
    let open: Vec<(u16, f64)> = asked.join_all().await.into_iter().flatten().collect();
    let ms = echo.or_else(|| open.iter().map(|o| o.1).min_by(f64::total_cmp))?;
    let mut ports: Vec<u16> = open.into_iter().map(|o| o.0).collect();
    ports.sort_unstable();
    Some(Found { ip, name: name_of(ip).await, ms, ports })
}

/// The name the system's resolver has for an address, or nothing. A resolver that does not answer keeps its thread, so only a
/// few are asked at once and nobody waits longer than a second for the answer.
pub(crate) async fn name_of(ip: Ipv4Addr) -> String {
    static TURNS: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(16)));
    let Ok(turn) = TURNS.clone().acquire_owned().await else { return String::new() };
    let asked = tokio::task::spawn_blocking(move || {
        let _turn = turn;
        dns_lookup::lookup_addr(&IpAddr::V4(ip))
    });
    let Ok(Ok(Ok(name))) = timeout(Duration::from_secs(1), asked).await else { return String::new() };
    // Whoever runs the name server chooses this text.
    let name: String = name.trim().trim_end_matches('.').chars().filter(|c| !c.is_control()).take(120).collect();
    if name == ip.to_string() { String::new() } else { name }
}

/// Writes how far a look is and what it found since the last time. `false`: it was ended or removed meanwhile.
pub(crate) fn write(db: &mut Connection, id: i64, done: usize, fresh: &mut Vec<Found>, over: Option<&str>) -> Result<bool> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let open = tx.execute(
        "UPDATE monitor_find SET done=?2, ended=?3, fault=?4 WHERE id=?1 AND ended IS NULL",
        params![id, done as i64, over.map(|_| now()), over.unwrap_or("")],
    )?;
    if open == 0 {
        return Ok(false);
    }
    for f in fresh.drain(..) {
        let ip = f.ip.to_string();
        let ports = f.ports.iter().map(u16::to_string).collect::<Vec<_>>().join(", ");
        tx.execute(
            "INSERT OR REPLACE INTO monitor_found(find,ip,name,ms,ports,kind,asset) VALUES(?1,?2,?3,?4,?5,?6,(SELECT id FROM base_asset WHERE address=?2 AND removed IS NULL LIMIT 1))",
            params![id, ip, f.name, f.ms, ports, guess(&f.ports)],
        )?;
    }
    tx.commit()?;
    Ok(true)
}

/// Does one look until it is over, ended by a person, or the service stops.
async fn look(db: &mut Connection, id: i64, hosts: Vec<Ipv4Addr>, ports: &[u16], stop: &mut watch::Receiver<bool>) -> Result<()> {
    // Without echoes the ports still tell who is there; the look says that it was half blind.
    let pinger = Pinger::new().map(Arc::new).map_err(|e| eprintln!("monitor.find: no echo from this computer: {e}")).ok();
    let blind = if pinger.is_some() { "" } else { "noping" };
    let (ports, sockets): (Arc<[u16]>, _) = (ports.into(), Arc::new(Semaphore::new(SOCKETS)));
    let (mut todo, mut asked, mut fresh, mut done) = (hosts.into_iter(), JoinSet::new(), Vec::new(), 0);
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        while asked.len() < AT_ONCE
            && let Some(ip) = todo.next()
        {
            asked.spawn(one(ip, ports.clone(), pinger.clone(), sockets.clone()));
        }
        tokio::select! {
            answer = asked.join_next() => {
                let Some(answer) = answer else { break };
                done += 1;
                fresh.extend(answer.ok().flatten());
            }
            _ = tick.tick() => {
                let over = (!block_in_place(|| net::ranges_on(db))?).then_some("off");
                if !block_in_place(|| write(db, id, done, &mut fresh, over))? || over.is_some() {
                    return Ok(());
                }
            }
            () = async { let _ = stop.wait_for(|s| *s).await; } => {
                block_in_place(|| write(db, id, done, &mut fresh, Some("cut")))?;
                return Ok(());
            }
        }
    }
    block_in_place(|| write(db, id, done, &mut fresh, Some(blind)))?;
    Ok(())
}

/// What was running when the service last stopped will never be over by itself.
fn close_cut(db: &Connection, now: i64) -> Result<()> {
    db.execute("UPDATE monitor_find SET ended=?1, fault='cut' WHERE ended IS NULL AND began IS NOT NULL", [now])?;
    Ok(())
}

/// The look that waits to be done, marked as begun.
pub(crate) fn claim(db: &Connection, now: i64) -> Result<Option<Wanted>> {
    db.execute("UPDATE monitor_find SET ended=?1, fault='late' WHERE ended IS NULL AND began IS NULL AND asked_at<?2", [now, now - LATE])?;
    Ok(db
        .query_row(
            "UPDATE monitor_find SET began=?1 WHERE id=(SELECT MIN(id) FROM monitor_find WHERE ended IS NULL AND began IS NULL) RETURNING id,range,targets",
            [now],
            |r| Ok(Wanted { id: r.get(0)?, range: r.get(1)?, targets: r.get(2)? }),
        )
        .optional()?)
}

pub async fn run(path: PathBuf, mut stop: watch::Receiver<bool>) -> Result<()> {
    let mut db = db::open(&path)?;
    block_in_place(|| close_cut(&db, now()))?;
    while !*stop.borrow() {
        if let Some(Wanted { id, range: text, targets }) = block_in_place(|| claim(&db, now()))? {
            if let Ok(all) = crate::ask::list(&targets) {
                crate::ask::each(&mut db, id, &all, crate::ask::PAUSE, &mut stop).await?;
                continue;
            }
            match range(&text) {
                // It may have been switched off since somebody asked, or never on before an update.
                Ok(_) if !block_in_place(|| net::ranges_on(&db))? => {
                    block_in_place(|| write(&mut db, id, 0, &mut Vec::new(), Some("off")))?;
                }
                Ok(hosts) => look(&mut db, id, hosts, &PORTS, &mut stop).await?,
                Err(_) => {
                    block_in_place(|| write(&mut db, id, 0, &mut Vec::new(), Some("range")))?;
                }
            }
        }
        let _ = timeout(Duration::from_secs(1), stop.wait_for(|s| *s)).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_private_ranges_of_a_size_are_looked_at() {
        let size = |t: &str| range(t).map(|a| a.len()).ok();
        assert_eq!(size("10.0.0.0/24"), Some(254));
        assert_eq!(size(" 172.16.0.1/22 "), Some(1022));
        assert_eq!(size("192.168.0.10-50"), Some(41));
        assert_eq!(size("192.168.0.1/32"), Some(1));
        assert_eq!(size("192.168.0.5"), Some(1));
        for bad in
            ["10.0.0.0/21", "192.0.2.0/24", "203.0.113.1-9", "172.32.0.0/24", "192.168.0.50-10", "192.168.0.1-300", "192.0.2.5", "10.0.0.0/+24", "", "host/24"]
        {
            assert!(range(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn ports_say_what_a_device_looks_like() {
        assert_eq!(guess(&[80, 9100]), "printer");
        assert_eq!(guess(&[22]), "ssh");
        assert_eq!(guess(&[22, 80]), "");
        assert_eq!(guess(&[]), "");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_look_finds_the_open_port_and_the_device_is_taken_in_once() {
        let path = std::env::temp_dir().join(format!("sr-ops-find-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut db = db::open(&path).unwrap();
        db::migrate(&mut db, &[crate::MODULE]).unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        assert!(ask(&db, now(), "admin", "127.0.0.1-3").is_err(), "a range is asked only after an administrator switched it on");
        db::set(&db, net::RANGES, "on").unwrap();
        let id = ask(&db, now(), "admin", "127.0.0.1-3").unwrap();
        assert!(ask(&db, now(), "admin", "127.0.0.1-3").is_err(), "one look at a time");
        let wanted = claim(&db, now()).unwrap().unwrap();
        assert_eq!(wanted.id, id);
        let (_halt, mut stop) = watch::channel(false);
        look(&mut db, id, range(&wanted.range).unwrap(), &[port], &mut stop).await.unwrap();

        let (done, over): (i64, bool) =
            db.query_row("SELECT done,ended IS NOT NULL FROM monitor_find WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert!(done == 3 && over);
        let ports: String = db.query_row("SELECT ports FROM monitor_found WHERE find=?1 AND ip='127.0.0.1'", [id], |r| r.get(0)).unwrap();
        assert_eq!(ports, port.to_string());

        let first = take_in(&db, now(), "admin", id, &["127.0.0.1", "198.51.100.9"]).unwrap();
        let again = take_in(&db, now(), "admin", id, &["127.0.0.1"]).unwrap();
        assert_eq!((first.added.len(), again.added.len(), again.changed.len(), again.same), (1, 0, 0, 1));
        let devices: i64 = db.query_row("SELECT COUNT(*) FROM base_asset", [], |r| r.get(0)).unwrap();
        let known: bool = db.query_row("SELECT asset IS NOT NULL FROM monitor_found WHERE find=?1 AND ip='127.0.0.1'", [id], |r| r.get(0)).unwrap();
        assert!(devices == 1 && known);

        // Another machine with a name that is taken is added beside it; the first one is not moved.
        let name: String = db.query_row("SELECT name FROM base_asset", [], |r| r.get(0)).unwrap();
        let other = park::add(&db, now(), "admin", &[(name, "198.51.100.7".into(), "device".into())]).unwrap();
        assert_eq!((other.added.len(), other.changed.len()), (1, 0));

        // A person's stop ends a look; the service writes nothing into it afterwards. A restart closes what ran.
        let stopped = ask(&db, now(), "admin", "127.0.0.1-3").unwrap();
        claim(&db, now()).unwrap();
        end(&db, now(), "admin", stopped).unwrap();
        assert!(!write(&mut db, stopped, 2, &mut Vec::new(), None).unwrap());
        let cut = ask(&db, now(), "admin", "127.0.0.1-3").unwrap();
        claim(&db, now()).unwrap();
        close_cut(&db, now()).unwrap();
        let fault: String = db.query_row("SELECT fault FROM monitor_find WHERE id=?1", [cut], |r| r.get(0)).unwrap();
        assert_eq!(fault, "cut");
        drop(db);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn no_range_is_asked_after_it_was_switched_off() {
        let path = std::env::temp_dir().join(format!("sr-ops-find-off-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut db = db::open(&path).unwrap();
        db::migrate(&mut db, &[crate::MODULE]).unwrap();
        let how = |db: &Connection, id: i64| -> (i64, Option<String>) {
            db.query_row("SELECT done,fault FROM monitor_find WHERE id=?1 AND ended IS NOT NULL", [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap_or((-1, None))
        };
        // One that runs ends within a second.
        db::set(&db, net::RANGES, "on").unwrap();
        let id = ask(&db, now(), "admin", "127.0.0.0/22").unwrap();
        claim(&db, now()).unwrap();
        db::set(&db, net::RANGES, "off").unwrap();
        let (halt, mut stop) = watch::channel(false);
        look(&mut db, id, range("127.0.0.0/22").unwrap(), &[1], &mut stop).await.unwrap();
        let (done, fault) = how(&db, id);
        assert!(done < 1022 && fault.as_deref() == Some("off"), "{done} {fault:?}");
        // One that waits is not begun.
        db::set(&db, net::RANGES, "on").unwrap();
        let id = ask(&db, now(), "admin", "127.0.0.1-3").unwrap();
        db::set(&db, net::RANGES, "off").unwrap();
        let service = tokio::spawn(run(path.clone(), stop));
        for _ in 0..50 {
            if how(&db, id).0 >= 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(how(&db, id), (0, Some("off".into())));
        halt.send(true).unwrap();
        service.await.unwrap().unwrap();
        drop(db);
        let _ = std::fs::remove_file(&path);
    }
}

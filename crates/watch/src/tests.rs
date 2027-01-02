use crate::{parse, receive, seen, store};
use base::{MINUTE, asset, db, rusqlite::Connection};
use std::net::{IpAddr, Ipv4Addr};

const NOW: i64 = 1_800_000_000_000;

fn modules() -> [base::Module; 3] {
    [incidents::MODULE, connect::MODULE, crate::MODULE]
}

fn device(db: &Connection, name: &str, address: &str) -> i64 {
    let zone = asset::zone(db, asset::site(db, "Main").unwrap(), "Hall").unwrap();
    asset::add(db, NOW, zone, name, address).unwrap()
}

fn one(db: &Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn incidents(db: &mut Connection, now: i64) {
    for job in incidents::MODULE.jobs {
        if let base::job::Work::Short(f) = job.work {
            f(db, now).unwrap();
        }
    }
}

#[test]
fn both_formats_are_read_and_broken_bytes_are_harmless() {
    let new = parse::read(b"<165>1 2027-01-01T08:00:00Z host sshd 12 ID1 [x@1 a=\"]\"] Failed password for root").unwrap();
    assert_eq!((new.severity, new.app.as_str()), (Some(5), "sshd"));
    assert!(new.text.contains("Failed password for root") && new.text.contains("a=\"]\""));
    let old = parse::read(b"<38>Jan  1 08:00:00 host sshd[812]: Accepted password for a\x00b\x1b[2J").unwrap();
    assert_eq!((old.severity, old.app.as_str()), (Some(6), "sshd"));
    assert!(!old.text.chars().any(char::is_control) && old.text.starts_with("host sshd[812]: Accepted"));
    // Anything at all: no panic, and no more is held than one message.
    let mut noise = 7u64;
    let mut framer = parse::Framer::default();
    let mut out = Vec::new();
    for round in 0..2000 {
        let bytes: Vec<u8> = (0..round % 97)
            .map(|_| {
                noise = noise.wrapping_mul(6364136223846793005).wrapping_add(1);
                b"<>[]\"\\ 0123456789\n-1Jan:\xff\xc3\x00"[(noise >> 33) as usize % 27]
            })
            .collect();
        parse::read(&bytes);
        framer.push(&bytes, &mut out);
        out.clear();
    }
    let mut framer = parse::Framer::default();
    framer.push(b"5 ab\ncdline\n99999 ", &mut out);
    framer.push(&vec![b'x'; 99999], &mut out);
    framer.push(&vec![b'y'; parse::LONGEST + 5], &mut out);
    framer.push(b"\nlast\n", &mut out);
    assert_eq!(out, [b"ab\ncd".to_vec(), b"line".to_vec(), b"last".to_vec()]);
    assert_eq!(framer.long, 2);
}

#[test]
fn a_stranger_keeps_nothing_and_a_flood_is_held_and_counted() {
    let mut gate = receive::Gate::default();
    let (listed, stranger): (IpAddr, IpAddr) = (Ipv4Addr::new(192, 0, 2, 1).into(), Ipv4Addr::new(198, 51, 100, 9).into());
    gate.allowed.insert(listed, 1);
    assert_eq!(gate.take(stranger, NOW), None);
    assert_eq!(gate.strange[&stranger], 1);
    let kept = (0..1000).filter(|_| gate.take(listed, NOW).is_some()).count() as u32;
    assert_eq!((kept, gate.over_limit), (receive::PER_SENDER, u64::from(1000 - receive::PER_SENDER)));
    assert!(gate.take(listed, NOW + 1000).is_some());
    for i in 0..40u8 {
        gate.allowed.insert(Ipv4Addr::new(192, 0, 2, 100 + i).into(), 2);
    }
    let all: usize =
        (0..40u8).map(|i| (0..receive::PER_SENDER).filter(|_| gate.take(Ipv4Addr::new(192, 0, 2, 100 + i).into(), NOW + 5000).is_some()).count()).sum();
    assert_eq!(all, receive::IN_TOTAL as usize);
}

#[test]
fn ten_failed_sign_ins_are_one_fault_that_ends() {
    let mut db = db::for_test(&modules());
    let asset = device(&db, "SW-1", "192.0.2.1");
    let failed = |i: i64| store::Heard {
        at: NOW + i * 1000,
        ip: "192.0.2.1".into(),
        asset,
        message: parse::read(b"<37>sshd[1]: Failed password for root from 198.51.100.7 port 4000 ssh2").unwrap(),
    };
    store::write(&mut db, &(0..9).map(failed).collect::<Vec<_>>()).unwrap();
    assert_eq!(one(&db, "SELECT count(*) FROM base_event WHERE kind='fault.began'"), 0);
    store::write(&mut db, &(9..25).map(failed).collect::<Vec<_>>()).unwrap();
    assert_eq!(one(&db, "SELECT count(*) FROM base_event WHERE kind='fault.began'"), 1);
    incidents(&mut db, NOW + MINUTE);
    assert_eq!(one(&db, "SELECT count(*) FROM incidents_case"), 1);
    store::tick(&mut db, NOW + 10 * MINUTE).unwrap();
    assert_eq!(one(&db, "SELECT count(*) FROM base_event WHERE kind='fault.ended'"), 0);
    store::tick(&mut db, NOW + 16 * MINUTE).unwrap();
    assert_eq!(one(&db, "SELECT count(*) FROM base_event WHERE kind='fault.ended'"), 1);
    assert_eq!(one(&db, "SELECT count(*) FROM watch_open"), 0);
    // The oldest go first, by number and by age.
    store::prune(&db, NOW, 10).unwrap();
    assert_eq!(one(&db, "SELECT count(*) FROM watch_msg"), 10);
    store::prune(&db, NOW + store::KEEP + MINUTE, 10).unwrap();
    assert_eq!(one(&db, "SELECT count(*) FROM watch_msg"), 0);
}

#[test]
fn a_known_device_is_never_new_and_new_ones_share_one_low_fault() {
    let mut db = db::for_test(&modules());
    device(&db, "SW-1", "192.0.2.1");
    device(&db, "NAS", "tcp://nas.example:443");
    let found = |last: u8, name: &str| monitor::Present { ip: Ipv4Addr::new(192, 0, 2, last), name: name.into(), ports: vec![22], kind: "server" };
    let round = || [found(1, ""), found(5, "nas.example"), found(9, ""), found(10, "")];
    seen::keep(&mut db, NOW, &round(), &[]).unwrap();
    seen::keep(&mut db, NOW + MINUTE, &round(), &[]).unwrap();
    assert_eq!(one(&db, "SELECT count(*) FROM watch_new"), 2);
    assert_eq!(one(&db, "SELECT count(*) FROM base_event WHERE kind='fault.began'"), 1);
    incidents(&mut db, NOW + MINUTE);
    assert_eq!(one(&db, "SELECT low FROM incidents_case"), 1);
    // One is registered, one is left: the fault ends.
    device(&db, "New", "192.0.2.9");
    db.execute("UPDATE watch_new SET state=1 WHERE ip='192.0.2.10'", []).unwrap();
    store::tick(&mut db, NOW + 2 * MINUTE).unwrap();
    assert_eq!(one(&db, "SELECT count(*) FROM base_event WHERE kind='fault.ended'"), 1);
}

/// The receiver as the service runs it, over real sockets of this machine.
#[tokio::test(flavor = "multi_thread")]
async fn heard_over_udp_and_tcp() {
    use tokio::io::AsyncWriteExt;
    let folder = std::env::temp_dir().join(format!("watch-test-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("t.db");
    let mut db = db::open(&path).unwrap();
    db::migrate(&mut db, &modules()).unwrap();
    device(&db, "Here", "127.0.0.1");
    let port = std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    db::set(&db, receive::ON, "on").unwrap();
    db::set(&db, receive::PORT, &port.to_string()).unwrap();
    let (stop, watch) = tokio::sync::watch::channel(false);
    let job = tokio::spawn(receive::run(path.clone(), watch));
    let udp = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let mut heard = 0;
    for _ in 0..100 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        if let Ok(mut tcp) = tokio::net::TcpStream::connect(("127.0.0.1", port)).await {
            udp.send_to(b"<37>over udp", ("127.0.0.1", port)).unwrap();
            tcp.write_all(b"<37>over tcp\n16 <37>counted tcp!").await.unwrap();
            tcp.shutdown().await.unwrap();
            break;
        }
    }
    for _ in 0..100 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        heard = one(&db, "SELECT count(DISTINCT text) FROM watch_msg");
        if heard == 3 {
            break;
        }
    }
    stop.send(true).unwrap();
    job.await.unwrap().unwrap();
    drop(db);
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(heard, 3);
}

#[test]
fn the_hourly_look_needs_both_switches() {
    let db = db::for_test(&modules());
    db::set(&db, seen::RANGES, "10.0.0.1-3").unwrap();
    assert!(seen::due(&db, NOW).unwrap().is_none(), "off as installed");
    db::set(&db, seen::ON, "on").unwrap();
    assert!(seen::due(&db, NOW).unwrap().is_none(), "ranges as a whole are not allowed yet");
    db::set(&db, base::net::RANGES, "on").unwrap();
    assert_eq!(seen::due(&db, NOW).unwrap().unwrap().len(), 3);
}

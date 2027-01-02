//! A printer that answers by SNMP as RFC 3805 says, and a device of version 3 that refuses everybody.

use super::{act, one, page, round, visit};
use crate::{
    MODULE,
    make::snmp::{allowed, targets},
};
use base::{MINUTE, db::for_test, rusqlite::Connection};
use std::{
    collections::BTreeMap,
    net::UdpSocket,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

pub(super) fn tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let n = body.len();
    let len = if n < 128 { vec![n as u8] } else { vec![0x82, (n >> 8) as u8, n as u8] };
    [&[tag][..], &len, body].concat()
}

pub(super) fn int(tag: u8, n: i64) -> Vec<u8> {
    tlv(tag, &n.to_be_bytes())
}

pub(super) fn oid(name: &[u64]) -> Vec<u8> {
    let mut out = vec![(name[0] * 40 + name[1]) as u8];
    for n in &name[2..] {
        let parts: Vec<u8> = (0..5).rev().map(|i| (n >> (7 * i)) as u8 & 127).skip_while(|b| *b == 0).collect();
        let last = parts.len().saturating_sub(1);
        out.extend(parts.iter().enumerate().map(|(i, b)| if i < last { b | 128 } else { *b }));
        if parts.is_empty() {
            out.push(0);
        }
    }
    tlv(6, &out)
}

/// The kind, the content and what comes after it.
fn part(b: &[u8]) -> (u8, &[u8], &[u8]) {
    let (from, len) = match b[1] {
        n @ 0..=127 => (2, n as usize),
        0x81 => (3, b[2] as usize),
        _ => (4, usize::from(b[2]) << 8 | usize::from(b[3])),
    };
    (b[0], &b[from..from + len], &b[from + len..])
}

fn number(b: &[u8]) -> i64 {
    b.iter().fold(0, |n, b| n << 8 | i64::from(*b))
}

fn name(b: &[u8]) -> Vec<u64> {
    let (mut out, mut n) = (vec![u64::from(b[0] / 40), u64::from(b[0] % 40)], 0);
    for b in &b[1..] {
        n = n << 7 | u64::from(b & 127);
        if b & 128 == 0 {
            out.push(std::mem::take(&mut n));
        }
    }
    out
}

pub(super) type Says = BTreeMap<Vec<u64>, Vec<u8>>;

pub(super) struct Agent {
    pub(super) port: u16,
    /// The kind of every question.
    pub(super) asked: Arc<Mutex<Vec<u8>>>,
    says: Arc<Mutex<Says>>,
    pub(super) mute: Arc<AtomicBool>,
    /// What lies below this name ends in an error of the device.
    broken: Arc<Mutex<Vec<u64>>>,
    /// It answers only every third time, and then late.
    slow: Arc<AtomicBool>,
    /// It knows no password and answers without a signature, as an older version.
    lies: Arc<AtomicBool>,
}

impl Agent {
    pub(super) fn start(word: &'static str, says: Says) -> Agent {
        let door = UdpSocket::bind("127.0.0.1:0").unwrap();
        let it = Agent {
            port: door.local_addr().unwrap().port(),
            asked: Arc::default(),
            says: Arc::new(Mutex::new(says)),
            mute: Arc::default(),
            broken: Arc::default(),
            slow: Arc::default(),
            lies: Arc::default(),
        };
        let (asked, says, mute, broken, slow, lies) = (it.asked.clone(), it.says.clone(), it.mute.clone(), it.broken.clone(), it.slow.clone(), it.lies.clone());
        std::thread::spawn(move || {
            let mut b = [0; 4096];
            while let Ok((n, from)) = door.recv_from(&mut b) {
                let (_, all, _) = part(&b[..n]);
                let (_, version, rest) = part(all);
                if mute.load(Ordering::Relaxed) {
                    continue;
                }
                let answer = if number(version) == 3 {
                    let (_, head, _) = part(rest);
                    let (_, id, flags) = part(head);
                    let flags = part(part(flags).2).1[0];
                    asked.lock().unwrap().push(flags);
                    if flags & 1 == 1 && lies.load(Ordering::Relaxed) {
                        let row = tlv(0x30, &[oid(&[1, 3, 6, 1, 2, 1, 1, 1, 0]), tlv(4, b"I am your switch")].concat());
                        let pdu = tlv(0xa2, &[int(2, number(id)), int(2, 0), int(2, 0), tlv(0x30, &row)].concat());
                        tlv(0x30, &[int(2, 1), tlv(4, b"watch"), pdu].concat())
                    } else {
                        refuse(number(id))
                    }
                } else {
                    let (_, said, rest) = part(rest);
                    let (kind, ask, _) = part(rest);
                    let turn = {
                        let mut asked = asked.lock().unwrap();
                        asked.push(kind);
                        asked.len()
                    };
                    if slow.load(Ordering::Relaxed) {
                        if turn % 3 != 0 {
                            continue;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(1800));
                    }
                    if said != word.as_bytes() {
                        continue;
                    }
                    let (_, id, rest) = part(ask);
                    let (_, _, rest) = part(rest);
                    let (_, many, rest) = part(rest);
                    let at = name(part(part(part(rest).1).1).1);
                    let many = if kind == 0xa5 { number(many) as usize } else { 1 };
                    let mut rows: Vec<Vec<u8>> =
                        says.lock().unwrap().iter().filter(|r| *r.0 > at).take(many).map(|(n, v)| tlv(0x30, &[oid(n), v.clone()].concat())).collect();
                    if rows.is_empty() {
                        rows.push(tlv(0x30, &[oid(&at), vec![0x82, 0]].concat()));
                    }
                    let root = broken.lock().unwrap().clone();
                    // 5 is genErr.
                    let wrong = if !root.is_empty() && at.starts_with(&root) { 5 } else { 0 };
                    let pdu = tlv(0xa2, &[int(2, number(id)), int(2, wrong), int(2, 0), tlv(0x30, &rows.concat())].concat());
                    tlv(0x30, &[int(2, number(version)), tlv(4, said), pdu].concat())
                };
                door.send_to(&answer, from).unwrap();
            }
        });
        it
    }
    fn count(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

/// "I do not know this user", without a signature.
fn refuse(id: i64) -> Vec<u8> {
    let engine = tlv(4, &[0x80, 0, 0, 0, 4, 1, 2, 3]);
    let head = tlv(0x30, &[int(2, id), int(2, 65507), tlv(4, &[0]), int(2, 3)].concat());
    let user = tlv(0x30, &[engine.clone(), int(2, 1), int(2, 9), tlv(4, b""), tlv(4, b""), tlv(4, b"")].concat());
    let row = tlv(0x30, &[oid(&[1, 3, 6, 1, 6, 3, 15, 1, 1, 3, 0]), int(0x41, 1)].concat());
    let report = tlv(0xa8, &[int(2, 0), int(2, 0), int(2, 0), tlv(0x30, &row)].concat());
    tlv(0x30, &[int(2, 3), head, tlv(4, &user), tlv(0x30, &[engine, tlv(4, b""), report].concat())].concat())
}

fn printer() -> Says {
    let text = |t: &str| tlv(4, t.as_bytes());
    let (sys, unit, own) = ([1, 3, 6, 1, 2, 1, 1], [1, 3, 6, 1, 2, 1, 25, 3], [1, 3, 6, 1, 2, 1, 43]);
    let at = |root: &[u64], more: &[u64]| [root, more].concat();
    [
        (at(&sys, &[1, 0]), text("Example printer, firmware 5")),
        (at(&sys, &[2, 0]), oid(&[1, 3, 6, 1, 4, 1, 1347, 41])),
        (at(&sys, &[3, 0]), int(0x43, 9_000_000)),
        (at(&sys, &[5, 0]), text("PRN-LOBBY")),
        (at(&sys, &[6, 0]), text("Lobby")),
        (at(&unit, &[2, 1, 2, 1]), oid(&[1, 3, 6, 1, 2, 1, 25, 3, 1, 5])),
        (at(&unit, &[2, 1, 3, 1]), text("Example M4132")),
        // Door open and toner low.
        (at(&unit, &[5, 1, 2, 1]), tlv(4, &[0b0010_1000, 0])),
        (at(&own, &[5, 1, 1, 17, 1]), text("SN0001")),
        (at(&own, &[8, 2, 1, 9, 1, 1]), int(2, 500)),
        (at(&own, &[8, 2, 1, 10, 1, 1]), int(2, -3)),
        (at(&own, &[8, 2, 1, 13, 1, 1]), text("Tray 1")),
        (at(&own, &[10, 2, 1, 4, 1, 1]), int(0x41, 48_213)),
        (at(&own, &[11, 1, 1, 4, 1, 1]), int(2, 3)),
        (at(&own, &[11, 1, 1, 4, 1, 2]), int(2, 3)),
        (at(&own, &[11, 1, 1, 6, 1, 1]), text("Black toner")),
        (at(&own, &[11, 1, 1, 6, 1, 2]), text("Drum")),
        (at(&own, &[11, 1, 1, 8, 1, 1]), int(2, 12_000)),
        (at(&own, &[11, 1, 1, 8, 1, 2]), int(2, 100)),
        (at(&own, &[11, 1, 1, 9, 1, 1]), int(2, 480)),
        (at(&own, &[11, 1, 1, 9, 1, 2]), int(2, 71)),
    ]
    .into()
}

pub(super) fn todo(db: &Connection, now: i64) -> String {
    let all = visit(db, now, None, &[], MODULE.desk.as_ref().unwrap().todo.unwrap()).unwrap();
    all.iter().map(|t| format!("{} {}; ", t.what, t.sub)).collect()
}

#[test]
fn a_printer_says_what_it_needs() {
    let it = Agent::start("sample-word", printer());
    let (mut db, now) = (for_test(&[MODULE]), 1_800_000_000_000);
    // Nothing listens at the other place.
    let free = UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let to = format!("127.0.0.1:{}, 127.0.0.1:{free}", it.port);
    let sent = [("id", "0"), ("kind", "snmp"), ("name", "Printers"), ("address", &to), ("version", "2c"), ("community", "sample-word")];
    act(&db, now, "save", &sent).unwrap();
    // The server itself is never asked.
    round(&mut db, now, false).unwrap();
    assert_eq!(it.count(), 0);
    round(&mut db, now + 6 * MINUTE, true).unwrap();
    let now = now + 6 * MINUTE;
    let list = page(&db, now, "gear", None);
    for part in ["PRN-LOBBY", "Example M4132", "Lobby", "Black toner 4 % left", "Cover open", "lowest supply 4 %", "Never answered"] {
        assert!(list.contains(part), "{part}: {list}");
    }
    let id: i64 = one(&db, "SELECT id FROM connect_thing WHERE kind='printer'");
    let own = page(&db, now, "thing", Some(id));
    for part in ["SN0001", "48213", "Kyocera", "Drum", "71 %", "some left"] {
        assert!(own.contains(part), "{part}: {own}");
    }
    assert!(todo(&db, now).contains("PRN-LOBBY Black toner 4 % left, Cover open"));
    // Only questions that read, and the word is in no page and stored sealed.
    assert!(it.asked.lock().unwrap().iter().all(|k| matches!(k, 0xa1 | 0xa5)));
    let sealed: Vec<u8> = one(&db, "SELECT config FROM connect_link");
    assert!(!sealed.windows(11).any(|w| w == b"sample-word") && !page(&db, now, "link", Some(1)).contains("sample-word"));
    // The same word does not go to another address by itself.
    let moved = [("id", "1"), ("name", "Printers"), ("address", "192.0.2.5"), ("version", "2c"), ("community", "")];
    assert!(act(&db, now, "save", &moved).is_err());

    // An error of the device is not "nothing there".
    *it.broken.lock().unwrap() = vec![1, 3, 6, 1, 2, 1, 43];
    let now = now + 6 * MINUTE;
    round(&mut db, now, true).unwrap();
    assert!(todo(&db, now).contains("PRN-LOBBY Black toner 4 % left, Cover open"), "{}", todo(&db, now));

    // If it stays, the rest is read without it.
    let later = now + 16 * MINUTE;
    round(&mut db, later, true).unwrap();
    assert_eq!(one::<i64>(&db, "SELECT detailed FROM connect_thing"), later);
    it.broken.lock().unwrap().clear();
    let now = later + 6 * MINUTE;
    round(&mut db, now, true).unwrap();

    it.mute.store(true, Ordering::Relaxed);
    let now = now + 6 * MINUTE;
    round(&mut db, now, true).unwrap();
    assert!(todo(&db, now).contains("PRN-LOBBY does not answer SNMP"), "{}", todo(&db, now));
    assert!(page(&db, now, "thing", Some(id)).contains("SN0001"), "what was known last stays");
}

#[test]
fn a_device_that_refuses_is_left_alone_until_a_person_looked() {
    let it = Agent::start("", Says::new());
    let (mut db, now) = (for_test(&[MODULE]), 1_800_000_000_000);
    let to = format!("127.0.0.1:{}", it.port);
    let more = [("user", "watch"), ("safety", "SHA-256, AES-128"), ("password", "sample-one"), ("privacy", "sample-two")];
    act(&db, now, "save", &[&[("id", "0"), ("kind", "snmp3"), ("name", "Closed"), ("address", &to)][..], &more].concat()).unwrap();
    let signed = || it.asked.lock().unwrap().iter().filter(|flags| **flags & 1 == 1).count();
    for n in 0..4 {
        round(&mut db, now + n * 60 * MINUTE, true).unwrap();
    }
    assert_eq!(signed(), 1);
    assert!(page(&db, now, "link", Some(1)).contains(crate::talk::REFUSED));
    act(&db, now, "test", &[("id", "1")]).unwrap();
    round(&mut db, now + 300 * MINUTE, true).unwrap();
    assert_eq!(signed(), 2);
}

/// A connection to some addresses, with version 2c or 3.
pub(super) fn save(db: &Connection, now: i64, kind: &str, to: &str) {
    let base = [("id", "0"), ("kind", kind), ("name", "All"), ("address", to)];
    let open = [("version", "2c"), ("community", "sample-word")];
    let closed = [("user", "watch"), ("safety", "SHA-256, AES-128"), ("password", "sample-one"), ("privacy", "sample-two")];
    act(db, now, "save", &[&base[..], if kind == "snmp" { &open } else { &closed }].concat()).unwrap();
}

#[test]
fn a_range_is_taken_only_when_it_is_allowed() {
    let (db, now) = (for_test(&[MODULE]), 1_800_000_000_000);
    let all = |name: &'static str, to: &'static str| {
        [("id", "0"), ("kind", "snmp"), ("name", name), ("address", to), ("version", "2c"), ("community", "sample-word")]
    };
    act(&db, now, "save", &all("Single", "192.168.2.31, 192.168.2.32")).unwrap();
    for to in ["192.168.2.40-60", "192.168.2.31, 10.0.0.0/28"] {
        let Err(why) = act(&db, now, "save", &all("Wide", to)) else { panic!("{to} was taken") };
        assert!(why.to_string().contains("ranges") || why.to_string().contains("dải"), "{why}");
    }
    base::db::set(&db, base::net::RANGES, "on").unwrap();
    act(&db, now, "save", &all("Wide", "192.168.2.40-60")).unwrap();
}

#[test]
fn a_range_that_was_saved_is_not_asked_while_ranges_are_off() {
    let it = Agent::start("sample-word", printer());
    let (mut db, now) = (for_test(&[MODULE]), 1_800_000_000_000);
    let asked = || it.asked.lock().unwrap().len();
    let to = |db: &Connection| visit(db, now, None, &[], MODULE.desk.as_ref().unwrap().talks.unwrap()).unwrap().len();
    base::db::set(&db, base::net::RANGES, "on").unwrap();
    save(&db, now, "snmp", &format!("127.0.0.1-1:{}", it.port));
    base::db::set(&db, base::net::RANGES, "off").unwrap();
    round(&mut db, now, true).unwrap();
    assert_eq!((asked(), to(&db)), (0, 0));
    base::db::set(&db, base::net::RANGES, "on").unwrap();
    round(&mut db, now + 6 * MINUTE, true).unwrap();
    let met = asked();
    assert!(met > 0);
    // What was found stays watched.
    base::db::set(&db, base::net::RANGES, "off").unwrap();
    round(&mut db, now + 12 * MINUTE, true).unwrap();
    assert!(asked() > met && to(&db) == 1);
}

#[test]
fn a_range_outside_private_networks_is_never_asked() {
    let all = |to| allowed(targets(to).unwrap(), true, &Default::default(), false).len();
    assert_eq!((all("192.0.2.0/28"), all("10.0.0.0/28"), all("192.0.2.5")), (0, 14, 1));
}

#[test]
fn an_answer_without_a_signature_is_no_device_of_version_3() {
    let it = Agent::start("", Says::new());
    it.lies.store(true, Ordering::Relaxed);
    let (mut db, now) = (for_test(&[MODULE]), 1_800_000_000_000);
    save(&db, now, "snmp3", &format!("127.0.0.1:{}", it.port));
    round(&mut db, now, true).unwrap();
    assert!(it.asked.lock().unwrap().iter().any(|flags| flags & 1 == 1));
    assert_eq!(one::<i64>(&db, "SELECT count(*) FROM connect_thing WHERE state='on' OR detail IS NOT NULL"), 0);
}

#[test]
fn a_slow_device_holds_back_no_other_and_its_end_is_told() {
    let (slow, good) = (Agent::start("sample-word", printer()), Agent::start("sample-word", printer()));
    slow.slow.store(true, Ordering::Relaxed);
    let (mut db, now) = (for_test(&[MODULE]), 1_800_000_000_000);
    save(&db, now, "snmp", &format!("127.0.0.1:{}, 127.0.0.1:{}", slow.port, good.port));
    round(&mut db, now, true).unwrap();
    let all = "SELECT group_concat(state||' '||(detail IS NOT NULL),', ') FROM (SELECT * FROM connect_thing ORDER BY key<>'127.0.0.1:";
    let all = format!("{all}{}')", slow.port);
    assert_eq!(one::<String>(&db, &all), "on 0, on 1");
    // It never came through, and it is missed all the same.
    slow.mute.store(true, Ordering::Relaxed);
    round(&mut db, now + 6 * MINUTE, true).unwrap();
    assert_eq!(one::<String>(&db, &all), "off 0, on 1");
}

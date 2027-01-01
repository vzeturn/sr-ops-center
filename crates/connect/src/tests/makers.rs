//! Devices that fill the own tables of their makers, as the MIB files of these makers say.

use super::{
    one, page, round,
    snmp::{Agent, Says, int, oid, save, tlv, todo},
};
use crate::MODULE;
use base::{MINUTE, db::for_test};
use std::sync::atomic::Ordering;

enum Is {
    N(i64),
    T(&'static str),
}
use Is::{N, T};

/// What every device says, and the rows of its maker: a name below "enterprises" and the value.
fn device(maker: u64, name: &str, rows: &[(&str, Is)]) -> Says {
    let root = |t: &str| [vec![1, 3, 6, 1], t.split('.').map(|n| n.parse().unwrap()).collect::<Vec<u64>>()].concat();
    let mut all: Says = [(root("2.1.1.1.0"), tlv(4, b"Example box")), (root("2.1.1.5.0"), tlv(4, name.as_bytes()))].into();
    all.insert(root("2.1.1.2.0"), oid(&[1, 3, 6, 1, 4, 1, maker, 1]));
    for (at, is) in rows {
        let value = match is {
            N(n) => int(2, *n),
            T(t) => tlv(4, t.as_bytes()),
        };
        all.insert(root(at), value);
    }
    all
}

/// One connection to one device, read once: its page and what stands on the overview.
fn told(says: Says) -> (String, String) {
    let it = Agent::start("sample-word", says);
    let (mut db, now) = (for_test(&[MODULE]), 1_800_000_000_000);
    save(&db, now, "snmp", &format!("127.0.0.1:{}", it.port));
    round(&mut db, now, true).unwrap();
    assert!(it.asked.lock().unwrap().iter().all(|k| matches!(k, 0xa1 | 0xa5)));
    (page(&db, now, "thing", Some(one(&db, "SELECT id FROM connect_thing"))), todo(&db, now))
}

/// The words that a person reads.
fn has(html: &str, parts: &[&str]) {
    let text = html.split('<').map(|t| t.split_once('>').map_or(t, |t| t.1)).collect::<Vec<_>>().join(" ");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for part in parts {
        assert!(text.contains(part), "{part}: {text}");
    }
}

#[test]
fn makers_say_more_in_their_own_tables() {
    let (own, todo) = told(device(
        9,
        "SW-CORE",
        &[
            ("2.1.47.1.1.1.1.5.1", N(11)),
            ("2.1.47.1.1.1.1.5.1000", N(3)),
            ("2.1.47.1.1.1.1.10.1000", T("17.9.4")),
            ("2.1.47.1.1.1.1.11.1000", T("SAMPLE-SW")),
            ("2.1.47.1.1.1.1.13.1000", T("C0000-24P")),
            ("4.1.9.9.109.1.1.1.1.8.1", N(37)),
            ("4.1.9.9.48.1.1.1.5.1", N(300)),
            ("4.1.9.9.48.1.1.1.6.1", N(700)),
            ("4.1.9.9.13.1.3.1.2.1", T("Inlet")),
            ("4.1.9.9.13.1.3.1.3.1", N(41)),
            ("4.1.9.9.13.1.3.1.6.1", N(1)),
            ("4.1.9.9.13.1.5.1.2.1", T("PSU A")),
            ("4.1.9.9.13.1.5.1.3.1", N(6)),
            ("4.1.9.9.13.1.5.1.2.2", T("PSU B")),
            ("4.1.9.9.13.1.5.1.3.2", N(5)),
        ],
    ));
    has(&own, &["SAMPLE-SW", "C0000-24P", "17.9.4", "CPU 37 %, memory 30 %", "Highest temperature 41 °C", "PSU A"]);
    assert!(!own.contains("PSU B"), "an empty place is no part: {own}");
    has(&todo, &["SW-CORE PSU A has a fault"]);

    let (own, todo) = told(device(
        6574,
        "NAS",
        &[
            ("4.1.6574.1.1.0", N(1)),
            ("4.1.6574.1.2.0", N(44)),
            ("4.1.6574.1.3.0", N(1)),
            ("4.1.6574.1.4.1.0", N(2)),
            ("4.1.6574.1.5.1.0", T("DS000+")),
            ("4.1.6574.1.5.2.0", T("SAMPLE-NAS")),
            ("4.1.6574.2.1.1.2.0", T("Disk 1")),
            ("4.1.6574.2.1.1.5.0", N(1)),
            ("4.1.6574.2.1.1.6.0", N(36)),
            ("4.1.6574.2.1.1.13.0", N(2)),
            ("4.1.6574.3.1.1.2.0", T("Volume 1")),
            ("4.1.6574.3.1.1.3.0", N(11)),
        ],
    ));
    has(&own, &["DS000+", "SAMPLE-NAS", "Highest temperature 44 °C", "36 °C", "Storage"]);
    has(&todo, &["System fan has a fault", "Disk 1 needs a look", "Volume 1 has a fault"]);

    let (own, todo) = told(device(
        24681,
        "NAS-2",
        &[
            ("4.1.24681.1.2.1.0", T("12.5 %")),
            ("4.1.24681.1.2.2.0", T("2000.0 MB")),
            ("4.1.24681.1.2.3.0", T("500.0 MB")),
            ("4.1.24681.1.2.6.0", T("35 C/95 F")),
            ("4.1.24681.1.2.12.0", T("TS-000")),
            ("4.1.24681.1.2.11.1.2.1", T("HDD1")),
            ("4.1.24681.1.2.11.1.4.1", N(-9)),
            ("4.1.24681.1.2.11.1.2.2", T("HDD2")),
            ("4.1.24681.1.2.11.1.4.2", N(-5)),
            ("4.1.24681.1.2.17.1.2.1", T("DataVol1")),
            ("4.1.24681.1.2.17.1.6.1", T("Ready")),
        ],
    ));
    has(&own, &["TS-000", "memory 75 %", "Highest temperature 35 °C", "DataVol1"]);
    assert!(!own.contains("HDD2"), "{own}");
    assert!(todo.contains("HDD1 has a fault") && !todo.contains("DataVol1"), "{todo}");

    // A card that does not know the common table of UPS.
    let (own, todo) = told(device(
        318,
        "UPS-RACK",
        &[
            ("4.1.318.1.1.1.1.1.1.0", T("Example UPS 1500")),
            ("4.1.318.1.1.1.1.2.3.0", T("SAMPLE-UPS")),
            ("4.1.318.1.1.1.2.2.1.0", N(64)),
            ("4.1.318.1.1.1.2.2.3.0", N(120_000)),
            ("4.1.318.1.1.1.2.2.4.0", N(2)),
            ("4.1.318.1.1.1.4.1.1.0", N(3)),
            ("4.1.318.1.1.25.1.2.1.3.1.1", T("Rack front")),
            ("4.1.318.1.1.25.1.2.1.6.1.1", N(31)),
            ("4.1.318.1.1.25.1.2.1.7.1.1", N(48)),
            ("4.1.318.1.1.25.1.2.1.9.1.1", N(3)),
            ("4.1.318.1.1.25.1.2.1.10.1.1", N(2)),
        ],
    ));
    has(&own, &["Example UPS 1500", "SAMPLE-UPS", "64 %", "31 °C, 48 %"]);
    has(&todo, &["On battery, 20 min left", "The battery needs to be replaced", "Rack front has a fault"]);
}

#[test]
fn access_points_of_a_controller_stand_one_by_one() {
    let points = device(
        25053,
        "WLAN",
        &[
            ("4.1.25053.1.4.2.1.1.2.2.1.5.1", T("AP-HALLWAY-2")),
            ("4.1.25053.1.4.2.1.1.2.2.1.9.1", T("SAMPLE-AP1")),
            ("4.1.25053.1.4.2.1.1.2.2.1.16.1", T("Disconnect")),
            ("4.1.25053.1.4.2.1.1.2.2.1.19.1", T("Floor 2, hallway")),
            ("4.1.25053.1.4.2.1.1.2.2.1.5.2", T("AP-LOBBY")),
            ("4.1.25053.1.4.2.1.1.2.2.1.15.2", N(23)),
            ("4.1.25053.1.4.2.1.1.2.2.1.16.2", T("Connect")),
        ],
    );
    // The virtual firewall 1 and the serial number "AP9" letter by letter.
    let wall = device(
        12356,
        "FW",
        &[
            ("4.1.12356.100.1.1.1.0", T("SAMPLE-FW")),
            ("4.1.12356.101.4.1.1.0", T("v7.0.0")),
            ("4.1.12356.101.4.1.3.0", N(12)),
            ("4.1.12356.101.12.2.2.1.2.1", T("To branch")),
            ("4.1.12356.101.12.2.2.1.20.1", N(1)),
            ("4.1.12356.101.14.4.3.1.3.1.3.65.80.57", T("AP-GARDEN")),
            ("4.1.12356.101.14.4.4.1.7.1.3.65.80.57", N(1)),
        ],
    );
    // The access point that was asked speaks for the other one too.
    let instant = device(
        14823,
        "IAP",
        &[
            ("4.1.14823.2.3.3.1.2.1.1.2.1", T("IAP-A")),
            ("4.1.14823.2.3.3.1.2.1.1.3.1", T("127.0.0.1")),
            ("4.1.14823.2.3.3.1.2.1.1.4.1", T("SAMPLE-IAP")),
            ("4.1.14823.2.3.3.1.2.1.1.11.1", N(1)),
            ("4.1.14823.2.3.3.1.2.1.1.2.2", T("IAP-B")),
            ("4.1.14823.2.3.3.1.2.1.1.3.2", T("192.0.2.8")),
            ("4.1.14823.2.3.3.1.2.1.1.11.2", N(1)),
        ],
    );
    let all = [points, wall, instant].map(|says| Agent::start("sample-word", says));
    let (mut db, now) = (for_test(&[MODULE]), 1_800_000_000_000);
    save(&db, now, "snmp", &all.each_ref().map(|a| format!("127.0.0.1:{}", a.port)).join(", "));
    round(&mut db, now, true).unwrap();
    let states = "SELECT group_concat(name||' '||kind||' '||state,', ') FROM (SELECT * FROM connect_thing ORDER BY name)";
    let calm = "AP-GARDEN ap off, AP-HALLWAY-2 ap off, AP-LOBBY ap on, FW gateway on, IAP ap on, IAP-B ap on, WLAN controller on";
    assert_eq!(one::<String>(&db, states), calm);
    has(&page(&db, now, "things", None), &["AP-HALLWAY-2", "Floor 2, hallway", "Offline", "AP-LOBBY"]);
    has(&page(&db, now, "thing", Some(one(&db, "SELECT id FROM connect_thing WHERE name='AP-GARDEN'"))), &["Serial number AP9"]);
    has(&page(&db, now, "thing", Some(one(&db, "SELECT id FROM connect_thing WHERE name='AP-LOBBY'"))), &["Wi-Fi clients 23"]);
    has(&page(&db, now, "thing", Some(one(&db, "SELECT id FROM connect_thing WHERE name='FW'"))), &["SAMPLE-FW", "To branch", "Not connected"]);
    // A tunnel that sleeps is no alarm.
    assert_eq!(todo(&db, now), "All says that 2 devices are offline ; ");

    // Nobody knows how the access points of a silent controller are; the controller is what is missed.
    all[0].mute.store(true, Ordering::Relaxed);
    all[1].mute.store(true, Ordering::Relaxed);
    let now = now + 6 * MINUTE;
    round(&mut db, now, true).unwrap();
    let silent = "AP-GARDEN ap unknown, AP-HALLWAY-2 ap unknown, AP-LOBBY ap unknown, FW gateway off, IAP ap on, IAP-B ap on, WLAN controller off";
    assert_eq!(one::<String>(&db, states), silent);
    all[0].mute.store(false, Ordering::Relaxed);
    all[1].mute.store(false, Ordering::Relaxed);
    let now = now + 6 * MINUTE;
    round(&mut db, now, true).unwrap();
    assert_eq!(one::<String>(&db, states), calm);
}

#[test]
fn a_switch_tells_who_is_at_the_other_end_of_its_cables() {
    let mut says = device(
        9,
        "SW-CORE",
        &[
            ("2.1.31.1.1.1.1.7", T("Gi1/0/7")),
            ("4.1.9.9.23.1.2.1.1.3.7.1", N(1)),
            ("4.1.9.9.23.1.2.1.1.6.7.1", T("PHONE-7")),
            ("4.1.9.9.23.1.2.1.1.7.7.1", T("Port 1")),
        ],
    );
    let mut lldp = |more: &[u64], body: Vec<u8>| says.insert([&[1, 0, 8802, 1, 1, 2, 1][..], more].concat(), body);
    let text = |t: &str| tlv(4, t.as_bytes());
    lldp(&[3, 1, 0], int(2, 4));
    lldp(&[3, 2, 0], tlv(4, &[2, 0, 0, 0, 0, 1]));
    lldp(&[3, 7, 1, 2, 24], int(2, 5));
    lldp(&[3, 7, 1, 3, 24], text("Gi1/0/24"));
    lldp(&[4, 1, 1, 4, 0, 24, 1], int(2, 4));
    lldp(&[4, 1, 1, 5, 0, 24, 1], tlv(4, &[2, 0, 0, 0, 0, 0xfe]));
    lldp(&[4, 1, 1, 6, 0, 24, 1], int(2, 3));
    lldp(&[4, 1, 1, 7, 0, 24, 1], tlv(4, &[2, 0, 0, 0, 0, 0xff]));
    lldp(&[4, 1, 1, 8, 0, 24, 1], text("uplink"));
    lldp(&[4, 1, 1, 9, 0, 24, 1], text("sw-2.example.org"));
    lldp(&[4, 2, 1, 3, 0, 24, 1, 1, 4, 192, 0, 2, 3], int(2, 2));
    let it = Agent::start("sample-word", says);
    let (mut db, now) = (for_test(&[MODULE]), 1_800_000_000_000);
    save(&db, now, "snmp", &format!("127.0.0.1:{}", it.port));
    round(&mut db, now, true).unwrap();
    let told: Vec<_> = crate::cables(&db).unwrap().into_iter().map(|c| (c.from.name, c.from.port, c.to.name, c.to.address, c.to.port, c.by)).collect();
    let want = |a: [&str; 6]| a.map(String::from).into();
    assert_eq!(
        told,
        [want(["SW-CORE", "Gi1/0/24", "sw-2.example.org", "192.0.2.3", "uplink", "LLDP"]), want(["SW-CORE", "Gi1/0/7", "PHONE-7", "", "Port 1", "CDP"])]
    );
    assert_eq!(one::<String>(&db, "SELECT json_extract(detail,'$.mac') FROM connect_thing"), "02:00:00:00:00:01");
}

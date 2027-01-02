//! What devices say about themselves becomes a fault, once, and ends.

use super::*;
use crate::{EVERY, Seen, State, Thing, worry};

fn printer(notes: Value) -> Thing {
    Thing {
        key: "p1".into(),
        name: "PRN-1".into(),
        kind: "printer",
        address: "192.0.2.9".into(),
        state: State::On,
        detail: Some(json!({"notes": notes})),
        ..Thing::default()
    }
}

fn point(name: &str, state: State) -> Thing {
    Thing { key: name.into(), name: name.into(), kind: "ap", state, detail: Some(json!({"notes": []})), ..Thing::default() }
}

fn events(db: &Connection) -> Vec<(String, Value)> {
    let mut all = db.prepare("SELECT kind,data FROM base_event ORDER BY id").unwrap();
    all.query_map([], |r| Ok((r.get::<_, String>(0)?, base::serde_json::from_str(&r.get::<_, String>(1)?).unwrap()))).unwrap().map(Result::unwrap).collect()
}

#[test]
fn a_device_that_says_it_has_a_fault_opens_one_and_ends_it() {
    let mut db = for_test(&[MODULE]);
    db.execute_batch("INSERT INTO base_site(id,name) VALUES(1,'S'); INSERT INTO base_zone(id,site,name) VALUES(1,1,'Z'); INSERT INTO base_asset(id,zone,name,address,created) VALUES(7,1,'PRN-1','192.0.2.9',0);")
        .unwrap();
    let mut read = |now: i64, things: Vec<Thing>| {
        crate::pretend(&mut db, now, "snmp2", "Printers", "192.0.2.9", Seen { things, ..Seen::default() }).unwrap();
        worry::follow(&db, now, 1).unwrap();
        (events(&db), crate::needs_a_look(&db, now).unwrap())
    };
    let cover = json!([{"what": "door_open", "name": "", "n": null, "bad": true}]);
    let low = json!([{"what": "supply_low", "name": "Black", "n": 9, "bad": false}]);
    let t = 1_000_000_000;
    // Only low: the map shows it, nobody is called.
    let (all, look) = read(t, vec![printer(low)]);
    assert_eq!((all.len(), look), (0, vec![7]));
    // An open cover calls only when the next reading still sees it.
    assert!(read(t + EVERY, vec![printer(cover.clone())]).0.is_empty());
    let (all, _) = read(t + 2 * EVERY, vec![printer(cover.clone())]);
    assert_eq!((all.len(), all[0].0.as_str(), &all[0].1["what"][1], &all[0].1["assets"]), (1, "fault.began", &json!("PRN-1: Cover open"), &json!([7])));
    assert_eq!(read(t + 3 * EVERY, vec![printer(cover)]).0.len(), 1);
    let (all, look) = read(t + 4 * EVERY, vec![printer(json!([]))]);
    assert_eq!((all.len(), all[1].0.as_str(), look.len()), (2, "fault.ended", 0));
}

#[test]
fn access_points_that_are_gone_are_one_fault_and_smoke_does_not_wait() {
    let mut db = for_test(&[MODULE]);
    let t = 1_000_000_000;
    let mut read = |now: i64, things: Vec<Thing>| {
        crate::pretend(&mut db, now, "omada", "Controller", "https://192.0.2.1", Seen { things, ..Seen::default() }).unwrap();
        worry::follow(&db, now, 1).unwrap();
        events(&db)
    };
    let gone = || vec![point("AP-1", State::Off), point("AP-2", State::Off), point("AP-3", State::On)];
    assert!(read(t, gone()).is_empty());
    let all = read(t + EVERY, gone());
    assert_eq!((all.len(), &all[0].1["what"][1]), (1, &json!("2 devices are offline at Controller: AP-1, AP-2")));
    let mut smoke = printer(json!([{"what": "smoke", "name": "", "n": null, "bad": true}]));
    (smoke.name, smoke.kind, smoke.address) = ("Hall".into(), "sensor", String::new());
    let all = read(t + 2 * EVERY, vec![point("AP-1", State::On), point("AP-2", State::On), smoke]);
    assert_eq!(all.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), ["fault.began", "fault.ended", "fault.began"]);
    assert_eq!(all[2].1["major"], true);
    worry::forget(&db, t + 3 * EVERY, 1).unwrap();
    assert_eq!(events(&db).last().unwrap().1["aside"], 1);
}

/// Who got which message, in order: kind, level and subject.
fn messages(db: &mut Connection, now: i64) -> Vec<(String, i64, String)> {
    let read = alert::MODULE.jobs.iter().find(|j| j.name == "alert.read").unwrap();
    let base::job::Work::Short(read) = read.work else { panic!("alert.read is short") };
    read(db, now).unwrap();
    let mut all = db.prepare("SELECT kind,level,subject FROM alert_message ORDER BY id").unwrap();
    all.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect()
}

fn with_way() -> Connection {
    let db = for_test(&[MODULE, alert::MODULE]);
    db.execute_batch("INSERT INTO alert_way(kind,name,lang,shown,config,only_major,names,since,wait) VALUES('mail','IT','vi','',x'00',0,0,0,0);").unwrap();
    db
}

fn device(name: &str, kind: &'static str, notes: Value) -> Thing {
    Thing { key: name.into(), name: name.into(), kind, state: State::On, detail: Some(json!({"notes": notes})), ..Thing::default() }
}

/// One reading of the device, then what was sent until then.
fn step(db: &mut Connection, now: i64, thing: Thing) -> Vec<(String, i64, String)> {
    crate::pretend(db, now, "snmp2", "Devices", "192.0.2.9", Seen { things: vec![thing], ..Seen::default() }).unwrap();
    worry::follow(db, now, 1).unwrap();
    messages(db, now + MINUTE)
}

#[test]
fn a_ups_with_an_open_fault_that_loses_power_is_told_once_more_as_major() {
    let mut db = with_way();
    let t = 1_000_000_000;
    let test = json!({"what": "battery_test", "name": "", "n": null, "bad": true});
    let power = |left: i64| json!({"what": "on_battery", "name": "", "n": left, "bad": true});
    let low = json!({"what": "battery_low", "name": "", "n": 20, "bad": true});
    let mut read = |n: i64, notes: Value| step(&mut db, t + n * EVERY, device("UPS-1", "ups", notes));
    read(0, json!([test]));
    let all = read(1, json!([test]));
    assert_eq!(all, [("began".into(), 3, "UPS-1: Tự kiểm tra pin không đạt".into())]);
    // At the first reading, and the new trouble stands in front.
    let all = read(2, json!([test, power(12)]));
    assert_eq!((all.len(), &all[1]), (2, &("major".into(), 2, "UPS-1: Đang chạy bằng pin, còn 12 phút, Tự kiểm tra pin không đạt".into())));
    // Fewer minutes, power that comes and goes: the same kind is not told again.
    assert_eq!(read(3, json!([test, power(7)])).len(), 2);
    assert_eq!(read(4, json!([test])).len(), 2);
    assert_eq!(read(5, json!([test, power(9)])).len(), 2);
    // One more kind, not urgent: the second reading tells it, once, also in a fault that is major already.
    assert_eq!(read(6, json!([test, power(6), low])).len(), 2);
    let all = read(7, json!([test, power(5), low]));
    assert_eq!((all.len(), all[2].0.as_str(), all[2].1), (3, "more", 2));
    assert!(all[2].2.starts_with("UPS-1: Pin yếu, "), "{}", all[2].2);
    assert_eq!(read(8, json!([test, power(4), low])).len(), 3);
    // Once it is over, everything is new again.
    assert_eq!(read(9, json!([])).last().unwrap().0, "ended");
    assert_eq!(read(10, json!([power(30)])).last().unwrap().0, "major");
}

#[test]
fn the_second_failed_disk_of_a_storage_is_major() {
    let mut db = with_way();
    let t = 1_000_000_000;
    let disk = |n: i64| json!({"what": "part", "name": format!("Disk {n}"), "n": null, "bad": true, "part": "disk"});
    let fan = json!({"what": "part", "name": "Fan", "n": null, "bad": true, "part": "fan"});
    let mut read = |n: i64, notes: Value| step(&mut db, t + n * EVERY, device("NAS-1", "storage", notes));
    read(0, json!([disk(1)]));
    assert_eq!(read(1, json!([disk(1)])).len(), 1);
    // A fan is another kind, but not major.
    read(2, json!([disk(1), fan]));
    let all = read(3, json!([disk(1), fan]));
    assert_eq!((all.len(), all[1].0.as_str(), all[1].1), (2, "more", 3));
    assert_eq!(read(4, json!([disk(1), disk(2), fan])).len(), 2);
    let all = read(5, json!([disk(1), disk(2), fan]));
    assert_eq!((all.len(), &all[2]), (3, &("major".into(), 2, "NAS-1: Disk 2 có lỗi, Disk 1 có lỗi, Fan có lỗi".into())));
    assert_eq!(read(6, json!([disk(1), disk(2), fan])).len(), 3);
}

#[test]
fn access_points_that_are_lost_later_are_told_with_their_number() {
    let mut db = with_way();
    let t = 1_000_000_000;
    let mut read = |n: i64, lost: &[i64]| {
        let now = t + n * EVERY;
        let things = (1..=8).map(|i| point(&format!("AP-{i}"), if lost.contains(&i) { State::Off } else { State::On })).collect();
        crate::pretend(&mut db, now, "omada", "Controller", "https://192.0.2.1", Seen { things, ..Seen::default() }).unwrap();
        worry::follow(&db, now, 1).unwrap();
        // As if the fault was opened by the version before, which kept no names.
        if n == 1 {
            db.execute("UPDATE connect_worry SET kinds='{}'", []).unwrap();
        }
        messages(&mut db, now + MINUTE)
    };
    read(0, &[8]);
    assert_eq!(read(1, &[8]), [("began".into(), 3, "AP-8 mất kết nối với Controller".into())]);
    assert_eq!(read(2, &[8]).len(), 1);
    // One that is gone for one reading is no news; five more at the second reading are, once, and major.
    assert_eq!(read(3, &[7, 8]).len(), 1);
    assert_eq!(read(4, &[8]).len(), 1);
    assert_eq!(read(5, &[1, 2, 3, 4, 5, 8]).len(), 1);
    let all = read(6, &[1, 2, 3, 4, 5, 8]);
    assert_eq!((all.len(), &all[1]), (2, &("major".into(), 2, "6 thiết bị mất kết nối với Controller: AP-1, AP-2, AP-3, …".into())));
    assert_eq!(read(7, &[1, 2, 3, 4, 5, 8]).len(), 2);
    // One that came back for a while and is lost again is told again, in front.
    read(8, &[1, 8]);
    read(9, &[1, 8]);
    read(10, &[1, 3, 8]);
    let all = read(11, &[1, 3, 8]);
    assert_eq!((all.len(), &all[2].2), (3, &"3 thiết bị mất kết nối với Controller: AP-3, AP-1, AP-8".to_string()));
}

#[test]
fn what_is_major_is_told_again_when_it_was_gone_for_two_readings_and_comes_back() {
    let mut db = with_way();
    let t = 1_000_000_000;
    let test = json!({"what": "battery_test", "name": "", "n": null, "bad": true});
    let power = json!({"what": "on_battery", "name": "", "n": null, "bad": true});
    let low = json!({"what": "battery_low", "name": "", "n": null, "bad": true});
    let mut read = |n: i64, notes: Value| step(&mut db, t + n * EVERY, device("UPS-1", "ups", notes));
    read(0, json!([test, low]));
    assert_eq!(read(1, json!([test, low])).len(), 1);
    assert_eq!(read(2, json!([test, low, power])).len(), 2);
    // Gone for one reading each time: flapping, however often.
    for n in [3, 5, 7, 9] {
        assert_eq!(read(n, json!([test])).len(), 2);
        assert_eq!(read(n + 1, json!([test, power])).len(), 2);
    }
    // Gone for two readings: the second power loss is told at once, and once.
    assert_eq!(read(11, json!([test])).len(), 2);
    assert_eq!(read(12, json!([test])).len(), 2);
    let all = read(13, json!([test, power]));
    assert_eq!((all.len(), &all[2]), (3, &("more".into(), 2, "UPS-1: Đang chạy bằng pin, Tự kiểm tra pin không đạt".into())));
    assert_eq!(read(14, json!([test, power])).len(), 3);
    // What is not major stays told, however long it was gone.
    read(15, json!([test, power, low]));
    assert_eq!(read(16, json!([test, power, low])).len(), 3);
}

#[test]
fn a_failed_disk_that_was_gone_and_comes_back_is_told_again() {
    let mut db = with_way();
    let t = 1_000_000_000;
    let part = |name: &str, part: &str| json!({"what": "part", "name": name, "n": null, "bad": true, "part": part});
    let (one, two, fan) = (part("Disk 1", "disk"), part("Disk 2", "disk"), part("Fan", "fan"));
    let mut read = |n: i64, notes: Value| step(&mut db, t + n * EVERY, device("NAS-1", "storage", notes));
    read(0, json!([one, fan]));
    assert_eq!(read(1, json!([one, fan])).len(), 1);
    // One disk, not major, but a disk: at its second reading, as at the beginning.
    read(2, json!([fan]));
    read(3, json!([fan]));
    assert_eq!(read(4, json!([one, fan])).len(), 1);
    let all = read(5, json!([one, fan]));
    assert_eq!((all.len(), &all[1]), (2, &("more".into(), 3, "NAS-1: Disk 1 có lỗi, Fan có lỗi".into())));
    // The second disk fails, goes and comes back: each time one message, and a fan that returns says nothing.
    read(6, json!([one, two]));
    assert_eq!(read(7, json!([one, two])).len(), 3);
    read(8, json!([one]));
    read(9, json!([one]));
    read(10, json!([one, two, fan]));
    let all = read(11, json!([one, two, fan]));
    assert_eq!((all.len(), all[3].0.as_str(), all[3].1), (4, "more", 2));
    assert!(all[3].2.starts_with("NAS-1: Disk 2 có lỗi, "), "{}", all[3].2);
    assert_eq!(read(12, json!([one, two, fan])).len(), 4);
}

#[test]
fn a_fault_that_was_open_before_the_update_only_tells_what_is_major() {
    let mut db = with_way();
    let t = 1_000_000_000;
    let test = json!({"what": "battery_test", "name": "", "n": null, "bad": true});
    let power = json!({"what": "on_battery", "name": "", "n": null, "bad": true});
    step(&mut db, t, device("UPS-1", "ups", json!([test])));
    assert_eq!(step(&mut db, t + EVERY, device("UPS-1", "ups", json!([test]))).len(), 1);
    db.execute("UPDATE connect_worry SET kinds=NULL", []).unwrap();
    assert_eq!(step(&mut db, t + 2 * EVERY, device("UPS-1", "ups", json!([test]))).len(), 1);
    db.execute("UPDATE connect_worry SET kinds=NULL", []).unwrap();
    assert_eq!(step(&mut db, t + 3 * EVERY, device("UPS-1", "ups", json!([test, power]))).last().unwrap().0, "major");
    // One that was told as major already is not told again, and what cannot be read is as if it was not kept.
    db.execute("UPDATE connect_worry SET kinds='?'", []).unwrap();
    assert_eq!(step(&mut db, t + 4 * EVERY, device("UPS-1", "ups", json!([test, power]))).len(), 2);
}

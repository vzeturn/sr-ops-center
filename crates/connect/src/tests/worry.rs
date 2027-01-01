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

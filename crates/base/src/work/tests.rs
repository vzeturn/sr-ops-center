use super::*;
use crate::{Ctx, HOUR, desk::Fields, text::Lang};

fn at(t: &str) -> i64 {
    text::parse_local(t).unwrap()
}

/// A database with one device.
fn one_device() -> (Connection, i64) {
    let db = db::for_test(&[]);
    let zone = crate::asset::site(&db, "A").and_then(|s| crate::asset::zone(&db, s, "B")).unwrap();
    let asset = crate::asset::add(&db, 0, zone, "SW-1", "192.0.2.1").unwrap();
    (db, asset)
}

fn second_person_on(db: &Connection) {
    db::set(db, SECOND_PERSON, "on").unwrap();
}

/// What the device page and the measuring see.
fn quiet(db: &Connection, asset: i64) -> (Option<i64>, Option<i64>) {
    db.query_row("SELECT maint_from,maint_until FROM base_asset WHERE id=?1", [asset], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
}

fn one_of(db: &Connection, id: i64) -> Work {
    load(db, "w.id=?1", [id]).unwrap().pop().unwrap()
}

/// Calls an act as this person, the way a browser or a hand-made request would.
fn act(db: &Connection, now: i64, person: (&str, Way), sent: &[(&str, &str)], run: fn(&Visit) -> Result<Done>) -> Result<Done> {
    let sent = Fields(sent.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect());
    let who = Who { name: person.0.into(), role: Role::Admin, way: person.1 };
    run(&Visit {
        c: Ctx { db, now, lang: Lang::En },
        who: &who,
        me: None,
        id: None,
        sent: &sent,
        found: &Ok(None),
        site: "",
        demo: crate::demo::Demo::Off,
        modules: &[],
        every: &[],
    })
}

const AN: (&str, Way) = ("HOTEL\\an", Way::Windows);
const BINH: (&str, Way) = ("HOTEL\\binh", Way::Windows);

fn answer(db: &Connection, now: i64, person: (&str, Way), id: i64, run: fn(&Visit) -> Result<Done>) -> bool {
    let (id_text, rev) = (id.to_string(), one_of(db, id).rev.to_string());
    act(db, now, person, &[("id", &id_text), ("rev", &rev)], run).is_ok()
}

fn plan(asset: i64, from: &str, until: &str) -> Plan {
    Plan { title: "Firmware".into(), from: at(from), until: at(until), devices: BTreeSet::from([asset]), ..Plan::default() }
}

const NOW: &str = "2027-01-04T08:00";

#[test]
fn what_comes_again_is_planned_anew_and_missed_times_are_left_out() {
    let (db, asset) = one_device();
    let (from, until) = (at("2027-01-04T22:00"), at("2027-01-04T23:00"));
    db.execute("INSERT INTO base_work(id,title,began,until,by,made,every) VALUES(1,'Backup',?1,?2,'x',0,'week')", [from, until]).unwrap();
    db.execute("INSERT INTO base_work_asset(work,asset) VALUES(1,?1)", [asset]).unwrap();
    let next = || load(&db, "w.state=0 ORDER BY w.id DESC", []).unwrap().iter().map(|w| (w.began, w.until, w.devices)).collect::<Vec<_>>();
    give(&db, from).unwrap();
    assert_eq!(next(), [(at("2027-01-11T22:00"), at("2027-01-11T23:00"), 1)]);
    // The service stood still for two weeks.
    give(&db, at("2027-01-26T08:00")).unwrap();
    assert_eq!(next(), [(at("2027-02-01T22:00"), at("2027-02-01T23:00"), 1)]);
}

#[test]
fn without_a_second_person_a_plan_holds_as_before() {
    let (db, asset) = one_device();
    let p = plan(asset, "2027-01-04T08:00", "2027-01-04T10:00");
    let id = write(&db, at(NOW), AN.0, &p).unwrap();
    assert_eq!(one_of(&db, id).ok, APPROVED);
    assert_eq!(quiet(&db, asset), (Some(p.from), Some(p.until)));
}

#[test]
fn nothing_is_quiet_before_another_person_approved_it() {
    let (db, asset) = one_device();
    second_person_on(&db);
    let p = plan(asset, "2027-01-04T09:00", "2027-01-04T10:00");
    let id = write(&db, at(NOW), AN.0, &p).unwrap();
    give(&db, at("2027-01-04T09:30")).unwrap();
    assert_eq!(quiet(&db, asset), (None, None), "asked only: alarms come");
    assert!(answer(&db, at("2027-01-04T09:30"), BINH, id, approve));
    // A late approval does not hide what happened before it.
    assert_eq!(quiet(&db, asset), (Some(at("2027-01-04T09:30")), Some(p.until)), "and alarms come again after the end");
    let log: i64 = db.query_row("SELECT COUNT(*) FROM base_audit WHERE action IN ('work.plan','work.approve')", [], |r| r.get(0)).unwrap();
    assert_eq!(log, 2);
}

#[test]
fn nobody_approves_their_own_plan_not_even_by_a_direct_call() {
    let (db, asset) = one_device();
    second_person_on(&db);
    let now = at(NOW);
    let p = plan(asset, "2027-01-04T09:00", "2027-01-04T10:00");
    let id = write(&db, now, AN.0, &p).unwrap();
    for person in [AN, ("hotel\\AN", Way::Windows), ("Emergency key", Way::Emergency), ("HOTEL\\binh", Way::Setup)] {
        assert!(!answer(&db, now, person, id, approve), "{}", person.0);
    }
    // Whoever changed it last cannot either, and the asker still cannot.
    write(&db, now, BINH.0, &Plan { id: Some(id), title: "Firmware, floor 2".into(), ..p.clone() }).unwrap();
    assert!(!answer(&db, now, BINH, id, approve));
    assert!(!answer(&db, now, AN, id, approve));
    // A page that was read before a change is no answer to the plan as it is now.
    let stale = act(&db, now, ("HOTEL\\chi", Way::Windows), &[("id", &id.to_string()), ("rev", "0")], approve);
    assert!(stale.is_err());
    assert_eq!(one_of(&db, id).ok, ASKED);
    assert!(answer(&db, now, ("HOTEL\\chi", Way::Windows), id, approve));
    assert!(!answer(&db, now, ("HOTEL\\dung", Way::Windows), id, reject), "answered once");
}

#[test]
fn a_new_time_or_other_devices_ask_again_other_words_do_not() {
    let (db, asset) = one_device();
    let zone: i64 = db.query_row("SELECT zone FROM base_asset WHERE id=?1", [asset], |r| r.get(0)).unwrap();
    let other = crate::asset::add(&db, 0, zone, "SW-2", "192.0.2.2").unwrap();
    second_person_on(&db);
    let now = at(NOW);
    let p = plan(asset, "2027-01-05T09:00", "2027-01-05T10:00");
    let id = write(&db, now, AN.0, &p).unwrap();
    let changed = |change: Plan| {
        assert!(answer(&db, now, ("HOTEL\\chi", Way::Windows), id, approve) || one_of(&db, id).ok == APPROVED);
        write(&db, now, AN.0, &Plan { id: Some(id), ..change }).unwrap();
        one_of(&db, id).ok
    };
    assert_eq!(changed(Plan { why: "Old firmware".into(), ..p.clone() }), APPROVED);
    assert_eq!(changed(Plan { until: at("2027-01-05T11:00"), ..p.clone() }), ASKED);
    assert_eq!(changed(Plan { devices: BTreeSet::from([asset, other]), ..p.clone() }), ASKED);
    assert_eq!(changed(Plan { every: "day".into(), devices: BTreeSet::from([asset, other]), ..p.clone() }), ASKED);
}

#[test]
fn a_series_keeps_its_answer_and_an_unanswered_one_asks_for_its_next_time() {
    let (db, asset) = one_device();
    second_person_on(&db);
    let now = at(NOW);
    let weekly = Plan { every: "week".into(), ..plan(asset, "2027-01-04T09:00", "2027-01-04T10:00") };
    let id = write(&db, now, AN.0, &weekly).unwrap();
    // Nobody answered in time: the same plan waits for next week.
    give(&db, at("2027-01-05T08:00")).unwrap();
    let moved = one_of(&db, id);
    assert_eq!((moved.began, moved.ok, moved.state), (at("2027-01-11T09:00"), ASKED, PLANNED));
    assert!(answer(&db, at("2027-01-05T08:00"), BINH, id, approve));
    give(&db, at("2027-01-11T09:00")).unwrap();
    let next = load(&db, "w.state=0", []).unwrap().pop().unwrap();
    assert_eq!((next.began, next.ok, next.answered_by.as_deref()), (at("2027-01-18T09:00"), APPROVED, Some(BINH.0)));
}

#[test]
fn a_refused_plan_never_holds_and_never_comes_again() {
    let (db, asset) = one_device();
    second_person_on(&db);
    let weekly = Plan { every: "week".into(), ..plan(asset, "2027-01-04T09:00", "2027-01-04T10:00") };
    let id = write(&db, at(NOW), AN.0, &weekly).unwrap();
    assert!(answer(&db, at(NOW), BINH, id, reject));
    give(&db, at("2027-01-18T09:30")).unwrap();
    assert_eq!(quiet(&db, asset), (None, None));
    assert_eq!(load(&db, "1", []).unwrap().len(), 1);
}

#[test]
fn a_plan_that_was_never_approved_is_called_off_not_over() {
    let (db, asset) = one_device();
    second_person_on(&db);
    let id = write(&db, at(NOW), AN.0, &plan(asset, "2027-01-04T08:00", "2027-01-04T10:00")).unwrap();
    act(&db, at("2027-01-04T09:00"), AN, &[("id", &id.to_string())], end).unwrap();
    assert_eq!(one_of(&db, id).state, CALLED_OFF);
    assert_eq!(quiet(&db, asset), (None, None));
}

#[test]
fn an_unreadable_setting_counts_as_on() {
    let (db, _) = one_device();
    assert!(!second_person(&db).unwrap());
    db::set(&db, SECOND_PERSON, "ON ").unwrap();
    assert!(second_person(&db).unwrap());
    assert!(act(&db, at(NOW), ("Emergency key", Way::Emergency), &[("title", "x")], save).is_err());
}

#[test]
fn what_is_behind_a_device_clashes_with_it() {
    // 2 stands behind 1, 3 behind 2, 4 alone.
    let behind = [(2, 1), (3, 2)].into();
    let clash = |a: &[i64], b: &[i64], from| calendar::clash((0, HOUR, a), (from, from + HOUR, b), &behind);
    assert!(clash(&[1], &[1], 0));
    assert!(clash(&[3], &[1], 0) && clash(&[1], &[3], 0));
    assert!(!clash(&[3], &[4], 0));
    assert!(!clash(&[1], &[1], HOUR), "one after the other is no clash");
}

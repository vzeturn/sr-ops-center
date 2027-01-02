//! Who is on duty, and whom a fault reaches because of it.

use super::*;
use crate::duty::{EVERY_DAY, Roster, Rota, State, Swap, days, days_text, told, who};
use base::{db::for_test, text};

const NOW: i64 = 1_800_000_000_000;

/// 4 January 2027 is a Monday.
fn t(text: &str) -> i64 {
    text::parse_local(text).unwrap()
}

fn rota(people: &[i64]) -> Rota {
    Rota { name: "IT".into(), people: people.to_vec(), first: "2027-01-04".into(), ..Rota::default() }
}

#[test]
fn the_turn_passes_on_at_the_hour_of_change_and_an_exception_replaces_one() {
    let mut roster = Roster { rotas: vec![(1, rota(&[1, 2]))], swaps: vec![] };
    for (at, on) in [
        ("2027-01-03T12:00", vec![]),
        ("2027-01-04T07:59", vec![]),
        ("2027-01-04T08:00", vec![1]),
        ("2027-01-11T07:59", vec![1]),
        ("2027-01-11T08:00", vec![2]),
        ("2027-01-18T08:00", vec![1]),
    ] {
        assert_eq!(who(&roster, t(at)), on, "{at}");
    }
    let (from, until) = (t("2027-01-05T00:00"), t("2027-01-06T00:00"));
    roster.swaps.push(Swap { id: 1, from, until, person: 3, instead: 1, note: String::new() });
    // Whoever is not on duty then is not replaced.
    roster.swaps.push(Swap { id: 2, from, until, person: 4, instead: 2, note: String::new() });
    assert_eq!(who(&roster, from - 1), [1]);
    assert_eq!(who(&roster, from), [3]);
    assert_eq!(who(&roster, until), [1]);
}

#[test]
fn two_who_change_with_each_other_both_have_duty_and_who_stands_in_can_be_replaced() {
    let at = t("2027-01-05T12:00");
    let swap = |person, instead| Swap { id: 1, from: at, until: at + MINUTE, person, instead, note: String::new() };
    for (swaps, on) in [
        (vec![swap(2, 1), swap(1, 2)], vec![2, 1]),
        (vec![swap(2, 1)], vec![2]),
        (vec![swap(3, 1), swap(4, 3)], vec![4, 2]),
        (vec![swap(2, 1), swap(3, 2)], vec![3]),
    ] {
        let roster = Roster { rotas: vec![(1, rota(&[1])), (2, rota(&[2]))], swaps };
        assert_eq!(who(&roster, at), on);
    }
}

#[test]
fn a_gap_and_an_empty_or_broken_rotation_leave_nobody() {
    let office = Rota { days: days("2-6").unwrap(), begin: 8 * 60, finish: 18 * 60, ..rota(&[1]) };
    let roster = Roster { rotas: vec![(1, office)], swaps: vec![] };
    assert_eq!(who(&roster, t("2027-01-05T09:00")), [1]);
    assert_eq!(who(&roster, t("2027-01-05T18:00")), Vec::<i64>::new(), "after work");
    assert_eq!(who(&roster, t("2027-01-09T09:00")), Vec::<i64>::new(), "on Saturday");
    for broken in [rota(&[]), Rota { first: "soon".into(), ..rota(&[1]) }, Rota { last: "2027-01-04".into(), ..rota(&[1]) }] {
        assert!(who(&Roster { rotas: vec![(1, broken)], swaps: vec![] }, t("2027-01-06T09:00")).is_empty());
    }
    // A night over midnight belongs to the day on which it begins or ends, as the time says.
    let night = Roster { rotas: vec![(1, Rota { begin: 18 * 60, finish: 8 * 60, ..rota(&[1]) })], swaps: vec![] };
    assert_eq!(who(&night, t("2027-01-05T23:00")), [1]);
    assert_eq!(who(&night, t("2027-01-06T03:00")), [1]);
    assert!(who(&night, t("2027-01-06T12:00")).is_empty());
    assert_eq!((days(""), days("7,CN").map(days_text), days("8")), (Some(EVERY_DAY), Some("7,CN".into()), None));
}

#[test]
fn nobody_who_can_be_reached_is_never_the_answer() {
    assert_eq!(told(&[1], &[1, 2], &[1, 2]), [1]);
    assert_eq!(told(&[], &[1, 2], &[1, 2, 3]), [1, 2], "a gap");
    assert_eq!(told(&[1], &[1, 2], &[2]), [2], "on duty without a way");
    assert_eq!(told(&[], &[1], &[3]), [3], "nobody of the rotations can be reached");
}

fn person(db: &Connection, name: &str) -> i64 {
    save_person(db, NOW, "an", None, name, "", "").unwrap()
}

fn way(db: &Connection, name: &str, again: i64, of: Option<i64>) {
    db.execute(
        "INSERT INTO alert_way(kind,name,lang,shown,config,only_major,names,since,wait,sites,untaken,again) VALUES('mail',?1,'en','',x'00',0,0,?2,0,'[]',0,?3)",
        params![name, NOW - MINUTE, again],
    )
    .unwrap();
    if of.is_some() {
        give_way(db, NOW, "an", name, of).unwrap();
    }
}

fn fault(db: &Connection) {
    let data = base::json!({"began": NOW, "place": "Floor 2", "major": false, "everything": false, "devices": 1, "assets": []});
    db::event(db, NOW, "fault.began", "a", &data).unwrap();
}

/// Who got which kind of message up to this minute.
fn said(db: &mut Connection, minute: i64) -> Vec<String> {
    job::events(db, "alert.events", on_event).unwrap();
    decide(db, NOW + minute * MINUTE).unwrap();
    let mut all = db.prepare("SELECT w.name||' '||m.kind FROM alert_message m JOIN alert_way w ON w.id=m.way ORDER BY m.id").unwrap();
    all.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

/// An and Binh take turns, so far so that it is always An here; the desk belongs to nobody.
fn two_and_a_desk(again: i64) -> (Connection, i64, i64) {
    let db = for_test(&[MODULE]);
    let (an, binh) = (person(&db, "An"), person(&db, "Bình"));
    let always = Rota { name: "IT".into(), people: vec![an, binh], every: 60, first: "2026-06-01".into(), ..Rota::default() };
    save_rota(&db, NOW, "an", None, &Rota { hour: 0, ..always }).unwrap();
    way(&db, "an", again, Some(an));
    way(&db, "binh", again, Some(binh));
    way(&db, "desk", 0, None);
    (db, an, binh)
}

#[test]
fn only_the_person_on_duty_hears_and_a_way_of_nobody_stays_as_it_was() {
    let (mut db, ..) = two_and_a_desk(0);
    fault(&db);
    assert_eq!(said(&mut db, 1), ["an began", "desk began"]);
}

#[test]
fn with_nobody_on_duty_or_no_way_to_the_one_on_duty_the_whole_roster_is_told() {
    let (mut db, ..) = two_and_a_desk(0);
    db.execute("UPDATE alert_rota SET last='2026-06-02'", []).unwrap();
    assert!(State::load(&db, NOW).unwrap().trouble().is_some(), "the pages say it");
    fault(&db);
    assert_eq!(said(&mut db, 1), ["an began", "binh began", "desk began"]);

    let (mut db, ..) = two_and_a_desk(0);
    db.execute("UPDATE alert_way SET active=0 WHERE name='an'", []).unwrap();
    assert!(State::load(&db, NOW).unwrap().trouble().is_some());
    fault(&db);
    assert_eq!(said(&mut db, 1), ["binh began", "desk began"]);
}

#[test]
fn a_fault_that_the_way_of_the_one_on_duty_does_not_tell_goes_to_the_roster() {
    let (an, both) = (["an", "desk"], ["binh", "desk"]);
    for (least, major, everything, heard) in [
        (EVERY, false, false, an),
        (ONLY_MAJOR, false, false, both),
        (ONLY_MAJOR, true, false, an),
        (ONLY_MAJOR, false, true, an),
        (ONLY_ALL, false, false, both),
        (ONLY_ALL, true, false, both),
        (ONLY_ALL, false, true, an),
        (NEVER, false, false, both),
        (NEVER, true, false, both),
        (NEVER, false, true, both),
    ] {
        let (mut db, ..) = two_and_a_desk(0);
        db.execute("UPDATE alert_way SET only_major=?1 WHERE name='an'", [least]).unwrap();
        let data = base::json!({"began": NOW, "place": "Floor 2", "major": major, "everything": everything, "devices": 1, "assets": []});
        db::event(&db, NOW, "fault.began", "a", &data).unwrap();
        let told: Vec<String> = said(&mut db, 1).iter().map(|m| m.split(' ').next().unwrap_or("").to_string()).collect();
        assert_eq!(told, heard, "{least} {major} {everything}");
        let state = State::load(&db, NOW).unwrap();
        assert_eq!(
            (state.partly().is_some(), state.trouble().is_some()),
            (matches!(least, ONLY_MAJOR | ONLY_ALL), least == NEVER),
            "the page says it: {least}"
        );
    }
}

#[test]
fn a_change_of_duty_in_an_open_fault_tells_the_new_one_and_the_end_reaches_both_once() {
    let (mut db, an, binh) = two_and_a_desk(10);
    fault(&db);
    assert_eq!(said(&mut db, 1), ["an began", "desk began"]);
    save_swap(&db, NOW, "an", binh, an, NOW + 5 * MINUTE, NOW + 600 * MINUTE, "").unwrap();
    assert_eq!(said(&mut db, 6), ["an began", "desk began", "binh began"]);
    assert_eq!(said(&mut db, 7).len(), 3, "no message twice");
    let after = said(&mut db, 30);
    assert_eq!(after[3..], ["binh again"], "reminders go to who is on duty now");
    db::event(&db, NOW + 31 * MINUTE, "fault.ended", "a", &base::json!({"ended": NOW + 31 * MINUTE, "back": 1, "aside": 0})).unwrap();
    let mut ends = said(&mut db, 32).split_off(4);
    ends.sort();
    assert_eq!(ends, ["an ended", "binh ended", "desk ended"]);
    assert_eq!(said(&mut db, 60).len(), 7);
}

#[test]
fn saved_twice_is_once_and_what_is_still_used_is_not_removed() {
    let (db, an, binh) = two_and_a_desk(0);
    assert_eq!(person(&db, "An"), an);
    let swap = |note| save_swap(&db, NOW, "an", binh, an, NOW, NOW + MINUTE, note).unwrap();
    assert_eq!(swap("a"), swap("b"));
    assert!(save_swap(&db, NOW, "an", binh, an, NOW + MINUTE, NOW, "").is_err(), "ends before it begins");
    assert!(save_swap(&db, NOW, "an", 999, an, NOW, NOW + MINUTE, "").is_err(), "unknown person");
    assert!(remove_person(&db, NOW, "an", an).is_err());
    assert!(save_rota(&db, NOW, "an", None, &rota(&[])).is_err());
    let audits: i64 = db.query_row("SELECT COUNT(*) FROM base_audit WHERE action LIKE 'duty.%'", [], |r| r.get(0)).unwrap();
    assert!(audits >= 7, "{audits}");
}

#[test]
fn the_calendar_file_names_who_is_on_duty() {
    let (db, ..) = two_and_a_desk(0);
    db.execute("UPDATE alert_person SET name='An; the, first' WHERE name='An'", []).unwrap();
    let file = crate::duty_desk::calendar(&State::load(&db, NOW).unwrap(), NOW);
    assert!(file.starts_with("BEGIN:VCALENDAR\r\n") && file.ends_with("END:VCALENDAR\r\n"), "{file}");
    assert!(file.contains("An\\; the\\, first") && file.contains("DTSTART:"), "{file}");
    assert!(file.lines().all(|l| l.len() <= 75), "{file}");
}

//! Who is told, when, and how often.

use super::*;
use base::db::for_test;

const NOW: i64 = 1_800_000_000_000;

fn way(db: &Connection, name: &str, wait: i64, untaken: bool, again: i64) {
    db.execute(
        "INSERT INTO alert_way(kind,name,lang,shown,config,only_major,names,since,wait,sites,untaken,again) VALUES('mail',?1,'en','',x'00',0,0,?2,?3,'[]',?4,?5)",
        params![name, NOW - MINUTE, wait, untaken, again],
    )
    .unwrap();
}

fn fault(db: &Connection, key: &str) {
    let data = base::json!({"began": NOW, "place": "Floor 2", "major": false, "everything": false, "devices": 1, "assets": []});
    db::event(db, NOW, "fault.began", key, &data).unwrap();
}

/// Who got which kind of message up to this minute, in order.
fn said(db: &mut Connection, minute: i64) -> Vec<(String, String)> {
    job::events(db, "alert.events", on_event).unwrap();
    decide(db, NOW + minute * MINUTE).unwrap();
    let mut all = db.prepare("SELECT w.name,m.kind FROM alert_message m JOIN alert_way w ON w.id=m.way ORDER BY m.id").unwrap();
    all.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
}

fn is(all: &[(String, String)], want: &[(&str, &str)]) {
    let all: Vec<(&str, &str)> = all.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    assert_eq!(all, want);
}

#[test]
fn the_next_step_is_told_and_reminded_until_somebody_takes_it() {
    let mut db = for_test(&[MODULE]);
    way(&db, "duty", 0, false, 10);
    way(&db, "head", 15, true, 0);
    fault(&db, "a");
    is(&said(&mut db, 1), &[("duty", "began")]);
    is(&said(&mut db, 10), &[("duty", "began")]);
    is(&said(&mut db, 11), &[("duty", "began"), ("duty", "again")]);
    let text: String = db.query_row("SELECT subject||' | '||body FROM alert_message ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(text.starts_with("Still open: Connection lost: Floor 2 | Nobody has taken it for 11 min"), "{text}");
    is(&said(&mut db, 15), &[("duty", "began"), ("duty", "again"), ("head", "began")]);
    db::event(&db, NOW + 16 * MINUTE, "incident.taken", "a", &base::json!({})).unwrap();
    assert_eq!(said(&mut db, 60).len(), 3);
}

#[test]
fn the_next_step_hears_nothing_of_what_was_taken_in_time_and_nobody_is_reminded_for_ever() {
    let mut db = for_test(&[MODULE]);
    way(&db, "head", 15, true, 0);
    fault(&db, "a");
    db::event(&db, NOW + MINUTE, "incident.taken", "a", &base::json!({})).unwrap();
    assert!(said(&mut db, 30).is_empty());
    way(&db, "duty", 0, false, 5);
    fault(&db, "b");
    for n in 0..40 {
        said(&mut db, 30 + n * 5);
    }
    let duty = said(&mut db, 300).iter().filter(|m| m.0 == "duty").count() as i64;
    // Both faults are open, and one of them was taken: it is told once.
    assert_eq!(duty, TIMES + 1);
}

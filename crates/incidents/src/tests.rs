use crate::{HIGH, LIMITS, LOW_KINDS, MODULE, NORMAL, URGENT, pages, parse_limits, read, take, tell};
use base::{Ctx, DAY, HOUR, Lang, MINUTE, db, json, rusqlite::Connection, wall::Tone};

const NOW: i64 = 1_798_430_400_000;

fn at(db: &Connection, now: i64) -> Ctx<'_> {
    Ctx { db, now, lang: Lang::Vi }
}

fn began(db: &Connection, id: i64, at: i64, major: bool, everything: bool) {
    db::event(
        db,
        at,
        "fault.began",
        &format!("fault:{id}"),
        &json!({"began": at, "place": "Kho, Tòa B", "major": major, "everything": everything, "devices": 3}),
    )
    .unwrap();
}

fn severity(db: &Connection, id: i64) -> i64 {
    db.query_row("SELECT severity FROM incidents_case WHERE ref=?1", [format!("fault:{id}")], |r| r.get(0)).unwrap()
}

#[test]
fn an_incident_follows_its_fault() {
    let mut db = db::for_test(&[MODULE]);
    began(&db, 1, NOW - HOUR, false, false);
    read(&mut db, NOW).unwrap();
    read(&mut db, NOW).unwrap();
    assert_eq!(severity(&db, 1), NORMAL);
    db::event(&db, NOW, "fault.major", "fault:1", &json!({"place": "Tòa B", "everything": false})).unwrap();
    read(&mut db, NOW).unwrap();
    assert_eq!(severity(&db, 1), HIGH);
    db::event(&db, NOW, "fault.major", "fault:1", &json!({"place": "Tòa B", "everything": true})).unwrap();
    db::event(&db, NOW, "fault.ended", "fault:1", &json!({"ended": NOW - MINUTE})).unwrap();
    read(&mut db, NOW).unwrap();
    assert_eq!(severity(&db, 1), URGENT);
    let ended: (i64, i64) = db.query_row("SELECT COUNT(*),MAX(ended) FROM incidents_case", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(ended, (1, NOW - MINUTE));
}

#[test]
fn faults_that_turn_out_to_be_one_count_once_and_keep_what_people_did() {
    let mut db = db::for_test(&[MODULE]);
    began(&db, 1, NOW - HOUR, false, false);
    began(&db, 2, NOW - 2 * HOUR, true, false);
    read(&mut db, NOW).unwrap();
    assert!(take(&db, NOW - 50 * MINUTE, "an", 2).unwrap());
    db::event(&db, NOW, "fault.joined", "fault:2", &json!({"into": "fault:1"})).unwrap();
    read(&mut db, NOW).unwrap();
    let one: (i64, i64, i64, String) = db
        .query_row("SELECT began,severity,taken,taken_by FROM incidents_case WHERE joined IS NULL", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap();
    assert_eq!(one, (NOW - 2 * HOUR, HIGH, NOW - 50 * MINUTE, "an".into()));
    assert_eq!(pages::response(&at(&db, NOW)).unwrap()[0].d["figs"][0]["n"], "1");
}

#[test]
fn a_fault_that_ended_by_a_pause_says_so() {
    let mut db = db::for_test(&[MODULE]);
    began(&db, 1, NOW - HOUR, false, false);
    began(&db, 2, NOW - HOUR, false, false);
    db::event(&db, NOW, "fault.ended", "fault:1", &json!({"ended": NOW, "aside": 2})).unwrap();
    db::event(&db, NOW, "fault.ended", "fault:2", &json!({"ended": NOW, "aside": 0})).unwrap();
    read(&mut db, NOW).unwrap();
    let all: Vec<(i64, String)> = db
        .prepare("SELECT incident,text FROM incidents_note WHERE kind='aside'")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(all, [(1, "2".into())]);
}

#[test]
fn events_of_an_unknown_fault_change_nothing() {
    let mut db = db::for_test(&[MODULE]);
    for (kind, data) in
        [("fault.ended", json!({"ended": NOW})), ("fault.major", json!({})), ("fault.joined", json!({"into": "fault:8"})), ("something.else", json!(null))]
    {
        db::event(&db, NOW, kind, "fault:9", &data).unwrap();
    }
    read(&mut db, NOW).unwrap();
    assert_eq!(pages::response(&at(&db, NOW)).unwrap()[0].tone, Tone::None);
    assert!(pages::steps(&at(&db, NOW), "fault:9").unwrap().is_empty());
}

#[test]
fn yellow_only_after_the_limit_of_its_severity() {
    let mut db = db::for_test(&[MODULE]);
    began(&db, 1, NOW, false, false);
    read(&mut db, NOW).unwrap();
    let page = |now| pages::response(&at(&db, now)).unwrap().remove(0);
    let limit = 1440 * MINUTE;
    assert_eq!((page(NOW + limit).tone, page(NOW + limit + 1).tone), (Tone::Ok, Tone::Warn));
    assert_eq!(page(NOW + limit + 25 * MINUTE).more, ["Mức thường, quá hạn 25\u{a0}phút."]);
    assert_eq!(page(NOW + HOUR).d["figs"][3]["n"], "–", "still open and still in time: nobody knows yet");
    let share = page(NOW + limit + 1).d["figs"][3].clone();
    assert_eq!((&share["n"], &share["of"]), (&json!("0"), &json!("1")), "an overdue incident of yesterday is not within the limit");
    assert_eq!(pages::today(&at(&db, NOW + limit + 1)).unwrap().tone, Tone::Warn);
    db::set(&db, LIMITS.0, "1:2,3:4,5:60").unwrap();
    assert_eq!(page(NOW + HOUR + 1).tone, Tone::Warn);
    db::set(&db, LIMITS.0, "nonsense").unwrap();
    assert_eq!(page(NOW + HOUR + 1).tone, Tone::Ok);
}

#[test]
fn the_day_is_counted_from_now_and_fills_every_hour_once() {
    let mut db = db::for_test(&[MODULE]);
    for (id, back) in [(1, 0), (2, DAY - 1), (3, DAY), (4, 2 * DAY - 1), (5, 2 * DAY)] {
        began(&db, id, NOW - back, false, false);
        db::event(&db, NOW, "fault.ended", &format!("fault:{id}"), &json!({"ended": NOW - back + 10 * MINUTE})).unwrap();
    }
    read(&mut db, NOW).unwrap();
    let d = pages::response(&at(&db, NOW)).unwrap().remove(0).d;
    let bars: Vec<i64> = d["bars"].as_array().unwrap().iter().map(|b| b[0].as_i64().unwrap()).collect();
    assert_eq!((bars.len(), bars[0], bars[23], bars.iter().sum::<i64>()), (24, 1, 1, 2));
    assert_eq!(d["figs"][0]["text"], "sự cố, hôm\u{a0}trước\u{a0}2");
    assert_eq!((&d["figs"][3]["n"], &d["figs"][3]["of"]), (&json!("2"), &json!("2")));
}

#[test]
fn steps_show_what_is_missing() {
    let mut db = db::for_test(&[MODULE]);
    began(&db, 1, NOW, true, false);
    read(&mut db, NOW).unwrap();
    let states = || pages::steps(&at(&db, NOW + HOUR), "fault:1").unwrap().iter().map(|s| s.state).collect::<Vec<_>>();
    assert_eq!(states(), ["now", "open"]);
    assert!(take(&db, NOW + MINUTE, "an", 1).unwrap());
    assert!(!take(&db, NOW + 2 * MINUTE, "bình", 1).unwrap(), "the first name stays");
    assert!(tell(&db, NOW + 3 * MINUTE, "an", 1).unwrap());
    assert_eq!(states(), ["done", "done"]);
    assert_eq!(db.query_row("SELECT COUNT(*) FROM base_audit", [], |r| r.get::<_, i64>(0)).unwrap(), 2);
}

#[test]
fn a_ticket_that_nobody_keeps_any_more_leaves_its_number() {
    let mut db = db::for_test(&[MODULE]);
    began(&db, 1, NOW, true, false);
    let seen = json!({"number": "INC1", "link": "https://sn.example/1", "state": "Closed", "who": "", "closed": true});
    db::event(&db, NOW, "ticket.seen", "fault:1", &seen).unwrap();
    read(&mut db, NOW).unwrap();
    let how = |db: &base::rusqlite::Connection| {
        db.query_row("SELECT ticket||' '||ticket_link||' '||ticket_closed FROM incidents_case", [], |r| r.get::<_, String>(0)).unwrap()
    };
    assert_eq!(how(&db), "INC1 https://sn.example/1 1");
    let asked = |db: &base::rusqlite::Connection| db.query_row("SELECT ticket_asked FROM incidents_case", [], |r| r.get::<_, Option<i64>>(0)).unwrap();
    db::event(&db, NOW, "ticket.unsure", "fault:1", &json!({})).unwrap();
    read(&mut db, NOW).unwrap();
    assert_eq!(asked(&db), None, "this one has a ticket");
    db::event(&db, NOW, "ticket.gone", "fault:1", &json!({})).unwrap();
    db::event(&db, NOW, "ticket.seen", "fault:1", &json!({"number": "INC2", "link": "https://sn.example/2"})).unwrap();
    read(&mut db, NOW).unwrap();
    assert_eq!(how(&db), "INC1  0", "now it is as if a person had typed it in");
}

#[test]
fn an_incident_of_minor_devices_only_is_of_the_lowest_level() {
    let mut db = db::for_test(&[MODULE]);
    db.execute_batch(
        "INSERT INTO base_site(id,name) VALUES(1,'A'); INSERT INTO base_zone(id,site,name) VALUES(1,1,'x');
         INSERT INTO base_asset(id,zone,name,address,kind,created) VALUES(1,1,'p1','10.0.0.1','Máy in',0),(2,1,'p2','10.0.0.2','máy in',0),(3,1,'s1','10.0.0.3','switch',0)",
    )
    .unwrap();
    db::set(&db, LOW_KINDS, " MÁY IN ; camera ").unwrap();
    let low = |db: &Connection, id: i64| {
        db.query_row("SELECT severity,low FROM incidents_case WHERE ref=?1", [format!("fault:{id}")], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
            .unwrap()
    };
    let new = |db: &Connection, id: i64, major: bool, assets: &[i64]| {
        db::event(db, NOW, "fault.began", &format!("fault:{id}"), &json!({"began": NOW, "place": "x", "major": major, "everything": false, "assets": assets}))
            .unwrap()
    };
    new(&db, 1, false, &[1, 2]);
    new(&db, 2, false, &[3]);
    new(&db, 3, true, &[1, 2]);
    read(&mut db, NOW).unwrap();
    assert_eq!([low(&db, 1), low(&db, 2), low(&db, 3)], [(NORMAL, 1), (NORMAL, 0), (HIGH, 0)], "a major fault is never low");
    // It becomes normal when a switch joins, and stays as a person said.
    db::event(&db, NOW, "fault.more", "fault:1", &json!({"assets": [3]})).unwrap();
    new(&db, 4, false, &[1]);
    read(&mut db, NOW).unwrap();
    assert_eq!(low(&db, 1), (NORMAL, 0));
    db.execute("UPDATE incidents_case SET low=0,level_by='An' WHERE ref='fault:4'", []).unwrap();
    db::event(&db, NOW, "fault.more", "fault:4", &json!({"assets": [2]})).unwrap();
    read(&mut db, NOW).unwrap();
    assert_eq!(low(&db, 4), (NORMAL, 0));
}

#[test]
fn three_limits_of_before_still_hold_for_the_fourth_level() {
    let four = parse_limits(LIMITS.1).unwrap();
    assert!(four.1[3] > four.1[2]);
    let three = parse_limits("15:240,30:480,240:1440").unwrap();
    assert_eq!((three.0[3], three.1[3]), (three.0[2], three.1[2]));
    for bad in ["", "1:2", "15:240,30:480", "15:240,30:480,240:1440,480:4320,1:1", "a:b,1:2,3:4"] {
        assert!(parse_limits(bad).is_none(), "{bad}");
    }
}

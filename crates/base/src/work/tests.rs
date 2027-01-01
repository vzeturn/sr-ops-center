use super::*;

#[test]
fn what_comes_again_is_planned_anew_and_missed_times_are_left_out() {
    let db = db::for_test(&[]);
    let zone = crate::asset::site(&db, "A").and_then(|s| crate::asset::zone(&db, s, "B")).unwrap();
    let asset = crate::asset::add(&db, 0, zone, "SW-1", "192.0.2.1").unwrap();
    let at = |t: &str| text::parse_local(t).unwrap();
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

use super::*;
use base::{HOUR, Value, json, rusqlite::types::FromSql};
use std::sync::Mutex;

pub const T: i64 = 1_800_000_000_000;

pub fn data() -> Connection {
    db::for_test(&[MODULE])
}

fn devices(db: &Connection, n: i64) {
    db.execute_batch("INSERT INTO base_site(id,name) VALUES(1,'A'); INSERT INTO base_zone(id,site,name) VALUES(1,1,'x')").unwrap();
    for i in 1..=n {
        db.execute("INSERT INTO base_asset(id,zone,name,address,created) VALUES(?1,1,'switch-'||?1,'10.0.0.'||?1,0)", [i]).unwrap();
    }
}

pub fn way(db: &Connection, name: &str, only_major: bool, names: bool) -> i64 {
    let c = secret::seal(&json!({"url": name}).to_string()).unwrap();
    db.execute(
        "INSERT INTO alert_way(kind,name,lang,shown,config,only_major,names,since) VALUES('webhook',?1,'en','',?2,?3,?4,?5)",
        params![name, c, only_major, names, T - 1],
    )
    .unwrap();
    db.last_insert_rowid()
}

pub fn tell(db: &Connection, at: i64, kind: &str, n: i64, data: Value) {
    db::event(db, at, kind, &format!("fault:{n}"), &data).unwrap();
}

pub fn began(db: &Connection, at: i64, n: i64, major: bool, assets: &[i64]) {
    tell(db, at, "fault.began", n, json!({"began": at, "place": format!("Room {n}"), "major": major, "everything": false, "assets": assets}));
}

fn say(db: &Connection, at: i64, way: i64, kind: &str, subject: &str, body: &str) -> Result<()> {
    queue(db, way, &Text { kind: kind.into(), subject: subject.into(), body: body.into(), at, level: 3, ..Text::default() })
}

pub fn one<R: FromSql>(db: &Connection, sql: &str) -> R {
    db.query_row(sql, [], |r| r.get(0)).unwrap()
}

/// "way kind subject" of every message, in order.
pub fn said(db: &Connection) -> Vec<String> {
    db.prepare("SELECT way||' '||kind||' '||subject FROM alert_message ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

#[test]
fn a_fault_is_told_once_after_the_wait_and_so_is_its_end() {
    let mut db = data();
    let w = way(&db, "a", false, false);
    began(&db, T, 1, false, &[1, 2]);
    read(&mut db, T + 59 * SECOND).unwrap();
    assert!(said(&db).is_empty(), "too early");
    for s in [60, 65, 600] {
        read(&mut db, T + s * SECOND).unwrap();
    }
    assert_eq!(said(&db), [format!("{w} began Connection lost: Room 1")]);
    assert!(one::<String>(&db, "SELECT body FROM alert_message").starts_with("No answer from 2\u{a0}devices."));
    tell(&db, T + HOUR, "fault.ended", 1, json!({"ended": T + HOUR}));
    read(&mut db, T + HOUR).unwrap();
    read(&mut db, T + HOUR + MINUTE).unwrap();
    assert_eq!(said(&db)[1..], [format!("{w} ended Connection is back: Room 1")]);
    assert_eq!(one::<i64>(&db, "SELECT (SELECT COUNT(*) FROM alert_fault)+(SELECT COUNT(*) FROM alert_told)"), 0, "nothing stays behind");
}

#[test]
fn a_device_that_was_only_taken_aside_is_not_said_to_be_back() {
    let mut db = data();
    let w = way(&db, "a", false, false);
    for n in 1..=3 {
        began(&db, T, n, false, &[n * 2, n * 2 + 1]);
    }
    read(&mut db, T + MINUTE).unwrap();
    for (n, back, aside) in [(1, 2, 0), (2, 1, 1), (3, 0, 2)] {
        tell(&db, T + HOUR + n * SECOND, "fault.ended", n, json!({"ended": T + HOUR, "back": back, "aside": aside}));
        read(&mut db, T + HOUR + n * SECOND).unwrap();
    }
    assert_eq!(
        said(&db)[3..],
        [
            format!("{w} ended Connection is back: Room 1"),
            format!("{w} aside Connection is partly back: Room 2"),
            format!("{w} aside No longer watched: Room 3")
        ]
    );
    assert_eq!(one::<i64>(&db, "SELECT (SELECT COUNT(*) FROM alert_fault)+(SELECT COUNT(*) FROM alert_told)"), 0, "nothing stays behind");
}

#[test]
fn a_short_loss_disturbs_nobody() {
    let mut db = data();
    way(&db, "a", false, false);
    began(&db, T, 1, false, &[1]);
    read(&mut db, T + 30 * SECOND).unwrap();
    tell(&db, T + 40 * SECOND, "fault.ended", 1, json!({"ended": T + 40 * SECOND}));
    read(&mut db, T + HOUR).unwrap();
    assert!(said(&db).is_empty());
}

#[test]
fn who_wants_only_major_faults_hears_when_one_becomes_major() {
    let mut db = data();
    let (every, major) = (way(&db, "a", false, false), way(&db, "b", true, false));
    began(&db, T, 1, false, &[1]);
    read(&mut db, T + MINUTE).unwrap();
    tell(&db, T + 2 * MINUTE, "fault.major", 1, json!({"place": "House", "everything": true}));
    read(&mut db, T + 2 * MINUTE).unwrap();
    read(&mut db, T + 3 * MINUTE).unwrap();
    let m = |w| format!("{w} major Major fault: the whole network");
    assert_eq!(said(&db), [format!("{every} began Connection lost: Room 1"), m(every), m(major)]);
    // A fault that is major from its beginning on is one message.
    began(&db, T + HOUR, 2, true, &[1]);
    read(&mut db, T + 2 * HOUR).unwrap();
    assert_eq!(said(&db).len(), 5);
}

#[test]
fn a_way_can_wait_longer_and_hear_only_of_the_worst() {
    let mut db = data();
    let (late, worst) = (way(&db, "late", false, false), way(&db, "worst", false, false));
    db.execute("UPDATE alert_way SET wait=10 WHERE id=?1", [late]).unwrap();
    db.execute("UPDATE alert_way SET only_major=?2 WHERE id=?1", params![worst, ONLY_ALL]).unwrap();
    began(&db, T, 1, true, &[1]);
    read(&mut db, T + 9 * MINUTE).unwrap();
    assert!(said(&db).is_empty(), "one waits ten minutes, the other does not care");
    read(&mut db, T + 10 * MINUTE).unwrap();
    assert_eq!(said(&db), [format!("{late} major Major fault: Room 1")]);
    tell(&db, T + HOUR, "fault.major", 1, json!({"place": "House", "everything": true}));
    read(&mut db, T + HOUR).unwrap();
    assert_eq!(said(&db)[1..], [format!("{worst} major Major fault: the whole network")]);
}

#[test]
fn a_way_for_some_buildings_hears_of_no_other() {
    let mut db = data();
    devices(&db, 1);
    db.execute_batch(
        "INSERT INTO base_site(id,name) VALUES(2,'B'); INSERT INTO base_zone(id,site,name) VALUES(2,2,'y');
         INSERT INTO base_asset(id,zone,name,address,created) VALUES(2,2,'other','10.0.1.1',0)",
    )
    .unwrap();
    let w = way(&db, "a", false, false);
    db.execute("UPDATE alert_way SET sites='[2]' WHERE id=?1", [w]).unwrap();
    began(&db, T, 1, false, &[1]);
    began(&db, T, 2, false, &[2]);
    read(&mut db, T + MINUTE).unwrap();
    assert_eq!(said(&db), [format!("{w} began Connection lost: Room 2")]);
    // The fault grows into the building it is for.
    tell(&db, T + 2 * MINUTE, "fault.more", 1, json!({"assets": [2]}));
    read(&mut db, T + 3 * MINUTE).unwrap();
    assert_eq!(said(&db)[1..], [format!("{w} began Connection lost: Room 1")]);
    // Everything lost concerns everybody, and so does a device that nobody knows.
    tell(&db, T + HOUR, "fault.began", 3, json!({"began": T + HOUR, "place": "x", "major": true, "everything": true, "assets": [1]}));
    began(&db, T + HOUR, 4, false, &[99]);
    read(&mut db, T + 2 * HOUR).unwrap();
    assert_eq!(said(&db).len(), 4);
    // With its building gone it hears of all rather than of nothing.
    db.execute("UPDATE alert_way SET sites='[77]' WHERE id=?1", [w]).unwrap();
    began(&db, T + 3 * HOUR, 5, false, &[1]);
    read(&mut db, T + 4 * HOUR).unwrap();
    assert_eq!(said(&db).len(), 5);
}

#[test]
fn two_faults_that_become_one_are_told_as_one() {
    let mut db = data();
    let w = way(&db, "a", false, true);
    devices(&db, 3);
    began(&db, T, 1, false, &[1]);
    began(&db, T + SECOND, 2, false, &[2]);
    read(&mut db, T + 2 * MINUTE).unwrap();
    assert_eq!(said(&db).len(), 2);
    tell(&db, T + 3 * MINUTE, "fault.joined", 2, json!({"into": "fault:1"}));
    tell(&db, T + 3 * MINUTE, "fault.more", 1, json!({"assets": [2, 3]}));
    read(&mut db, T + 3 * MINUTE).unwrap();
    assert_eq!(said(&db).len(), 2, "nothing new to say");
    assert_eq!(one::<String>(&db, "SELECT assets FROM alert_fault"), "[1,2,3]");
    // One that is older than the module takes over what was told.
    began(&db, T + 4 * MINUTE, 8, false, &[1]);
    read(&mut db, T + 6 * MINUTE).unwrap();
    tell(&db, T + 6 * MINUTE, "fault.joined", 8, json!({"into": "fault:7"}));
    tell(&db, T + 7 * MINUTE, "fault.ended", 7, json!({"ended": T + 7 * MINUTE}));
    read(&mut db, T + 7 * MINUTE).unwrap();
    assert_eq!(said(&db)[2..], [format!("{w} began Connection lost: Room 8"), format!("{w} ended Connection is back: Room 8")]);
}

#[test]
fn a_new_way_does_not_hear_about_what_was_before() {
    let mut db = data();
    began(&db, T - DAY, 1, true, &[1]);
    way(&db, "a", false, false);
    read(&mut db, T).unwrap();
    assert!(said(&db).is_empty());
}

#[test]
fn a_new_way_hears_when_an_old_fault_grows() {
    let mut db = data();
    began(&db, T - HOUR, 1, false, &[1]);
    let w = way(&db, "a", false, false);
    read(&mut db, T).unwrap();
    assert!(said(&db).is_empty());
    tell(&db, T + MINUTE, "fault.major", 1, json!({"place": "House", "everything": true}));
    read(&mut db, T + MINUTE).unwrap();
    assert_eq!(said(&db), [format!("{w} major Major fault: the whole network")]);
}

#[test]
fn a_clock_that_was_ahead_holds_up_nothing() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut db = data();
    let w = way(&db, "clock", false, false);
    // All of this was written down 60 days ahead.
    db.execute("UPDATE alert_way SET since=?1", [T + 60 * DAY]).unwrap();
    say(&db, T + 60 * DAY, w, "began", "ahead", "x").unwrap();
    began(&db, T + 60 * DAY, 1, false, &[1]);
    deliver(&mut db, T, pretend).unwrap();
    assert_eq!(out(), ["clock: ahead"]);
    read(&mut db, T).unwrap();
    began(&db, T + MINUTE, 2, false, &[2]);
    read(&mut db, T + 2 * MINUTE).unwrap();
    assert_eq!(said(&db).len(), 3, "{:?}", said(&db));
}

#[test]
fn what_cannot_be_written_down_is_not_sent() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut db = data();
    let w = way(&db, "full", false, false);
    say(&db, T, w, "began", "a", "x").unwrap();
    // The disk is full from now on.
    db.execute_batch("CREATE TRIGGER full BEFORE UPDATE ON alert_message BEGIN SELECT RAISE(FAIL,'database or disk is full'); END").unwrap();
    for s in 0..5 {
        assert!(deliver(&mut db, T + s * MINUTE, pretend).is_err());
    }
    assert!(out().is_empty());
    // Only the word that it went out cannot be written: it is not repeated every five seconds.
    db.execute_batch("DROP TRIGGER full; CREATE TRIGGER full BEFORE UPDATE OF sent ON alert_message BEGIN SELECT RAISE(FAIL,'database or disk is full'); END")
        .unwrap();
    for s in 0..60 {
        let _ = deliver(&mut db, T + s * SECOND, pretend);
    }
    assert_eq!(out().len(), 3, "after 0, 10 and 30 seconds");
}

#[test]
fn a_message_that_only_some_got_is_not_sent_again() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut db = data();
    let w = way(&db, "part", false, false);
    say(&db, T, w, "began", "a", "x").unwrap();
    deliver(&mut db, T, pretend).unwrap();
    deliver(&mut db, T + HOUR, pretend).unwrap();
    assert_eq!(out(), ["part: a"]);
    assert_eq!(one::<String>(&db, "SELECT why FROM alert_message WHERE sent IS NOT NULL"), "not taken: a@example");
}

#[test]
fn devices_are_named_only_if_it_was_chosen_and_not_without_end() {
    let mut db = data();
    devices(&db, 12);
    let (without, with) = (way(&db, "a", false, false), way(&db, "b", false, true));
    db::set(&db, SITE, "https://ops.example").unwrap();
    began(&db, T, 1, false, &(1..=12).collect::<Vec<_>>());
    read(&mut db, T + MINUTE).unwrap();
    let body = |w: i64| one::<String>(&db, &format!("SELECT body FROM alert_message WHERE way={w}"));
    let name = one::<String>(&db, "SELECT name FROM base_asset WHERE id=1");
    assert!(!body(without).contains(&name));
    assert!(body(with).contains(&name) && body(with).contains(" and 2 more\nhttps://ops.example"), "{}", body(with));
}

/// What went out in the test, by the name of the way, and which ways refuse. Tests that send wait for each other.
static OUT: Mutex<Vec<String>> = Mutex::new(Vec::new());
static ONE: Mutex<()> = Mutex::new(());

fn pretend(_: &str, c: &Config, _: &str, t: &Text) -> Result<Sent> {
    if c["url"].starts_with("dead") {
        base::bail!("no answer");
    }
    if let Some(one) = c.get("to") {
        if t.body == "not yet" {
            base::bail!("451");
        }
        OUT.lock().unwrap().push(format!("{one}: {}", t.subject));
        return Ok(Sent::default());
    }
    OUT.lock().unwrap().push(format!("{}: {}", c["url"], t.subject));
    let note = c["url"].starts_with("part").then(|| "not taken: a@example".into());
    Ok(Sent { note, left: if c["url"] == "part-later" { vec!["b@example".into()] } else { vec![] }, ticket: None })
}

fn out() -> Vec<String> {
    std::mem::take(&mut *OUT.lock().unwrap())
}

#[test]
fn an_address_that_was_put_off_gets_it_later_and_holds_up_nobody() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut db = data();
    let w = way(&db, "part-later", false, false);
    say(&db, T, w, "began", "first", "not yet").unwrap();
    deliver(&mut db, T, pretend).unwrap();
    assert_eq!(out(), ["part-later: first"]);
    let waits = |db: &Connection| one::<i64>(db, "SELECT COUNT(*) FROM alert_message WHERE sent IS NULL AND only='b@example'");
    assert_eq!(waits(&db), 1);
    // It is refused again; the next message goes to the others all the same.
    let at = T + 11 * SECOND;
    say(&db, at, w, "ended", "second", "x").unwrap();
    deliver(&mut db, at, pretend).unwrap();
    assert_eq!(out(), ["part-later: second"]);
    assert_eq!((waits(&db), one::<i64>(&db, "SELECT MAX(tries) FROM alert_message WHERE only IS NOT NULL")), (2, 2));
    db.execute("UPDATE alert_message SET body='x' WHERE only IS NOT NULL", []).unwrap();
    deliver(&mut db, at + 21 * SECOND, pretend).unwrap();
    assert_eq!(out(), ["b@example: first", "b@example: second"], "in order, and only this one");
    assert_eq!(waits(&db), 0);
    assert_eq!(one::<i64>(&db, "SELECT COUNT(*) FROM alert_message"), 4);
}

#[test]
fn a_way_that_fails_is_tried_again_and_holds_up_no_other() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut db = data();
    let (dead, good) = (way(&db, "dead", false, false), way(&db, "good", false, false));
    for w in [dead, good] {
        say(&db, T, w, "began", "first", "x").unwrap();
        say(&db, T, w, "ended", "second", "x").unwrap();
    }
    deliver(&mut db, T, pretend).unwrap();
    assert_eq!(out(), ["good: first", "good: second"], "in order");
    let next = |db: &Connection| one::<i64>(db, "SELECT MIN(next) FROM alert_message WHERE sent IS NULL");
    assert_eq!(next(&db), T + 10 * SECOND);
    assert_eq!(one::<i64>(&db, "SELECT SUM(tries) FROM alert_message WHERE sent IS NULL"), 1, "the second waits for the first");
    deliver(&mut db, T + 9 * SECOND, pretend).unwrap();
    assert_eq!(one::<i64>(&db, "SELECT SUM(tries) FROM alert_message WHERE sent IS NULL"), 1, "not yet");
    let mut at = T;
    for _ in 0..12 {
        at = next(&db);
        deliver(&mut db, at, pretend).unwrap();
    }
    assert_eq!(next(&db) - at, 15 * MINUTE, "never longer");
    // The server is back: the oldest goes first, each once.
    db.execute("UPDATE alert_way SET config=?1 WHERE id=?2", params![secret::seal("{\"url\":\"back\"}").unwrap(), dead]).unwrap();
    let at = next(&db);
    deliver(&mut db, at, pretend).unwrap();
    deliver(&mut db, at + DAY / 2, pretend).unwrap();
    assert_eq!(out(), ["back: first", "back: second"]);
}

#[test]
fn many_messages_go_out_as_one_and_an_old_one_is_given_up() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut db = data();
    let w = way(&db, "many", false, false);
    for n in 0..40 {
        say(&db, T, w, "began", &format!("fault {n}"), "x").unwrap();
    }
    deliver(&mut db, T, pretend).unwrap();
    assert_eq!(out(), ["many: 40 alerts"]);
    assert_eq!(one::<i64>(&db, "SELECT COUNT(*) FROM alert_message WHERE sent IS NULL"), 0);
    // A jump of the clock gives nothing up that was never tried.
    say(&db, T, w, "began", "yesterday", "x").unwrap();
    deliver(&mut db, T + DAY + 1, pretend).unwrap();
    assert_eq!(out(), ["many: yesterday"]);
    db.execute("UPDATE alert_way SET config=?1", [secret::seal("{\"url\":\"dead\"}").unwrap()]).unwrap();
    say(&db, T, w, "began", "lost", "x").unwrap();
    deliver(&mut db, T, pretend).unwrap();
    deliver(&mut db, T + DAY + 1, pretend).unwrap();
    assert!(out().is_empty());
    assert_eq!(one::<i64>(&db, "SELECT COUNT(*) FROM alert_message WHERE given_up IS NOT NULL"), 1);
    deliver(&mut db, T + KEEP + 1, pretend).unwrap();
    assert_eq!(one::<i64>(&db, "SELECT COUNT(*) FROM alert_message"), 0, "the list does not grow for ever");
}

#[test]
fn what_another_server_sealed_is_named_and_not_sent() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut db = data();
    let w = way(&db, "x", false, false);
    db.execute("UPDATE alert_way SET config=x'00'", []).unwrap();
    say(&db, T, w, "began", "a", "x").unwrap();
    deliver(&mut db, T, pretend).unwrap();
    assert!(out().is_empty() && one::<String>(&db, "SELECT why FROM alert_message").contains("type it in again"));
}

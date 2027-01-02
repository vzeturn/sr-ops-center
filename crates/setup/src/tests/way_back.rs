//! The way back: whose import it is, what does not come back with it, and what happens when others write meanwhile.

use super::*;
use crate::desk;
use base::copy;
use files::{real_sample, workbook};

fn devices(rows: &[&[&str]]) -> Vec<u8> {
    workbook(&[("Thiết bị", &["Mã", "Tên", "Địa chỉ"], rows)])
}

#[test]
fn a_confirmation_counts_for_the_last_import_only_and_twice_is_once() {
    let mut s = site("confirm");
    let before = snapshot(&s.db);
    take(&s.db, NOW, Demo::Off, &devices(&[&["A", "One", "192.0.2.1"]]), true, None).unwrap();
    let (first, between) = (sure(&s.db), snapshot(&s.db));
    // The same second: each import has a copy of its own.
    take(&s.db, NOW, Demo::Off, &devices(&[&["B", "Two", "192.0.2.2"]]), true, None).unwrap();
    assert_eq!((copies(&s), one(&s.db, "SELECT COUNT(DISTINCT copy) FROM setup_run")), (2, 2));
    let after = snapshot(&s.db);
    let only = |run: &str, at: &str| vec![("sure", "1".to_string()), ("run", run.into()), ("run_at", at.into())];
    for wrong in [first, only("", ""), only("99", &NOW.to_string()), only("2", "1"), vec![("sure", "1".into())]] {
        assert!(act(&s.db, NOW + MINUTE, Demo::Off, "back", &wrong).is_err(), "{wrong:?}");
    }
    assert_eq!(one(&s.db, "SELECT COUNT(*) FROM setup_back"), 0);
    let right = sure(&s.db);
    act(&s.db, NOW + MINUTE, Demo::Off, "back", &right).unwrap();
    act(&s.db, NOW + MINUTE + 5_000, Demo::Off, "back", &right).unwrap();
    assert_eq!(one(&s.db, "SELECT at FROM setup_back"), NOW + MINUTE, "pressed twice is one wish");
    assert_eq!(snapshot(&s.db), after);
    back::tick(&mut s.db, &modules(), NOW + 2 * MINUTE).unwrap();
    assert_eq!(snapshot(&s.db), between);
    // The form of the import that is gone does nothing; the one before it can still be taken back.
    assert!(act(&s.db, NOW + 3 * MINUTE, Demo::Off, "back", &right).is_err());
    act(&s.db, NOW + 3 * MINUTE, Demo::Off, "back", &sure(&s.db)).unwrap();
    back::tick(&mut s.db, &modules(), NOW + 3 * MINUTE).unwrap();
    assert_eq!(snapshot(&s.db), before);
}

#[test]
fn what_was_taken_away_since_the_import_does_not_come_back() {
    let mut s = site("since");
    s.db.execute_batch(
        "INSERT INTO base_grant(id,sid,name,is_group,role,at,by) VALUES(1,'S-1-5-21-1','stays',0,3,1,'t'),(2,'S-1-5-21-2','goes',0,3,1,'t');
         INSERT INTO base_key(kind,digest,made) VALUES('emergency',x'01',1);
         INSERT INTO base_screen(id,name,secret,pages,created,created_by) VALUES(1,'Hall',x'01','[]',1,'t');
         INSERT INTO base_session(digest,kind,began,last) VALUES(x'01','emergency',1,1);
         INSERT INTO alert_way(id,kind,name,lang,shown,config,only_major,names,since) VALUES(1,'mail','Mail','vi','',x'01',0,0,1),(2,'mail','Gone','vi','',x'01',0,0,1);
         INSERT INTO alert_message(way,made,kind,subject,body,next) VALUES(1,1,'fault','waits','',1);
         INSERT INTO connect_link(id,kind,name,address,config,created) VALUES(1,'unifi','Link','https://192.0.2.9',x'01',1),(2,'unifi','Old','https://192.0.2.8',x'01',1);",
    )
    .unwrap();
    take(&s.db, NOW, Demo::Off, &devices(&[&["A", "One", "192.0.2.1"]]), true, None).unwrap();
    s.db.execute_batch(
        "DELETE FROM base_grant WHERE id=2; UPDATE base_key SET digest=x'02'; UPDATE base_screen SET withdrawn=5;
         INSERT INTO base_session(digest,kind,began,last) VALUES(x'02','emergency',2,2);
         UPDATE alert_way SET active=0,config=x'02' WHERE id=1; DELETE FROM alert_way WHERE id=2;
         UPDATE connect_link SET active=0,config=x'02',address='https://192.0.2.7' WHERE id=1; DELETE FROM connect_link WHERE id=2;",
    )
    .unwrap();
    db::audit(&s.db, NOW, "admin", "made.up", "test", "since").unwrap();
    act(&s.db, NOW + MINUTE, Demo::Off, "back", &sure(&s.db)).unwrap();
    back::tick(&mut s.db, &modules(), NOW + MINUTE).unwrap();
    assert_eq!(one(&s.db, "SELECT COUNT(*) FROM setup_back WHERE done IS NOT NULL"), 1);
    for (what, sql, want) in [
        ("rights", "SELECT SUM(id) FROM base_grant", 1),
        ("keys", "SELECT COUNT(*) FROM base_key WHERE digest=x'02'", 1),
        ("screens", "SELECT COUNT(*) FROM base_screen WHERE withdrawn=5", 1),
        ("everybody signs in again", "SELECT COUNT(*) FROM base_session", 0),
        ("ways that are on", "SELECT COUNT(*) FROM alert_way WHERE active", 0),
        ("keys of ways", "SELECT COUNT(*) FROM alert_way WHERE id=1 AND config=x'02'", 1),
        ("messages that wait", "SELECT COUNT(*) FROM alert_message WHERE sent IS NULL AND given_up IS NULL", 0),
        ("links that are on", "SELECT COUNT(*) FROM connect_link WHERE active", 0),
        ("key and address of a link", "SELECT COUNT(*) FROM connect_link WHERE id=1 AND config=x'02' AND address='https://192.0.2.7'", 1),
        ("the log since", "SELECT COUNT(*) FROM base_audit WHERE action='made.up'", 1),
        ("the log of the import", "SELECT COUNT(*) FROM base_audit WHERE action='setup.import'", 1),
        ("the log of the way back", "SELECT COUNT(*) FROM base_audit WHERE action='setup.back.done'", 1),
        ("devices", "SELECT COUNT(*) FROM base_asset WHERE removed IS NULL", 0),
    ] {
        assert_eq!(one(&s.db, sql), want, "{what}");
    }
}

#[test]
fn what_changed_between_trial_and_import_stops_it_and_leaves_no_copy() {
    let s = site("meanwhile");
    let file = devices(&[&["A", "One", "192.0.2.1"], &["B", "Two", "192.0.2.2"]]);
    let book = book::read(file.clone()).unwrap();
    visit(&s.db, NOW, Demo::Off, &[], |v| {
        let began = desk::state(v.db).unwrap();
        let tried = desk::tried(v, &book, &|_| true).unwrap();
        // Somebody adds one of the devices by hand: the numbers that were shown are not true any more.
        let sent = Fields(vec![("name".into(), "Two".into()), ("address".into(), "192.0.2.2".into())]);
        plan::save(v.db, NOW, "admin", &sent).unwrap();
        let before = snapshot(v.db);
        assert!(desk::import(v, &book, &|_| true, &tried, &began).is_err());
        assert_eq!(snapshot(v.db), before);
        // Somebody imports the same file: the second one is refused, whatever it would do.
        let tried = desk::tried(v, &book, &|_| true).unwrap();
        take(v.db, NOW, Demo::Off, &file, true, None).unwrap();
        let before = snapshot(v.db);
        assert!(desk::import(v, &book, &|_| true, &tried, &began).is_err());
        assert_eq!(snapshot(v.db), before);
    });
    assert_eq!((copies(&s), one(&s.db, "SELECT COUNT(*) FROM setup_run")), (1, 1));
}

#[test]
fn two_imports_at_once_are_both_whole_or_one_is_refused() {
    let s = site("at-once");
    let path = s.dir.join("t.db");
    let done: Vec<bool> = std::thread::scope(|all| {
        let both = [["A", "One", "192.0.2.1"], ["B", "Two", "192.0.2.2"]].map(|row| {
            let path = &path;
            all.spawn(move || take(&db::open(path).unwrap(), NOW, Demo::Off, &devices(&[&row]), true, None).is_ok())
        });
        both.map(|one| one.join().unwrap()).to_vec()
    });
    let good = done.iter().filter(|d| **d).count();
    assert!(good >= 1, "{done:?}");
    let n = |sql| one(&s.db, sql) as usize;
    assert_eq!(
        (n("SELECT COUNT(*) FROM base_asset"), n("SELECT COUNT(*) FROM setup_code"), n("SELECT COUNT(*) FROM setup_run"), copies(&s)),
        (good, good, good, good)
    );
}

#[test]
fn a_copy_from_before_this_part_of_the_program_can_be_used() {
    let mut s = site("old-copy");
    let old = s.dir.join("old");
    std::fs::create_dir_all(&old).unwrap();
    let mut before = db::open(&old.join("t.db")).unwrap();
    db::migrate(&mut before, &modules()[..9]).unwrap();
    let copy = copy::make(&before, &old, NOW).unwrap();
    take(&s.db, NOW, Demo::Off, &real_sample(), true, None).unwrap();
    s.db.execute("UPDATE setup_run SET copy=?1", [copy.display().to_string()]).unwrap();
    act(&s.db, NOW, Demo::Off, "back", &sure(&s.db)).unwrap();
    back::tick(&mut s.db, &modules(), NOW).unwrap();
    assert_eq!(one(&s.db, "SELECT COUNT(*) FROM setup_back WHERE done IS NOT NULL"), 1);
    assert_eq!(one(&s.db, "SELECT (SELECT COUNT(*) FROM setup_run)+(SELECT COUNT(*) FROM base_asset)"), 0);
}

#[test]
fn a_wish_that_was_open_in_a_copy_is_void_when_the_copy_is_used() {
    let mut s = site("open-wish");
    take(&s.db, NOW, Demo::Off, &devices(&[&["A", "One", "192.0.2.1"]]), true, None).unwrap();
    act(&s.db, NOW, Demo::Off, "back", &sure(&s.db)).unwrap();
    let copy = copy::make(&s.db, &s.dir.join("copies"), NOW + 1_000).unwrap();
    base::back::back(&mut s.db, &modules(), &copy, "admin", NOW + 2_000, &|_, _| Ok(())).unwrap();
    assert_eq!(one(&s.db, "SELECT COUNT(*) FROM setup_back WHERE fault='void' AND done IS NULL"), 1);
    assert!(!back::due(&s.db, NOW + 3_000).unwrap());
}

/// The lock that keeps everybody else waiting, measured: run it by hand as a release build.
#[test]
#[ignore = "a measurement, for a release build"]
fn two_thousand_devices_hold_the_others_for_less_than_two_seconds() {
    let s = site("many");
    let text: Vec<[String; 7]> = (0..2000)
        .map(|n| {
            let front = if n % 50 == 0 { String::new() } else { format!("D{}", n / 50 * 50) };
            [
                format!("D{n}"),
                format!("Device {n}"),
                format!("tcp://192.0.2.{}:{}", n % 250 + 1, 1000 + n),
                front,
                "P1".into(),
                (n % 40).to_string(),
                (n / 40).to_string(),
            ]
        })
        .collect();
    let rows: Vec<Vec<&str>> = text.iter().map(|r| r.iter().map(String::as_str).collect()).collect();
    let rows: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
    let file = workbook(&[
        ("Tòa nhà", &["Mã", "Tên", "Rộng (m)", "Sâu (m)"], &[&["T1", "House", "60", "60"]]),
        ("Tầng", &["Mã", "Tên", "Mã tòa nhà"], &[&["F1", "Floor", "T1"]]),
        ("Phòng", &["Mã", "Tên", "Mã tầng", "Rộng (m)", "Sâu (m)"], &[&["P1", "Room", "F1", "60", "60"]]),
        ("Thiết bị", &["Mã", "Tên", "Địa chỉ", "Nối qua", "Mã phòng", "X (m)", "Y (m)"], &rows),
    ]);
    let (path, stop) = (s.dir.join("t.db"), std::sync::atomic::AtomicBool::new(false));
    let longest = std::thread::scope(|all| {
        let other = all.spawn(|| {
            let db = Connection::open(&path).unwrap();
            db.busy_timeout(std::time::Duration::from_secs(60)).unwrap();
            let mut longest = std::time::Duration::ZERO;
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                let began = std::time::Instant::now();
                db.execute_batch("BEGIN IMMEDIATE; COMMIT").unwrap();
                longest = longest.max(began.elapsed());
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            longest
        });
        let began = std::time::Instant::now();
        let page = take(&s.db, NOW, Demo::Off, &file, true, None).unwrap();
        println!("the whole import: {:?}", began.elapsed());
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(page.contains("Imported: 2003 added"), "{}", &page[..page.len().min(2000)]);
        other.join().unwrap()
    });
    println!("the longest wait of another writer: {longest:?}");
    assert!(longest < std::time::Duration::from_secs(2), "{longest:?}");
}

//! The base knows no module by name: a third one is added, one fails, one is switched off.

use base::{
    Ctx, Lang, Module, Result, SECOND, bail, db,
    job::{self, Job, Work},
    json, now,
    screen::Screen,
    wall::{self, Page, Part, Scene, Today, Tone},
};
use std::sync::Arc;

const fn part(pages: &'static [Page], today: Option<fn(&Ctx) -> Result<Today>>) -> Part {
    Part { pages, script: "", style: "", today, alarm: None, steps: None, seen: None }
}

/// The third module: one table, one page, one job, and nothing about it anywhere else.
const TINY: Module = Module {
    id: "tiny",
    name: ("Nhỏ", "Tiny"),
    migrations: &["CREATE TABLE tiny_count(n INTEGER NOT NULL) STRICT; INSERT INTO tiny_count VALUES(0);"],
    wall: Some(part(&[Page { id: "tiny", name: ("Nhỏ", "Tiny"), usual: true, build: tiny }], None)),
    jobs: &[Job { name: "tiny.count", every: 20, work: Work::Short(count) }],
    desk: None,
    old: &[],
    carry: None,
};

fn tiny(c: &Ctx) -> Result<Vec<Scene>> {
    let n: i64 = c.db.query_row("SELECT n FROM tiny_count", [], |r| r.get(0))?;
    Ok(vec![Scene { kind: "tiny", say: n.to_string(), d: json!({}), ..Scene::default() }])
}

fn count(db: &mut base::rusqlite::Connection, _: i64) -> Result<()> {
    db.execute("UPDATE tiny_count SET n=n+1", [])?;
    Ok(())
}

const BROKEN: Module = Module {
    id: "broken",
    name: ("Hỏng", "Broken"),
    migrations: &[],
    wall: Some(part(
        &[
            Page { id: "error", name: ("Lỗi", "Error"), usual: true, build: |_| bail!("no such thing") },
            Page { id: "panic", name: ("Sập", "Panic"), usual: true, build: |_| panic!("out of range") },
        ],
        Some(|_| bail!("no")),
    )),
    jobs: &[Job { name: "broken.job", every: 20, work: Work::Short(|_, _| panic!("job")) }],
    desk: None,
    old: &[],
    carry: None,
};

fn screen() -> Screen {
    Screen { id: 1, name: String::new(), lang: Lang::Vi, pages: vec![], pin: None, seconds: 20, dim: (20, 6) }
}

#[test]
fn a_failing_module_loses_its_own_pages_only_and_the_fault_is_named() {
    let modules = [BROKEN, TINY];
    let db = db::for_test(&modules);
    let b = wall::board(&db, &modules, Lang::Vi, now()).unwrap();
    let names: Vec<&str> = b.scenes.iter().map(|s| s.page.as_str()).collect();
    assert_eq!(names, ["error", "panic", "tiny"]);
    assert_eq!((b.scenes[0].tone, b.scenes[2].say.as_str()), (Tone::None, "0"));
    let faults: Vec<&str> = b.faults.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(faults, ["error", "panic", "broken.today"]);
    let sent = b.for_screen(&modules, &screen(), now(), "x", "").to_string();
    assert!(!sent.contains("no such thing") && !sent.contains("out of range"), "the reason stays on the server");
}

#[test]
fn today_names_the_first_reason_of_every_module_before_any_second_one() {
    const NOTES: [&[&str]; 2] = [&["a1", "a2", "a3", "a4", "a5", "a6"], &["b1"]];
    fn notes(of: usize) -> Result<Today> {
        Ok(Today { tone: Tone::Warn, notes: NOTES[of].iter().map(|s| s.to_string()).collect(), ..Today::default() })
    }
    let one = |id, today| Module { id, name: ("", ""), migrations: &[], wall: Some(part(&[], Some(today))), jobs: &[], desk: None, old: &[], carry: None };
    let modules = [one("a", |_| notes(0)), one("b", |_| notes(1))];
    let db = db::for_test(&modules);
    let b = wall::board(&db, &modules, Lang::Vi, now()).unwrap();
    assert_eq!(b.scenes[0].more, ["a1", "b1", "a2", "a3", "a4", "Và 2 việc khác."]);
}

#[test]
fn a_module_that_is_off_has_no_page_and_keeps_its_data() {
    let modules = [TINY];
    let db = db::for_test(&modules);
    db.execute("UPDATE tiny_count SET n=7", []).unwrap();
    db::set(&db, "module.tiny", "off").unwrap();
    assert!(wall::board(&db, &modules, Lang::Vi, now()).unwrap().scenes.is_empty());
    db::set(&db, "module.tiny", "on").unwrap();
    assert_eq!(wall::board(&db, &modules, Lang::Vi, now()).unwrap().scenes[0].say, "7");
}

/// Works only while nobody else does.
const LONE: Module = Module {
    id: "lone",
    name: ("Một mình", "Alone"),
    migrations: &[],
    wall: None,
    jobs: &[Job { name: "lone.work", every: 20, work: Work::Alone { due: asked, work: lone } }],
    desk: None,
    old: &[],
    carry: None,
};

fn asked(db: &base::rusqlite::Connection, _: i64) -> Result<bool> {
    Ok(db::setting(db, "lone")?.as_deref() == Some("asked"))
}

fn lone(db: &mut base::rusqlite::Connection, _: &[Module], _: i64) -> Result<()> {
    let n = |db: &base::rusqlite::Connection| db.query_row("SELECT n FROM tiny_count", [], |r| r.get::<_, i64>(0));
    let before = n(db)?;
    std::thread::sleep(std::time::Duration::from_millis(400));
    db::set(db, "lone", if n(db)? == before { "was alone" } else { "was not alone" })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_that_has_to_be_alone_is_and_all_others_begin_anew_after_it() {
    let folder = std::env::temp_dir().join(format!("sr-ops-alone-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("t.db");
    let modules = Arc::new(vec![TINY, LONE]);
    let mut db = db::open(&path).unwrap();
    db::migrate(&mut db, &modules).unwrap();
    let (tell, stop) = tokio::sync::watch::channel(false);
    let all = tokio::spawn(job::run_all(path, modules, stop));
    let n = |db: &base::rusqlite::Connection| db.query_row("SELECT n FROM tiny_count", [], |r| r.get::<_, i64>(0)).unwrap();
    let wait = || tokio::time::sleep(std::time::Duration::from_millis(50));
    for _ in 0..2 {
        let from = n(&db);
        for _ in 0..400 {
            if n(&db) > from + 2 {
                break;
            }
            wait().await;
        }
        assert!(n(&db) > from + 2, "the others work, also after the one that was alone");
        db::set(&db, "lone", "asked").unwrap();
        for _ in 0..400 {
            if !asked(&db, 0).unwrap() {
                break;
            }
            wait().await;
        }
        assert_eq!(db::setting(&db, "lone").unwrap().as_deref(), Some("was alone"));
    }
    tell.send(true).unwrap();
    all.await.unwrap().unwrap();
    drop(db);
    std::fs::remove_dir_all(folder).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn jobs_run_beside_a_failing_one_and_rest_while_their_module_is_off() {
    let folder = std::env::temp_dir().join(format!("sr-ops-jobs-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("t.db");
    let modules = Arc::new(vec![BROKEN, TINY]);
    let mut db = db::open(&path).unwrap();
    db::migrate(&mut db, &modules).unwrap();
    let (tell, stop) = tokio::sync::watch::channel(false);
    let all = tokio::spawn(job::run_all(path, modules, stop));
    let n = |db: &base::rusqlite::Connection| db.query_row("SELECT n FROM tiny_count", [], |r| r.get::<_, i64>(0)).unwrap();
    let wait = |ms| tokio::time::sleep(std::time::Duration::from_millis(ms));
    for _ in 0..100 {
        if n(&db) > 3 {
            break;
        }
        wait(50).await;
    }
    assert!(n(&db) > 3);
    let fault: String = db.query_row("SELECT fault FROM base_job WHERE name='broken.job'", [], |r| r.get(0)).unwrap();
    assert!(!fault.is_empty());
    assert!(job::last_beat(&db).unwrap().is_some_and(|at| now() - at < 10 * SECOND));
    db::set(&db, "module.tiny", "off").unwrap();
    wait(300).await;
    let still = n(&db);
    wait(300).await;
    assert_eq!(n(&db), still);
    tell.send(true).unwrap();
    all.await.unwrap().unwrap();
    // Windows does not remove a file that is still open.
    drop(db);
    std::fs::remove_dir_all(folder).unwrap();
}

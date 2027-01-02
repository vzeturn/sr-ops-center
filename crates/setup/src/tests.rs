use crate::{MODULE, back, book};
use base::{
    Ctx, Lang, MINUTE, db,
    demo::Demo,
    desk::{Done, Fields, Visit, base64},
    rusqlite::{Connection, types::Value},
    user::{Role, Way, Who},
};
use std::path::PathBuf;

mod again;
mod files;
mod rules;
mod untrusted;
mod way_back;

const NOW: i64 = 1_800_000_000_000;
const SAMPLE: &[u8] = include_bytes!("../static/mau-ha-tang.xlsx");

fn modules() -> [base::Module; 10] {
    [connect::MODULE, monitor::MODULE, plan::MODULE, probe::MODULE, incidents::MODULE, alert::MODULE, watch::MODULE, register::MODULE, risk::MODULE, MODULE]
}

/// A database on disk, as the copies need one; gone with its folder at the end of the test.
struct Site {
    db: Connection,
    dir: PathBuf,
}

impl Drop for Site {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn site(name: &str) -> Site {
    let dir = std::env::temp_dir().join(format!("sr-setup-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut db = db::open(&dir.join("t.db")).unwrap();
    db::migrate(&mut db, &modules()).unwrap();
    Site { db, dir }
}

fn visit<T>(db: &Connection, now: i64, demo: Demo, sent: &[(&str, String)], f: impl FnOnce(&Visit) -> T) -> T {
    let all = modules();
    let on: Vec<&base::Module> = all.iter().collect();
    let sent = Fields(sent.iter().map(|(a, b)| (a.to_string(), b.clone())).collect());
    let who = Who { name: "admin".into(), role: Role::Admin, way: Way::Setup };
    f(&Visit { c: Ctx { db, now, lang: Lang::En }, who: &who, me: None, id: None, sent: &sent, found: &Ok(None), site: "", demo, modules: &on, every: &[] })
}

/// An act as the web runs it: in one transaction that is kept only when the act ends well, or alone with its own connection.
fn act(db: &Connection, now: i64, demo: Demo, path: &str, sent: &[(&str, String)]) -> base::Result<Done> {
    let desk = MODULE.desk.as_ref().unwrap();
    if let Some(aside) = desk.aside.iter().find(|a| a.path == path) {
        let own = db::open(std::path::Path::new(db.path().unwrap())).unwrap();
        return visit(&own, now, demo, sent, aside.run);
    }
    let run = desk.acts.iter().find(|a| a.path == path).unwrap().run;
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    let done = visit(db, now, demo, sent, run);
    db.execute_batch(if done.is_ok() { "COMMIT" } else { "ROLLBACK" }).unwrap();
    done
}

/// The errors of a file as (sheet, row, column), read from the same run that the import is.
fn faults(db: &Connection, file: &[u8]) -> Vec<(String, usize, String)> {
    let book = book::read(file.to_vec()).unwrap();
    db.execute_batch("SAVEPOINT t").unwrap();
    let report = visit(db, NOW, Demo::Off, &[], |v| crate::run::run(v, &book, &|_| true)).unwrap();
    db.execute_batch("ROLLBACK TO t; RELEASE t").unwrap();
    report.faults.iter().map(|f| (f.sheet.to_string(), f.row, f.column.to_string())).collect()
}

/// What the result page said.
fn take(db: &Connection, now: i64, demo: Demo, file: &[u8], go: bool, only: Option<&[&str]>) -> base::Result<String> {
    let mut sent = vec![("book", base64(file)), ("go", if go { "1" } else { "0" }.to_string())];
    if let Some(only) = only {
        sent.push(("picked", "1".into()));
        sent.extend(only.iter().map(|s| ("s", s.to_string())));
    }
    match act(db, now, demo, "take", &sent)? {
        Done::Show(page) => Ok(page.body.text().to_string()),
        _ => panic!("no page"),
    }
}

/// Every row of every table that holds data of the modules. Not the log, the jobs and the events about them.
fn snapshot(db: &Connection) -> Vec<(String, Vec<String>)> {
    let tables: Vec<String> = db
        .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' AND name NOT IN ('base_audit','base_job','setup_run','setup_back') ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    tables
        .into_iter()
        .map(|t| {
            let mut st = db.prepare(&format!("SELECT * FROM \"{t}\"")).unwrap();
            let n = st.column_count();
            let mut rows: Vec<String> = st
                .query_map([], |r| (0..n).map(|i| r.get::<_, Value>(i)).collect::<Result<Vec<_>, _>>())
                .unwrap()
                .map(|r| format!("{:?}", r.unwrap()))
                .collect();
            rows.sort();
            (t, rows)
        })
        .collect()
}

/// What the page "Yes, go back" sends about the last import.
fn sure(db: &Connection) -> Vec<(&'static str, String)> {
    let last = |column: &str| one(db, &format!("SELECT {column} FROM setup_run ORDER BY id DESC LIMIT 1")).to_string();
    vec![("sure", "1".into()), ("run", last("id")), ("run_at", last("at"))]
}

/// The copies in the folder: numbers and half files would be names too.
fn copies(s: &Site) -> usize {
    std::fs::read_dir(s.dir.join("copies")).map_or(0, |all| all.flatten().filter(|f| f.file_name().to_string_lossy().ends_with(".db")).count())
}

fn one(db: &Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |r| r.get(0)).unwrap()
}

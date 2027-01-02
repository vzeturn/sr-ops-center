use crate::{
    MODULE,
    desk::DESK,
    due,
    rights::{self, Member},
    sheet,
};
use base::{
    Ctx, DAY, Lang, Module, asset, db,
    desk::{Answer, Done, Fields, Visit},
    rusqlite::Connection,
    text,
    user::{Role, Way, Who},
};

mod patch;

const ALL: [Module; 3] = [MODULE, incidents::MODULE, risk::MODULE];
/// Some noon in January 2027.
const T: i64 = 1_800_000_000_000;

fn database() -> Connection {
    db::for_test(&ALL)
}

fn day(from: i64) -> String {
    text::day(T + from * DAY)
}

/// The deadline job, and what the other modules make of its events.
fn tick(db: &mut Connection, now: i64) {
    for module in ALL {
        for job in module.jobs {
            if let base::job::Work::Short(f) = job.work {
                f(db, now).unwrap();
            }
        }
    }
}

fn count(db: &Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn faults(db: &Connection, kind: &str, open: bool) -> i64 {
    let ended = if open { "AND ended IS NULL" } else { "" };
    count(db, &format!("SELECT count(*) FROM incidents_case WHERE ref LIKE 'review:{kind}:%' {ended}"))
}

fn everything(db: &Connection, sql: &str) -> String {
    let mut query = db.prepare(sql).unwrap();
    let rows = query.query_map([], |r| r.get::<_, String>(0)).unwrap();
    rows.map(|r| r.unwrap()).collect::<Vec<_>>().join("\n")
}

const HEAD: &str = "group,account,name,enabled,last sign-in\n";

/// A list of (group, account).
fn list(members: &[(&str, &str)]) -> String {
    members.iter().fold(HEAD.to_string(), |all, (g, a)| format!("{all}{g},{a},,true,2027-01-10\n"))
}

fn take(db: &Connection, now: i64, members: &[(&str, &str)]) -> rights::Look {
    rights::take(db, now, "lan", &list(members)).unwrap()
}

fn answer(db: &Connection, now: i64, run: i64, remove: &[&str]) {
    for (key, m) in rights::current(db).unwrap() {
        let keep = !remove.contains(&m.account.as_str());
        rights::mark(db, now, "lan", run, &key, keep, "made-up reason").unwrap();
    }
}

fn reviewed(db: &Connection, now: i64, remove: &[&str], control: &str) -> i64 {
    let run = rights::open(db, now, "lan").unwrap();
    answer(db, now, run, remove);
    rights::close(db, now, "lan", Role::Operator, run, control).unwrap();
    run
}

fn visit<T2>(db: &Connection, lang: Lang, role: Role, id: Option<i64>, sent: &[(&str, &str)], run: impl FnOnce(&Visit) -> T2) -> T2 {
    let sent = Fields(sent.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect());
    let who = Who { name: "lan".into(), role, way: Way::Setup };
    let modules: Vec<&Module> = ALL.iter().collect();
    let c = Ctx { db, now: T, lang };
    run(&Visit { c, who: &who, me: None, id, sent: &sent, found: &Ok(None), site: "", demo: base::demo::Demo::Off, modules: &modules, every: &ALL })
}

/// The title and the text of a page, or the text of a file.
fn open(db: &Connection, lang: Lang, role: Role, path: &str, id: Option<i64>) -> String {
    let view = DESK.views.iter().find(|v| v.path == path).unwrap();
    match visit(db, lang, role, id, &[], |v| (view.build)(v)).unwrap() {
        Answer::Page(p) => format!("{}\n{}\n{}", p.title, p.right.text(), p.body.text()),
        Answer::File { bytes, .. } => String::from_utf8(bytes).unwrap(),
        Answer::Missing => "missing".into(),
        _ => panic!("{path}: neither a page nor a file"),
    }
}

/// One act in one transaction, as the web server runs it. What it showed, or where it went.
fn act(db: &Connection, path: &str, sent: &[(&str, &str)]) -> base::Result<String> {
    let act = DESK.acts.iter().find(|a| a.path == path).unwrap();
    let tx = db.unchecked_transaction()?;
    let said = match visit(&tx, Lang::En, Role::Operator, None, sent, |v| (act.run)(v))? {
        Done::Go(to) => to,
        Done::Show(p) => p.body.text().to_string(),
        _ => panic!("{path}: neither"),
    };
    tx.commit()?;
    Ok(said)
}

#[test]
fn the_list_is_read_in_both_languages_with_every_separator_and_refused_lines_are_numbered() {
    let english = "group,account,name,enabled,last sign-in\nDomain Admins,an.nguyen,\"Nguyen, An\",TRUE,2027-01-10 08:00\n";
    let vietnamese = "\u{feff}Nhóm;Tài khoản;Tên;Đang bật;Đăng nhập lần cuối\nDomain Admins;an.nguyen;Nguyễn Văn An;Có;10/01/2027\n";
    let tabbed = "Group\tSamAccountName\tDisplay name\tEnabled\tLastLogonDate\nDomain Admins\tan.nguyen\t\t\t\n";
    for text in [english, vietnamese, tabbed] {
        let read = rights::parse(text, T).unwrap();
        assert!(read.refused.is_empty(), "{text}");
        assert_eq!(read.members.iter().map(Member::key).collect::<Vec<_>>(), ["domain admins|an.nguyen"], "{text}");
    }
    let m = &rights::parse(vietnamese, T).unwrap().members[0];
    assert_eq!((m.enabled, m.seen.as_str()), (Some(true), "2027-01-10"));
    let bad =
        format!("{HEAD},an,,true,\nDomain Admins,binh,,perhaps,\nDomain Admins,chi,,true,31/02/2027\nDomain Admins,,Dung,true,\nDomain Admins,em,,false,\n");
    let read = rights::parse(&bad, T).unwrap();
    assert_eq!(read.refused.iter().map(|r| r.line).collect::<Vec<_>>(), [2, 3, 4, 5]);
    assert_eq!(read.members.len(), 1);
    assert!(rights::parse("a,b\n1,2\n", T).is_err(), "no known heading");
    assert!(rights::parse("", T).is_err());
    assert!(sheet::read::<1>("group\n", [&["group"]], 1).is_err(), "a heading only");
}

#[test]
fn a_look_writes_nothing_and_the_same_list_twice_adds_nothing() {
    let mut db = database();
    take(&db, T, &[("Domain Admins", "an"), ("Domain Admins", "binh")]);
    let next = list(&[("Domain Admins", "an"), ("Domain Admins", "chi")]);
    let look = rights::look(&db, &next, T).unwrap();
    assert_eq!((look.new.len(), look.gone.len(), look.same, look.nothing), (1, 1, 1, false));
    let shown = act(&db, "look", &[("text", &next)]).unwrap();
    assert!(shown.contains("New: 1. Gone: 1. The same: 1."), "{shown}");
    assert_eq!(count(&db, "SELECT count(*) FROM review_list"), 1);
    for _ in 0..2 {
        assert_eq!(act(&db, "take", &[("text", &next)]).unwrap(), "/review");
    }
    assert_eq!(count(&db, "SELECT count(*) FROM review_list"), 2);
    assert_eq!(count(&db, "SELECT count(*) FROM base_audit WHERE action='review.list'"), 2);
    tick(&mut db, T + 1);
    assert_eq!(faults(&db, "new", false), 1);
    assert!(act(&db, "take", &[("text", HEAD)]).is_err(), "nothing to take");
}

#[test]
fn a_list_that_stops_half_way_leaves_nothing() {
    let db = database();
    db.execute_batch("CREATE TRIGGER stop BEFORE INSERT ON review_member WHEN new.account='binh' BEGIN SELECT RAISE(ABORT,'stop'); END;").unwrap();
    assert!(act(&db, "take", &[("text", &list(&[("Domain Admins", "an"), ("Domain Admins", "binh")]))]).is_err());
    for table in ["review_list", "review_member", "base_audit"] {
        assert_eq!(count(&db, &format!("SELECT count(*) FROM {table}")), 0, "{table}");
    }
}

#[test]
fn a_group_not_named_or_with_a_refused_line_keeps_who_it_had() {
    let db = database();
    take(&db, T, &[("Domain Admins", "an"), ("Backup Operators", "binh"), ("Print Operators", "chi")]);
    // Domain Admins is not named, Backup Operators has a line that cannot be read, Print Operators says it is empty.
    let next = format!("{HEAD}Backup Operators,dung,,true,\nBackup Operators,binh,,perhaps,\nPrint Operators,,,,\n");
    let look = rights::take(&db, T, "lan", &next).unwrap();
    assert_eq!(look.silent, ["Domain Admins"]);
    assert_eq!(look.gone.iter().map(|m| m.account.as_str()).collect::<Vec<_>>(), ["chi"]);
    let left: Vec<String> = rights::current(&db).unwrap().into_values().map(|m| m.account).collect();
    assert_eq!(left, ["binh", "dung", "an"]);
}

#[test]
fn a_new_member_is_shown_on_top_and_is_one_fault() {
    let mut db = database();
    take(&db, T, &[("Domain Admins", "an")]);
    tick(&mut db, T);
    assert_eq!(faults(&db, "new", false), 0, "against nothing nobody is new");
    take(&db, T + 1, &[("Domain Admins", "an"), ("Domain Admins", "intruder"), ("Backup Operators", "other")]);
    tick(&mut db, T + 2);
    tick(&mut db, T + 3);
    assert_eq!((faults(&db, "new", false), faults(&db, "new", true)), (1, 1));
    let page = open(&db, Lang::En, Role::Operator, "", None);
    let top = page.find("New members of groups with high rights").expect("shown");
    assert!(top < page.find("This quarter").unwrap(), "{page}");
    reviewed(&db, T + 4, &[], "");
    tick(&mut db, T + 5);
    assert_eq!(faults(&db, "new", true), 0);

    // A new member that leaves again ends its fault without a review.
    take(&db, T + 6, &[("Domain Admins", "an"), ("Domain Admins", "guest"), ("Backup Operators", "other")]);
    tick(&mut db, T + 7);
    assert_eq!(faults(&db, "new", true), 1);
    take(&db, T + 8, &[("Domain Admins", "an"), ("Backup Operators", "other")]);
    tick(&mut db, T + 9);
    assert_eq!(faults(&db, "new", true), 0);
}

#[test]
fn a_review_closes_only_when_every_line_has_an_answer_and_is_a_proof() {
    let mut db = database();
    assert!(rights::open(&db, T, "lan").is_err(), "no list");
    db.execute_batch(
        "INSERT INTO risk_item(id,code,title,il,ii,rl,ri,identified) VALUES(1,'R-1','Quyền cao',3,3,2,2,'2026-01-01');
         INSERT INTO risk_control(id,code,risk,title) VALUES(1,'C-1',1,'Rà soát quyền');",
    )
    .unwrap();
    take(&db, T, &[("Domain Admins", "an"), ("Domain Admins", "binh")]);
    let run = rights::open(&db, T, "lan").unwrap();
    assert_eq!(rights::open(&db, T, "minh").unwrap(), run, "one open review at a time");
    let keys: Vec<String> = rights::current(&db).unwrap().into_keys().collect();
    assert!(rights::mark(&db, T, "lan", run, &keys[0], true, "  ").is_err(), "no reason");
    assert!(rights::mark(&db, T, "lan", run, "domain admins|nobody", true, "x").is_err());
    rights::mark(&db, T, "lan", run, &keys[0], true, "IT manager").unwrap();
    assert!(rights::close(&db, T, "lan", Role::Operator, run, "").is_err(), "one line without an answer");
    rights::mark(&db, T, "lan", run, &keys[1], true, "=cmd|'/c calc'!A1").unwrap();
    assert!(rights::close(&db, T, "lan", Role::Reader, run, "").is_err(), "a reader may not close");
    assert!(DESK.acts.iter().all(|a| a.need >= Role::Operator));
    // A line that arrives after the answers needs one too.
    take(&db, T, &[("Domain Admins", "an"), ("Domain Admins", "binh"), ("Domain Admins", "chi")]);
    assert!(rights::close(&db, T, "lan", Role::Operator, run, "").is_err());
    answer(&db, T, run, &[]);
    rights::mark(&db, T, "lan", run, &keys[1], true, "=cmd|'/c calc'!A1").unwrap();
    rights::close(&db, T, "lan", Role::Operator, run, "c-1").unwrap();
    assert!(rights::close(&db, T, "lan", Role::Operator, run, "").is_err(), "closed once");
    assert!(rights::mark(&db, T, "lan", run, &keys[0], false, "late").is_err());
    tick(&mut db, T);
    let tested: String = db.query_row("SELECT tested FROM risk_control WHERE id=1", [], |r| r.get(0)).unwrap();
    assert_eq!(tested, day(0));

    let file = open(&db, Lang::En, Role::Operator, "csv", Some(run));
    assert!(file.starts_with("\u{feff}Quarter,Group,Account"), "{file}");
    assert!(file.contains("2027-Q1,Domain Admins,binh") && file.contains(",'=cmd|"), "{file}");
    assert!(!file.contains(",=cmd"), "{file}");
    assert_eq!(open(&db, Lang::En, Role::Operator, "csv", Some(run + 1)), "missing");
    // The review keeps showing what it was made on, whatever comes later.
    take(&db, T + 1, &[("Domain Admins", "dung")]);
    assert_eq!(open(&db, Lang::En, Role::Operator, "csv", Some(run)), file);
}

#[test]
fn a_line_to_remove_stays_a_task_until_a_later_list_lacks_it() {
    let db = database();
    take(&db, T, &[("Domain Admins", "an"), ("Domain Admins", "binh")]);
    reviewed(&db, T, &["binh"], "");
    let open_tasks = || rights::open_tasks(&db).unwrap().len();
    assert_eq!(open_tasks(), 1);
    let todo = visit(&db, Lang::En, Role::Reader, None, &[], |v| DESK.todo.unwrap()(v)).unwrap();
    let words: String = todo.iter().map(|t| format!("{} {} {}\n", t.what, t.sub, t.who)).collect();
    assert!(words.contains("Remove 1 account(s) from the group Domain Admins") && !words.contains("binh"), "{words}");
    take(&db, T + 1, &[("Domain Admins", "an"), ("Domain Admins", "binh")]);
    // A list that does not say anything about the group is no proof that the account left.
    take(&db, T + 2, &[("Backup Operators", "chi")]);
    assert_eq!(open_tasks(), 1);
    take(&db, T + 3, &[("Domain Admins", "an"), ("Backup Operators", "chi")]);
    assert_eq!(open_tasks(), 0);

    // Decided again in the next review, and withdrawn by a still later decision to keep.
    reviewed(&db, T + 4, &["an"], "");
    assert_eq!(open_tasks(), 1);
    reviewed(&db, T + 5, &[], "");
    assert_eq!(open_tasks(), 0);
}

#[test]
fn an_overdue_review_is_one_low_fault_ended_when_closed() {
    let mut db = database();
    tick(&mut db, T + 1000 * DAY);
    assert_eq!(faults(&db, "overdue", false), 0, "nothing to review without a list");
    take(&db, T, &[("Domain Admins", "an")]);
    tick(&mut db, T + 89 * DAY);
    assert_eq!(faults(&db, "overdue", false), 0);
    tick(&mut db, T + 90 * DAY);
    tick(&mut db, T + 91 * DAY);
    assert_eq!((faults(&db, "overdue", false), count(&db, "SELECT count(*) FROM incidents_case WHERE low=1")), (1, 1));
    reviewed(&db, T + 92 * DAY, &[], "");
    tick(&mut db, T + 92 * DAY);
    assert_eq!(faults(&db, "overdue", true), 0);
    db::set(&db, due::DAYS, "10").unwrap();
    assert_eq!(due::due_at(&db).unwrap(), Some(T + 102 * DAY));
    tick(&mut db, T + 102 * DAY);
    assert_eq!((faults(&db, "overdue", false), faults(&db, "overdue", true)), (2, 1));
}

#[test]
fn account_names_are_for_an_operator_only() {
    let db = database();
    take(&db, T, &[("Domain Admins", "secretname")]);
    take(&db, T + 1, &[("Domain Admins", "secretname"), ("Domain Admins", "othername")]);
    let run = reviewed(&db, T + 2, &["othername"], "C-9");
    for lang in [Lang::Vi, Lang::En] {
        let reader = open(&db, lang, Role::Reader, "", None);
        assert!(reader.contains("Domain Admins") && !reader.contains("secretname") && !reader.contains("othername"), "{reader}");
        let operator = open(&db, lang, Role::Operator, "", None);
        assert!(operator.contains("secretname") && operator.contains("othername"), "{operator}");
    }
    assert!(DESK.views.iter().any(|v| v.path == "csv" && v.need == Role::Operator));
    let logged = everything(&db, "SELECT action||' '||ref||' '||detail FROM base_audit") + &everything(&db, "SELECT ref||data FROM base_event");
    assert!(logged.contains("Domain Admins") && logged.contains(&format!("review.close {run}")), "{logged}");
    assert!(!logged.contains("secretname") && !logged.contains("othername"), "{logged}");
}

#[test]
fn a_line_without_account_or_with_a_stray_quote_ends_nobody() {
    let db = database();
    take(&db, T, &[("Domain Admins", "u1"), ("Domain Admins", "u2"), ("Domain Admins", "u3")]);
    reviewed(&db, T + 1, &["u3"], "");
    let tasks = |db: &Connection| count(db, "SELECT count(*) FROM review_task WHERE done IS NULL");
    for text in
        ["Domain Admins,,,true,2027-01-10\n", "Domain Admins,u1,,true,2027-01-10\n\"Domain Admins,u2,,true,2027-01-10\nDomain Admins,u3,,true,2027-01-10\n"]
    {
        let look = rights::look(&db, &format!("{HEAD}{text}"), T + 2).unwrap();
        assert_eq!((look.refused.len(), look.gone.len()), (1, 0), "{text}");
        let _ = rights::take(&db, T + 2, "lan", &format!("{HEAD}{text}"));
        assert_eq!((rights::current(&db).unwrap().len(), tasks(&db)), (3, 1), "{text}");
    }
}

#[test]
fn the_proof_names_the_quarter_in_which_the_review_was_opened() {
    let db = database();
    take(&db, T, &[("Domain Admins", "u1")]);
    let run = rights::open(&db, T, "lan").unwrap();
    answer(&db, T, run, &[]);
    rights::close(&db, T + 100 * DAY, "lan", Role::Operator, run, "A.5.18").unwrap();
    let words = everything(&db, "SELECT data FROM base_event WHERE kind='control.proof'");
    assert!(words.contains(&rights::quarter(T)) && !words.contains(&rights::quarter(T + 100 * DAY)), "{words}");
}

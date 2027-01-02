use crate::{KINDS, MODULE, Put, desk::DESK, due, kind, loose, pretend, put, restore, store};
use base::{
    Ctx, DAY, Lang, Module, Value, asset, db,
    desk::{Answer, Done, Fields, Refused, Visit},
    rusqlite::Connection,
    text,
    user::{Role, Way, Who},
};

const ALL: [Module; 2] = [MODULE, incidents::MODULE];
/// Some noon in January 2027.
const T: i64 = 1_800_000_000_000;

fn database() -> Connection {
    db::for_test(&ALL)
}

fn day(from: i64) -> String {
    text::day(T + from * DAY)
}

fn add(db: &Connection, kind: &str, code: &str, values: &[(&str, &str)]) -> Put {
    put(db, T, "importer", kind, code, values).unwrap()
}

fn refused(db: &Connection, kind: &str, code: &str, values: &[(&str, &str)]) -> String {
    let refusal = put(db, T, "importer", kind, code, values).unwrap_err();
    refusal.downcast_ref::<Refused>().expect("a refusal").text(Lang::Vi).to_string()
}

fn count(db: &Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn id(db: &Connection, code: &str) -> i64 {
    db.query_row("SELECT id FROM register_row WHERE code=?1", [code], |r| r.get(0)).unwrap()
}

fn device(db: &Connection, name: &str, address: &str) -> i64 {
    let site = asset::site(db, "Main").unwrap();
    let zone = asset::zone(db, site, "Hall").unwrap();
    asset::add(db, T, zone, name, address).unwrap()
}

/// The deadline job, and what the incidents make of its events.
fn tick(db: &mut Connection, now: i64) {
    for module in ALL {
        for job in module.jobs {
            if let base::job::Work::Short(f) = job.work {
                f(db, now).unwrap();
            }
        }
    }
}

const OPEN: &str = "SELECT count(*) FROM incidents_case WHERE ended IS NULL AND ref LIKE 'register:%' AND low=1";
const EVER: &str = "SELECT count(*) FROM incidents_case WHERE ref LIKE 'register:%'";

fn visit<T2>(db: &Connection, lang: Lang, role: Role, id: Option<i64>, sent: &[(&str, &str)], run: impl FnOnce(&Visit) -> T2) -> T2 {
    let sent = Fields(sent.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect());
    let who = Who { name: "lan".into(), role, way: Way::Setup };
    let modules: Vec<&Module> = ALL.iter().collect();
    let c = Ctx { db, now: T, lang };
    run(&Visit { c, who: &who, me: None, id, sent: &sent, found: &Ok(None), site: "", demo: base::demo::Demo::Off, modules: &modules, every: &ALL })
}

/// The title and the text of a page, or the text of a file.
fn open(db: &Connection, lang: Lang, role: Role, path: &str, id: Option<i64>, sent: &[(&str, &str)]) -> String {
    let view = DESK.views.iter().find(|v| v.path == path).unwrap();
    match visit(db, lang, role, id, sent, |v| (view.build)(v)).unwrap() {
        Answer::Page(p) => format!("{}\n{}\n{}", p.title, p.right.text(), p.body.text()),
        Answer::File { bytes, .. } => String::from_utf8(bytes).unwrap(),
        Answer::Missing => "missing".into(),
        _ => panic!("{path}: neither a page nor a file"),
    }
}

fn act(db: &Connection, path: &str, sent: &[(&str, &str)]) -> base::Result<String> {
    let act = DESK.acts.iter().find(|a| a.path == path).unwrap();
    visit(db, Lang::En, Role::Operator, None, sent, |v| (act.run)(v)).map(|done| match done {
        Done::Go(to) => to,
        _ => panic!("{path}: does not go on"),
    })
}

#[test]
fn a_row_is_added_once_changed_and_kept_where_the_value_is_empty() {
    let db = database();
    let values = [("Tên", "Công ty Mẫu"), ("Email", "a@example.com")];
    assert_eq!(add(&db, "Nhà cung cấp", "NCC-01", &values), Put::Added);
    assert_eq!(add(&db, "supplier", "ncc-01", &values), Put::Same);
    assert_eq!(add(&db, "supplier", "NCC-01", &[("Email", ""), ("Giờ hỗ trợ", "8-17")]), Put::Changed);
    let row = store::one(&db, id(&db, "NCC-01")).unwrap().unwrap();
    assert_eq!((row.get("email"), row.get("hours"), row.get("name")), ("a@example.com", "8-17", "Công ty Mẫu"));
    assert_eq!(count(&db, "SELECT count(*) FROM register_row"), 1);
    assert_eq!(count(&db, "SELECT count(*) FROM base_audit WHERE action LIKE 'register.%'"), 2);
}

#[test]
fn a_refusal_names_the_column_and_writes_nothing() {
    let db = database();
    for (kind, values, names) in [
        ("vlan", vec![("Số VLAN", "5000")], "Số VLAN"),
        ("vlan", vec![("Số VLAN", "1.000")], "Số VLAN"),
        ("vlan", vec![("Tên", "x")], "Số VLAN"),
        ("vlan", vec![("Số VLAN", "10"), ("Màu", "xanh")], "Màu"),
        ("vlan", vec![("Số VLAN", "10"), ("Số VLAN", "11")], "Số VLAN"),
        ("vlan", vec![("Số VLAN", "10"), ("Mã", "KHAC")], "Mã"),
        ("domain", vec![("Tên miền", "vi-du.example"), ("Ngày hết hạn", "31/01/2027")], "Ngày hết hạn"),
        ("domain", vec![("Tên miền", "vi-du.example"), ("Ngày hết hạn", "2027-02-30")], "Ngày hết hạn"),
        ("domain", vec![("Tên miền", "vi-du.example"), ("Tự gia hạn", "maybe")], "Tự gia hạn"),
        ("supplier", vec![("Tên", "x"), ("Loại", "không rõ là gì")], "Loại"),
    ] {
        let said = refused(&db, kind, "X-1", &values);
        assert!(said.contains(names), "{values:?}: {said}");
    }
    assert!(refused(&db, "Không có", "X-1", &[]).contains("Không có"));
    assert!(refused(&db, "supplier", " ", &[("Tên", "x")]).contains("Mã"));
    assert_eq!(count(&db, "SELECT count(*) FROM register_row"), 0);
}

#[test]
fn a_removed_row_stays_in_the_table_and_comes_back_without_its_old_values() {
    let db = database();
    add(&db, "supplier", "NCC-01", &[("Tên", "Công ty Mẫu"), ("Email", "a@example.com")]);
    let row = id(&db, "NCC-01");
    store::remove(&db, T, "lan", row).unwrap();
    assert!(store::one(&db, row).unwrap().is_none());
    assert!(store::remove(&db, T, "lan", row).is_err());
    assert_eq!(count(&db, "SELECT count(*) FROM register_row WHERE removed IS NOT NULL"), 1);
    assert_eq!(add(&db, "supplier", "ncc-01", &[("Tên", "Công ty Khác")]), Put::Added);
    let back = store::one(&db, row).unwrap().unwrap();
    assert_eq!((back.get("name"), back.get("email")), ("Công ty Khác", ""));
}

#[test]
fn a_reference_to_nothing_is_a_warning_until_the_row_is_there() {
    let db = database();
    add(&db, "contract", "HD-01", &[("Mã nhà cung cấp", "ncc-01"), ("Nội dung", "Bảo trì")]);
    let found = loose(&db).unwrap();
    assert_eq!(
        found.iter().map(|l| (l.kind, l.code.as_str(), l.head, l.value.as_str())).collect::<Vec<_>>(),
        [("contract", "HD-01", "Mã nhà cung cấp", "ncc-01")]
    );
    add(&db, "supplier", "NCC-01", &[("Tên", "Công ty Mẫu")]);
    assert!(loose(&db).unwrap().is_empty());
}

#[test]
fn rows_hang_on_devices_by_code_or_name_and_one_device_has_one_row_of_a_kind() {
    let mut db = database();
    let first = device(&db, "VP-SW-01", "192.0.2.1");
    // The sheet of the servers comes before the sheet that says which device TB-01 is.
    add(&db, "server", "TB-01", &[("Vai trò", "Máy chủ")]);
    assert_eq!(loose(&db).unwrap().len(), 1);
    add(&db, "device", "TB-01", &[("Tên", "vp-sw-01"), ("Hết bảo hành", &day(500))]);
    assert!(loose(&db).unwrap().is_empty());
    tick(&mut db, T);
    assert_eq!(count(&db, &format!("SELECT count(*) FROM register_row WHERE device={first}")), 2);
    let lines = visit(&db, Lang::En, Role::Reader, None, &[], |v| DESK.about.unwrap()(v, first)).unwrap();
    assert_eq!(lines.iter().map(|l| l.kind.as_str()).collect::<Vec<_>>(), ["Devices", "Servers and virtual machines"]);
    assert!(refused(&db, "server", "VP-SW-01", &[]).contains("TB-01"));
    assert!(refused(&db, "device", "TB-09", &[("Tên", "192.0.2.1")]).contains("TB-01"));
    let second = device(&db, "VP-SW-02", "192.0.2.2");
    assert!(refused(&db, "server", "TB-01", &[("Mã thiết bị", &format!("#{second}"))]).contains("Mã thiết bị"));
}

#[test]
fn a_deadline_is_told_once_on_its_day_and_ends_when_the_date_moves() {
    let mut db = database();
    add(&db, "contract", "HD-01", &[("Mã nhà cung cấp", "NCC-01"), ("Nội dung", "Bảo trì"), ("Đến ngày", &day(40))]);
    tick(&mut db, T);
    assert_eq!(count(&db, EVER), 0);
    // The administrator chooses the number of days.
    db::set(&db, due::DAYS, "40").unwrap();
    tick(&mut db, T);
    tick(&mut db, T + DAY);
    tick(&mut db, T + 2 * DAY);
    assert_eq!((count(&db, EVER), count(&db, OPEN)), (1, 1));
    add(&db, "contract", "HD-01", &[("Đến ngày", &day(400))]);
    tick(&mut db, T + 2 * DAY);
    assert_eq!((count(&db, EVER), count(&db, OPEN)), (1, 0));
    // A new date comes near again.
    tick(&mut db, T + 361 * DAY);
    assert_eq!((count(&db, EVER), count(&db, OPEN)), (2, 1));
}

#[test]
fn the_number_of_days_of_a_row_counts_before_the_general_one() {
    let mut db = database();
    add(&db, "domain", "TM-01", &[("Tên miền", "vi-du.example"), ("Ngày hết hạn", &day(50)), ("Nhắc trước (ngày)", "60")]);
    add(&db, "domain", "TM-02", &[("Tên miền", "khac.example"), ("Ngày hết hạn", &day(20)), ("Nhắc trước (ngày)", "10")]);
    tick(&mut db, T);
    assert_eq!(count(&db, OPEN), 1);
    assert_eq!(count(&db, "SELECT count(*) FROM register_alarm a JOIN register_row r ON r.id=a.row WHERE r.code='TM-01'"), 1);
}

#[test]
fn every_kind_of_date_is_a_deadline_with_who_is_responsible() {
    let db = database();
    device(&db, "VP-UPS-01", "192.0.2.3");
    db.execute("UPDATE base_asset SET owner='Tổ mạng'", []).unwrap();
    add(&db, "person", "NV-01", &[("Họ tên", "Nguyễn Văn An")]);
    add(&db, "ups", "VP-UPS-01", &[("Ngày thay pin", "2024-01-15"), ("Tuổi pin tối đa (năm)", "3")]);
    add(&db, "licence", "BQ-01", &[("Tên phần mềm", "Mẫu"), ("Mã nhà cung cấp", "NCC-01"), ("Hết hạn", &day(1))]);
    add(&db, "certificate", "CT-01", &[("Tên", "Mẫu"), ("Ngày hết hạn", &day(2)), ("Người phụ trách", "nv-01")]);
    // No date, no deadline.
    add(&db, "ups", "UPS-KHAC", &[("Ngày thay pin", "2024-01-15")]);
    let all = due::all(&db, T).unwrap();
    let seen: Vec<_> = all.iter().map(|d| (d.row.code.as_str(), d.what, d.who.as_str())).collect();
    // The battery is due today, so it stands first.
    assert_eq!(seen, [("VP-UPS-01", "battery", "Tổ mạng"), ("BQ-01", "end", ""), ("CT-01", "end", "Nguyễn Văn An")]);
    assert_eq!(all[0].due, "2027-01-15");
    db.execute("UPDATE base_asset SET removed=1", []).unwrap();
    assert_eq!(due::all(&db, T).unwrap().len(), 2);
}

#[test]
fn a_reminder_set_aside_or_a_removed_row_ends_the_fault() {
    let mut db = database();
    add(&db, "domain", "TM-01", &[("Tên miền", "vi-du.example"), ("Ngày hết hạn", &day(5))]);
    add(&db, "domain", "TM-02", &[("Tên miền", "khac.example"), ("Ngày hết hạn", &day(6))]);
    tick(&mut db, T);
    assert_eq!(count(&db, OPEN), 2);
    let row = id(&db, "TM-01").to_string();
    assert!(act(&db, "aside", &[("row", &row), ("what", "end"), ("due", &day(4))]).is_err());
    let sent = [("row", row.as_str()), ("what", "end"), ("due", &day(5))];
    act(&db, "aside", &sent).unwrap();
    act(&db, "aside", &sent).unwrap();
    store::remove(&db, T, "lan", id(&db, "TM-02")).unwrap();
    tick(&mut db, T + DAY);
    assert_eq!((count(&db, EVER), count(&db, OPEN)), (2, 0));
    assert_eq!(count(&db, "SELECT count(*) FROM base_audit WHERE action='register.aside'"), 1);
    assert!(due::all(&db, T).unwrap()[0].aside);
    // A new date is told again.
    add(&db, "domain", "TM-01", &[("Ngày hết hạn", &day(7))]);
    tick(&mut db, T + DAY);
    assert_eq!(count(&db, OPEN), 1);
}

fn test_of(backup: i64, result: &str, at: i64, control: &str) -> Vec<(&'static str, String)> {
    let all = [
        ("backup", backup.to_string()),
        ("day", day(at)),
        ("tester", "An".into()),
        ("result", result.into()),
        ("restored", "Một thư mục".into()),
        ("control", control.into()),
    ];
    all.into()
}

fn prove(db: &Connection, sent: &[(&str, String)]) -> base::Result<String> {
    let sent: Vec<(&str, &str)> = sent.iter().map(|(a, b)| (*a, b.as_str())).collect();
    act(db, "prove", &sent)
}

#[test]
fn a_backup_is_due_until_a_restore_test_has_worked() {
    let mut db = database();
    let due_of = |db: &Connection| due::all(db, T).unwrap()[0].due.clone();
    add(&db, "backup", "BK-01", &[("Tên", "Sao lưu")]);
    let backup = id(&db, "BK-01");
    tick(&mut db, T);
    assert_eq!(count(&db, OPEN), 0);
    db.execute("UPDATE register_row SET created=created-180*86400000", []).unwrap();
    tick(&mut db, T);
    assert_eq!(count(&db, OPEN), 1);
    add(&db, "backup", "BK-01", &[("Lần thử khôi phục", &day(-1))]);
    assert_eq!(due_of(&db), day(179), "what the workbook says counts until a test is written here");
    prove(&db, &test_of(backup, "worked", -10, "")).unwrap();
    tick(&mut db, T);
    assert_eq!((due_of(&db), count(&db, OPEN)), (day(170), 0));
    // The newest one counts: a restore that failed is to be tried again now, whatever worked before.
    for result in ["failed", "partly"] {
        prove(&db, &test_of(backup, result, 0, "")).unwrap();
        // Not in the same moment as the fault before, which had the same day.
        tick(&mut db, T + 1);
        assert_eq!((due_of(&db), count(&db, OPEN)), (day(0), 1), "{result}");
    }
    prove(&db, &test_of(backup, "worked", 0, "")).unwrap();
    tick(&mut db, T);
    assert_eq!((due_of(&db), count(&db, OPEN)), (day(180), 0));
    // A backup that was removed and written down again has no test yet.
    store::remove(&db, T, "lan", backup).unwrap();
    add(&db, "backup", "BK-01", &[("Tên", "Sao lưu mới"), ("Lần thử khôi phục", &day(-100))]);
    assert_eq!(id(&db, "BK-01"), backup);
    db.execute("UPDATE register_row SET created=created+1", []).unwrap();
    assert_eq!(due_of(&db), day(80));
    db.execute("UPDATE register_row SET created=created-1", []).unwrap();
    db::set(&db, due::RESTORE_DAYS, "20").unwrap();
    tick(&mut db, T);
    assert_eq!((due::all(&db, T).unwrap()[0].due.clone(), count(&db, OPEN)), (day(20), 1));
}

#[test]
fn a_restore_test_is_written_once_and_tells_the_control() {
    let db = database();
    add(&db, "backup", "BK-01", &[("Tên", "Sao lưu")]);
    let backup = id(&db, "BK-01");
    assert!(prove(&db, &test_of(backup, "worked", 1, "")).is_err());
    assert!(prove(&db, &test_of(backup, "", 0, "")).is_err());
    assert!(prove(&db, &test_of(backup + 1, "worked", 0, "")).is_err());
    let sent = test_of(backup, "worked", 0, "BP-07");
    prove(&db, &sent).unwrap();
    assert!(prove(&db, &sent).unwrap_err().to_string().contains("already"));
    assert_eq!(restore::tests(&db, Some(backup)).unwrap().len(), 1);
    assert_eq!(count(&db, "SELECT count(*) FROM base_event WHERE kind='control.proof'"), 1);
    let data: String = db.query_row("SELECT data FROM base_event WHERE kind='control.proof'", [], |r| r.get(0)).unwrap();
    let data: Value = base::serde_json::from_str(&data).unwrap();
    assert_eq!((data["control"].as_str(), data["day"].as_str(), data["who"].as_str()), (Some("BP-07"), Some(day(0).as_str()), Some("An")));
    assert_eq!(data["result"], "worked");
    assert!(data["words"].as_str().unwrap().contains("BK-01"));
    // The history outlives the row.
    store::remove(&db, T, "lan", backup).unwrap();
    assert!(prove(&db, &test_of(backup, "failed", 0, "")).is_err());
    assert!(open(&db, Lang::En, Role::Reader, "restore", None, &[]).contains("BK-01"));
    assert!(open(&db, Lang::En, Role::Reader, "restore-csv", None, &[]).contains("BK-01"));
}

#[test]
fn only_an_operator_may_change() {
    assert!(DESK.acts.iter().all(|a| a.need == Role::Operator));
    assert!(DESK.views.iter().all(|v| v.need == if v.path == "new" { Role::Operator } else { Role::Reader }));
    let db = database();
    add(&db, "backup", "BK-01", &[("Tên", "Sao lưu")]);
    let backup = id(&db, "BK-01");
    db.execute("UPDATE register_row SET created=created-180*86400000", []).unwrap();
    for (path, id, sent) in
        [("row", Some(backup), vec![]), ("list", None, vec![("kind", "backup")]), ("restore", Some(backup), vec![]), ("deadlines", None, vec![])]
    {
        let read = open(&db, Lang::En, Role::Reader, path, id, &sent);
        assert!(!read.contains("method=\"post\"") && !read.contains("/register/new"), "{path}: {read}");
        let work = open(&db, Lang::En, Role::Operator, path, id, &sent);
        assert!(work.contains("method=\"post\"") || work.contains("/register/new"), "{path}");
    }
}

#[test]
fn how_to_reach_a_person_is_for_who_works_with_the_register_and_never_in_the_log() {
    let db = database();
    add(&db, "person", "NV-01", &[("Họ tên", "Nguyễn Văn An"), ("Email", "an@example.com"), ("Điện thoại", "0900000000")]);
    add(&db, "person", "NV-01", &[("Email", "an2@example.com"), ("Điện thoại", "0900000001")]);
    let row = Some(id(&db, "NV-01"));
    for (path, id, sent) in [("row", row, vec![]), ("list", None, vec![("kind", "person")]), ("csv", None, vec![("kind", "person")])] {
        for (role, may) in [(Role::Reader, false), (Role::Operator, true)] {
            let seen = open(&db, Lang::En, role, path, id, &sent);
            assert!(seen.contains("Nguyễn Văn An"), "{path}: {seen}");
            assert_eq!((seen.contains("an2@example.com"), seen.contains("0900000001")), (may, may), "{path}");
        }
    }
    let found = |words: &str, role| visit(&db, Lang::En, role, None, &[], |v| crate::share::search(v, words).unwrap().len());
    assert_eq!((found("0900000001", Role::Reader), found("0900000001", Role::Operator), found("nv-01", Role::Reader)), (0, 1, 1));
    assert_eq!(count(&db, "SELECT count(*) FROM base_audit WHERE detail LIKE '%090000000%' OR detail LIKE '%@example.com%'"), 0);
}

#[test]
fn the_form_adds_changes_and_removes_and_does_not_write_over_another_change() {
    let db = database();
    let new = [("kind", "supplier"), ("code", "NCC-01"), ("f_name", "Công ty Mẫu"), ("f_email", "a@example.com")];
    let to = act(&db, "save", &new).unwrap();
    let row = id(&db, "NCC-01");
    assert_eq!(to, format!("/register/row/{row}"));
    assert!(act(&db, "save", &new).unwrap_err().to_string().contains("NCC-01"));
    let (row_text, stamp) = (row.to_string(), T.to_string());
    let change = [("kind", "supplier"), ("id", &row_text), ("stamp", &stamp), ("f_name", "Công ty Mẫu"), ("f_email", "")];
    assert!(act(&db, "save", &[("kind", "supplier"), ("id", &row_text), ("stamp", "1"), ("f_name", "x")]).is_err());
    act(&db, "save", &change).unwrap();
    assert_eq!(store::one(&db, row).unwrap().unwrap().get("email"), "");
    let history = open(&db, Lang::En, Role::Reader, "row", Some(row), &[]);
    assert!(history.contains("a@example.com") && history.contains("lan"), "{history}");
    assert_eq!(act(&db, "remove", &[("id", &row_text)]).unwrap(), "/register/list?kind=supplier");
    assert_eq!(open(&db, Lang::En, Role::Reader, "row", Some(row), &[]), "missing");
}

#[test]
fn a_list_is_searched_and_sorted_by_numbers() {
    let db = database();
    for (code, number, name) in [("V-A", "100", "KHÁCH"), ("V-B", "9", "SERVER"), ("V-C", "20", "Khách mời")] {
        add(&db, "vlan", code, &[("Số VLAN", number), ("Tên", name)]);
    }
    let order = |text: &str| {
        let mut at: Vec<(usize, &str)> = ["V-A", "V-B", "V-C"].into_iter().filter_map(|c| text.find(c).map(|i| (i, c))).collect();
        at.sort();
        at.into_iter().map(|x| x.1).collect::<Vec<_>>()
    };
    let csv = |sent: &[(&str, &str)]| open(&db, Lang::Vi, Role::Reader, "csv", None, sent);
    assert_eq!(order(&csv(&[("kind", "vlan"), ("sort", "number")])), ["V-B", "V-C", "V-A"]);
    assert_eq!(order(&csv(&[("kind", "vlan"), ("sort", "number"), ("down", "1")])), ["V-A", "V-C", "V-B"]);
    assert_eq!(order(&csv(&[("kind", "vlan"), ("q", "khach")])), ["V-A", "V-C"]);
    assert!(csv(&[("kind", "vlan")]).starts_with("\u{feff}Mã,Số VLAN,Tên,"));
    let hits = visit(&db, Lang::En, Role::Reader, None, &[], |v| DESK.search.unwrap()(v, "khach moi")).unwrap();
    assert_eq!(hits.len(), 1);
}

#[test]
fn the_kinds_and_the_settings_hold_together() {
    for k in KINDS {
        let mut keys: Vec<&str> = k.fields.iter().map(|f| f.key).collect();
        let mut heads: Vec<&str> = k.fields.iter().map(|f| f.vi).collect();
        keys.sort();
        heads.sort();
        assert!(keys.windows(2).all(|w| w[0] != w[1]) && heads.windows(2).all(|w| w[0] != w[1]), "{}", k.id);
        assert!(k.title.is_empty() || k.field(k.title).is_some(), "{}", k.id);
        assert!(k.fields.iter().all(|f| !matches!(f.kind, crate::Type::Ref(to) if kind(to).is_none())), "{}", k.id);
        assert_eq!((kind(k.id).unwrap().id, kind(k.vi).unwrap().id), (k.id, k.id));
    }
    let valid = |key: &str, value: &str| (DESK.settings.iter().find(|s| s.key == key).unwrap().valid)(value);
    assert!(valid(due::DAYS, "1") && valid(due::DAYS, "365") && !valid(due::DAYS, "0") && !valid(due::DAYS, "366"));
    assert!(valid(due::RESTORE_DAYS, "180") && !valid(due::RESTORE_DAYS, "0") && !valid(due::RESTORE_DAYS, ""));
}

#[test]
fn the_demo_fills_every_page_in_both_languages() {
    let mut db = database();
    for n in 1..=4 {
        device(&db, &format!("VP-{n}"), &format!("192.0.2.{n}"));
    }
    pretend(&mut db, T).unwrap();
    pretend(&mut db, T).unwrap();
    assert!(loose(&db).unwrap().is_empty());
    assert_eq!(count(&db, "SELECT count(*) FROM register_proof"), 1);
    assert!(due::all(&db, T).unwrap().iter().filter(|d| d.left <= d.lead).count() >= 5);
    for lang in [Lang::Vi, Lang::En] {
        for path in ["", "deadlines", "restore", "restore-csv"] {
            assert!(!open(&db, lang, Role::Admin, path, None, &[]).is_empty());
        }
        for k in KINDS {
            for path in ["list", "csv", "new"] {
                assert!(!open(&db, lang, Role::Admin, path, None, &[("kind", k.id)]).is_empty());
            }
        }
        let rows = store::rows(&db, None).unwrap();
        for row in &rows {
            assert!(open(&db, lang, Role::Admin, "row", Some(row.id), &[]).contains(&row.code));
            assert!(open(&db, lang, Role::Reader, "row", Some(row.id), &[]).contains(&row.code));
        }
        assert!(!visit(&db, lang, Role::Reader, None, &[], |v| DESK.todo.unwrap()(v)).unwrap().is_empty());
    }
}

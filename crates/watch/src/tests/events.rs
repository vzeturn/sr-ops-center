//! Windows events and events of SR Vigil. The XML is made up, in the shape the system renders.

use super::{NOW, device, incidents, modules, one};
use crate::{
    desk::DESK,
    eventlog::{self, Batch, Fail},
    store,
    winevent::{self, high_group},
};
use base::{
    Ctx, DAY, HOUR, Lang, MINUTE, Module, db,
    desk::{Answer, Fields, Visit},
    rusqlite::Connection,
    user::{Role, Way, Who},
};
use std::cell::RefCell;

const SECURITY: &str = "Microsoft-Windows-Security-Auditing";

/// An event of `minute` minutes after NOW.
fn xml(provider: &str, id: u32, channel: &str, computer: &str, level: u8, minute: i64, body: &str) -> String {
    // NOW is 2027-01-15 08:00 UTC.
    let time = format!("2027-01-15T{:02}:{:02}:00.0000000Z", 8 + minute / 60, minute % 60);
    format!(
        "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='{provider}' Guid='{{0}}'/><EventID Qualifiers='0'>{id}</EventID><Level>{level}</Level><TimeCreated SystemTime='{time}'/><Channel>{channel}</Channel><Computer>{computer}</Computer><Security/></System>{body}</Event>"
    )
}

fn data(values: &[(&str, &str)]) -> String {
    let inner: String = values.iter().map(|(n, v)| format!("<Data Name='{n}'>{v}</Data>")).collect();
    format!("<EventData>{inner}</EventData>")
}

fn security(id: u32, computer: &str, minute: i64, values: &[(&str, &str)]) -> String {
    xml(SECURITY, id, "Security", computer, 0, minute, &data(values))
}

fn failed(computer: &str, minute: i64, user: &str, address: &str) -> String {
    security(4625, computer, minute, &[("TargetUserName", user), ("IpAddress", address)])
}

fn vigil(id: u32, level: u8, kind: &str) -> String {
    let said = format!(
        "{{&quot;seq&quot;:7,&quot;ts&quot;:1,&quot;actor&quot;:&quot;guard&quot;,&quot;kind&quot;:&quot;{kind}&quot;,&quot;target&quot;:&quot;tool.exe &amp; child&quot;,&quot;details&quot;:{{&quot;why&quot;:&quot;50\\u0025 sure&quot;}}}}"
    );
    xml("Vigil", id, "Application", "PC-01", level, 0, &format!("<EventData><Data>{said}</Data></EventData>"))
}

fn told(xml: &str) -> Option<winevent::Event> {
    winevent::tell(xml, NOW + HOUR)
}

#[test]
fn only_the_named_events_become_messages() {
    let e = told(&failed("pc-01.example.test", 1, "Alice", "::ffff:192.0.2.7")).unwrap();
    assert_eq!((e.at, e.computer.as_str()), (NOW + MINUTE, "pc-01.example.test"));
    assert_eq!((e.told.code.as_str(), e.told.from.as_str(), e.told.account.as_str()), ("4625", "192.0.2.7", "alice"));
    assert_eq!(e.message.text, "winevent security 4625: sign-in failed from 192.0.2.7, account \"Alice\"");
    for local in ["-", "::1", "127.0.0.1", ""] {
        assert_eq!(told(&failed("PC-01", 0, "a", local)).unwrap().told.from, "", "{local}");
    }
    let locked = told(&security(4740, "DC-01", 0, &[("TargetUserName", "bob"), ("TargetDomainName", "PC-09")])).unwrap();
    assert_eq!(locked.message.text, "winevent security 4740: account \"bob\" locked, from computer \"PC-09\"");
    assert!(
        told(&security(4720, "DC-01", 0, &[("TargetUserName", "new"), ("SubjectUserName", "admin")]))
            .unwrap()
            .message
            .text
            .contains("\"new\" created by \"admin\"")
    );
    for (id, sid) in [(4728, "S-1-5-21-1-2-3-512"), (4732, "S-1-5-32-544"), (4756, "S-1-5-21-1-2-3-519")] {
        let e = told(&security(id, "DC-01", 0, &[("MemberName", "-"), ("MemberSid", "S-1-5-21-1-2-3-1104"), ("TargetSid", sid)])).unwrap();
        assert!(e.message.text.contains("\"S-1-5-21-1-2-3-1104\" added to group"), "{}", e.message.text);
    }
    assert!(told(&security(4732, "DC-01", 0, &[("TargetSid", "S-1-5-32-545")])).is_none());
    assert!(!high_group("S-1-5-21-1-2-3-513") && !high_group("S-1-5-32-555") && high_group("S-1-5-32-551"));
    let cleared = "<UserData><LogFileCleared xmlns='x'><SubjectUserName>admin</SubjectUserName></LogFileCleared></UserData>";
    let e = told(&xml("Microsoft-Windows-Eventlog", 1102, "Security", "PC-01", 4, 0, cleared)).unwrap();
    assert_eq!((e.message.severity, e.message.text.ends_with("cleared by \"admin\"")), (Some(2), true));
    let service = data(&[("ServiceName", "Tool"), ("ImagePath", "C:\\tool.exe &quot;-x&quot;"), ("AccountName", "LocalSystem")]);
    let e = told(&xml("Service Control Manager", 7045, "System", "PC-01", 4, 0, &service)).unwrap();
    assert_eq!(e.message.text, "winevent system 7045: new service \"Tool\" file \"C:\\tool.exe -x\" account \"LocalSystem\"");

    let e = told(&vigil(106, 3, "kill")).unwrap();
    assert_eq!((e.told.code.as_str(), e.message.app.as_str()), ("vigil:kill", "Vigil"));
    assert_eq!(e.message.text, "winevent vigil kill: guard tool.exe & child {why:50% sure}");
    for kind in ["respawn_kill", "panic", "health"] {
        assert_eq!(told(&vigil(110, 3, kind)).unwrap().told.code, format!("vigil:{kind}"));
    }
    // Information only, another kind, and an id below those of Vigil.
    assert!(told(&vigil(106, 4, "kill")).is_none() && told(&vigil(104, 3, "decision")).is_none() && told(&vigil(1, 3, "kill")).is_none());

    // The same number from another source or channel is something else.
    assert!(told(&xml("Other", 4625, "Security", "PC-01", 0, 0, "")).is_none());
    assert!(told(&xml(SECURITY, 4625, "Application", "PC-01", 0, 0, "")).is_none());
    assert!(told(&security(4624, "PC-01", 0, &[])).is_none());
    // Without a computer nobody is meant; a time ahead of the clock is taken as now; noise is nothing.
    assert!(told(&failed("", 0, "a", "-")).is_none());
    assert_eq!(told(&failed("PC-01", 600, "a", "-")).unwrap().at, NOW + HOUR);
    for noise in ["", "<", "<Event><System></Event>", "&&&<><>", "<Computer>a</Computer><EventID>4625</EventID>", "<Data Name='x'>&#xFFFFFFFF;&bad"] {
        assert!(told(noise).is_none(), "{noise}");
    }
    let long = told(&failed("PC-01", 0, &"ơ".repeat(9000), "-")).unwrap();
    assert!(long.message.text.len() <= 2048);
}

#[test]
fn words_never_make_an_event_and_events_are_not_read_as_words() {
    for r in crate::rules::RULES {
        assert!(!r.matches("winevent security 1102: the log was cleared by \"x\"") || !r.events.contains(&"1102"));
    }
    let mut db = db::for_test(&modules());
    device(&db, "PC-01", "192.0.2.1");
    // A service whose name reads like a broken power supply is a new service, not a broken power supply.
    let service = data(&[("ServiceName", "power supply fail"), ("ImagePath", "x"), ("AccountName", "y")]);
    run(&mut db, NOW, &[xml("Service Control Manager", 7045, "System", "PC-01", 4, 0, &service)]);
    assert_eq!(rules_open(&db), "service_new");
}

fn on(db: &Connection) {
    db::set(db, eventlog::ON, "on").unwrap();
    db::set(db, eventlog::CHANNELS, "Security").unwrap();
}

/// One turn in which the only channel gives these events.
fn run(db: &mut Connection, now: i64, events: &[String]) {
    on(db);
    eventlog::turn(db, now, |_, _, _, _| Ok(Batch { events: events.to_vec(), bookmark: Some("<b/>".into()) })).unwrap();
}

fn rules_open(db: &Connection) -> String {
    db.query_row("SELECT COALESCE(group_concat(rule, ' '), '') FROM (SELECT rule FROM watch_open ORDER BY rule)", [], |r| r.get(0)).unwrap()
}

fn text_of(db: &Connection, sql: &str) -> String {
    db.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn many_from_one_address_or_to_one_account_is_a_fault() {
    let mut db = db::for_test(&modules());
    device(&db, "PC-01", "192.0.2.1");
    // No address and a different account each time says nothing.
    let many: Vec<String> = (0..12).map(|i| failed("PC-01", 0, &format!("user{i}"), "-")).collect();
    run(&mut db, NOW, &many);
    assert_eq!(rules_open(&db), "");
    // One address, many accounts.
    let many: Vec<String> = (0..10).map(|i| failed("PC-01", 1, &format!("other{i}"), "192.0.2.7")).collect();
    run(&mut db, NOW + MINUTE, &many);
    assert_eq!(rules_open(&db), "signin_failed");
    // One account, many addresses.
    let many: Vec<String> = (0..10).map(|i| failed("PC-01", 2, "Carol", &format!("192.0.2.{}", 20 + i))).collect();
    run(&mut db, NOW + 2 * MINUTE, &many);
    assert_eq!(rules_open(&db), "signin_failed signin_failed_account");
    let faults = text_of(&db, "SELECT group_concat(data, ' ') FROM base_event WHERE kind='fault.began'");
    assert!(faults.contains("192.0.2.7") && !faults.to_lowercase().contains("carol"), "{faults}");
    incidents(&mut db, NOW + 3 * MINUTE);
    assert_eq!(one(&db, "SELECT count(*) FROM incidents_case"), 2);
}

#[test]
fn each_other_event_has_its_rule() {
    let mut db = db::for_test(&modules());
    device(&db, "PC-01", "192.0.2.1");
    let cleared = "<UserData><LogFileCleared><SubjectUserName>a</SubjectUserName></LogFileCleared></UserData>";
    let mut events = vec![
        security(4740, "PC-01", 0, &[("TargetUserName", "a")]),
        security(4720, "PC-01", 0, &[("TargetUserName", "a")]),
        security(4732, "PC-01", 0, &[("TargetSid", "S-1-5-32-544")]),
        xml("Microsoft-Windows-Eventlog", 1102, "Security", "PC-01", 4, 0, cleared),
    ];
    events.extend(["kill", "panic", "health"].map(|kind| vigil(106, 3, kind)));
    run(&mut db, NOW, &events);
    assert_eq!(rules_open(&db), "account_created account_locked group_high log_cleared vigil_health vigil_kill vigil_panic");
    for r in crate::rules::RULES {
        assert!(r.name.iter().chain(&r.first).all(|t| !t.is_empty()), "{}", r.id);
    }
}

#[test]
fn a_backlog_read_late_makes_one_fault() {
    let mut db = db::for_test(&modules());
    device(&db, "PC-01", "192.0.2.1");
    let locked = |minute| security(4740, "PC-01", minute, &[("TargetUserName", "a")]);
    run(&mut db, NOW + DAY, &[locked(0)]);
    store::tick(&mut db, NOW + DAY + 10_000).unwrap();
    run(&mut db, NOW + DAY + 20_000, &[locked(1)]);
    assert_eq!(one(&db, "SELECT count(*) FROM base_event WHERE kind LIKE 'fault.%'"), 1);
}

#[test]
fn the_computer_named_in_the_event_is_the_device() {
    let mut db = db::for_test(&modules());
    let by_name = device(&db, "PC-01", "192.0.2.1");
    let by_address = device(&db, "Front desk", "pc-02.example.test");
    device(&db, "Twin", "192.0.2.3");
    device(&db, "twin", "192.0.2.4");
    let locked = |computer: &str| security(4740, computer, 0, &[("TargetUserName", "a")]);
    run(&mut db, NOW, &["pc-01.example.test", "PC-02", "TWIN", "nobody", "nobody"].map(locked));
    assert_eq!(text_of(&db, "SELECT group_concat(asset, ' ') FROM watch_msg ORDER BY id"), format!("{by_name} {by_address}"));
    assert_eq!(one(&db, "SELECT n FROM watch_sender WHERE ip='nobody'"), 2);
    assert_eq!(one(&db, "SELECT n FROM watch_sender WHERE ip='TWIN'"), 1);
}

#[test]
fn a_turn_keeps_its_place_and_reads_no_more_than_allowed() {
    let mut db = db::for_test(&modules());
    device(&db, "PC-01", "192.0.2.1");
    // Switched off, as installed: nothing is asked.
    eventlog::turn(&mut db, NOW, |_, _, _, _| panic!("read while off")).unwrap();
    db::set(&db, eventlog::ON, "on").unwrap();
    let asked = RefCell::new(Vec::new());
    let reader = |name: &str, mark: Option<&str>, since: i64, most: usize| {
        asked.borrow_mut().push((name.to_string(), mark.map(str::to_string), since, most));
        match name {
            "Security" => Err(Fail::Denied),
            "Application" => Ok(Batch { events: Vec::new(), bookmark: None }),
            _ => Ok(Batch { events: vec![failed("PC-01", 0, "a", "-"); most], bookmark: Some(format!("at {most}")) }),
        }
    };
    eventlog::turn(&mut db, NOW, &reader).unwrap();
    let first = asked.take();
    assert_eq!(first.iter().map(|a| a.0.as_str()).collect::<Vec<_>>(), ["ForwardedEvents", "Security", "Application"]);
    assert!(first.iter().all(|a| a.1.is_none() && a.2 == NOW - HOUR));
    assert!(first.iter().map(|a| a.3).sum::<usize>() >= eventlog::MOST && first[0].3 == 166);
    assert!(one(&db, "SELECT count(*) FROM watch_msg") as usize <= eventlog::MOST);
    // The next turn goes on from the bookmark; a channel that was not read keeps the oldest time of the first look.
    eventlog::turn(&mut db, NOW + MINUTE, &reader).unwrap();
    let next = asked.take();
    assert_eq!((next[0].1.as_deref(), next[1].1.clone(), next[1].2), (Some("at 166"), None, NOW - HOUR));
    assert_eq!(text_of(&db, "SELECT group_concat(name || '=' || problem, ' ') FROM watch_channel"), "ForwardedEvents= Security=denied Application=");

    let page = shown(&db);
    assert!(page.contains("May not be read") && page.contains("S-1-5-32-573") && page.contains("Reading"), "{page}");

    // A channel taken out of the list is forgotten, and switched off everything is.
    db::set(&db, eventlog::CHANNELS, "Application").unwrap();
    eventlog::turn(&mut db, NOW + MINUTE, &reader).unwrap();
    assert_eq!(asked.take()[0].3, eventlog::MOST);
    assert_eq!(one(&db, "SELECT count(*) FROM watch_channel"), 1);
    db::set(&db, eventlog::ON, "off").unwrap();
    eventlog::turn(&mut db, NOW + MINUTE, |_, _, _, _| panic!("read while off")).unwrap();
    assert_eq!(one(&db, "SELECT count(*) FROM watch_channel"), 0);
    assert!(shown(&db).contains("Switched off"));
}

#[test]
fn stopped_half_way_neither_messages_nor_the_place_are_kept() {
    let mut db = db::for_test(&modules());
    device(&db, "PC-01", "192.0.2.1");
    run(&mut db, NOW, &[failed("PC-01", 0, "a", "-")]);
    db.execute_batch("CREATE TRIGGER stop BEFORE INSERT ON watch_msg WHEN NEW.text LIKE '%\"b\"' BEGIN SELECT RAISE(ABORT, 'stop'); END").unwrap();
    let batch = |_: &str, _: Option<&str>, _: i64, _: usize| {
        Ok(Batch { events: vec![failed("PC-01", 1, "c", "-"), failed("PC-01", 1, "b", "-")], bookmark: Some("later".into()) })
    };
    assert!(eventlog::turn(&mut db, NOW + MINUTE, batch).is_err());
    assert_eq!(one(&db, "SELECT count(*) FROM watch_msg"), 1);
    assert_eq!(text_of(&db, "SELECT bookmark FROM watch_channel"), "<b/>");
}

#[test]
fn channel_names_are_checked() {
    assert_eq!(eventlog::channels(eventlog::USUAL_CHANNELS).unwrap().len(), 3);
    assert_eq!(eventlog::channels("Security; security,Microsoft-Windows-Sysmon/Operational").unwrap().len(), 2);
    for bad in ["", " , ", "a'b", "a\"]", "<x>", "a*"] {
        assert!(eventlog::channels(bad).is_none(), "{bad}");
    }
}

/// The page of the device messages, as an operator sees it.
fn shown(db: &Connection) -> String {
    let view = DESK.views.iter().find(|v| v.path.is_empty()).unwrap();
    let sent = Fields(Vec::new());
    let who = Who { name: "lan".into(), role: Role::Operator, way: Way::Setup };
    let all: [Module; 3] = modules();
    let on: Vec<&Module> = all.iter().collect();
    let c = Ctx { db, now: NOW, lang: Lang::En };
    let visit = Visit { c, who: &who, me: None, id: None, sent: &sent, found: &Ok(None), site: "", demo: base::demo::Demo::Off, modules: &on, every: &all };
    match (view.build)(&visit).unwrap() {
        Answer::Page(p) => p.body.text().to_string(),
        _ => panic!("no page"),
    }
}

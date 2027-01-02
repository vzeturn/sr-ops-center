use super::*;
use crate::patches::{self, State};

const TITLES: &str = "machine,patched,missing,cves,looked\n";

fn device(db: &Connection, name: &str, address: &str, critical: bool) -> i64 {
    let site = asset::site(db, "Main").unwrap();
    let zone = asset::zone(db, site, "Hall").unwrap();
    let id = asset::add(db, T, zone, name, address).unwrap();
    db.execute("UPDATE base_asset SET critical=?2 WHERE id=?1", base::rusqlite::params![id, critical]).unwrap();
    id
}

/// One line: name, days since the last patch, missing updates, days since the look.
fn line(machine: &str, patched: i64, missing: i64, looked: i64) -> String {
    format!("{machine},{},{missing},,{}\n", day(-patched), day(-looked))
}

fn take(db: &Connection, lines: &[String]) -> patches::Look {
    patches::take(db, T, "lan", &format!("{TITLES}{}", lines.concat())).unwrap()
}

fn states(db: &Connection) -> Vec<(String, State)> {
    patches::lines(db, T).unwrap().into_iter().map(|l| (l.name, l.state)).collect()
}

#[test]
fn machines_are_matched_by_name_then_address_and_never_made() {
    let db = database();
    let by_name = device(&db, "PC-Front", "192.0.2.10", false);
    let by_address = device(&db, "Printer desk", "192.0.2.11", false);
    device(&db, "Twin", "192.0.2.12", false);
    device(&db, "twin", "192.0.2.13", false);
    let text = format!("{TITLES}{}{}{}{}", line("pc-front.example.local", 1, 0, 0), line("192.0.2.11", 1, 0, 0), line("Twin", 1, 0, 0), line("GHOST", 1, 2, 0));
    let look = patches::look(&db, &text, T).unwrap();
    assert_eq!(look.changed.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [by_name, by_address]);
    assert_eq!(look.strangers.iter().map(|r| r.machine.as_str()).collect::<Vec<_>>(), ["GHOST", "Twin"]);
    assert_eq!(count(&db, "SELECT count(*) FROM review_machine"), 0, "a look writes nothing");
    for _ in 0..2 {
        act(&db, "patch-take", &[("text", &text)]).unwrap();
    }
    assert_eq!(count(&db, "SELECT count(*) FROM base_asset"), 4);
    assert_eq!(count(&db, "SELECT count(*) FROM review_machine"), 2);
    assert_eq!(count(&db, "SELECT count(*) FROM review_stranger"), 2);
    assert_eq!(count(&db, "SELECT count(*) FROM base_audit WHERE action='review.patches'"), 1, "the same list adds nothing");
    let page = open(&db, Lang::En, Role::Reader, "patches", None);
    assert!(page.to_lowercase().contains("ghost"), "{page}");
}

#[test]
fn no_data_is_not_known_and_critical_devices_over_their_limit_come_first() {
    let db = database();
    for (i, (name, critical)) in [
        ("a-other-over", false),
        ("b-crit-over", true),
        ("c-none", true),
        ("d-good", false),
        ("e-old-look", false),
        ("f-more-over", false),
        ("g-no-day", false),
        ("h-within", false),
    ]
    .into_iter()
    .enumerate()
    {
        device(&db, name, &format!("192.0.2.{}", 30 + i), critical);
    }
    take(
        &db,
        &[
            line("a-other-over", 40, 2, 0),
            line("b-crit-over", 20, 1, 0),
            line("d-good", 100, 0, 30),
            line("e-old-look", 100, 0, 31),
            line("f-more-over", 60, 1, 0),
            format!("g-no-day,,1,,{}\n", day(0)),
            line("h-within", 30, 1, 0),
        ],
    );
    let expected = [
        ("b-crit-over", State::Over(6)),
        ("c-none", State::Unknown),
        ("g-no-day", State::OverUnknown),
        ("f-more-over", State::Over(30)),
        ("a-other-over", State::Over(10)),
        ("e-old-look", State::Unknown),
        ("h-within", State::Within),
        ("d-good", State::Good),
    ];
    assert_eq!(states(&db), expected.map(|(n, s)| (n.to_string(), s)));
    let page = open(&db, Lang::En, Role::Reader, "patches", None);
    assert!(page.contains("Not known"), "{page}");
}

#[test]
fn one_fault_per_device_over_its_limit_ended_by_newer_data() {
    let mut db = database();
    device(&db, "server", "192.0.2.20", true);
    device(&db, "pc", "192.0.2.21", false);
    device(&db, "silent", "192.0.2.22", true);
    take(&db, &[line("server", 20, 3, 2), line("pc", 20, 3, 2)]);
    tick(&mut db, T);
    tick(&mut db, T + 1);
    assert_eq!(faults(&db, "patch", false), 1, "the critical one only; no data is no fault");
    // The limits are settings.
    db::set(&db, patches::OTHER, "15").unwrap();
    tick(&mut db, T + 2);
    assert_eq!((faults(&db, "patch", false), faults(&db, "patch", true)), (2, 2));
    // An older look does not replace a newer one.
    assert_eq!(take(&db, &[line("server", 5, 0, 3)]).older, 1);
    tick(&mut db, T + 3);
    assert_eq!(faults(&db, "patch", true), 2);
    take(&db, &[line("server", 0, 0, 0), line("pc", 20, 3, 0)]);
    tick(&mut db, T + 4);
    assert_eq!((faults(&db, "patch", false), faults(&db, "patch", true)), (2, 1));
}

#[test]
fn a_line_that_cannot_be_read_is_refused_with_its_number() {
    let text = format!(
        "{TITLES},,1,,{today}\npc,,x,,{today}\npc,,1,,\npc,,1,,{later}\npc,{today},1,,{before}\npc,,1,CVE-26-1,{today}\npc,,1,cve-2026-0002 CVE-2026-0001;CVE-2026-0002,{today}\n",
        today = day(0),
        later = day(3),
        before = day(-1)
    );
    let (rows, refused) = patches::parse(&text, T).unwrap();
    assert_eq!(refused.iter().map(|r| r.line).collect::<Vec<_>>(), [2, 3, 4, 5, 6, 7]);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].cves, "CVE-2026-0001 CVE-2026-0002");
    assert!(patches::take(&database(), T, "lan", &format!("{TITLES},,,,\n")).is_err());
}

#[test]
fn a_machine_that_does_not_answer_keeps_what_is_known() {
    let mut db = database();
    device(&db, "server", "192.0.2.20", true);
    let known = |db: &Connection| everything(db, "SELECT coalesce(missing,'-')||' '||looked||' '||coalesce(silent,'-') FROM review_machine");
    let silent = |ago: i64| format!("server,,,,{}\n", day(-ago));
    take(&db, &[line("server", 60, 3, 2)]);
    tick(&mut db, T);
    assert_eq!(faults(&db, "patch", true), 1);
    take(&db, &[silent(1)]);
    tick(&mut db, T + 1);
    assert_eq!(faults(&db, "patch", true), 1, "nobody patched it");
    assert!(known(&db).contains(&format!("3 {} {}", day(-2), day(-1))), "{}", known(&db));
    assert!(open(&db, Lang::En, Role::Reader, "patches", None).contains(&format!("No answer on {}", day(-1))));
    assert_eq!(take(&db, &[silent(1)]).same, 1);
    // In one list, the line without an answer does not hide the other one.
    take(&db, &[line("server", 60, 2, 1), silent(0)]);
    assert!(known(&db).contains(&format!("2 {} {}", day(-1), day(0))), "{}", known(&db));
    // "Nothing missing" from a look that is too old proves nothing.
    db::set(&db, patches::CRITICAL, "0").unwrap();
    take(&db, &[line("server", 1, 0, 1)]);
    tick(&mut db, T + 2);
    assert_eq!(faults(&db, "patch", true), 1);
    take(&db, &[line("server", 0, 0, 0)]);
    tick(&mut db, T + 3);
    assert_eq!(faults(&db, "patch", true), 0);
    assert_eq!(known(&db), format!("0 {} -", day(0)));
}

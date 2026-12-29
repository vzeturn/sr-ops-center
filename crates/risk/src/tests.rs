use crate::{
    MODULE, pages,
    register::{Due, Level, Register},
};
use base::{
    Ctx, DAY, Lang, db,
    rusqlite::{Connection, params},
    text::day,
    wall::Tone,
};

const NOW: i64 = 1_798_430_400_000; // 28 December 2026, noon in Vietnam

fn at(db: &Connection) -> Ctx<'_> {
    Ctx { db, now: NOW, lang: Lang::Vi }
}

fn item(db: &Connection, code: &str, after: (i64, i64), identified: &str) -> i64 {
    db.execute("INSERT INTO risk_item(code,title,il,ii,rl,ri,identified) VALUES(?1,'secret title',5,4,?2,?3,?4)", params![code, after.0, after.1, identified])
        .unwrap();
    db.last_insert_rowid()
}

#[test]
fn an_empty_register_says_so_and_is_not_green() {
    let db = db::for_test(&[MODULE]);
    for page in [pages::risk, pages::nist, pages::before] {
        let s = page(&at(&db)).unwrap().remove(0);
        assert_eq!((s.tone, s.kind), (Tone::None, "empty"));
    }
    assert_eq!(pages::today(&at(&db)).unwrap().tone, Tone::None);
}

#[test]
fn levels_follow_the_settings() {
    let db = db::for_test(&[MODULE]);
    let r = Register::load(&at(&db)).unwrap();
    assert_eq!([(1, 4), (1, 5), (2, 5), (3, 5), (4, 5)].map(|x| r.level(x)), [Level::Low, Level::Medium, Level::High, Level::High, Level::Critical]);
    db::set(&db, "risk.critical_from", "15").unwrap();
    assert_eq!(Register::load(&at(&db)).unwrap().level((3, 5)), Level::Critical);
}

#[test]
fn yellow_only_by_facts_that_are_counted() {
    let db = db::for_test(&[MODULE]);
    let id = item(&db, "R1", (3, 4), "2026-01-10");
    let tone = || pages::risk(&at(&db)).unwrap().remove(0).tone;
    assert_eq!(tone(), Tone::Ok, "a high risk alone is no warning");
    // Due today is not overdue; yesterday is.
    db.execute("INSERT INTO risk_action(code,risk,title,due) VALUES('A1',?1,'t',?2)", params![id, day(NOW)]).unwrap();
    assert_eq!(tone(), Tone::Ok);
    db.execute("UPDATE risk_action SET due=?1", [day(NOW - DAY)]).unwrap();
    assert_eq!(tone(), Tone::Warn);
    db.execute("UPDATE risk_action SET status='done'", []).unwrap();
    assert_eq!(tone(), Tone::Ok);
    db.execute("UPDATE risk_item SET review=?1", [day(NOW - DAY)]).unwrap();
    assert_eq!(tone(), Tone::Warn);
    db.execute("UPDATE risk_item SET review=NULL,rl=4,ri=5", []).unwrap();
    assert_eq!(tone(), Tone::Warn, "a risk of the highest level");
    db.execute("UPDATE risk_item SET rl=1", []).unwrap();
    db.execute("INSERT INTO risk_proposal(risk,rl,ri,reason,at,by) VALUES(?1,4,4,'r',?2,'x')", [id, NOW]).unwrap();
    assert_eq!(tone(), Tone::Warn);
    db.execute("UPDATE risk_proposal SET decided=?1,accepted=0", [NOW]).unwrap();
    assert_eq!(tone(), Tone::Ok);
}

#[test]
fn a_closed_risk_takes_its_actions_reviews_and_controls_with_it() {
    let db = db::for_test(&[MODULE]);
    let id = item(&db, "R1", (4, 5), "2026-01-10");
    item(&db, "R2", (1, 1), "2026-02-10");
    db.execute("INSERT INTO risk_action(code,risk,title,due) VALUES('A1',?1,'t','2026-01-01')", [id]).unwrap();
    db.execute("INSERT INTO risk_control(code,risk,title,evidence) VALUES('C1',?1,'t','x')", [id]).unwrap();
    db.execute("INSERT INTO risk_proposal(risk,rl,ri,reason,at,by) VALUES(?1,4,4,'r',?2,'x')", [id, NOW]).unwrap();
    db.execute("UPDATE risk_item SET status='closed',closed='2026-06-15',review='2026-01-01' WHERE id=?1", [id]).unwrap();
    let r = Register::load(&at(&db)).unwrap();
    assert_eq!((r.open().count(), r.overdue(Due::Action), r.overdue(Due::Review), r.controls, r.proposals), (1, 0, 0, 0, 0));
    assert_eq!(["2026-01-09", "2026-01-31", "2026-05-31", "2026-06-15", "2026-06-30"].map(|d| r.open_on(d)), [0, 1, 2, 1, 1]);
}

#[test]
fn the_pages_of_the_register_agree() {
    let db = db::for_test(&[MODULE]);
    for (i, after) in [(4, 5), (3, 4), (2, 3), (1, 1), (3, 4)].into_iter().enumerate() {
        item(&db, &format!("R{i}"), after, "2025-03-01");
    }
    db.execute("UPDATE risk_item SET csf=2 WHERE code IN ('R1','R2')", []).unwrap();
    let c = at(&db);
    let (risk, nist, before) = (pages::risk(&c).unwrap().remove(0), pages::nist(&c).unwrap().remove(0), pages::before(&c).unwrap().remove(0));
    assert_eq!(risk.fig.unwrap().n, "3");
    assert_eq!(risk.d["cells"].as_array().unwrap().iter().map(|x| x[1].as_i64().unwrap()).sum::<i64>(), 5);
    assert_eq!(risk.d["cells"][4], base::json!(["crit", 0]));
    assert_eq!(risk.d["cells"][9], base::json!(["crit", 1]), "likelihood 4, impact 5");
    assert_eq!(nist.d["rows"].as_array().unwrap().iter().map(|x| x[1].as_i64().unwrap()).sum::<i64>(), 5);
    assert_eq!(nist.d["rows"][6][1], 3, "risks without a group are shown as such");
    assert_eq!(before.d["facts"][0][0]["n"], "5 → 3");
    assert_eq!((risk.tone, nist.tone, before.tone), (Tone::Warn, Tone::Warn, Tone::Warn));
    let text = format!("{}{}{}", risk.d, nist.d, before.d);
    assert!(!text.contains("secret"));
}

#[test]
fn what_is_due_next_is_counted_by_day() {
    let db = db::for_test(&[MODULE]);
    let id = item(&db, "R1", (1, 1), "2026-01-10");
    for (i, d) in [-1, 0, 6, 6, 9, 30].into_iter().enumerate() {
        db.execute("INSERT INTO risk_action(code,risk,title,due) VALUES(?1,?2,'t',?3)", params![i.to_string(), id, day(NOW + d * DAY)]).unwrap();
    }
    let t = pages::today(&at(&db)).unwrap();
    let items = &t.bands[1]["items"];
    assert_eq!(items.as_array().unwrap().len(), 3);
    assert_eq!((&items[0][0], &items[1][1]), (&base::json!("hôm nay"), &base::json!("2 việc giảm rủi ro")));
    assert_eq!(t.notes, ["1 việc quá hạn."]);
}

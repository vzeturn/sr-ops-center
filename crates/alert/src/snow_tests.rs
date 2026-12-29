//! Tickets, against a small ServiceNow of our own.

use super::*;
use crate::tests::{T, began, data, one, said, tell, way};
use base::HOUR;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct Table {
    rows: Vec<base::Value>,
    /// "METHOD path authorization" of every request.
    asked: Vec<String>,
    /// The next new ticket is made, and its answer gets lost.
    lose: bool,
    /// New tickets are taken, nothing is answered, and they stand in the table only when somebody moves them there.
    late: Option<Vec<base::Value>>,
    /// The account may not write the correlation_id, which nobody says.
    drop: bool,
    refuse: Option<(&'static str, u16)>,
    /// The account may not read the correlation_id.
    hide: bool,
    html: bool,
}

type Shared = Arc<Mutex<Table>>;

fn shown(row: &base::Value, hide: bool) -> base::Value {
    let mut out = json!({});
    for key in ["sys_id", "number", "state", "assigned_to", "correlation_id"] {
        let value = if hide && key == "correlation_id" { "" } else { row[key].as_str().unwrap_or("") };
        let label = match (key, value) {
            ("state", "1") => "New",
            ("state", "2") => "In Progress",
            ("state", "6") => "Resolved",
            ("state", "7") => "Closed",
            _ => value,
        };
        out[key] = json!({"value": value, "display_value": label});
    }
    out
}

fn answer(t: &mut Table, method: &str, path: &str, body: &str) -> Option<(u16, base::Value)> {
    if let Some((which, status)) = t.refuse.filter(|(which, _)| *which == method) {
        return Some((status, json!({"error": {"message": format!("No {which}"), "detail": "pass-word"}, "status": "failure"})));
    }
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let data: base::Value = serde_json::from_str(body).unwrap_or_default();
    Some(match (method, path) {
        ("POST", "/oauth_token.do") if body.contains("client_id=u&") && body.contains("client_secret=pass-word") => (200, json!({"access_token": "short"})),
        ("GET", "/api/now/table/incident") => {
            let asked =
                |by: &str| query.split('&').find_map(|q| q.strip_prefix(&format!("sysparm_query={by}IN"))).map(|m| m.replace("%3A", ":").replace("%2C", ","));
            let (marks, ids) = (asked("correlation_id"), asked("sys_id"));
            let is = |these: &Option<String>, value: &base::Value| these.as_ref().is_none_or(|m| m.split(',').any(|m| value == m));
            let all = t.rows.iter().filter(|r| is(&marks, &r["correlation_id"]) && is(&ids, &r["sys_id"]));
            (200, json!({"result": all.map(|r| shown(r, t.hide)).collect::<Vec<_>>()}))
        }
        ("POST", "/api/now/table/incident") => {
            assert!(query.contains("sysparm_input_display_value=true"));
            let mut row = data;
            if t.drop {
                row["correlation_id"] = "".into();
            }
            row["sys_id"] = format!("{:032x}", t.rows.len() + 1).into();
            row["number"] = format!("INC{:07}", t.rows.len() + 1).into();
            row["state"] = "1".into();
            if let Some(late) = &mut t.late {
                late.push(row);
                return None;
            }
            t.rows.push(row.clone());
            if std::mem::take(&mut t.lose) {
                return None;
            }
            (201, json!({"result": shown(&row, t.hide)}))
        }
        ("PATCH", _) => {
            let id = path.rsplit('/').next().unwrap();
            let hide = t.hide;
            let row = t.rows.iter_mut().find(|r| r["sys_id"] == id).unwrap();
            for (key, value) in data.as_object().unwrap() {
                // Every note is kept.
                let had = row[key].as_str().filter(|_| key == "work_notes").map(|had| format!("{had}|")).unwrap_or_default();
                row[key] = format!("{had}{}", value.as_str().unwrap()).into();
            }
            (200, json!({"result": shown(row, hide)}))
        }
        _ => (404, json!({})),
    })
}

fn servicenow() -> (String, Shared) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let (url, table) = (format!("http://{}", l.local_addr().unwrap()), Shared::default());
    let of = table.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = BufReader::new(s.unwrap());
            let (mut first, mut long, mut sign) = (String::new(), 0, String::new());
            s.read_line(&mut first).unwrap();
            loop {
                let mut line = String::new();
                s.read_line(&mut line).unwrap();
                let Some((key, value)) = line.trim().split_once(':') else { break };
                match key.to_ascii_lowercase().as_str() {
                    "content-length" => long = value.trim().parse().unwrap(),
                    "authorization" => sign = value.trim().to_string(),
                    _ => {}
                }
            }
            let mut body = vec![0; long];
            s.read_exact(&mut body).unwrap();
            let mut words = first.split(' ');
            let (method, path) = (words.next().unwrap(), words.next().unwrap());
            let mut t = of.lock().unwrap();
            t.asked.push(format!("{method} {} {sign}", path.split('?').next().unwrap()).trim_end().to_string());
            if let Some((status, what)) = answer(&mut t, method, path, &String::from_utf8(body).unwrap()) {
                let text = if t.html { "<html>".to_string() } else { what.to_string() };
                let _ = write!(s.get_mut(), "HTTP/1.1 {status} x\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}", text.len());
            }
        }
    });
    (url, table)
}

fn snow(db: &Connection, url: &str, least: i64, more: &[(&str, &str)]) -> i64 {
    let mut c = json!({"url": url, "sign": "basic", "user": "u", "password": "pass-word", "group": "Network", "caller": "", "after": "note", "code": "Solution provided"});
    for (key, value) in more {
        c[key] = (*value).into();
    }
    db.execute(
        "INSERT INTO alert_way(kind,name,lang,shown,config,only_major,names,since) VALUES('servicenow','snow','en','',?1,?2,0,?3)",
        params![secret::seal(&c.to_string()).unwrap(), least, T - 1],
    )
    .unwrap();
    db.last_insert_rowid()
}

fn round(db: &mut Connection, at: i64) {
    read(db, at).unwrap();
    deliver(db, at, send::send).unwrap();
    tickets(db, at, send::send).unwrap();
}

fn field(table: &Shared, n: usize, key: &str) -> String {
    table.lock().unwrap().rows[n][key].as_str().unwrap_or("").to_string()
}

/// "ref number state who" of every event about a ticket.
fn news(db: &Connection) -> Vec<String> {
    db.prepare("SELECT ref||' '||(data->>'number')||' '||(data->>'state')||' '||(data->>'who') FROM base_event WHERE kind='ticket.seen' ORDER BY id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn a_ticket_is_made_once_also_when_the_answer_is_lost() {
    let (url, table) = servicenow();
    let mut db = data();
    snow(&db, &url, EVERY, &[]);
    began(&db, T, 1, false, &[1, 2]);
    table.lock().unwrap().lose = true;
    round(&mut db, T + MINUTE);
    assert_eq!(rows(&table), 1);
    assert!(one::<String>(&db, "SELECT why FROM alert_message").starts_with("no connection"), "nobody knows yet that it was made");
    round(&mut db, T + 2 * MINUTE);
    assert_eq!(rows(&table), 1, "it is found again");
    assert_eq!(one::<i64>(&db, "SELECT COUNT(*) FROM alert_message WHERE sent IS NULL"), 0);
    assert_eq!(news(&db), ["fault:1 INC0000001 New "]);
    let (mark, link) = (one::<String>(&db, "SELECT mark FROM alert_ticket"), one::<String>(&db, "SELECT link FROM alert_ticket"));
    assert_eq!((mark, field(&table, 0, "correlation_id")), (format!("sr-ops-center:fault:1:{T}"), format!("sr-ops-center:fault:1:{T}")));
    assert_eq!(link, format!("{url}/nav_to.do?uri=incident.do%3Fsys_id%3D{:032x}", 1));
    for (key, value) in [("short_description", "Connection lost: Room 1"), ("assignment_group", "Network"), ("impact", "2"), ("urgency", "2")] {
        assert_eq!(field(&table, 0, key), value);
    }
    assert!(table.lock().unwrap().rows[0]["caller_id"].is_null(), "what is empty is not sent");
    assert!(table.lock().unwrap().asked.iter().all(|a| a.ends_with("Basic dTpwYXNzLXdvcmQ=")), "u:pass-word");
}

#[test]
fn a_ticket_follows_its_fault() {
    let (url, table) = servicenow();
    let mut db = data();
    let w = snow(&db, &url, EVERY, &[("after", "resolve")]);
    for n in 1..=3 {
        began(&db, T, n, false, &[n]);
    }
    round(&mut db, T + MINUTE);
    tell(&db, T + 2 * MINUTE, "fault.major", 1, json!({"place": "House", "everything": true}));
    round(&mut db, T + 2 * MINUTE);
    assert_eq!((field(&table, 0, "impact"), field(&table, 0, "urgency")), ("1".into(), "1".into()));
    assert!(field(&table, 0, "work_notes").starts_with("Major fault: the whole network\n"));
    // A person closed the second one, and the third is only written into.
    table.lock().unwrap().rows[1]["state"] = "7".into();
    let end = |db: &Connection, n| tell(db, T + 5 * MINUTE, "fault.ended", n, json!({"ended": T + 5 * MINUTE}));
    end(&db, 1);
    end(&db, 2);
    round(&mut db, T + 5 * MINUTE);
    assert_eq!((field(&table, 0, "state"), field(&table, 0, "close_code")), ("6".into(), "Solution provided".into()));
    assert!(field(&table, 0, "close_notes").starts_with("Connection is back"));
    assert_eq!((field(&table, 1, "state"), field(&table, 1, "close_notes")), ("7".into(), String::new()));
    db.execute(
        "UPDATE alert_way SET config=?2 WHERE id=?1",
        params![w, {
            let mut c = open(&one::<Vec<u8>>(&db, "SELECT config FROM alert_way")).unwrap();
            c.insert("after".into(), "note".into());
            secret::seal(&serde_json::to_string(&c).unwrap()).unwrap()
        }],
    )
    .unwrap();
    end(&db, 3);
    round(&mut db, T + 6 * MINUTE);
    assert_eq!(field(&table, 2, "state"), "1");
    assert!(field(&table, 2, "work_notes").starts_with("Connection is back"));
    // A change that is refused is named and holds up nothing.
    began(&db, T + HOUR, 4, false, &[4]);
    round(&mut db, T + HOUR + MINUTE);
    table.lock().unwrap().refuse = Some(("PATCH", 403));
    tell(&db, T + HOUR + 2 * MINUTE, "fault.ended", 4, json!({"ended": T + HOUR + 2 * MINUTE}));
    round(&mut db, T + HOUR + 2 * MINUTE);
    assert_eq!(one::<String>(&db, "SELECT why FROM alert_message WHERE sent IS NOT NULL ORDER BY id DESC LIMIT 1"), "ServiceNow answers 403: No PATCH. •••");
}

#[test]
fn a_ticket_stays_open_when_the_device_was_only_taken_aside() {
    let (url, table) = servicenow();
    let mut db = data();
    snow(&db, &url, EVERY, &[("after", "resolve")]);
    began(&db, T, 1, false, &[1]);
    round(&mut db, T + MINUTE);
    tell(&db, T + 5 * MINUTE, "fault.ended", 1, json!({"ended": T + 5 * MINUTE, "aside": 1}));
    round(&mut db, T + 5 * MINUTE);
    assert_eq!(field(&table, 0, "state"), "1");
    assert_eq!(field(&table, 0, "close_notes"), "");
    assert!(field(&table, 0, "work_notes").starts_with("No longer watched"));
}

#[test]
fn two_faults_that_become_one_keep_one_ticket() {
    let (url, table) = servicenow();
    let mut db = data();
    snow(&db, &url, EVERY, &[("after", "resolve")]);
    began(&db, T, 1, false, &[1]);
    began(&db, T, 2, false, &[2]);
    round(&mut db, T + MINUTE);
    tell(&db, T + 2 * MINUTE, "fault.joined", 2, json!({"into": "fault:1"}));
    round(&mut db, T + 2 * MINUTE);
    assert_eq!((field(&table, 0, "state"), field(&table, 1, "state")), ("1".into(), "6".into()));
    assert!(field(&table, 1, "close_notes").ends_with("INC0000001"), "it says where it goes on");
    // Only the second one has a ticket: the one fault goes on with it, by the same mark.
    began(&db, T + HOUR, 4, false, &[4]);
    round(&mut db, T + HOUR + MINUTE);
    began(&db, T + HOUR + MINUTE, 3, false, &[3]);
    tell(&db, T + HOUR + MINUTE, "fault.joined", 4, json!({"into": "fault:3"}));
    tell(&db, T + 2 * HOUR, "fault.ended", 3, json!({"ended": T + 2 * HOUR}));
    round(&mut db, T + 2 * HOUR);
    assert_eq!(rows(&table), 3);
    assert_eq!((field(&table, 2, "state"), news(&db).pop().unwrap()), ("6".into(), "fault:3 INC0000003 Resolved ".to_string()));
}

#[test]
fn tickets_stay_apart_and_do_not_hold_up_the_mail() {
    let (url, table) = servicenow();
    let mut db = data();
    snow(&db, &url, EVERY, &[]);
    for n in 1..=7 {
        began(&db, T, n, false, &[n]);
    }
    read(&mut db, T + MINUTE).unwrap();
    deliver(&mut db, T + MINUTE, |_, _, _, _| panic!("a ticket goes its own way")).unwrap();
    tickets(&mut db, T + MINUTE, send::send).unwrap();
    assert_eq!(rows(&table), 5);
    tickets(&mut db, T + 2 * MINUTE, send::send).unwrap();
    assert_eq!(rows(&table), 7);
}

fn rows(table: &Shared) -> usize {
    table.lock().unwrap().rows.len()
}

fn posts(table: &Shared) -> usize {
    table.lock().unwrap().asked.iter().filter(|a| a.starts_with("POST ")).count()
}

#[test]
fn a_ticket_that_comes_late_is_not_made_twice() {
    let (url, table) = servicenow();
    let mut db = data();
    snow(&db, &url, EVERY, &[]);
    began(&db, T, 1, false, &[1]);
    table.lock().unwrap().late = Some(Vec::new());
    for s in 0..16 {
        round(&mut db, T + MINUTE + s * 10 * SECOND);
    }
    assert_eq!(posts(&table), 1, "for minutes it is only looked for");
    assert!(one::<String>(&db, "SELECT why FROM alert_message").starts_with("it is not known whether"));
    {
        let mut t = table.lock().unwrap();
        let row = t.late.take().unwrap().remove(0);
        t.rows.push(row);
    }
    round(&mut db, T + 10 * MINUTE);
    assert_eq!((posts(&table), news(&db)), (1, vec!["fault:1 INC0000001 New ".to_string()]));
    // One that never came is made again, but only after that time.
    began(&db, T + HOUR, 2, false, &[2]);
    table.lock().unwrap().late = Some(Vec::new());
    round(&mut db, T + HOUR + MINUTE);
    table.lock().unwrap().late = None;
    round(&mut db, T + HOUR + 2 * MINUTE);
    assert_eq!(rows(&table), 1);
    round(&mut db, T + HOUR + 5 * MINUTE);
    assert_eq!((posts(&table), rows(&table)), (3, 2));
    // The service stopped while it asked: nobody knows more than after a lost answer.
    began(&db, T + 2 * HOUR, 3, false, &[3]);
    read(&mut db, T + 2 * HOUR + MINUTE).unwrap();
    db.execute("UPDATE alert_ticket SET asked=?1 WHERE ref='fault:3'", [T + 2 * HOUR + MINUTE]).unwrap();
    round(&mut db, T + 2 * HOUR + 2 * MINUTE);
    assert_eq!(posts(&table), 3);
    // The clock was ahead then: it does not take longer than that time.
    round(&mut db, T + HOUR + 10 * MINUTE);
    round(&mut db, T + HOUR + 14 * MINUTE);
    assert_eq!(posts(&table), 4);
}

#[test]
fn a_ticket_without_its_mark_is_followed_and_named() {
    let (url, table) = servicenow();
    let mut db = data();
    let w = snow(&db, &url, EVERY, &[("after", "resolve")]);
    table.lock().unwrap().drop = true;
    began(&db, T, 1, false, &[1]);
    round(&mut db, T + MINUTE);
    assert_eq!((one::<String>(&db, "SELECT why FROM alert_message"), newest_kept(&db, w).unwrap()), (snow::NO_MARK.to_string(), Some(false)));
    assert_eq!(news(&db), ["fault:1 INC0000001 New "], "its number is known");
    tell(&db, T + 2 * MINUTE, "fault.major", 1, json!({"place": "House", "everything": true}));
    round(&mut db, T + 2 * MINUTE);
    look(&mut db, T + 3 * MINUTE, send::tickets).unwrap();
    tell(&db, T + 4 * MINUTE, "fault.ended", 1, json!({"ended": T + 4 * MINUTE}));
    round(&mut db, T + 4 * MINUTE);
    assert_eq!((rows(&table), field(&table, 0, "impact"), field(&table, 0, "state")), (1, "1".into(), "6".into()));
    // Without marks a lost answer cannot be put right: it is not made a second time, also not when the right is given meanwhile.
    began(&db, T + HOUR, 2, false, &[2]);
    table.lock().unwrap().lose = true;
    round(&mut db, T + HOUR + MINUTE);
    table.lock().unwrap().drop = false;
    began(&db, T + HOUR + MINUTE, 3, false, &[3]);
    for m in 2..60 {
        round(&mut db, T + HOUR + m * MINUTE);
    }
    assert_eq!((rows(&table), newest_kept(&db, w).unwrap()), (3, Some(true)));
    let given_up = "SELECT why FROM alert_message WHERE given_up IS NOT NULL";
    assert_eq!(one::<String>(&db, given_up), snow::NOT_KNOWN);
    // Somebody looked and wants one.
    db::event(&db, T + 2 * HOUR, "incident.ticket", "fault:2", &json!({"severity": 2})).unwrap();
    round(&mut db, T + 2 * HOUR);
    assert_eq!(rows(&table), 4);
}

#[test]
fn the_first_ticket_without_an_answer_is_not_made_twice() {
    // Nothing shows yet whether ServiceNow keeps the marks.
    for (drop, lost) in [(true, true), (false, true), (true, false)] {
        let (url, table) = servicenow();
        let mut db = data();
        snow(&db, &url, EVERY, &[]);
        table.lock().unwrap().drop = drop;
        table.lock().unwrap().lose = lost;
        began(&db, T, 1, false, &[1]);
        for m in 1..60 {
            round(&mut db, T + m * MINUTE);
        }
        assert_eq!((rows(&table), news(&db).len()), (1, usize::from(!(drop && lost))));
        assert_eq!(one::<i64>(&db, "SELECT COUNT(*) FROM base_event WHERE kind='ticket.unsure'"), i64::from(drop && lost));
    }
}

#[test]
fn a_ticket_that_is_refused_holds_up_no_other() {
    let (url, table) = servicenow();
    let mut db = data();
    snow(&db, &url, EVERY, &[("after", "resolve")]);
    began(&db, T, 1, false, &[1]);
    round(&mut db, T + MINUTE);
    table.lock().unwrap().refuse = Some(("POST", 400));
    for n in 2..=7 {
        began(&db, T + 2 * MINUTE, n, false, &[n]);
    }
    for m in 3..20 {
        round(&mut db, T + m * MINUTE);
    }
    tell(&db, T + 20 * MINUTE, "fault.ended", 1, json!({"ended": T + 20 * MINUTE}));
    round(&mut db, T + 20 * MINUTE);
    round(&mut db, T + 20 * MINUTE + 20 * SECOND);
    assert_eq!(field(&table, 0, "state"), "6");
    // A wrong password is no matter of one ticket: ServiceNow locks an account that tries again and again.
    table.lock().unwrap().refuse = Some(("GET", 401));
    let asked = || table.lock().unwrap().asked.len();
    let hours = |db: &mut Connection, from: i64, hours: i64| {
        let before = asked();
        for s in 0..hours * 180 {
            round(db, from + s * 20 * SECOND);
            if s % 6 == 0 {
                look(db, from + s * 20 * SECOND, send::tickets).unwrap();
            }
        }
        asked() - before
    };
    let all = hours(&mut db, T + HOUR, 2);
    assert!(all < 16, "{all}");
    table.lock().unwrap().refuse = None;
    round(&mut db, T + 4 * HOUR);
    round(&mut db, T + 4 * HOUR + MINUTE);
    assert_eq!(rows(&table), 7);
    // The same when nothing waits and only the state of the tickets is asked for.
    table.lock().unwrap().refuse = Some(("GET", 401));
    let all = hours(&mut db, T + 5 * HOUR, 24);
    assert!((24..110).contains(&all), "{all}");
    table.lock().unwrap().refuse = None;
    look(&mut db, T + 30 * HOUR, send::tickets).unwrap();
    // An answer that cannot be read is no reason to hold up new tickets, and what somebody put right meanwhile stays.
    let held = |db: &Connection| one::<i64>(db, "SELECT next FROM alert_way") > T + 30 * HOUR;
    look(&mut db, T + 30 * HOUR, |_, _, _| Err(base::anyhow!("the other side does not answer as ServiceNow does"))).unwrap();
    assert!(!held(&db));
    look(&mut db, T + 30 * HOUR, |_, _, _| Err(base::anyhow!("ServiceNow does not take the account or its password"))).unwrap();
    assert!(held(&db));
    db.execute("UPDATE alert_way SET tries=0,next=0", []).unwrap();
    // A change that does not go through is a matter of its ticket as well.
    table.lock().unwrap().refuse = Some(("PATCH", 409));
    tell(&db, T + 30 * HOUR, "fault.ended", 2, json!({"ended": T + 30 * HOUR}));
    for s in 0..90 {
        round(&mut db, T + 30 * HOUR + s * 20 * SECOND);
    }
    began(&db, T + 31 * HOUR, 9, true, &[9]);
    round(&mut db, T + 31 * HOUR + MINUTE);
    assert_eq!(rows(&table), 8);
}

#[test]
fn a_ticket_hears_of_the_end_that_came_while_its_way_was_off() {
    let (url, table) = servicenow();
    let mut db = data();
    let w = snow(&db, &url, EVERY, &[("after", "resolve")]);
    for n in 1..=3 {
        began(&db, T, n, false, &[n]);
    }
    round(&mut db, T + MINUTE);
    turn(&db, T + 2 * MINUTE, w, false).unwrap();
    tell(&db, T + 3 * MINUTE, "fault.ended", 1, json!({"ended": T + 3 * MINUTE}));
    tell(&db, T + 3 * MINUTE, "fault.joined", 2, json!({"into": "fault:3"}));
    began(&db, T + 3 * MINUTE, 4, false, &[4]);
    round(&mut db, T + 5 * MINUTE);
    round(&mut db, T + 3 * DAY);
    assert_eq!((field(&table, 0, "state"), field(&table, 1, "state")), ("1".into(), "1".into()), "off is off");
    turn(&db, T + 3 * DAY, w, true).unwrap();
    round(&mut db, T + 3 * DAY + MINUTE);
    assert_eq!((field(&table, 0, "state"), field(&table, 1, "state")), ("6".into(), "6".into()));
    tell(&db, T + 4 * DAY, "fault.ended", 3, json!({"ended": T + 4 * DAY}));
    round(&mut db, T + 4 * DAY);
    assert_eq!((field(&table, 2, "state"), rows(&table)), ("6".into(), 3), "nothing is told about the fourth");
    forget_tickets(&db, T + 5 * DAY, w).unwrap();
    assert_eq!(one::<i64>(&db, "SELECT COUNT(*) FROM base_event WHERE kind='ticket.gone'"), 2);
    // Switched off while nobody knows whether a ticket was made: it is found, and hears of the end.
    table.lock().unwrap().late = Some(Vec::new());
    began(&db, T + 6 * DAY, 5, false, &[5]);
    round(&mut db, T + 6 * DAY + MINUTE);
    turn(&db, T + 6 * DAY + 2 * MINUTE, w, false).unwrap();
    tell(&db, T + 6 * DAY + 2 * MINUTE, "fault.ended", 5, json!({"ended": T + 6 * DAY + 2 * MINUTE}));
    read(&mut db, T + 6 * DAY + 2 * MINUTE).unwrap();
    turn(&db, T + 6 * DAY + 3 * MINUTE, w, true).unwrap();
    round(&mut db, T + 6 * DAY + 3 * MINUTE);
    let row = table.lock().unwrap().late.take().unwrap().remove(0);
    table.lock().unwrap().rows.push(row);
    round(&mut db, T + 6 * DAY + 4 * MINUTE);
    assert_eq!((posts(&table), field(&table, 3, "state")), (4, "6".into()));
}

#[test]
fn all_that_waits_for_a_ticket_goes_in_its_order() {
    let (url, table) = servicenow();
    let mut db = data();
    snow(&db, &url, EVERY, &[("after", "resolve")]);
    table.lock().unwrap().drop = true;
    began(&db, T, 1, false, &[1]);
    read(&mut db, T + MINUTE).unwrap();
    tell(&db, T + 2 * MINUTE, "fault.major", 1, json!({"place": "House", "everything": true}));
    read(&mut db, T + 2 * MINUTE).unwrap();
    tell(&db, T + 3 * MINUTE, "fault.ended", 1, json!({"ended": T + 3 * MINUTE}));
    round(&mut db, T + 3 * MINUTE);
    assert_eq!((rows(&table), field(&table, 0, "impact"), field(&table, 0, "state")), (1, "1".into(), "6".into()), "also without its mark there is one");
    // Nothing goes into one that a person closed, and that is said.
    table.lock().unwrap().rows[0]["state"] = "7".into();
    db::event(&db, T + HOUR, "incident.note", "fault:1", &json!({"text": "Toner", "who": "An"})).unwrap();
    round(&mut db, T + HOUR);
    assert_eq!(one::<String>(&db, "SELECT why FROM alert_message ORDER BY id DESC LIMIT 1"), "the ticket is closed: nothing was written into it");
    assert_eq!(one::<i64>(&db, "SELECT data->>'closed' FROM base_event WHERE kind='ticket.seen' ORDER BY id DESC LIMIT 1"), 1);
}

#[test]
fn a_joined_fault_gives_its_number_to_the_one_that_goes_on() {
    let (url, _table) = servicenow();
    let mut db = data();
    snow(&db, &url, EVERY, &[]);
    began(&db, T, 2, false, &[2]);
    round(&mut db, T + MINUTE);
    began(&db, T + MINUTE, 1, false, &[1]);
    tell(&db, T + MINUTE, "fault.joined", 2, json!({"into": "fault:1"}));
    round(&mut db, T + 2 * MINUTE);
    assert_eq!(news(&db), ["fault:2 INC0000001 New ", "fault:1 INC0000001 New "]);
}

#[test]
fn a_ticket_only_when_somebody_asks() {
    let (url, table) = servicenow();
    let mut db = data();
    snow(&db, &url, NEVER, &[]);
    let w = way(&db, "a", false, false);
    began(&db, T, 1, true, &[1]);
    read(&mut db, T + MINUTE).unwrap();
    assert_eq!(said(&db), [format!("{w} major Major fault: Room 1")], "the others are told as always");
    db.execute("DELETE FROM alert_way WHERE id=?1", [w]).unwrap();
    let ask = |db: &Connection, at: i64, r: &str, data: base::Value| db::event(db, at, "incident.ticket", r, &data).unwrap();
    for _ in 0..2 {
        ask(&db, T + 2 * MINUTE, "fault:1", json!({"severity": 2, "began": T, "what": "x", "place": "y"}));
    }
    ask(&db, T + 2 * MINUTE, "incident:7", json!({"severity": 3, "began": T, "what": "Printer", "place": "A"}));
    round(&mut db, T + 2 * MINUTE);
    ask(&db, T + 3 * MINUTE, "fault:1", json!({}));
    round(&mut db, T + 3 * MINUTE);
    assert_eq!(rows(&table), 2);
    assert_eq!((field(&table, 0, "short_description"), field(&table, 0, "impact")), ("Major fault: Room 1".into(), "2".into()));
    assert_eq!(field(&table, 1, "short_description"), "Printer");
    assert!(field(&table, 1, "description").starts_with("A\nIt began at "));
    // From now on it is a ticket like the others.
    tell(&db, T + HOUR, "fault.ended", 1, json!({"ended": T + HOUR}));
    db::event(&db, T + HOUR, "incident.note", "incident:7", &json!({"text": "Toner", "who": "An"})).unwrap();
    db::event(&db, T + HOUR, "incident.note", "incident:8", &json!({"text": "nothing", "who": "An"})).unwrap();
    db::event(&db, T + HOUR, "incident.resolve", "incident:7", &json!({"text": "New toner", "who": "An"})).unwrap();
    round(&mut db, T + HOUR);
    assert!(field(&table, 0, "work_notes").starts_with("Connection is back"));
    assert!(field(&table, 1, "work_notes").ends_with("Toner\nAn"));
    assert!(field(&table, 1, "close_notes").ends_with("New toner\nAn"));
    assert_eq!(field(&table, 1, "state"), "6");
}

#[test]
fn the_state_of_a_ticket_comes_back() {
    let (url, table) = servicenow();
    let mut db = data();
    snow(&db, &url, EVERY, &[("sign", "oauth")]);
    began(&db, T, 1, false, &[1]);
    round(&mut db, T + MINUTE);
    look(&mut db, T + 2 * MINUTE, send::tickets).unwrap();
    assert_eq!(news(&db).len(), 1, "nothing changed");
    {
        let mut t = table.lock().unwrap();
        t.rows[0]["state"] = "2".into();
        t.rows[0]["assigned_to"] = "Bình".into();
    }
    look(&mut db, T + 4 * MINUTE, send::tickets).unwrap();
    assert_eq!(news(&db)[1..], ["fault:1 INC0000001 In Progress Bình"]);
    table.lock().unwrap().html = true;
    look(&mut db, T + 6 * MINUTE, send::tickets).unwrap();
    assert_eq!(one::<String>(&db, "SELECT unread FROM alert_way"), "the other side does not answer as ServiceNow does");
    table.lock().unwrap().html = false;
    table.lock().unwrap().rows[0]["state"] = "7".into();
    look(&mut db, T + 8 * MINUTE, send::tickets).unwrap();
    assert_eq!(one::<i64>(&db, "SELECT unread IS NULL FROM alert_way"), 1);
    let asked = table.lock().unwrap().asked.len();
    look(&mut db, T + 10 * MINUTE, send::tickets).unwrap();
    assert_eq!(table.lock().unwrap().asked.len(), asked, "nobody asks about a closed one");
    assert!(table.lock().unwrap().asked.iter().all(|a| a == "POST /oauth_token.do" || a.ends_with(" Bearer short")));
}

#[test]
fn what_servicenow_refuses_is_named_without_the_password() {
    let (url, table) = servicenow();
    let c = |sign: &str, password: &str| -> Config {
        [("url", url.as_str()), ("sign", sign), ("user", "u"), ("password", password)].map(|(k, v)| (k.to_string(), v.to_string())).into()
    };
    let text = |kind: &str, mark: Option<&str>| Text {
        kind: kind.into(),
        subject: "a".into(),
        body: "b".into(),
        at: T,
        mark: mark.map(str::to_string),
        level: 3,
        make: true,
        ..Text::default()
    };
    let why = |c: &Config, t: &Text| send::send(SNOW, c, "", t).unwrap_err().to_string();
    let good = c("basic", "pass-word");
    assert_eq!(send::send(SNOW, &good, "", &text("test", None)).unwrap(), Sent::default());
    assert!(table.lock().unwrap().asked.iter().all(|a| a.starts_with("GET ")), "a test only reads");
    assert_eq!(why(&c("oauth", "wrong"), &text("test", None)), "ServiceNow does not take the account or its password");
    table.lock().unwrap().refuse = Some(("GET", 401));
    assert_eq!(why(&good, &text("test", None)), "ServiceNow does not take the account or its password");
    table.lock().unwrap().refuse = Some(("POST", 403));
    assert_eq!(why(&good, &text("began", Some("m"))), "ServiceNow answers 403: No POST. •••");
    table.lock().unwrap().refuse = None;
    send::send(SNOW, &good, "", &text("began", Some("m"))).unwrap();
    table.lock().unwrap().hide = true;
    assert!(why(&good, &text("ended", Some("m"))).contains("correlation_id"));
    table.lock().unwrap().hide = false;
    table.lock().unwrap().rows.clear();
    assert_eq!(send::send(SNOW, &good, "", &text("ended", Some("m"))).unwrap().note.unwrap(), "the ticket is not there any more");
    assert!(table.lock().unwrap().rows.is_empty(), "the end of a fault makes no ticket");
}

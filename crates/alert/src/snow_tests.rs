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
            let marks = query.split('&').find_map(|q| q.strip_prefix("sysparm_query=correlation_idIN")).map(|m| m.replace("%3A", ":").replace("%2C", ","));
            let all = t.rows.iter().filter(|r| marks.as_ref().is_none_or(|m| m.split(',').any(|m| r["correlation_id"] == m)));
            (200, json!({"result": all.map(|r| shown(r, t.hide)).collect::<Vec<_>>()}))
        }
        ("POST", "/api/now/table/incident") => {
            assert!(query.contains("sysparm_input_display_value=true"));
            let mut row = data;
            row["sys_id"] = format!("{:032x}", t.rows.len() + 1).into();
            row["number"] = format!("INC{:07}", t.rows.len() + 1).into();
            row["state"] = "1".into();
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
    assert_eq!(table.lock().unwrap().rows.len(), 1);
    assert!(one::<String>(&db, "SELECT why FROM alert_message").starts_with("no connection"), "nobody knows yet that it was made");
    round(&mut db, T + 2 * MINUTE);
    assert_eq!(table.lock().unwrap().rows.len(), 1, "it is found again");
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
    assert_eq!(table.lock().unwrap().rows.len(), 3);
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
    round(&mut db, T + MINUTE);
    assert_eq!(table.lock().unwrap().rows.len(), 5);
    round(&mut db, T + MINUTE + 5 * SECOND);
    assert_eq!(table.lock().unwrap().rows.len(), 5, "the others wait for their time");
    round(&mut db, T + 2 * MINUTE);
    assert_eq!(table.lock().unwrap().rows.len(), 7);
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
    assert_eq!(table.lock().unwrap().rows.len(), 2);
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
    let text =
        |kind: &str, mark: Option<&str>| Text { kind: kind.into(), subject: "a".into(), body: "b".into(), at: T, mark: mark.map(str::to_string), level: 3 };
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

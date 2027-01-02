use super::*;
use crate::doc::{Doc, Spec, check, parse};
use base::{
    Ctx, Lang, Value,
    desk::{Answer, Done, Fields, Visit},
    json,
    rusqlite::Connection,
    user::{Role, Way, Who},
};
use std::collections::HashMap;

const ALL: [base::Module; 3] = [monitor::MODULE, incidents::MODULE, MODULE];
const NOW: i64 = 1_800_000_000_000;

fn database() -> Connection {
    let mut db = Connection::open_in_memory().unwrap();
    base::db::migrate(&mut db, &ALL).unwrap();
    db
}

fn visit<T>(db: &Connection, now: i64, id: Option<i64>, sent: &[(&str, &str)], run: impl FnOnce(&Visit) -> T) -> T {
    let sent = Fields(sent.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect());
    let who = Who { name: "admin".into(), role: Role::Admin, way: Way::Setup };
    let modules: Vec<&base::Module> = ALL.iter().collect();
    run(&Visit {
        c: Ctx { db, now, lang: Lang::En },
        who: &who,
        me: None,
        id,
        sent: &sent,
        found: &Ok(None),
        site: "",
        demo: base::demo::Demo::Off,
        modules: &modules,
        every: &ALL,
    })
}

fn act(db: &Connection, now: i64, path: &str, sent: &[(&str, &str)]) -> base::Result<Value> {
    let act = MODULE.desk.as_ref().unwrap().acts.iter().find(|a| a.path == path).unwrap();
    let Done::Json(x) = visit(db, now, None, sent, act.run)? else { panic!("no answer from {path}") };
    Ok(x)
}

fn get(db: &Connection, now: i64, path: &str) -> Value {
    let view = MODULE.desk.as_ref().unwrap().views.iter().find(|a| a.path == path).unwrap();
    let Answer::Json(x) = visit(db, now, None, &[], view.build).unwrap() else { panic!("no answer from {path}") };
    x
}

/// One building, one floor, what stands in `places`.
fn plan(places: Value) -> Value {
    json!({"v": 1, "name": "Plan", "places": places, "buildings": [{
        "id": "b1", "name": "Main", "short": "M", "x": 0, "y": 0, "w": 60, "d": 40,
        "floors": [{"id": "f1", "name": "Floor 1", "short": "F1", "level": 1,
            "rooms": [{"id": "r1", "name": "Server room", "kind": "server", "x": 0, "y": 0, "w": 10, "d": 10}], "things": []}]}]})
}

fn refused(doc: &Value, known: &HashMap<String, Spec>) -> String {
    match parse(&doc.to_string()).and_then(|d| check(d, known)) {
        Ok(_) => panic!("accepted: {doc}"),
        Err(e) => format!("{e:?}"),
    }
}

#[test]
fn a_wrong_plan_is_refused() {
    let spec = |name: &str, kind: &str, units| (name.to_string(), Spec { name: name.into(), kind: kind.into(), height: 0, units });
    let known: HashMap<String, Spec> = HashMap::from([
        ("g1".into(), spec("Rack", "rack", 12).1),
        ("a1".into(), spec("Server A", "server", 0).1),
        ("a2".into(), spec("Server B", "server", 0).1),
        ("a3".into(), spec("Guest", "vm", 0).1),
    ]);
    let rack = json!({"floor": "f1", "x": 1, "y": 1});
    let good = plan(json!({"g1": rack, "a1": {"rack": "g1", "u": 1, "side": "front"}, "gone": {"floor": "f1", "x": 2, "y": 2}}));
    let checked: Doc = check(parse(&good.to_string()).unwrap(), &known).unwrap();
    assert_eq!((checked.places.len(), checked.dropped), (2, 1));

    let overlap = plan(json!({"g1": rack, "a1": {"rack": "g1", "u": 1, "side": "front"}, "a2": {"rack": "g1", "u": 1, "side": "rear"}}));
    assert!(refused(&overlap, &known).contains("Server B"));
    assert!(refused(&plan(json!({"a3": rack})), &known).contains("Guest"));
    assert!(refused(&plan(json!({"a1": {"floor": "f9", "x": 1, "y": 1}})), &known).contains("Server A"));
    for src in ["https://example.com/a.png", "/plan/picture/9"] {
        let mut foreign = plan(json!({}));
        foreign["buildings"][0]["floors"][0]["picture"] = json!({"src": src, "x": 0, "y": 0, "w": 10, "d": 10, "opacity": 0.5});
        // A picture of this module is checked against the pictures it keeps when the plan is published.
        if src.starts_with("https") {
            assert!(parse(&foreign.to_string()).and_then(|d| check(d, &known)).is_err());
        } else {
            let db = database();
            assert!(act(&db, NOW, "publish", &[("base", "0"), ("doc", &foreign.to_string())]).is_err());
        }
    }
}

#[test]
fn published_once_from_one_base_and_read_back() {
    let db = database();
    db.execute("INSERT INTO base_site(id,name) VALUES(1,'Main')", []).unwrap();
    let first = get(&db, NOW, "data");
    assert_eq!((first["version"].as_i64(), first["doc"]["buildings"][0]["id"].as_str()), (Some(0), Some("b1")));

    let rack = act(&db, NOW, "device-save", &[("name", "Rack 1"), ("type", "rack")]).unwrap();
    let rack = rack["id"].as_str().unwrap().to_string();
    let doc = plan(json!({rack.clone(): {"floor": "f1", "x": 1, "y": 1}}));
    let sent = [("base", "0"), ("doc", &doc.to_string()[..])];
    assert_eq!(act(&db, NOW, "publish", &sent).unwrap()["version"], 1);
    assert!(format!("{:?}", act(&db, NOW + 1, "publish", &sent).unwrap_err()).contains("version 1"));

    let data = get(&db, NOW, "data");
    assert_eq!((data["version"].as_i64(), &data["doc"]["places"][&rack]["floor"]), (Some(1), &json!("f1")));
    assert_eq!(data["devices"][0]["name"], "Rack 1");

    // The device goes: its place goes with it, the version stays as it was.
    act(&db, NOW + 2, "device-remove", &[("id", &rack)]).unwrap();
    assert_eq!(get(&db, NOW + 3, "data")["doc"]["places"], json!({}));
    let kept: String = db.query_row("SELECT doc FROM plan_version", [], |r| r.get(0)).unwrap();
    assert!(kept.contains(&rack));
    assert_eq!(act(&db, NOW + 4, "publish", &[("base", "1"), ("doc", &doc.to_string())]).unwrap()["dropped"], 1);
}

#[test]
fn one_alarm_for_a_fault_with_what_is_behind_it() {
    let mut db = database();
    let front = act(&db, NOW, "device-save", &[("name", "Switch"), ("address", "10.0.0.1")]).unwrap()["id"].clone();
    let front = front.as_str().unwrap();
    act(&db, NOW, "device-save", &[("name", "Camera"), ("address", "10.0.0.2"), ("parent", front)]).unwrap();
    act(&db, NOW, "device-save", &[("name", "Elsewhere"), ("address", "10.0.0.3")]).unwrap();
    let doc = plan(json!({front: {"floor": "f1", "x": 1, "y": 1}}));
    act(&db, NOW, "publish", &[("base", "0"), ("doc", &doc.to_string())]).unwrap();
    assert_eq!(get(&db, NOW, "live")["state"], json!({}));

    let mut pretend = monitor::Pretend::start(&db, NOW).unwrap();
    // All answer, then the switch and what is behind it are silent; a third one still answers.
    for n in 0..20 {
        pretend.step(&mut db, NOW + n * base::MINUTE, |id| (id == 3 || n < 5).then_some(1.0)).unwrap();
    }
    let live = get(&db, NOW + 20 * base::MINUTE, "live");
    assert_eq!(live["state"], json!({"a1": "crit", "a2": "lost", "a3": "ok"}), "{live}");
    assert_eq!(live["alarms"].as_array().unwrap().len(), 1, "{live}");
    let alarm = &live["alarms"][0];
    assert_eq!(
        (alarm["device"].as_str(), alarm["lost"].as_array().map(Vec::len), alarm["where"].as_str()),
        (Some(front), Some(1), Some("M F1 · Server room")),
        "{live}"
    );
}

/// An administrator of the server, for a program that is not set up yet.
struct Windows;

impl base::user::Directory for Windows {
    fn person(&self, _: &str) -> base::Result<base::user::Person> {
        Ok(base::user::Person { name: "admin".into(), sid: "S-1-5-21-1".into(), groups: vec!["S-1-5-32-544".into()] })
    }
    fn close(&self, _: &str) -> base::Result<()> {
        Ok(())
    }
    fn find(&self, _: &str) -> base::Result<Option<base::user::Account>> {
        Ok(None)
    }
}

/// The routes of the product take this module: a clash of addresses stops the program at its start.
#[tokio::test]
async fn served_at_its_addresses() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let app = base::web::App::new(database(), database(), ALL.into_iter().collect(), Some("p".into()), Box::new(Windows));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = base::web::router(app).into_make_service_with_connect_info::<std::net::SocketAddr>();
    tokio::spawn(async move { axum::serve(listener, router).await });
    for (path, status) in [("/plan", "200"), ("/plan/data", "200"), ("/plan/view.js", "200"), ("/nothing", "404")] {
        let mut line = tokio::net::TcpStream::connect(address).await.unwrap();
        line.write_all(format!("GET {path} HTTP/1.1\r\nHost: {address}\r\nMS-ASPNETCORE-TOKEN: p\r\nMS-ASPNETCORE-WINAUTHTOKEN: 1\r\nX-Forwarded-For: 127.0.0.1\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
        let mut answer = String::new();
        line.read_to_string(&mut answer).await.unwrap();
        assert!(answer.starts_with(&format!("HTTP/1.1 {status}")), "{path}: {answer}");
    }
}

#[test]
fn a_device_changed_by_somebody_else_is_not_written_over() {
    let db = database();
    let new = act(&db, NOW, "device-save", &[("name", "Switch"), ("address", "10.0.0.1"), ("owner", "An")]).unwrap();
    let id = new["id"].as_str().unwrap().to_string();
    assert_eq!(new["device"]["owner"], "An");
    let save = |was: &str, owner: &str| act(&db, NOW, "device-save", &[("id", &id), ("owner", owner), ("was-owner", was)]);
    assert_eq!(save("An", "Binh").unwrap()["device"]["owner"], "Binh");
    // The same page sends again after a lost answer.
    assert!(save("An", "Binh").is_ok());
    assert!(format!("{:?}", save("An", "Chi").unwrap_err()).contains("Somebody else"));
    // Another field is nobody's loss.
    act(&db, NOW, "device-save", &[("id", &id), ("note", "x"), ("was-note", "")]).unwrap();
    act(&db, NOW, "device-save", &[("id", &id), ("critical", "1"), ("was-critical", "")]).unwrap();
    let data = get(&db, NOW, "data");
    assert_eq!((&data["devices"][0]["owner"], &data["devices"][0]["note"]), (&json!("Binh"), &json!("x")));
}

#[test]
fn a_draft_is_in_the_log_when_begun_and_dropped() {
    let db = database();
    let doc = plan(json!({})).to_string();
    let logged = || -> i64 { db.query_row("SELECT COUNT(*) FROM base_audit WHERE action LIKE 'plan.draft%'", [], |r| r.get(0)).unwrap() };
    for rev in ["0", "1", "2"] {
        act(&db, NOW, "draft-save", &[("base", "0"), ("doc", &doc), ("tab", "one"), ("rev", rev)]).unwrap();
    }
    assert_eq!(logged(), 1);
    act(&db, NOW, "draft-drop", &[]).unwrap();
    act(&db, NOW, "draft-drop", &[]).unwrap();
    assert_eq!(logged(), 2);
}

#[test]
fn a_draft_is_not_lost_to_another_tab() {
    let db = database();
    let doc = plan(json!({})).to_string();
    let save = |tab: &str, rev: i64| act(&db, NOW, "draft-save", &[("base", "0"), ("doc", &doc), ("tab", tab), ("rev", &rev.to_string())]);
    assert_eq!(save("one", 0).unwrap()["rev"], 1);
    // A lost answer: the same page sends again with the number it knew.
    assert_eq!(save("one", 0).unwrap()["rev"], 2);
    // Another tab that has read it goes on with it, and then the first one is refused.
    assert_eq!(save("two", 2).unwrap()["rev"], 3);
    assert!(save("one", 2).is_err());
    assert!(save("three", 0).is_err());
    assert_eq!(get(&db, NOW, "draft")["draft"]["rev"], 3);
}

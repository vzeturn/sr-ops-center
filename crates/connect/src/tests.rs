//! Two devices that answer as the descriptions of their makers say, over real TLS on this computer.

mod hass;
mod makers;
mod meraki;
mod omada;
mod servers;
mod snmp;
mod worry;

use crate::{MODULE, Missed, reach::Trouble};
use base::{
    Ctx, Lang, MINUTE, Value,
    db::for_test,
    desk::{Answer, Done, Fields, Visit},
    json,
    rusqlite::Connection,
    user::{Role, Way, Who},
};
use std::sync::{Arc, Mutex};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    runtime::Runtime,
};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{ServerConfig, crypto::aws_lc_rs::default_provider, pki_types::PrivateKeyDer},
};

type Link = Arc<Mutex<Option<(&'static str, String)>>>;
type Reply = Arc<Mutex<Box<dyn Fn(&str) -> (u16, Value) + Send>>>;

fn round(db: &mut Connection, now: i64, own: bool) -> base::Result<()> {
    crate::round(db, now, own, &Missed::default())
}

struct Device {
    port: u16,
    /// Every question as it came, with its headers and what it brings.
    asked: Arc<Mutex<Vec<String>>>,
    reply: Reply,
    /// Its certificate.
    print: String,
    /// Once, after a question with this in it: where the list goes on.
    link: Link,
}

impl Device {
    /// `port` 0 takes a free one.
    fn start(work: &Runtime, port: u16, reply: impl Fn(&str) -> (u16, Value) + Send + 'static) -> (Device, tokio::task::JoinHandle<()>) {
        let own = rcgen::generate_simple_self_signed(vec!["device.example".into()]).unwrap();
        let key = PrivateKeyDer::try_from(own.signing_key.serialize_der()).unwrap();
        let tls = ServerConfig::builder_with_provider(default_provider().into())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![own.cert.der().clone()], key)
            .unwrap();
        let print = crate::reach::print(own.cert.der());
        let link = Link::default();
        let goes_on = link.clone();
        let door = work.block_on(TcpListener::bind(("127.0.0.1", port))).unwrap();
        let port = door.local_addr().unwrap().port();
        let (asked, reply): (Arc<Mutex<Vec<String>>>, Reply) = (Arc::default(), Arc::new(Mutex::new(Box::new(reply))));
        let (heard, says) = (asked.clone(), reply.clone());
        let task = work.spawn(async move {
            let tls = TlsAcceptor::from(Arc::new(tls));
            while let Ok((stream, _)) = door.accept().await {
                let Ok(mut s) = tls.accept(stream).await else { continue };
                let mut had = Vec::new();
                while s.read_buf(&mut had).await.is_ok_and(|n| n > 0) {
                    let Some(end) = had.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                    let head = String::from_utf8_lossy(&had[..end]).into_owned();
                    let more = head.lines().find_map(|l| l.strip_prefix("content-length: ")).map_or(0, |n| n.parse().unwrap());
                    if had.len() < end + 4 + more {
                        continue;
                    }
                    let ask = String::from_utf8(had.drain(..end + 4 + more).collect()).unwrap();
                    // Where every question goes to one place, the letter says what it is.
                    let path = ask.split(' ').nth(1).unwrap();
                    let path = if path == "/sdk" { ask.split_once("\r\n\r\n").unwrap().1 } else { path }.to_string();
                    heard.lock().unwrap().push(ask);
                    let (status, body) = says.lock().unwrap()(&path);
                    // The text "cut" promises more than it brings, and then the device hangs up.
                    let cut = body == "cut";
                    let body = body.as_str().filter(|t| t.starts_with("<?xml")).map_or_else(|| body.to_string(), str::to_string);
                    let more = goes_on.lock().unwrap().take_if(|(at, _)| path.contains(*at));
                    let more =
                        more.map(|(_, to)| format!("link: <https://else.example/>; rel=first, <https://else.example{to}>; rel=next\r\n")).unwrap_or_default();
                    let more = if body.contains("LoginResponse") { "set-cookie: vmware_soap_session=\"sample\"; Path=/; HttpOnly\r\n".into() } else { more };
                    let text = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\n{more}content-length: {}\r\n\r\n{body}",
                        body.len() + usize::from(cut)
                    );
                    let _ = s.write_all(text.as_bytes()).await;
                    if cut {
                        break;
                    }
                }
            }
        });
        (Device { port, asked, reply, print, link }, task)
    }
    fn count(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
    fn now_says(&self, reply: impl Fn(&str) -> (u16, Value) + Send + 'static) {
        *self.reply.lock().unwrap() = Box::new(reply);
    }
}

fn visit<T>(db: &Connection, now: i64, id: Option<i64>, sent: &[(&str, &str)], run: impl FnOnce(&Visit) -> T) -> T {
    let sent = Fields(sent.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect());
    let who = Who { name: "admin".into(), role: Role::Admin, way: Way::Setup };
    run(&Visit {
        c: Ctx { db, now, lang: Lang::En },
        who: &who,
        me: None,
        id,
        sent: &sent,
        found: &Ok(None),
        site: "",
        demo: base::demo::Demo::Off,
        modules: &[&MODULE],
        every: &[],
    })
}

fn act(db: &Connection, now: i64, path: &str, sent: &[(&str, &str)]) -> base::Result<Done> {
    let act = MODULE.desk.as_ref().unwrap().acts.iter().find(|a| a.path == path).unwrap();
    visit(db, now, None, sent, act.run)
}

fn page(db: &Connection, now: i64, path: &str, id: Option<i64>) -> String {
    let view = MODULE.desk.as_ref().unwrap().views.iter().find(|a| a.path == path).unwrap();
    let Answer::Page(p) = visit(db, now, id, &[], view.build).unwrap() else { panic!("no page {path}") };
    format!("{} {} {} {} {}", p.title, p.sub.text(), p.mark.text(), p.right.text(), p.body.text())
}

fn one<T: base::rusqlite::types::FromSql>(db: &Connection, sql: &str) -> T {
    db.query_row(sql, [], |r| r.get(0)).unwrap()
}

/// What a person does after the first contact.
fn trust(db: &Connection, now: i64) {
    let print: String = one(db, "SELECT offered FROM connect_link WHERE id=1");
    assert!(page(db, now, "link", Some(1)).contains(&print), "the fingerprint stands on the page");
    act(db, now, "trust", &[("id", "1"), ("print", &print)]).unwrap();
}

const SITE: &str = "11111111-1111-4111-8111-111111111111";
const AP: &str = "22222222-2222-4222-8222-222222222222";
const SWITCH: &str = "33333333-3333-4333-8333-333333333333";
const KEY: &str = "sample-key-only-for-tests";

fn unifi(ap: &'static str, with_switch: bool) -> impl Fn(&str) -> (u16, Value) + Send + 'static {
    move |path| {
        let page = |data: Value| json!({"offset": 0, "limit": 200, "count": data.as_array().unwrap().len(), "totalCount": data.as_array().unwrap().len(), "data": data});
        let path = path.strip_prefix("/proxy/network/integration/v1").unwrap_or("");
        let site = format!("/sites/{SITE}");
        let answer = match path.split('?').next().unwrap().strip_prefix(&site) {
            Some("/clients") => json!({"offset": 0, "limit": 0, "count": 0, "totalCount": 42, "data": []}),
            Some("/devices") => {
                let mut all =
                    vec![json!({"id": AP, "name": "AP hall", "model": "U6 Pro", "macAddress": "00:00:5e:00:53:01", "ipAddress": "192.0.2.21", "state": ap,
                    "supported": true, "firmwareVersion": "6.6.55", "firmwareUpdatable": true, "features": ["accessPoint"], "interfaces": ["radios"]})];
                if with_switch {
                    all.push(json!({"id": SWITCH, "name": "Switch 1", "model": "USW 24", "macAddress": "00:00:5e:00:53:02", "ipAddress": "192.0.2.22", "state": "ONLINE",
                        "supported": true, "firmwareUpdatable": false, "features": ["switching"], "interfaces": ["ports"]}));
                }
                page(all.into())
            }
            Some(p) if p == format!("/devices/{AP}") => json!({"id": AP, "interfaces": {"radios": [{"frequencyGHz": 5}]}}),
            Some(p) if p == format!("/devices/{AP}/statistics/latest") => {
                json!({"uptimeSec": 90000, "cpuUtilizationPct": 12.5, "memoryUtilizationPct": 40.0, "interfaces": {"radios": [{"frequencyGHz": 5, "txRetriesPct": 7.0}]}})
            }
            Some(p) if p == format!("/devices/{SWITCH}") => json!({"id": SWITCH, "interfaces": {"ports": [
                {"idx": 1, "state": "UP", "connector": "RJ45", "maxSpeedMbps": 1000, "speedMbps": 1000, "poe": {"standard": "802.3at", "type": 2, "enabled": true, "state": "UP"}},
                {"idx": 2, "state": "DOWN", "connector": "RJ45", "maxSpeedMbps": 1000}]}}),
            Some(p) if p == format!("/devices/{SWITCH}/statistics/latest") => json!({"uptimeSec": 10}),
            _ if path == "/info" => json!({"applicationVersion": "10.3.58"}),
            _ if path.starts_with("/sites?") => page(json!([{"id": SITE, "internalReference": "default", "name": "Default"}])),
            _ => return (404, json!({"statusCode": 404})),
        };
        (200, answer)
    }
}

fn add(db: &Connection, now: i64, kind: &str, port: u16, more: &[(&str, &str)]) -> base::Result<Done> {
    let address = format!("https://127.0.0.1:{port}");
    act(db, now, "save", &[&[("id", "0"), ("kind", kind), ("name", "Test"), ("address", &address)], more].concat())
}

#[test]
fn a_controller_is_read_after_its_certificate_was_confirmed() {
    let work = Runtime::new().unwrap();
    let (it, _) = Device::start(&work, 0, unifi("ONLINE", true));
    let (mut db, now) = (for_test(&[MODULE]), 1_800_000_000_000);
    add(&db, now, "unifi", it.port, &[("key", KEY)]).unwrap();
    round(&mut db, now, true).unwrap();
    assert_eq!(it.count(), 0, "nothing is asked and no key is sent before a person confirmed the certificate");
    round(&mut db, now + MINUTE, true).unwrap();
    assert_eq!(it.count(), 0);
    trust(&db, now);
    round(&mut db, now, true).unwrap();
    assert_eq!(one::<Option<String>>(&db, "SELECT why FROM connect_link"), None);
    assert!(it.asked.lock().unwrap().iter().all(|a| a.starts_with("GET ") && a.contains(KEY)), "it only reads");
    assert_eq!(one::<i64>(&db, "SELECT clients FROM connect_link"), 42);
    let id = one(&db, "SELECT id FROM connect_thing WHERE kind='ap'");
    let ap = page(&db, now, "thing", Some(id));
    for part in ["AP hall", "U6 Pro", "192.0.2.21", "CPU 12 %", "5 GHz", "7 %", "1 d 1 h", "Online"] {
        assert!(ap.contains(part), "{part}: {ap}");
    }
    assert!(page(&db, now, "things", None).contains("1 of 2 ports up"));

    // The point is lost, and the switch was taken out.
    let later = now + 5 * MINUTE;
    it.now_says(unifi("OFFLINE", false));
    round(&mut db, later, true).unwrap();
    assert_eq!(one::<i64>(&db, "SELECT count(*) FROM connect_thing"), 1);
    assert_eq!(one::<i64>(&db, "SELECT since FROM connect_thing"), later);
    assert_eq!(one::<f64>(&db, "SELECT cpu FROM connect_thing"), 12.5, "what was known last stays");
    let todo = MODULE.desk.as_ref().unwrap().todo.unwrap();
    assert!(visit(&db, later, None, &[], todo).unwrap().iter().any(|t| t.what.contains("AP hall")));
    assert!(visit(&db, later + 20 * MINUTE, None, &[], todo).unwrap().iter().all(|t| !t.what.contains("AP hall")), "old news is no alarm");

    // The key is in no page and in no other place.
    let sealed: Vec<u8> = one(&db, "SELECT config FROM connect_link");
    assert!(!sealed.windows(KEY.len()).any(|w| w == KEY.as_bytes()));
    assert!(["links", "things"].iter().all(|p| !page(&db, later, p, None).contains(KEY)) && !page(&db, later, "link", Some(1)).contains(KEY));
    let log: String = one(&db, "SELECT group_concat(action||detail) FROM base_audit");
    assert!(log.contains("connect.trust") && !log.contains(KEY));
}

#[test]
fn after_one_refused_sign_in_nothing_is_asked_until_a_person_looked() {
    let work = Runtime::new().unwrap();
    let (it, _) = Device::start(&work, 0, |_| (401, json!({"error": 401, "message": "Unauthorized"})));
    let (mut db, now) = (for_test(&[MODULE]), 1_800_000_000_000);
    add(&db, now, "mikrotik", it.port, &[("user", "watch"), ("password", "sample")]).unwrap();
    round(&mut db, now, true).unwrap();
    trust(&db, now);
    for n in 0..4 {
        round(&mut db, now + n * 60 * MINUTE, true).unwrap();
    }
    assert_eq!(it.count(), 1);
    assert!(page(&db, now, "link", Some(1)).contains("the account or its password is refused"));
    // Another name is no reason to ask again, a look of a person is.
    let address = format!("https://127.0.0.1:{}", it.port);
    act(&db, now, "save", &[("id", "1"), ("name", "Other"), ("address", &address), ("user", "watch"), ("password", "")]).unwrap();
    round(&mut db, now, true).unwrap();
    assert_eq!(it.count(), 1);
    act(&db, now, "test", &[("id", "1")]).unwrap();
    round(&mut db, now, true).unwrap();
    assert_eq!(it.count(), 2);
}

#[test]
fn a_refusal_that_could_not_be_written_down_still_stops_and_an_old_answer_is_dropped() {
    let work = Runtime::new().unwrap();
    let (it, _) = Device::start(&work, 0, |_| (401, json!({})));
    let (mut db, now) = (for_test(&[MODULE]), 1_800_000_000_000);
    let account = [("user", "watch"), ("password", " sample ")];
    add(&db, now, "mikrotik", it.port, &account).unwrap();
    round(&mut db, now, true).unwrap();
    trust(&db, now);
    let missed = Missed::default();
    db.execute_batch("CREATE TRIGGER full BEFORE UPDATE OF stopped ON connect_link BEGIN SELECT RAISE(ABORT,'full'); END").unwrap();
    for n in 0..3 {
        assert!(crate::round(&mut db, now + n * 10 * MINUTE, true, &missed).is_err());
    }
    db.execute_batch("DROP TRIGGER full").unwrap();
    crate::round(&mut db, now + 60 * MINUTE, true, &missed).unwrap();
    assert_eq!(it.count(), 1);
    assert!(it.asked.lock().unwrap()[0].contains(&base::desk::base64(b"watch: sample ")), "the password goes as it was typed");
    assert!(one::<Option<i64>>(&db, "SELECT stopped FROM connect_link").is_some());

    // A connection was removed and another one added while the first was being read.
    let was = (one(&db, "SELECT id FROM connect_link"), one(&db, "SELECT rev FROM connect_link"));
    act(&db, now, "remove", &[("id", "1")]).unwrap();
    add(&db, now, "mikrotik", it.port, &account).unwrap();
    db.execute("UPDATE connect_link SET rev=?1", [was.1]).unwrap();
    let old = || Err(Trouble::Certificate("AA:OLD".into()));
    crate::keep(&mut db, now, was, &old(), true).unwrap();
    // The same connection, changed by a person while it was being read.
    let id = one(&db, "SELECT id FROM connect_link");
    crate::keep(&mut db, now, (id, was.1 - 1), &old(), true).unwrap();
    assert_eq!(one::<Option<String>>(&db, "SELECT offered FROM connect_link"), None);
}

#[test]
fn another_certificate_gets_no_account_and_another_address_asks_for_it_again() {
    let work = Runtime::new().unwrap();
    let router = |path: &str| match path.split('?').next().unwrap() {
        "/rest/system/resource" => (
            200,
            json!({"board-name": "hAP ax^2", "cpu-load": "7", "free-memory": "687116288", "total-memory": "1073741824", "uptime": "1d7h44m20s", "version": "7.12 (stable)"}),
        ),
        "/rest/system/identity" => (200, json!({"name": "Router 1"})),
        "/rest/interface" => (
            200,
            json!([{"name": "ether1", "type": "ether", "running": "true", "disabled": "false"}, {"name": "ether2", "type": "ether", "running": "false", "disabled": "false"},
            {"name": "ether3", "type": "ether", "running": "false", "disabled": "true"}]),
        ),
        _ => (404, json!({})),
    };
    let (it, task) = Device::start(&work, 0, router);
    let (mut db, now) = (for_test(&[MODULE]), 1_800_000_000_000);
    let account = [("user", "watch"), ("password", "sample")];
    add(&db, now, "mikrotik", it.port, &account).unwrap();
    round(&mut db, now, true).unwrap();
    trust(&db, now);
    round(&mut db, now, true).unwrap();
    let seen = page(&db, now, "things", None);
    for part in ["Router 1", "hAP ax^2", "7.12 (stable)", "CPU 7 %, memory 36 %", "1 of 2 ports up"] {
        assert!(seen.contains(part), "{part}: {seen}");
    }

    // Another machine takes its place.
    task.abort();
    let _ = work.block_on(task);
    let (other, _) = Device::start(&work, it.port, router);
    let later = now + 5 * MINUTE;
    round(&mut db, later, true).unwrap();
    assert_eq!(other.count(), 0, "no account is sent to it");
    assert!(page(&db, later, "link", Some(1)).contains("The certificate changed"));
    assert!(act(&db, later, "trust", &[("id", "1"), ("print", "AA:BB")]).is_err(), "only the certificate of the page is confirmed");

    // The stored password goes to no other place and with no other account.
    let save = |address: &str, user: &str, password: &str| {
        act(&db, later, "save", &[("id", "1"), ("name", "Test"), ("address", address), ("user", user), ("password", password)]).map(|_| ())
    };
    let here = format!("https://127.0.0.1:{}", it.port);
    assert!(save("https://192.0.2.9", "watch", "").is_err());
    assert!(save(&here, "other", "").is_err());
    assert!(save("http://192.0.2.9", "watch", "sample").is_err(), "only over TLS");
    save(&here, "watch", "").unwrap();
    assert!(one::<Option<String>>(&db, "SELECT pin FROM connect_link").is_some());
    save("https://192.0.2.9", "watch", "sample").unwrap();
    assert_eq!(one::<Option<String>>(&db, "SELECT pin FROM connect_link"), None);

    // This server itself is no device.
    save(&here, "watch", "sample").unwrap();
    round(&mut db, later, false).unwrap();
    assert_eq!(one::<String>(&db, "SELECT why FROM connect_link"), crate::reach::NEAR);
}

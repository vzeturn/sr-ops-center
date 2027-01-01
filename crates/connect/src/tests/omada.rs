//! A controller that answers as the description of the Open API says.

use super::*;

const SECRET: &str = "sample-secret-only-for-tests";
const WORD: &str = "AT-sample";
const FIRST: &str = "/openapi/authorize/token?grant_type=client_credentials";

type Says = fn(&str) -> (u16, Value);

fn good(result: Value) -> (u16, Value) {
    (200, json!({"errorCode": 0, "msg": "Success.", "result": result}))
}

fn controller(path: &str) -> (u16, Value) {
    if path == FIRST {
        return good(json!({"accessToken": WORD, "tokenType": "bearer", "expiresIn": 7200, "refreshToken": "RT-sample"}));
    }
    let Some((path, page)) = path.strip_prefix("/openapi/v1/abc123/sites").map(|p| p.split_once('?').unwrap_or((p, ""))) else { return (404, json!({})) };
    let all = |data: Value| good(json!({"totalRows": data.as_array().unwrap().len(), "currentPage": 1, "currentSize": 200, "data": data}));
    let device = |mac: &str, name: &str, kind: &str, status: i64, detail: i64| {
        json!({"mac": mac, "name": name, "type": kind, "modelName": "Sample 1", "ip": "192.0.2.9", "status": status, "detailStatus": detail,
            "cpuUtil": 7, "memUtil": 40, "firmwareVersion": "1.2.3"})
    };
    match path {
        // Two pages.
        "" if page.starts_with("page=1&") => good(json!({"totalRows": 2, "data": [{"siteId": "s1", "name": "Main house"}]})),
        "" => good(json!({"totalRows": 2, "data": [{"siteId": "s2", "name": "Annex"}]})),
        "/s1/devices" => all(json!([
            device("AA-00-00-00-00-01", "Gate", "gateway", 1, 14),
            device("AA-00-00-00-00-02", "Core", "switch", 1, 14),
            device("AA-00-00-00-00-03", "Corridor", "ap", 0, 0),
            device("AA-00-00-00-00-04", "Lobby", "ap", 1, 12),
            device("AA-00-00-00-00-05", "Of nobody", "ap", 2, 20),
        ])),
        "/s2/devices" => all(json!([device("AA-00-00-00-00-06", "Garden", "ap", 1, 14)])),
        "/s1/dashboard/overview-diagram" => good(json!({"totalClientNum": 12})),
        // This client may see the devices of the second site and not its overview.
        "/s2/dashboard/overview-diagram" => (200, json!({"errorCode": -1005, "msg": "Operation forbidden."})),
        "/s1/switches/ports/overview" => all(json!([
            {"port": 1, "portName": "Port1", "switchMac": "AA-00-00-00-00-02", "connectedStatus": 0, "linkSpeed": 3},
            {"port": 2, "portName": "Port2", "switchMac": "AA-00-00-00-00-02", "connectedStatus": 1, "linkSpeed": 0},
        ])),
        "/s1/gateways/AA-00-00-00-00-01/wan-status" => good(json!([
            {"port": 1, "name": "WAN1", "mode": 0, "status": 1, "internetState": 0, "speed": 3, "latency": 4},
            {"port": 2, "name": "LAN1", "mode": 1, "status": 1, "speed": 3},
        ])),
        _ => (404, json!({})),
    }
}

fn start(work: &Runtime, reply: Says) -> (Device, Connection) {
    let (it, _) = Device::start(work, 0, reply);
    let db = for_test(&[MODULE]);
    let to = format!("https://127.0.0.1:{}", it.port);
    let own = [("controller", "abc123"), ("client", "watch"), ("secret", SECRET)];
    act(&db, 1_000 * MINUTE, "save", &[&[("id", "0"), ("kind", "omada"), ("name", "Omada"), ("address", &to)][..], &own].concat()).unwrap();
    (it, db)
}

#[test]
fn an_omada_controller_is_read_with_all_its_sites() {
    let work = Runtime::new().unwrap();
    let (it, mut db) = start(&work, controller);
    let now = 1_000 * MINUTE;
    round(&mut db, now, true).unwrap();
    assert_eq!(it.count(), 0, "nothing is said before a person confirmed the certificate");
    trust(&db, now);
    round(&mut db, now + MINUTE, true).unwrap();

    let asked = it.asked.lock().unwrap().clone();
    assert!(asked[0].starts_with(&format!("POST {FIRST} ")) && asked[0].contains(SECRET));
    assert!(asked[1..].iter().all(|a| a.starts_with("GET ") && a.contains("AccessToken=AT-sample") && !a.contains(SECRET)));
    let states: String = one(&db, "SELECT group_concat(name||' '||state||' '||place,', ') FROM (SELECT * FROM connect_thing ORDER BY key)");
    assert_eq!(states, "Gate on Main house, Core on Main house, Corridor off Main house, Lobby busy Main house, Garden on Annex");
    assert_eq!(one::<i64>(&db, "SELECT clients FROM connect_link"), 12);
    let text = page(&db, now + MINUTE, "link", Some(1)) + &page(&db, now + MINUTE, "things", None);
    assert!(text.contains("WAN1: no Internet"), "{text}");
    let ports: String = one(&db, "SELECT detail FROM connect_thing WHERE name='Core'");
    assert!(ports.contains("Port1") && ports.contains("1000"), "{ports}");
    for secret in [SECRET, WORD] {
        assert!(!text.contains(secret));
    }
}

#[test]
fn a_refused_omada_client_is_asked_once() {
    let work = Runtime::new().unwrap();
    let ways: [(Says, &str); 4] = [
        // The status is good and the refusal stands inside.
        (|_| (200, json!({"errorCode": -44106, "msg": SECRET})), "the client ID or its secret is refused"),
        (|_| (200, json!({"errorCode": -7131, "msg": SECRET})), "the Omada ID is not known"),
        (|_| (400, json!({"errorCode": -44106, "msg": SECRET})), "the client ID or its secret is refused"),
        (|_| (401, json!({"errorCode": -1, "msg": SECRET})), "the client ID or its secret is refused"),
    ];
    for (reply, why) in ways {
        let (it, mut db) = start(&work, reply);
        let now = 1_000 * MINUTE;
        round(&mut db, now, true).unwrap();
        trust(&db, now);
        for n in 1..5 {
            round(&mut db, now + n * 60 * MINUTE, true).unwrap();
        }
        assert_eq!(it.count(), 1, "{why}");
        let text = page(&db, now + 300 * MINUTE, "link", Some(1));
        assert!(text.contains(why) && !text.contains(SECRET), "{text}");
    }
}

#[test]
fn an_omada_id_that_cannot_be_one_brings_out_no_secret() {
    let work = Runtime::new().unwrap();
    let (it, mut db) = start(&work, controller);
    let now = 1_000 * MINUTE;
    act(
        &db,
        now,
        "save",
        &[
            ("id", "1"),
            ("kind", "omada"),
            ("name", "Omada"),
            ("address", &format!("https://127.0.0.1:{}", it.port)),
            ("controller", "abc/1"),
            ("client", "watch"),
            ("secret", SECRET),
        ],
    )
    .unwrap();
    round(&mut db, now, true).unwrap();
    assert_eq!(it.count(), 0);
    assert!(page(&db, now, "link", Some(1)).contains("the Omada ID is not known"));
}

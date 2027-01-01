//! The cloud as its public description says. It is read by a certificate of its own, which only a test may do.

use super::*;

const SECRET: &str = "sample-meraki-key-only-for-tests";
const ROOT: &str = "/api/v1/organizations";

fn cloud(path: &str) -> (u16, Value) {
    let device = |serial: &str, name: &str, kind: &str, net: Value| {
        json!({"serial": serial, "name": name, "productType": kind, "networkId": net, "mac": "00:00:5e:00:53:01", "model": "Sample 1", "lanIp": "192.0.2.7",
            "firmware": "sample-1"})
    };
    let state = |serial: &str, status: &str| json!({"serial": serial, "status": status});
    let Some(path) = path.strip_prefix(ROOT) else { return (404, json!({})) };
    let all = match path.strip_prefix("/42/").unwrap_or(path).split('?').next().unwrap() {
        "" => json!([{"id": "42", "name": "Sample", "api": {"enabled": true}}, {"id": "43", "name": "Closed", "api": {"enabled": false}}]),
        "networks" => json!([{"id": "N_1", "name": "Main house"}]),
        "devices/availabilities" => {
            json!([state("Q-1", "online"), state("Q-2", "alerting"), state("Q-3", "offline"), state("Q-4", "online"), state("Q-5", "online")])
        }
        "devices" => json!([
            device("Q-1", "Gate", "appliance", json!("N_1")),
            device("Q-2", "Core", "switch", json!("N_1")),
            device("Q-3", "Corridor", "wireless", json!("N_1")),
            device("Q-4", "", "wireless", json!("N_1")),
            device("Q-5", "Cold room", "sensor", json!("N_1")),
            device("Q-6", "In the cupboard", "switch", Value::Null),
        ]),
        "assurance/alerts" => json!([{"title": "VLAN mismatch", "severity": "warning", "scope": {"devices": [{"serial": "Q-2"}]}}]),
        "appliance/uplink/statuses" => {
            json!([{"serial": "Q-1", "uplinks": [{"interface": "wan1", "status": "active"}, {"interface": "wan2", "status": "failed"}]}])
        }
        "wireless/clients/overview/byDevice" => json!({"items": [{"serial": "Q-4", "counts": {"byStatus": {"online": 12}}}]}),
        "switch/ports/statuses/bySwitch" => json!({"items": [{"serial": "Q-2", "ports": [
            {"portId": "1", "status": "Connected", "speed": "2.5 Gbps", "errors": [], "poe": {"isAllocated": true}},
            {"portId": "2", "status": "Connected", "speed": "1 Gbps", "errors": ["CRC errors"]},
            {"portId": "3", "status": "Disconnected", "speed": "", "errors": ["Port disconnected"]}]}]}),
        "sensor/readings/latest" => json!([{"serial": "Q-5", "readings": [
            {"metric": "temperature", "temperature": {"celsius": 4.25, "fahrenheit": 39.65}},
            {"metric": "water", "water": {"present": true}}]}]),
        // No right for the rest.
        _ => return (403, json!({"errors": [SECRET]})),
    };
    (200, all)
}

fn start(work: &Runtime) -> (Device, Connection) {
    let (it, _) = Device::start(work, 0, cloud);
    let db = for_test(&[MODULE]);
    let add = |name, address| act(&db, 1_000 * MINUTE, "save", &[("id", "0"), ("kind", "meraki"), ("name", name), ("address", address), ("key", SECRET)]);
    add("Cloud", "https://api.meraki.com").unwrap();
    assert!(add("Other", "https://cloud.example").is_err(), "only the addresses of the maker");
    db.execute("UPDATE connect_link SET address=?1", [format!("https://127.0.0.1:{}", it.port)]).unwrap();
    (it, db)
}

#[test]
fn a_cloud_without_a_valid_certificate_gets_no_key() {
    let work = Runtime::new().unwrap();
    let (it, mut db) = start(&work);
    round(&mut db, 1_000 * MINUTE, true).unwrap();
    assert_eq!(it.count(), 0);
    let (why, offered): (String, Option<String>) = db.query_row("SELECT why,offered FROM connect_link", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!((why.as_str(), offered), ("the certificate of the cloud is not valid here", None), "and nobody is asked to confirm it");
}

#[test]
fn a_key_that_is_refused_or_sees_nothing_is_told() {
    let work = Runtime::new().unwrap();
    let (it, mut db) = start(&work);
    db.execute("UPDATE connect_link SET pin=?1", [&it.print]).unwrap();
    let now = 1_000 * MINUTE;
    round(&mut db, now, true).unwrap();
    // The administrator lost the organization: its devices do not vanish as if all were well.
    it.now_says(|_| (200, json!([])));
    round(&mut db, now + 6 * MINUTE, true).unwrap();
    assert_eq!(one::<i64>(&db, "SELECT count(*) FROM connect_thing"), 5);
    assert!(page(&db, now, "link", Some(1)).contains("the key sees no organization whose API is on"));
    // A refusal counts even if its text never comes whole.
    it.now_says(|_| (401, json!("cut")));
    let had = it.count();
    for n in 2..5 {
        round(&mut db, now + n * 6 * MINUTE, true).unwrap();
    }
    assert_eq!(it.count(), had + 1);
    assert!(page(&db, now, "link", Some(1)).contains("the API key is refused"));
}

#[test]
fn the_cloud_of_meraki_is_read_page_by_page() {
    let work = Runtime::new().unwrap();
    let (it, mut db) = start(&work);
    *it.link.lock().unwrap() = Some(("/networks?perPage=1000", format!("{ROOT}/42/networks?perPage=1000&startingAfter=N_1")));
    db.execute("UPDATE connect_link SET pin=?1", [&it.print]).unwrap();
    let now = 1_000 * MINUTE;
    round(&mut db, now, true).unwrap();

    let asked = it.asked.lock().unwrap().clone();
    let bearer = format!("authorization: Bearer {SECRET}");
    assert!(asked.iter().all(|a| a.starts_with("GET /api/v1/organizations") && a.contains(&bearer)), "{asked:?}");
    assert!(asked.iter().any(|a| a.contains("startingAfter=N_1")) && !asked.iter().any(|a| a.contains("/43/")));
    let states: String = one(&db, "SELECT group_concat(name||' '||kind||' '||state,', ') FROM (SELECT * FROM connect_thing ORDER BY key)");
    assert_eq!(states, "Gate gateway on, Core switch on, Corridor ap off, 00:00:5e:00:53:01 ap on, Cold room sensor on");
    assert_eq!(one::<i64>(&db, "SELECT clients FROM connect_link"), 12);
    let text = page(&db, now, "link", Some(1)) + &page(&db, now, "things", None) + &page(&db, now, "gear", None);
    for said in ["WAN2: no Internet", "VLAN mismatch", "Port 2 has errors", "4.2 °C", "Water found", "Main house"] {
        assert!(text.contains(said), "{said}: {text}");
    }
    assert!(!text.contains(SECRET));
}

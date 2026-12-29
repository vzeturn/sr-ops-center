//! The TV addresses as a caller on the network sees them, over a real connection.

use base::{Lang, Value, db, json, now, screen, web};
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

#[allow(dead_code)]
#[path = "../examples/demo.rs"]
mod demo;

const STATES: [&str; 10] = ["ok", "warn", "one", "fault", "faults", "all", "order", "first", "nodata", "stale"];
const PAGES: [&str; 8] = ["infra", "links", "stable", "response", "risk", "today", "nist", "before"];

fn modules() -> Vec<base::Module> {
    vec![monitor::MODULE, incidents::MODULE, alert::MODULE, risk::MODULE]
}

struct Site {
    at: SocketAddr,
    address: String,
    folder: std::path::PathBuf,
}

impl Drop for Site {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Site {
    fn db(&self) -> base::rusqlite::Connection {
        db::open(&self.folder.join("sr-ops-center.db")).unwrap()
    }
}

/// Starts the web program on a file with example data.
async fn site(state: &str, many: usize, lang: Lang, pairing: Option<&str>) -> Site {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let folder = std::env::temp_dir().join(format!("sr-ops-web-{}-{}", std::process::id(), COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&folder).unwrap();
    let mut file = db::open(&folder.join("sr-ops-center.db")).unwrap();
    db::migrate(&mut file, &modules()).unwrap();
    demo::fill(&mut file, state, many, now()).unwrap();
    file.execute("INSERT INTO base_job(name,ran) VALUES('service',?1),('incidents.read',?1)", [now()]).unwrap();
    let pages = PAGES.map(String::from);
    let (_, address) = screen::create(&file, now(), "test", &screen::Wish { name: "SECRET-NAME-screen", lang, pages: &pages, pin: None, seconds: 20 }).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    let app = web::App::new(file, db::open(&folder.join("sr-ops-center.db")).unwrap(), modules(), pairing.map(String::from), Box::new(base::user::Nobody));
    tokio::spawn(async move { axum::serve(listener, web::router(app).into_make_service_with_connect_info::<SocketAddr>()).await });
    Site { at, address, folder }
}

async fn ask(at: SocketAddr, method: &str, path: &str, headers: &str) -> (u16, String) {
    let mut s = TcpStream::connect(at).await.unwrap();
    s.write_all(format!("{method} {path} HTTP/1.1\r\nHost: tv\r\nConnection: close\r\n{headers}\r\n").as_bytes()).await.unwrap();
    let mut all = Vec::new();
    s.read_to_end(&mut all).await.unwrap();
    let text = String::from_utf8_lossy(&all).into_owned();
    let status = text.split(' ').nth(1).and_then(|n| n.parse().ok()).unwrap_or(0);
    (status, text)
}

async fn data(s: &Site) -> Value {
    let (status, text) = ask(s.at, "GET", &format!("/tv/{}/data", s.address), "").await;
    assert_eq!(status, 200, "{text}");
    base::serde_json::from_str(&text[text.find('{').unwrap()..=text.rfind('}').unwrap()]).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn no_name_or_address_of_a_device_leaves_the_server_in_any_state() {
    for lang in [Lang::Vi, Lang::En] {
        for state in STATES {
            let s = site(state, 5, lang, None).await;
            let secret: i64 =
                s.db().query_row("SELECT COUNT(*) FROM base_asset WHERE name LIKE 'SECRET-NAME%' AND address LIKE '10.99.%'", [], |r| r.get(0)).unwrap();
            assert!(secret > 0 || state == "first", "the example data must hold something to hide");
            let d = data(&s).await;
            let text = d.to_string();
            assert!(!text.contains("SECRET-NAME") && !text.contains("10.99."), "{state}");
            assert!(!text.contains("Trang này đang lỗi") && !text.contains("not working"), "{state}: a page is broken");
            for page in PAGES {
                assert!(d["scenes"].as_array().unwrap().iter().any(|x| x["page"] == page), "{state}: {page} is missing");
            }
            assert_eq!(!d["alarm"].is_null(), matches!(state, "fault" | "faults" | "all"), "{state}");
            let (_, html) = ask(s.at, "GET", &format!("/tv/{}", s.address), "").await;
            assert!(!html.contains("SECRET-NAME") && !html.contains(&s.address));
        }
    }
}

#[tokio::test]
async fn a_withdrawn_address_says_the_same_as_one_that_never_existed() {
    let s = site("ok", 1, Lang::Vi, None).await;
    data(&s).await;
    screen::withdraw(&s.db(), now(), "test", 1).unwrap();
    let body = |t: String| t.split("\r\n\r\n").nth(1).unwrap().to_string();
    let closed = ask(s.at, "GET", &format!("/tv/{}/data", s.address), "").await;
    let unknown = ask(s.at, "GET", "/tv/aaaa-bbbb-cccc/data", "").await;
    assert_eq!((closed.0, unknown.0), (410, 410));
    assert_eq!(body(closed.1), body(unknown.1));
}

#[tokio::test]
async fn an_address_opens_nothing_else_and_takes_no_writing_request() {
    let s = site("ok", 1, Lang::Vi, None).await;
    for method in ["POST", "PUT", "PATCH", "DELETE"] {
        for path in [format!("/tv/{}", s.address), format!("/tv/{}/data", s.address)] {
            assert!(matches!(ask(s.at, method, &path, "Content-Length: 0\r\n").await.0, 403 | 405), "{method} {path}");
        }
    }
    for path in ["/tv", "/tv/", "/tv-files/x/../../Cargo.toml", "/tv-files/x/wall.html", "/tv-files/devices", &format!("/tv/{}/settings", s.address)] {
        assert_eq!(ask(s.at, "GET", path, "").await.0, 404, "{path}");
    }
    // The working side shows nothing without a sign-in.
    for (path, want) in [("/", 401), ("/base/devices", 401), ("/tv2/devices/1", 404), ("/admin", 404), ("/api", 404), ("/sr-ops-center.db", 404)] {
        assert_eq!(ask(s.at, "GET", path, "").await.0, want, "{path}");
    }
    assert_eq!(ask(s.at, "GET", "/tv/../data", "").await.0, 410, "an address like any other wrong one");
    let (_, head) = ask(s.at, "GET", &format!("/tv/{}", s.address), "").await;
    assert!(head.contains("default-src 'none'") && head.contains("no-store") && !head.to_lowercase().contains("set-cookie"));
}

#[tokio::test]
async fn only_the_internal_network_and_only_through_iis() {
    let s = site("ok", 1, Lang::Vi, Some("pair")).await;
    let path = format!("/tv/{}/data", s.address);
    for (headers, want) in [
        ("", 400),
        ("X-Forwarded-For: 10.1.2.3\r\n", 400),
        ("MS-ASPNETCORE-TOKEN: wrong\r\nX-Forwarded-For: 10.1.2.3\r\n", 400),
        ("MS-ASPNETCORE-TOKEN: pair\r\nMS-ASPNETCORE-TOKEN: pair\r\nX-Forwarded-For: 10.1.2.3\r\n", 400),
        ("MS-ASPNETCORE-TOKEN: pair\r\n", 404),
        ("MS-ASPNETCORE-TOKEN: pair\r\nX-Forwarded-For: 8.8.8.8\r\n", 404),
        // What the caller wrote himself stands in front of what IIS adds.
        ("MS-ASPNETCORE-TOKEN: pair\r\nX-Forwarded-For: 10.1.2.3, 8.8.8.8:4711\r\n", 404),
        ("MS-ASPNETCORE-TOKEN: pair\r\nX-Forwarded-For: 10.1.2.3:4711\r\n", 200),
        ("MS-ASPNETCORE-TOKEN: pair\r\nX-Forwarded-For: 10.1.2.3\r\nX-Forwarded-For: 8.8.8.8:4711\r\n", 404),
        ("MS-ASPNETCORE-TOKEN: pair\r\nX-Forwarded-For: 8.8.8.8\r\nX-Forwarded-For: 10.1.2.3\r\n", 404),
    ] {
        assert_eq!(ask(s.at, "GET", &path, headers).await.0, want, "{headers:?}");
    }
    db::set(&s.db(), "net.internal", "8.8.8.0/24").unwrap();
    assert_eq!(ask(s.at, "GET", &path, "MS-ASPNETCORE-TOKEN: pair\r\nX-Forwarded-For: 8.8.8.8\r\n").await.0, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_withdrawn_screen_hears_it_at_once_while_others_ask_for_wrong_addresses() {
    let s = site("ok", 1, Lang::Vi, None).await;
    data(&s).await;
    let at = s.at;
    let guesses: Vec<_> = (0..300)
        .map(|i| {
            tokio::spawn(async move {
                let start = Instant::now();
                (ask(at, "GET", &format!("/tv/aaaa-bbbb-c{i:03}/data"), "").await.0, start.elapsed())
            })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(60)).await;
    let real = Instant::now();
    data(&s).await;
    assert!(real.elapsed() < Duration::from_millis(400), "{:?}", real.elapsed());
    screen::withdraw(&s.db(), now(), "test", 1).unwrap();
    let closed = Instant::now();
    assert_eq!(ask(at, "GET", &format!("/tv/{}/data", s.address), "").await.0, 410);
    let closed = closed.elapsed();
    assert!(closed >= Duration::from_millis(250) && closed < Duration::from_secs(2), "{closed:?}");
    for g in guesses {
        let (status, took) = g.await.unwrap();
        assert!(status == 410 && took >= Duration::from_millis(250), "{status} after {took:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn somebody_else_who_writes_does_not_stop_the_screens() {
    let s = site("ok", 1, Lang::Vi, None).await;
    let writer = s.db();
    writer.execute_batch("BEGIN IMMEDIATE; UPDATE base_setting SET value=value;").unwrap();
    let start = Instant::now();
    data(&s).await;
    assert!(start.elapsed() < Duration::from_secs(1), "{:?}", start.elapsed());
    writer.execute_batch("ROLLBACK").unwrap();
}

#[tokio::test]
async fn a_module_that_does_not_keep_up_is_never_good_news() {
    let s = site("ok", 1, Lang::Vi, None).await;
    s.db().execute("UPDATE base_job SET ran=ran-3600000, fault='secret reason', tries=12 WHERE name='incidents.read'", []).unwrap();
    let d = data(&s).await;
    let page = |id: &str| d["scenes"].as_array().unwrap().iter().find(|x| x["page"] == id).unwrap().clone();
    assert_eq!((&page("response")["say"], &page("response")["tone"]), (&json!("Trang này đang lỗi"), &json!("none")));
    assert_eq!((&page("infra")["tone"], &page("today")["tone"]), (&json!("ok"), &json!("warn")));
    assert_eq!(page("today")["more"], json!(["Phần Sự cố đang lỗi."]));
    assert!(!d.to_string().contains("secret reason"));
}

#[tokio::test]
async fn a_device_that_is_left_out_is_not_shown_as_well() {
    let s = site("ok", 1, Lang::Vi, None).await;
    let marks = |d: &Value| d["scenes"][0]["d"]["sites"].to_string().matches("\"wait\"").count();
    assert_eq!(marks(&data(&s).await), 0);
    s.db().execute("UPDATE monitor_state SET last_at=last_at-3600000 WHERE asset=(SELECT MIN(asset) FROM monitor_state WHERE up=1)", []).unwrap();
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert_eq!(marks(&data(&s).await), 1);
}

#[tokio::test]
async fn neither_a_missing_measurement_nor_a_wrong_clock_makes_a_fault_look_good() {
    let (silent, open) = ("1 thiết bị không phản hồi", "Một sự cố chưa rõ đã hết");
    for (change, say) in [
        // The silent device is not measured any more.
        ("UPDATE monitor_state SET last_at=last_at-3600000 WHERE up=0", silent),
        // One device was measured in the future: the others are not older for it.
        ("UPDATE monitor_state SET last_at=last_at+3600000 WHERE asset=(SELECT MIN(asset) FROM monitor_state WHERE up=1)", silent),
        // The device that was measured last is taken out: the others are not older for it.
        (
            "UPDATE monitor_state SET last_at=last_at-40000 WHERE asset<>(SELECT MIN(asset) FROM monitor_state WHERE up=1); UPDATE base_asset SET removed=1 WHERE id=(SELECT MIN(asset) FROM monitor_state WHERE up=1)",
            silent,
        ),
        // Nobody knows how the fault went on.
        ("UPDATE monitor_state SET up=1", open),
        ("UPDATE monitor_state SET up=1; UPDATE monitor_fault SET ended=began+60000 WHERE ended IS NULL", "Không có sự cố"),
    ] {
        let s = site("one", 1, Lang::Vi, None).await;
        s.db().execute_batch(change).unwrap();
        let first = data(&s).await["scenes"][0].clone();
        assert_eq!(first["say"].as_str().unwrap().replace('\u{a0}', " "), say, "{change}");
        assert_eq!(first["tone"] == "ok", say == "Không có sự cố", "{change}");
        assert_eq!(first["d"]["sites"].to_string().matches("\"wait\"").count(), 0, "{change}");
    }
    let s = site("ok", 1, Lang::Vi, None).await;
    s.db().execute_batch("UPDATE monitor_state SET last_at=last_at+3600000").unwrap();
    let d = data(&s).await;
    assert!(d["seen"].as_i64().unwrap() > d["now"].as_i64().unwrap() + 3_000_000, "the page must learn that the time does not fit");
    let s = site("ok", 1, Lang::Vi, None).await;
    s.db().execute_batch("UPDATE base_job SET ran=ran+3600000 WHERE name='incidents.read'").unwrap();
    assert!(data(&s).await["scenes"].to_string().contains("Trang này đang lỗi"));
}

#[tokio::test]
async fn nothing_entered_and_nothing_measured_are_two_sentences() {
    let (first, none) = (site("first", 3, Lang::Vi, None).await, site("nodata", 3, Lang::Vi, None).await);
    assert_eq!(data(&first).await["scenes"][0]["say"], "Sẵn sàng");
    assert_eq!(data(&none).await["scenes"][0]["say"], "Chưa nhận được số liệu");
}

#[tokio::test]
async fn five_buildings_make_two_pages_and_all_numbers_agree() {
    let s = site("warn", 5, Lang::Vi, None).await;
    let d = data(&s).await;
    let scenes: Vec<&Value> = d["scenes"].as_array().unwrap().iter().collect();
    let infra: Vec<&&Value> = scenes.iter().filter(|x| x["page"] == "infra").collect();
    assert_eq!(infra.len(), 2);
    let sites = || infra.iter().flat_map(|x| x["d"]["sites"].as_array().unwrap());
    assert_eq!(sites().next().unwrap()["slow"], true, "the one in trouble stands first");
    let sum = |key: &str| sites().map(|x| x[key].as_i64().unwrap()).sum::<i64>().to_string();
    assert_eq!((infra[0]["fig"]["n"].as_str().unwrap(), infra[0]["fig"]["of"].as_str().unwrap()), (sum("up").as_str(), sum("all").as_str()));
    for row in sites().flat_map(|x| x["rows"].as_array().unwrap()) {
        assert!(row["dots"]["marks"].as_array().unwrap().len() <= 14);
    }
    let page = |id: &str| *scenes.iter().find(|x| x["page"] == id).unwrap();
    let open = page("nist")["fig"]["n"].as_str().unwrap().to_string();
    assert_eq!(page("risk")["d"]["facts"][0][0]["n"], open);
    assert!(page("today")["d"]["bands"][1]["title"].as_str().unwrap().starts_with(&open));
    assert_eq!(page("today")["tone"], "warn");
}

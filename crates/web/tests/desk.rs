//! The working pages as a browser behind IIS sees them, over a real connection.

use base::{
    Result, db, now,
    user::{self, Account, Directory, Person, Role, Way, Who},
    web,
};
use std::{
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

#[allow(dead_code)]
#[path = "../examples/demo.rs"]
mod demo;

/// How often the slow account was looked for.
static SLOW: AtomicUsize = AtomicUsize::new(0);

/// Windows of the test: the token is the name, "group:" names exist. Counts the handles it was given.
struct Office(Arc<AtomicUsize>);

impl Directory for Office {
    fn person(&self, token: &str) -> Result<Person> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(Person { name: format!("CORP\\{token}"), sid: format!("S-{token}"), groups: vec![format!("S-group-{token}")] })
    }
    fn close(&self, _: &str) -> Result<()> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    fn find(&self, name: &str) -> Result<Option<Account>> {
        if name.ends_with("slow") {
            SLOW.fetch_add(1, Ordering::Relaxed);
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        Ok(name.strip_prefix("CORP\\").map(|n| Account { sid: format!("S-{n}"), name: name.into(), group: n.starts_with("group") }))
    }
}

struct Site {
    at: SocketAddr,
    folder: std::path::PathBuf,
    handles: Arc<AtomicUsize>,
}

impl Drop for Site {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn modules() -> Vec<base::Module> {
    vec![monitor::MODULE, incidents::MODULE, alert::MODULE, risk::MODULE]
}

impl Site {
    fn db(&self) -> base::rusqlite::Connection {
        db::open(&self.folder.join("sr-ops-center.db")).unwrap()
    }
    fn one(&self, sql: &str) -> i64 {
        self.db().query_row(sql, [], |r| r.get(0)).unwrap()
    }
}

/// With the setup finished, "admin", "operator" and "reader" have the role of their name and "stranger" has none.
async fn site(finished: bool, state: Option<&str>) -> Site {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!("sr-ops-desk-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("sr-ops-center.db");
    let mut file = db::open(&path).unwrap();
    db::migrate(&mut file, &modules()).unwrap();
    if let Some(state) = state {
        demo::fill(&mut file, state, 3, now()).unwrap();
    }
    if finished {
        let by = Who { name: "test".into(), role: Role::Admin, way: Way::Setup };
        for (name, role) in [("group-admin", Role::Admin), ("group-operator", Role::Operator), ("group-reader", Role::Reader)] {
            user::grant(&file, now(), &by, None, &Account { sid: format!("S-{name}"), name: name.into(), group: true }, role).unwrap();
        }
        let key = user::emergency_key(&file, now(), "test").unwrap();
        user::prove_emergency(&file, now(), &key).unwrap();
        user::finish_setup(&file, now(), &by).unwrap();
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    let handles = Arc::new(AtomicUsize::new(0));
    let app = web::App::new(file, db::open(&path).unwrap(), modules(), Some("pair".into()), Box::new(Office(handles.clone())));
    tokio::spawn(async move { axum::serve(listener, web::router(app).into_make_service_with_connect_info::<SocketAddr>()).await });
    Site { at, folder, handles }
}

struct Reply {
    status: u16,
    head: String,
    body: String,
}

async fn send(s: &Site, method: &str, path: &str, headers: &str, body: &str) -> Reply {
    let mut c = TcpStream::connect(s.at).await.unwrap();
    let text = format!(
        "{method} {path} HTTP/1.1\r\nHost: ops.example\r\nConnection: close\r\nMS-ASPNETCORE-TOKEN: pair\r\nX-Forwarded-For: 10.0.0.5\r\nX-Forwarded-Proto: https\r\n{headers}Content-Length: {}\r\n\r\n{body}",
        body.len()
    );
    c.write_all(text.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    c.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw);
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    Reply { status: head[9..12].parse().unwrap(), head: head.to_lowercase(), body: body.into() }
}

fn as_user(name: &str) -> String {
    format!("MS-ASPNETCORE-WINAUTHTOKEN: {name}\r\n")
}

async fn get(s: &Site, name: &str, path: &str) -> Reply {
    send(s, "GET", path, &as_user(name), "").await
}

async fn post(s: &Site, name: &str, path: &str, body: &str) -> Reply {
    send(s, "POST", path, &format!("{}Origin: https://ops.example\r\nx-desk: 1\r\n", as_user(name)), body).await
}

/// Every page and every change of every part, with the role it names.
fn everything() -> [Vec<(String, Role)>; 2] {
    let (mut views, mut acts) = (vec![("/".to_string(), Role::Reader)], vec![]);
    let modules = modules();
    let parts = modules.iter().filter_map(|m| Some((m.id, m.desk.as_ref()?))).chain([("base", web::base_part())]);
    for (id, p) in parts {
        views.extend(p.views.iter().map(|w| (format!("/{id}/{}", w.path), w.need)));
        acts.extend(p.acts.iter().map(|a| (format!("/{id}/{}", a.path), a.need)));
    }
    [views, acts]
}

const PEOPLE: [(&str, Option<Role>); 4] =
    [("admin", Some(Role::Admin)), ("operator", Some(Role::Operator)), ("reader", Some(Role::Reader)), ("stranger", None)];

#[tokio::test]
async fn every_page_and_every_change_asks_for_the_role_it_names() {
    let s = site(true, Some("fault")).await;
    let [views, acts] = everything();
    assert!(views.len() > 10 && acts.len() > 10);
    let before = s.one("SELECT COUNT(*) FROM base_audit");
    for (name, role) in PEOPLE {
        for (path, need) in &views {
            let r = get(&s, name, path).await;
            let may = role.is_some_and(|r| r >= *need);
            // 404: a page of one thing, asked without saying which.
            assert!(if may { matches!(r.status, 200 | 303 | 404) } else { r.status == 403 }, "{name} {path}: {}", r.status);
            if role.is_none() {
                assert!(!r.body.contains("SECRET-NAME") && !r.body.contains("<nav") && !r.body.contains("Tòa A"), "{path}");
            }
        }
        for (path, need) in &acts {
            if role.is_none_or(|r| r < *need) {
                assert_eq!(post(&s, name, path, "id=1&name=x").await.status, 403, "{name} {path}");
            }
        }
    }
    assert_eq!(s.one("SELECT COUNT(*) FROM base_audit"), before, "nothing was changed");
    for (path, _) in views {
        let r = send(&s, "GET", &path, "", "").await;
        assert_eq!(r.status, 401, "{path}");
        assert!(!r.body.contains("<nav") && !r.body.contains("SECRET-NAME"));
    }
}

#[tokio::test]
async fn a_role_ends_with_the_next_click_and_forged_headers_give_none() {
    let s = site(true, None).await;
    assert_eq!(get(&s, "reader", "/").await.status, 200);
    let id = s.one("SELECT id FROM base_grant WHERE name='group-reader'");
    assert_eq!(post(&s, "admin", "/base/role-take", &format!("id={id}")).await.status, 200);
    assert_eq!(get(&s, "reader", "/").await.status, 403);
    let two = format!("{}{}", as_user("admin"), as_user("admin"));
    assert_eq!(send(&s, "GET", "/", &two, "").await.status, 401);
    // Every single token was taken, also on the way to a TV address, and two of them were never touched.
    let before = s.handles.load(Ordering::Relaxed);
    get(&s, "admin", "/tv/abcd-abcd-abcd/data").await;
    get(&s, "stranger", "/").await;
    send(&s, "GET", "/", &two, "").await;
    assert_eq!(s.handles.load(Ordering::Relaxed), before + 2);
}

#[tokio::test]
async fn a_form_of_another_site_changes_nothing() {
    let s = site(true, None).await;
    let body = "name=PC-1&address=10.0.0.1";
    for origin in [
        "",
        "Origin: https://evil.example\r\n",
        "Origin: null\r\n",
        "Origin: https://ops.example.evil\r\n",
        "Origin: https://ops.example\r\nOrigin: https://evil.example\r\n",
        "Origin: https://ops.example\r\nSec-Fetch-Site: cross-site\r\n",
    ] {
        assert_eq!(send(&s, "POST", "/base/device-save", &format!("{}{origin}", as_user("admin")), body).await.status, 403, "{origin}");
    }
    assert_eq!(s.one("SELECT COUNT(*) FROM base_asset"), 0);
    let good =
        send(&s, "POST", "/base/device-save", &format!("{}Origin: https://ops.example\r\nSec-Fetch-Site: same-origin\r\n", as_user("operator")), body).await;
    assert_eq!((good.status, s.one("SELECT COUNT(*) FROM base_asset")), (303, 1), "a form without the script");
    let r = get(&s, "admin", "/").await;
    for want in ["form-action 'self'", "default-src 'none'", "referrer-policy: same-origin", "cache-control: no-store", "x-frame-options: deny"] {
        assert!(r.head.contains(want), "{want}");
    }
}

#[tokio::test]
async fn a_slow_look_at_the_accounts_holds_up_nobody() {
    let s = site(true, None).await;
    let give = "name=CORP%5Cgroup-slow&role=1";
    assert_eq!(post(&s, "operator", "/base/role-give", give).await.status, 403);
    assert_eq!(SLOW.load(Ordering::Relaxed), 0, "only an administrator makes Windows look");
    let given = std::cell::Cell::new(false);
    let slow = async {
        assert_eq!(post(&s, "admin", "/base/role-give", give).await.status, 200);
        given.set(true);
    };
    let other = async {
        while SLOW.load(Ordering::Relaxed) == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        assert_eq!(get(&s, "reader", "/").await.status, 200);
        assert!(db::set(&s.db(), "test", "1").is_ok(), "the other program can write");
        assert!(!given.get(), "nobody waited for the look");
    };
    tokio::join!(slow, other);
    assert_eq!(s.one("SELECT count(*) FROM base_grant WHERE name='CORP\\group-slow'"), 1);
}

#[tokio::test]
async fn setup_from_the_code_to_the_end() {
    let s = site(false, None).await;
    let code = user::setup_code(&s.db(), now(), "server").unwrap();
    assert_eq!(get(&s, "stranger", "/").await.status, 403);
    let own = "Origin: https://ops.example\r\n";
    assert_eq!(send(&s, "POST", "/enter", own, "key=wrong").await.status, 403);
    let r = send(&s, "POST", "/enter", own, &format!("key={code}")).await;
    let cookie = r.head.lines().find_map(|l| l.strip_prefix("set-cookie: ")).unwrap().to_string();
    for want in ["httponly", "samesite=strict", "secure"] {
        assert!(cookie.contains(want), "{cookie}");
    }
    let me = format!("Cookie: {}\r\nOrigin: https://ops.example\r\nx-desk: 1\r\n", cookie.split(';').next().unwrap());
    assert!(send(&s, "GET", "/base/setup", &me, "").await.body.contains("Cài đặt lần đầu"));
    let post = async |path: &str, body: &str| send(&s, "POST", path, &me, body).await;
    assert_eq!(post("/base/setup-done", "").await.status, 422);
    assert_eq!(post("/base/role-give", "name=nobody&role=3").await.status, 422);
    assert_eq!(post("/base/role-give", "name=CORP%5Cgroup-admin&role=3").await.status, 200);
    let shown = post("/base/key-new", "").await.body;
    let key = shown.split("class=\\\"key\\\">").nth(1).unwrap().split('<').next().unwrap().to_string();
    assert_eq!(post("/base/setup-done", "").await.status, 422, "the key was not typed back");
    assert_eq!(post("/base/key-prove", &format!("key={key}")).await.status, 200);
    assert_eq!(post("/base/setup-done", "").await.status, 200);
    assert_eq!(send(&s, "GET", "/", &me, "").await.status, 401, "the code has ended");
    assert_eq!(get(&s, "admin", "/").await.status, 200);
    // The emergency key opens everything, and leaving ends it.
    let r = send(&s, "POST", "/enter", own, &format!("key={key}")).await;
    let cookie = r.head.lines().find_map(|l| l.strip_prefix("set-cookie: ")).unwrap().split(';').next().unwrap().to_string();
    let me = format!("Cookie: {cookie}\r\nOrigin: https://ops.example\r\n");
    assert!(send(&s, "GET", "/base/access", &me, "").await.body.contains("Bạn đang dùng khóa khẩn cấp"));
    send(&s, "POST", "/leave", &me, "").await;
    assert_eq!(send(&s, "GET", "/base/access", &me, "").await.status, 401);
    // Neither key nor cookie stands in the log.
    let log: Vec<String> = s
        .db()
        .prepare("SELECT who||action||ref||detail FROM base_audit")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(std::result::Result::unwrap)
        .collect();
    assert!(!log.iter().any(|l| l.contains(&key) || l.contains(&code) || l.contains(&cookie[6..])), "{log:?}");
}

#[tokio::test]
async fn a_device_through_its_whole_life() {
    let s = site(true, None).await;
    let save = |body: &str| {
        let body = body.to_string();
        let s = &s;
        async move { post(s, "operator", "/base/device-save", &body).await }
    };
    assert!(save("name=SW-1&address=10.0.0.1&site=B1&zone=X").await.body.contains("/base/device/1"));
    assert_eq!(save("name=%3Cb%3EPC%3C%2Fb%3E&address=10.0.0.2&site=B1&zone=X&behind=sw-1").await.status, 200);
    let r = get(&s, "reader", "/base/device/2").await;
    assert!(r.body.contains("&lt;b&gt;PC&lt;/b&gt;") && !r.body.contains("<b>PC</b>"));
    assert!(!r.body.contains("device-out"), "a reader sees no button that is refused");
    for (body, why) in [
        ("name=sw-1&address=10.0.0.9", "Đã có thiết bị"),
        ("name=x&address=http://a:b@c/d", "IP hoặc tên máy"),
        ("name=x&address=tcp://a", "tcp://máy:cổng"),
        ("name=x&address=10.0.0.9&behind=none", "Không có thiết bị nào tên"),
        ("id=1&version=2&name=SW-1&address=10.0.0.1&behind=%3Cb%3Epc%3C%2Fb%3E", "đứng sau chính nó"),
        ("id=1&version=1&name=SW-1&address=10.0.0.7", "Người khác vừa sửa"),
    ] {
        let r = save(body).await;
        assert_eq!(r.status, 422, "{body}: {}", r.body);
        assert!(r.body.contains(why), "{body}: {}", r.body);
    }
    assert_eq!(s.one("SELECT COUNT(*) FROM base_asset"), 2, "a refused change leaves nothing");
    let zones = s.one("SELECT COUNT(*) FROM base_zone");
    save("name=y&address=10.0.0.9&zone=NEW&behind=none").await;
    assert_eq!(s.one("SELECT COUNT(*) FROM base_zone"), zones);
    assert_eq!(post(&s, "operator", "/base/device-rest", "id=1&lasts=3600000").await.status, 200);
    assert_eq!(s.one("SELECT maint_until-maint_from FROM base_asset WHERE id=1"), 3_600_000);
    assert_eq!(post(&s, "operator", "/base/device-out", "id=1").await.status, 200);
    assert_eq!(s.one("SELECT COUNT(*) FROM base_asset WHERE behind IS NOT NULL OR (id=1 AND removed IS NULL)"), 0);
    assert!(!get(&s, "reader", "/base/devices").await.body.contains("SW-1"));
    assert!(get(&s, "reader", "/base/devices?out=1").await.body.contains("SW-1"));
    assert_eq!(post(&s, "operator", "/base/device-back", "id=1").await.status, 200);
    assert!(get(&s, "reader", "/base/search?q=sw-1").await.body.contains("/base/device/1"));
    assert!(get(&s, "reader", "/base/log").await.body.contains("CORP\\operator"));
}

#[tokio::test]
async fn a_list_is_looked_at_and_then_taken_in() {
    let s = site(true, None).await;
    let text = "text=T%C3%AAn%2C%C4%90%E1%BB%8Ba+ch%E1%BB%89%0APC-1%2C10.0.0.1%0APC-2%2C%0A";
    let r = post(&s, "operator", "/base/import-look", text).await;
    assert!(r.body.contains("Nhập 1 thiết bị, bỏ qua 1 dòng") && r.body.contains("Thiếu địa chỉ"), "{}", r.body);
    assert_eq!(s.one("SELECT COUNT(*) FROM base_asset"), 0);
    let r = post(&s, "operator", "/base/import-run", text).await;
    assert!(r.body.contains("Trước khi nhập có 0 thiết bị, bây giờ có 1."), "{}", r.body);
    let r = get(&s, "reader", "/base/device-list").await;
    assert!(r.head.contains("attachment; filename=") && r.body.contains("PC-1,10.0.0.1"));
}

#[tokio::test]
async fn a_screen_is_made_opened_and_withdrawn() {
    let s = site(true, Some("ok")).await;
    assert_eq!(post(&s, "admin", "/base/screen-add", "name=TV&lang=vi&seconds=20").await.status, 422, "no page chosen");
    let r = post(&s, "admin", "/base/screen-add", "name=TV&lang=vi&seconds=20&page=infra&page=today&page=nonsense").await;
    let address = r.body.split("https://ops.example/tv/").nth(1).unwrap()[..14].to_string();
    assert_eq!(get(&s, "stranger", &format!("/tv/{address}/data")).await.status, 200);
    assert!(!get(&s, "admin", "/base/screens").await.body.contains(&address), "it is shown once");
    assert!(!get(&s, "admin", "/base/log").await.body.contains(&address));
    let id = s.one("SELECT id FROM base_screen WHERE name='TV'");
    assert_eq!(post(&s, "admin", "/base/screen-close", &format!("id={id}")).await.status, 200);
    assert_eq!(get(&s, "stranger", &format!("/tv/{address}/data")).await.status, 410);
}

#[tokio::test]
async fn settings_are_checked_and_a_part_can_be_switched_off() {
    let s = site(true, Some("ok")).await;
    assert_eq!(post(&s, "admin", "/base/setting-save", "key=net.internal&value=100.64.0.0%2F10").await.status, 200);
    assert_eq!(post(&s, "admin", "/base/setting-save", "key=net.internal&value=everything").await.status, 422);
    assert_eq!(post(&s, "admin", "/base/setting-save", "key=setup.done&value=").await.status, 422, "only what a part offers");
    assert_eq!(post(&s, "admin", "/base/module-switch", "module=risk&to=off").await.status, 200);
    assert_eq!(s.one("SELECT COUNT(*) FROM base_setting WHERE key='module.risk' AND value='off'"), 1);
    assert_eq!(post(&s, "admin", "/base/module-switch", "module=risk&to=on").await.status, 200);
}

#[tokio::test]
async fn a_way_to_alert_keeps_its_secret() {
    let s = site(true, None).await;
    let hook = "kind=webhook&lang=en&names=1&url=https%3A%2F%2Fhooks.example%2Fkey-1&token=token-1";
    for who in ["reader", "operator"] {
        assert_eq!(get(&s, who, "/alert/ways").await.status, 403);
        assert_eq!(post(&s, who, "/alert/save", &format!("id=0&name=Duty&{hook}")).await.status, 403);
    }
    assert_eq!(get(&s, "admin", "/alert/new?kind=mail").await.status, 200);
    assert_eq!(get(&s, "admin", "/alert/new?kind=pigeon").await.status, 404);
    assert_eq!(post(&s, "admin", "/alert/save", &format!("id=0&name=&{hook}")).await.status, 422);
    assert_eq!(post(&s, "admin", "/alert/save", &format!("id=0&name=Duty&{hook}")).await.status, 200);
    assert_eq!(post(&s, "admin", "/alert/save", &format!("id=0&name=Duty&{hook}")).await.status, 422, "the name is taken");
    assert_eq!(s.one("SELECT COUNT(*) FROM alert_message WHERE kind='test'"), 1, "a new way is tried");
    let id = s.one("SELECT id FROM alert_way");
    let page = format!("/alert/way/{id}");
    for p in [page.as_str(), "/alert/ways", "/base/log", "/"] {
        let r = get(&s, "admin", p).await;
        assert!(r.status == 200 && !r.body.contains("key-1") && !r.body.contains("token-1"), "{p}");
    }
    // Left empty they stay; a new address does not get the old token.
    let config = || {
        let sealed: Vec<u8> = s.db().query_row("SELECT config FROM alert_way WHERE id=?1", [id], |r| r.get(0)).unwrap();
        base::secret::open(&sealed).unwrap()
    };
    let save = async |more: &str| post(&s, "admin", "/alert/save", &format!("id={id}&lang=vi&{more}")).await.status;
    assert_eq!(save("name=Night&url=&token=").await, 200);
    assert!(config().contains("key-1") && config().contains("token-1"));
    assert_eq!(save("name=Night&url=https%3A%2F%2Felsewhere.example%2Fkey-2&token=").await, 200);
    assert!(config().contains("key-2") && !config().contains("token-1"));
    // The same with the password of a mail server.
    let mail =
        |host: &str, password: &str| format!("name=Mail&to=a%40example.com&from=b%40example.com&host={host}&port=587&tls=starttls&user=u&password={password}");
    assert_eq!(post(&s, "admin", "/alert/save", &format!("id=0&kind=mail&lang=vi&{}", mail("mail.example", "word-1"))).await.status, 200);
    let of_mail = s.one("SELECT id FROM alert_way WHERE kind='mail'");
    let save = async |more: String| post(&s, "admin", "/alert/save", &format!("id={of_mail}&lang=vi&{more}")).await.status;
    assert_eq!(save(mail("mail.example", "")).await, 200);
    assert_eq!(save(mail("elsewhere.example", "")).await, 422, "the password does not go to another server");
    // Test, off, on, gone.
    let act = async |path: &str, more: &str| post(&s, "admin", &format!("/alert/{path}"), &format!("id={id}{more}")).await.status;
    assert_eq!(act("test", "").await, 200);
    assert_eq!(s.one(&format!("SELECT COUNT(*) FROM alert_message WHERE way={id}")), 1, "one test waits already");
    assert_eq!(act("switch", "&to=off").await, 200);
    assert_eq!(s.one(&format!("SELECT COUNT(*) FROM alert_message WHERE way={id}")), 0);
    assert_eq!(act("test", "").await, 422);
    assert_eq!(act("switch", "&to=on").await, 200);
    assert_eq!(act("remove", "").await, 200);
    assert_eq!(get(&s, "admin", &page).await.status, 404);
    for bad in ["key=alert.wait&value=90", "key=alert.proxy&value=http%3A%2F%2Fa%3Ab%40proxy", "key=alert.site&value=javascript%3A1"] {
        assert_eq!(post(&s, "admin", "/base/setting-save", bad).await.status, 422, "{bad}");
    }
    assert_eq!(post(&s, "admin", "/base/setting-save", "key=alert.site&value=https%3A%2F%2Fops.example").await.status, 200);
}

const SNOW: &str = "id=0&kind=servicenow&lang=en&url=https%3A%2F%2Fa.example&sign=basic&user=u&password=word-1&group=&caller=&when=never&after=note&code=x";

#[tokio::test]
async fn one_servicenow_at_most() {
    let s = site(true, None).await;
    let r = get(&s, "admin", "/alert/new?kind=servicenow").await;
    assert!(r.status == 200 && r.body.contains("Solution provided") && !r.body.contains("only_major"));
    assert_eq!(post(&s, "admin", "/alert/save", &format!("{SNOW}&name=Tickets")).await.status, 200);
    assert_eq!(s.one("SELECT only_major FROM alert_way"), 2, "only when somebody asks");
    assert_eq!(post(&s, "admin", "/alert/save", &format!("{SNOW}&name=More")).await.status, 422);
    let id = s.one("SELECT id FROM alert_way");
    let save = async |host: &str| {
        let form = SNOW.replace("id=0", &format!("id={id}")).replace("word-1", "").replace("a.example", host);
        post(&s, "admin", "/alert/save", &format!("{form}&name=Tickets")).await.status
    };
    assert_eq!(save("a.example").await, 200);
    assert_eq!(save("elsewhere.example").await, 422, "the password does not go to another server");
    assert!(!get(&s, "admin", &format!("/alert/way/{id}")).await.body.contains("word-1"));
}

#[tokio::test]
async fn an_incident_gets_a_ticket() {
    let s = site(true, Some("ok")).await;
    assert_eq!(post(&s, "operator", "/incidents/open", "title=Printer&severity=3&ago=0&device=&place=A").await.status, 200);
    let id = s.one("SELECT id FROM incidents_case WHERE title='Printer'");
    let page = format!("/incidents/case/{id}");
    let act = async |who: &str, path: &str, more: &str| post(&s, who, &format!("/incidents/{path}"), &format!("id={id}&{more}")).await.status;
    let events = |kind: &str| s.one(&format!("SELECT COUNT(*) FROM base_event WHERE kind='{kind}' AND ref='incident:{id}'"));
    let seen = |number: &str, state: &str| {
        let data = base::json!({"number": number, "link": "https://a.example/x?y=1", "state": state, "who": "<b>An"});
        db::event(&s.db(), now(), "ticket.seen", &format!("incident:{id}"), &data).unwrap();
        read_events(&s);
    };
    assert!(!get(&s, "operator", &page).await.body.contains("incidents/ticket"), "there is nothing that makes tickets");
    assert_eq!(act("operator", "ticket", "").await, 422);
    assert_eq!(post(&s, "admin", "/alert/save", &format!("{SNOW}&name=Tickets")).await.status, 200);
    assert!(get(&s, "operator", &page).await.body.contains("incidents/ticket"));
    assert_eq!(act("reader", "ticket", "").await, 403);
    assert_eq!(act("operator", "ticket", "").await, 200);
    assert_eq!(events("incident.ticket"), 1);
    assert!(get(&s, "reader", &page).await.body.contains("Đang được tạo"));
    assert_eq!(act("operator", "note", "text=early&too=1").await, 200);
    assert_eq!(events("incident.note"), 0, "there is no ticket yet");
    seen("INC0000009", "New");
    let r = get(&s, "operator", &page).await;
    for want in ["href=\"https://a.example/x?y=1\"", "INC0000009", "New, &lt;b&gt;An", "name=\"too\""] {
        assert!(r.body.contains(want), "{want}");
    }
    assert!(!r.body.contains("incidents/ticket"), "it has one");
    assert_eq!(act("operator", "note", "text=ours").await, 200);
    assert_eq!(events("incident.note"), 0, "without the tick it stays here");
    assert_eq!(act("operator", "note", "text=theirs&too=1").await, 200);
    assert_eq!(act("operator", "close", "solution=New+toner&too=1").await, 200);
    assert_eq!((events("incident.note"), events("incident.resolve")), (1, 1));
    seen("INC0000009", "Resolved");
    assert!(get(&s, "reader", &page).await.body.contains("Resolved"), "also after the end");
    // A number that a person typed in stays.
    assert_eq!(post(&s, "operator", "/incidents/open", "title=Phone&severity=3&ago=0&device=&place=A").await.status, 200);
    let other = s.one("SELECT id FROM incidents_case WHERE title='Phone'");
    assert_eq!(post(&s, "operator", "/incidents/tell", &format!("id={other}&ticket=MY-1")).await.status, 200);
    db::event(&s.db(), now(), "ticket.seen", &format!("incident:{other}"), &base::json!({"number": "INC1"})).unwrap();
    read_events(&s);
    assert_eq!(s.one("SELECT COUNT(*) FROM incidents_case WHERE ticket='MY-1'"), 1);
}

fn read_events(s: &Site) {
    let base::job::Work::Short(work) = incidents::MODULE.jobs[0].work else { unreachable!() };
    work(&mut s.db(), now()).unwrap();
}

#[tokio::test]
async fn an_incident_from_the_fault_to_the_solution() {
    let s = site(true, Some("ok")).await;
    let (a, b) = (s.one("SELECT MIN(id) FROM base_asset"), s.one("SELECT MAX(id) FROM base_asset"));
    let tell = |kind: &str, data: base::Value| db::event(&s.db(), now(), kind, "fault:900", &data).unwrap();
    tell("fault.began", base::json!({"began": now(), "place": "Kho, Tòa B", "major": false, "everything": false, "devices": 1, "assets": [a]}));
    tell("fault.more", base::json!({"assets": [a, b]}));
    read_events(&s);
    let id = s.one("SELECT id FROM incidents_case WHERE ref='fault:900'");
    let page = format!("/incidents/case/{id}");
    let act = async |who: &str, path: &str, more: &str| post(&s, who, &format!("/incidents/{path}"), &format!("id={id}&{more}")).await.status;
    let r = get(&s, "reader", &page).await;
    assert!(
        r.body.contains("Thiết bị (2)") && r.body.contains("Chưa có, cần nhận trước") && !r.body.contains("incidents/take"),
        "a reader sees, and changes nothing"
    );
    assert_eq!(act("operator", "take", "").await, 200);
    assert_eq!(act("admin", "take", "").await, 200, "somebody else goes on with it");
    assert_eq!(act("operator", "tell", "ticket=INC0001").await, 200);
    assert_eq!(act("operator", "note", "text=%3Cb%3Ehong%3C%2Fb%3E").await, 200);
    assert_eq!(act("operator", "note", "text=").await, 422);
    assert_eq!(act("operator", "level", "severity=1&why=").await, 422, "a level is changed with a reason");
    assert_eq!(act("operator", "level", "severity=7&why=x").await, 422);
    assert_eq!(act("operator", "level", "severity=1&why=line+1+stands").await, 200);
    assert_eq!(act("operator", "close", "solution=x").await, 422, "the devices are still silent");
    let r = get(&s, "reader", &page).await;
    for want in ["INC0001", "&lt;b&gt;hong", "line 1 stands", "nhận thay"] {
        assert!(r.body.contains(want), "{want}");
    }
    assert!(get(&s, "reader", "/").await.body.contains(&page), "it waits on the first page");
    assert!(get(&s, "reader", &format!("/base/device/{b}")).await.body.contains(&page));
    assert!(get(&s, "reader", "/base/search?q=inc0001").await.body.contains(&page));
    tell("fault.ended", base::json!({"ended": now()}));
    read_events(&s);
    assert_eq!(act("operator", "take", "").await, 422, "it is over");
    assert_eq!(act("operator", "solution", "solution=%3DSUM(1)").await, 200);
    let r = get(&s, "reader", "/incidents/export?days=7").await;
    assert!(r.body.contains("'=SUM(1)") && r.body.contains("INC0001"));
}

#[tokio::test]
async fn an_incident_is_given_to_somebody_and_is_found_by_month_and_level() {
    let s = site(true, Some("ok")).await;
    let a = s.one("SELECT MIN(id) FROM base_asset");
    let name: String = s.db().query_row("SELECT name FROM base_asset WHERE id=?1", [a], |r| r.get(0)).unwrap();
    let tell = |n: i64, at: i64| {
        db::event(&s.db(), at, "fault.began", &format!("fault:{n}"), &base::json!({"began": at, "place": format!("Room {n}"), "major": false, "assets": [a]}))
            .unwrap()
    };
    tell(901, now());
    read_events(&s);
    let id = s.one("SELECT id FROM incidents_case WHERE ref='fault:901'");
    let act = async |who: &str, path: &str, more: &str| post(&s, who, &format!("/incidents/{path}"), &format!("id={id}&{more}")).await.status;
    assert_eq!(act("reader", "give", "who=Binh").await, 403);
    assert_eq!(act("operator", "give", "who=").await, 422);
    assert_eq!(act("operator", "give", "who=Binh").await, 200);
    let taken = s.one("SELECT taken FROM incidents_case WHERE ref='fault:901'");
    assert_eq!(act("operator", "give", "who=Chi").await, 200, "handed on");
    assert_eq!(s.one("SELECT taken FROM incidents_case WHERE ref='fault:901'"), taken, "it was answered when the first one took it");
    assert_eq!(s.one("SELECT COUNT(*) FROM base_audit WHERE action='incident.give'"), 2);
    let r = get(&s, "reader", &format!("/incidents/case/{id}")).await;
    assert!(r.body.contains("Binh") && r.body.contains("Chi") && !r.body.contains("incidents/give"));
    assert_eq!(act("operator", "level", "severity=4&why=only+a+printer").await, 200);
    assert_eq!(s.one(&format!("SELECT severity*10+low FROM incidents_case WHERE id={id}")), 31);
    // Two months ago, the same place.
    s.db()
        .execute("INSERT INTO incidents_case(ref,place,severity,began,ended) VALUES('fault:801','Old room',3,?1,?1+60000)", [now() - 62 * base::DAY])
        .unwrap();
    let month = |at: i64| base::text::local(at).format("%Y-%m").to_string();
    let list = async |q: &str| get(&s, "reader", &format!("/incidents/list?{q}")).await.body;
    let export = async |q: &str| get(&s, "reader", &format!("/incidents/export?{q}")).await.body;
    let (new, old) = (format!("days={}", month(now())), format!("days={}", month(now() - 62 * base::DAY)));
    assert!(list(&new).await.contains("Room 901") && !list(&new).await.contains("Old room"));
    assert!(list(&old).await.contains("Old room") && !list(&old).await.contains("Room 901"));
    assert!(export(&old).await.contains("Old room") && !export(&old).await.contains("Room 901"));
    assert!(export(&format!("{new}&level=4")).await.contains("Room 901") && !export(&format!("{new}&level=3")).await.contains("Room 901"));
    assert!(export(&new).await.contains(&name), "the devices have names");
    for odd in ["days=2026-13", "days=x", "level=9", "days=&level="] {
        assert_eq!(get(&s, "reader", &format!("/incidents/list?{odd}")).await.status, 200, "{odd}");
        assert_eq!(get(&s, "reader", &format!("/incidents/months?{odd}")).await.status, 200, "{odd}");
    }
}

#[tokio::test]
async fn a_way_to_alert_has_its_own_wait_and_buildings() {
    let s = small_network().await;
    let hook = "id=0&kind=webhook&lang=en&url=https%3A%2F%2Fhooks.example%2Fk&token=";
    let save = async |more: &str| post(&s, "admin", "/alert/save", &format!("{hook}&{more}")).await.status;
    for bad in ["wait=-1", "wait=1441", "wait=soon"] {
        assert_eq!(save(&format!("name=x&{bad}")).await, 422, "{bad}");
    }
    assert_eq!(save("name=one&when=all&wait=10&site=2&site=2&site=77").await, 200);
    let of = |name: &str| -> (i64, Option<i64>, String) {
        s.db().query_row("SELECT only_major,wait,sites FROM alert_way WHERE name=?1", [name], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap()
    };
    assert_eq!(of("one"), (3, Some(10), "[2]".into()));
    assert_eq!(save("name=two&when=never&wait=&site=1&site=2").await, 200);
    assert_eq!(of("two"), (0, None, "[]".into()), "all buildings are the same as none named, and only tickets can wait for a button");
    let r = get(&s, "admin", "/alert/ways").await;
    assert!(r.body.contains("House Two, sau 10 phút"));
    let id = s.one("SELECT id FROM alert_way WHERE name='one'");
    let page = async || get(&s, "admin", &format!("/alert/way/{id}")).await.body;
    let body = page().await;
    assert!(body.contains("value=\"2\" checked") && body.contains("value=\"10\""));
    // A building that lost its last device stays chosen, and one that never was chosen cannot come in without devices.
    s.db().execute_batch("INSERT INTO base_site(id,name,pos) VALUES(3,'House Three',3); UPDATE base_asset SET removed=1 WHERE zone=2").unwrap();
    assert!(page().await.contains("value=\"2\" checked"));
    assert_eq!(post(&s, "admin", "/alert/save", &format!("id={id}&kind=webhook&lang=en&url=&token=&name=one&when=all&wait=5&site=2&site=3")).await.status, 200);
    assert_eq!(of("one"), (3, Some(5), "[2]".into()));
}

/// Five devices in two buildings: core, switch behind it, two printers behind that in another building, and one alone.
async fn small_network() -> Site {
    let s = site(true, None).await;
    s.db()
        .execute_batch(
            "INSERT INTO base_site(id,name,pos) VALUES(1,'House One',1),(2,'House Two',2);
             INSERT INTO base_zone(id,site,name,pos) VALUES(1,1,'Cellar',1),(2,2,'Office',1);
             INSERT INTO base_asset(id,zone,name,address,behind,created) VALUES
               (1,1,'core-x','10.0.0.1',NULL,1),(2,1,'switch-x','10.0.0.2',1,1),(3,2,'printer-a','10.0.0.3',2,1),(4,2,'printer-b','10.0.0.4',2,1),(5,1,'alone-x','10.0.0.5',NULL,1);",
        )
        .unwrap();
    let at = now();
    for (id, up) in [(1, 1), (2, 0), (3, 0), (4, 1), (5, 1)] {
        s.db().execute("INSERT INTO monitor_state(asset,address,up,last_at) SELECT id,address,?2,?3 FROM base_asset WHERE id=?1", [id, up, at]).unwrap();
    }
    s
}

#[tokio::test]
async fn the_map_shows_every_device_once_and_where_a_loss_begins() {
    let s = small_network().await;
    let page = get(&s, "reader", "/monitor/map").await.body.replace('\u{a0}', " ");
    for id in 1..=5 {
        assert_eq!(page.matches(&format!("href=\"/base/device/{id}\"")).count(), 1, "{id}");
    }
    let place = |text: &str| page.find(text).unwrap_or_else(|| panic!("{text}: {page}"));
    assert!(place("core-x") < place("switch-x") && place("switch-x") < place("printer-a") && place("printer-b") < place("alone-x"));
    assert_eq!(page.matches("Đứng sau thiết bị mất").count(), 1);
    assert!(page.contains("5 thiết bị, 2 mất kết nối. Lỗi bắt đầu ở 1 thiết bị"), "{page}");
    assert!(!page.contains("<details><summary>"), "a branch with a fault is open");
}

#[tokio::test]
async fn the_map_of_one_building_keeps_what_stands_in_front() {
    let s = small_network().await;
    let page = get(&s, "reader", "/monitor/map?site=2").await.body;
    assert!(["core-x", "switch-x", "printer-a", "printer-b"].iter().all(|n| page.contains(n)) && !page.contains("alone-x"));
    // The other way round: the core switch stands alone in its building, all behind it is in the other one.
    s.db().execute("UPDATE base_asset SET zone=2 WHERE id=2", []).unwrap();
    let r = get(&s, "reader", "/monitor/map?site=1").await;
    assert_eq!(r.status, 200);
    assert!(r.body.contains("core-x") && r.body.contains("alone-x") && !r.body.contains("switch-x") && !r.body.contains("printer-a"), "{}", r.body);
    assert_eq!(r.body.matches("Các thiết bị phía sau ở tòa nhà khác").count(), 1);
    let page = get(&s, "reader", "/monitor/map?site=99").await.body;
    assert!(page.contains("alone-x"), "a building that is not there means all");
}

#[tokio::test]
async fn a_strange_map_does_no_harm() {
    let s = small_network().await;
    s.db()
        .execute_batch(
            "UPDATE base_asset SET behind=4 WHERE id=5; UPDATE base_asset SET behind=5 WHERE id=4;
             WITH RECURSIVE n(i) AS (SELECT 10 UNION ALL SELECT i+1 FROM n WHERE i<3009)
             INSERT INTO base_asset(id,zone,name,address,behind,created) SELECT i,1,'row-'||i,'10.1.'||(i/250)||'.'||(i%250),CASE i WHEN 10 THEN 1 ELSE i-1 END,1 FROM n;",
        )
        .unwrap();
    let begin = std::time::Instant::now();
    let r = get(&s, "reader", "/monitor/map").await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body.matches("href=\"/base/device/").count(), 3005);
    assert!(begin.elapsed().as_secs() < 5, "{:?}", begin.elapsed());
}

/// The change was made: the page goes on to another one.
fn done(r: &Reply) -> bool {
    r.status == 200 && r.body.starts_with("{\"go\"")
}

fn typed(at: i64) -> String {
    base::text::local(at).format("%Y-%m-%dT%H:%M").to_string().replace(':', "%3A")
}

#[tokio::test]
async fn maintenance_is_planned_changed_and_called_off() {
    let s = small_network().await;
    let hour = base::HOUR;
    let t = now();
    let page = get(&s, "operator", "/base/work-edit?device=2").await.body;
    assert_eq!(page.matches(" checked").count(), 1, "the device it was opened from is ticked");
    // Zone 2 as a whole and one device of zone 1, from tomorrow on.
    let plan = |title: &str, from: i64, until: i64| format!("title={title}&from={}&until={}&zone=2&asset=2", typed(from), typed(until));
    let r = post(&s, "operator", "/base/work-save", &plan("Switches", t + 24 * hour, t + 26 * hour)).await;
    assert!(done(&r), "{}", r.body);
    assert_eq!((s.one("SELECT COUNT(*) FROM base_work_asset"), s.one("SELECT COUNT(*) FROM base_asset WHERE maint_from IS NOT NULL")), (3, 0));
    assert!(get(&s, "reader", "/base/work").await.body.contains("Switches"));
    assert!(get(&s, "reader", "/base/device/3").await.body.contains("Switches"), "the device tells what will come");
    // What cannot be.
    for (from, until) in [(t + 2 * hour, t + hour), (t - 5 * hour, t - 3 * hour)] {
        assert!(!done(&post(&s, "operator", "/base/work-save", &plan("X", from, until)).await));
    }
    assert!(!done(&post(&s, "operator", "/base/work-save", &format!("title=X&from={}&until={}", typed(t + hour), typed(t + 2 * hour))).await));
    // Changed so that it is on already: given at once. Then ended.
    let r = post(&s, "operator", "/base/work-save", &format!("id=1&{}", plan("Switches", t - 60_000, t + hour))).await;
    assert!(done(&r), "{}", r.body);
    assert_eq!(s.one("SELECT COUNT(*) FROM base_asset WHERE maint_from IS NOT NULL"), 3);
    assert!(get(&s, "reader", "/monitor/now").await.body.contains("Bảo trì"));
    assert!(done(&post(&s, "operator", "/base/work-end", "id=1").await));
    assert_eq!(s.one(&format!("SELECT COUNT(*) FROM base_asset WHERE maint_until>{}", now())), 0);
    assert!(!done(&post(&s, "operator", "/base/work-end", "id=1").await), "over is over");
    assert_eq!(s.one("SELECT COUNT(*) FROM base_audit WHERE action IN ('work.plan','work.end')"), 3);
}

#[tokio::test]
async fn a_device_can_be_paused_and_have_its_own_pace() {
    let s = small_network().await;
    assert!(done(&post(&s, "operator", "/base/device-pause", "id=2&on=1").await));
    assert_eq!(s.one("SELECT COUNT(*) FROM base_asset WHERE paused IS NOT NULL"), 1);
    assert!(get(&s, "reader", "/monitor/now").await.body.contains("Tạm dừng"));
    assert!(get(&s, "operator", "/base/device/2").await.body.contains("Hỏi lại"));
    assert!(done(&post(&s, "operator", "/base/device-pause", "id=2&on=0").await));
    assert_eq!(s.one("SELECT COUNT(*) FROM base_asset WHERE paused IS NOT NULL"), 0);
    let save = |more: &str| {
        format!("id=5&version={}&name=alone-x&address=10.0.0.5&site=House+One&zone=Cellar{more}", s.one("SELECT version FROM base_asset WHERE id=5"))
    };
    for wrong in ["&every=4", "&every=3601", "&every=x", "&misses=0", "&misses=21"] {
        assert!(!done(&post(&s, "operator", "/base/device-save", &save(wrong)).await), "{wrong}");
    }
    assert!(done(&post(&s, "operator", "/base/device-save", &save("&every=60&misses=5")).await));
    assert_eq!(s.one("SELECT every*100+misses FROM base_asset WHERE id=5"), 6005);
    assert!(get(&s, "reader", "/base/device-list").await.body.contains("không,60,5"));
    assert!(done(&post(&s, "operator", "/base/device-save", &save("")).await));
    assert_eq!(s.one("SELECT COUNT(*) FROM base_asset WHERE every IS NULL AND misses IS NULL AND id=5"), 1);
}

#[tokio::test]
async fn the_order_of_a_building_is_entered_in_one_table() {
    let s = small_network().await;
    let front = |id: i64| s.one(&format!("SELECT COALESCE(behind,0) FROM base_asset WHERE id={id}"));
    let page = get(&s, "operator", "/base/order?site=1").await.body;
    assert!(page.contains("name=\"to2\" value=\"core-x\"") && !page.contains("name=\"to3\""), "{page}");
    let row = |id: i64, was: &str, to: &str| format!("&ids={id}&was{id}={was}&to{id}={to}");
    let save = async |rows: String| post(&s, "operator", "/base/order-save", &format!("site=1{rows}")).await;
    // The two change places, and one gets a place.
    let r = save(row(1, "", "switch-x") + &row(2, "core-x", "") + &row(5, "", "Core-X")).await;
    assert!(done(&r), "{}", r.body);
    assert_eq!((front(1), front(2), front(5)), (2, 0, 1));
    // A circle, a strange name and an old page change nothing at all.
    for rows in [row(5, "core-x", "") + &row(2, "", "core-x"), row(5, "core-x", "") + &row(2, "", "nobody"), row(5, "", "switch-x")] {
        assert!(!done(&save(rows).await));
        assert_eq!((front(1), front(2), front(5)), (2, 0, 1));
    }
}

#[tokio::test]
async fn the_list_of_devices_is_filtered_and_names_are_checked() {
    let s = small_network().await;
    let list = async |q: &str| get(&s, "reader", &format!("/base/devices?{q}")).await.body;
    let has = |page: &str| ["core-x", "switch-x", "printer-a", "printer-b", "alone-x"].map(|n| page.contains(&format!(">{n}</a>")));
    assert_eq!(has(&list("site=House+Two").await), [false, false, true, true, false]);
    assert_eq!(has(&list("site=House+Two&zone=Cellar").await), [false, false, true, true, false], "an area of another building is forgotten");
    assert_eq!(has(&list("zone=Cellar&q=x").await), [true, true, false, false, true]);
    assert_eq!(has(&list("kind=nothing").await), [false; 5]);
    assert!(!list("").await.contains("odd=1"));
    assert!(done(&post(&s, "admin", "/base/setting-save", "key=base.name_pattern&value=*-x").await));
    assert!(list("").await.contains("2 chưa theo mẫu tên *-x"));
    assert_eq!(has(&list("odd=1").await), [false, false, true, true, false]);
    // A new device of a critical kind is critical; one that is there stays as it is.
    assert!(done(&post(&s, "admin", "/base/setting-save", "key=base.critical_kinds&value=Server%2C+firewall").await));
    let new = |name: &str, kind: &str| format!("name={name}&address=10.1.0.{}&kind={kind}", name.len());
    assert!(done(&post(&s, "operator", "/base/device-save", &new("one", "SERVER")).await));
    assert!(done(&post(&s, "operator", "/base/device-save", &new("three", "printer")).await));
    post(&s, "operator", "/base/import-run", "text=name%2Cip_address%2Ckind%2Ccritical%0Aa%2C10.2.0.1%2Cfirewall%2C%0Ab%2C10.2.0.2%2Cserver%2Cno%0A").await;
    let critical = |name: &str| s.one(&format!("SELECT critical FROM base_asset WHERE name='{name}'"));
    assert_eq!([critical("one"), critical("three"), critical("a"), critical("b")], [1, 0, 1, 0]);
}

#[tokio::test]
async fn the_page_of_one_device_shows_its_losses() {
    let s = small_network().await;
    assert_eq!(get(&s, "reader", "/monitor/device/99").await.status, 404);
    let page = get(&s, "reader", "/monitor/device/3").await.body;
    assert!(page.contains("Không lần nào trong khoảng này."), "{page}");
    let (t, minute) = (now(), base::MINUTE);
    let db = s.db();
    db.execute("INSERT INTO monitor_run(began,ended) VALUES(?1,?2)", [t - 600 * minute, t + minute]).unwrap();
    db.execute("UPDATE monitor_state SET up=1,first_up=?1,since=?1", [t - 600 * minute]).unwrap();
    db.execute("INSERT INTO monitor_fault(id,began,ended,place,devices) VALUES(1,?1,?2,'Office',1)", [t - 40 * minute, t - 34 * minute]).unwrap();
    db.execute("INSERT INTO monitor_loss(asset,fault,began,ended) VALUES(3,1,?1,?2)", [t - 40 * minute, t - 34 * minute]).unwrap();
    db.execute("INSERT INTO monitor_fault_zone VALUES(1,2)", []).unwrap();
    for (id, ms) in [(1, 10.0), (3, 80.0), (4, 40.0)] {
        db.execute("INSERT INTO monitor_minute VALUES(?1,?2,6,0,?3,?3)", base::rusqlite::params![(t - 20 * minute).div_euclid(minute) * minute, id, ms])
            .unwrap();
    }
    let page = get(&s, "reader", "/monitor/device/3?days=hour").await.body.replace('\u{a0}', " ");
    assert!(page.contains("<strong>90,00%</strong>") && page.contains("/monitor/fault/1") && page.contains("Thường là 80 ms"), "{page}");
    // The hour of all, and of one building by its areas: the slowest first, the fault only where it was.
    let page = get(&s, "reader", "/monitor/trend?days=hour").await.body;
    let at = |name: &str| page.find(name).unwrap();
    let slow = at("Phản hồi chậm nhất");
    assert!(page[slow..].find("printer-a").unwrap() < page[slow..].find("printer-b").unwrap(), "{page}");
    assert!(page.contains("/monitor/trend?days=hour&amp;site=2"), "{page}");
    let one = get(&s, "reader", "/monitor/trend?days=hour&site=1").await.body;
    assert!(one.contains("Theo khu vực") && one.contains("<strong>0</strong>") && !one.contains("printer-a"), "{one}");
}

#[tokio::test]
async fn trends_show_the_loss_and_what_was_before() {
    let s = small_network().await;
    let page = get(&s, "reader", "/monitor/trend").await.body;
    assert!(page.contains("trước đó chưa có số liệu") && page.contains("Chưa có số liệu trong khoảng này"), "{page}");
    // Ten days measured. Device 3 was away for six hours three days ago, in one fault.
    let (t, hour) = (now(), base::HOUR);
    let db = s.db();
    db.execute("INSERT INTO monitor_run(began,ended) VALUES(?1,?2)", [t - 240 * hour, t]).unwrap();
    db.execute("UPDATE monitor_state SET up=1,first_up=?1,since=?1", [t - 240 * hour]).unwrap();
    db.execute("INSERT INTO monitor_fault(id,began,ended,place,devices) VALUES(1,?1,?2,'Office',1)", [t - 72 * hour, t - 66 * hour]).unwrap();
    db.execute("INSERT INTO monitor_loss(asset,fault,began,ended) VALUES(3,1,?1,?2)", [t - 72 * hour, t - 66 * hour]).unwrap();
    db.execute("INSERT INTO monitor_hour SELECT ?1,id,360,0,id*10.0,id*10.0 FROM base_asset", [(t - 20 * hour).div_euclid(hour) * hour]).unwrap();
    let show = async |days: u8| get(&s, "reader", &format!("/monitor/trend?days={days}")).await.body.replace('\u{a0}', " ");
    let page = show(7).await;
    // Five devices for 168 hours, six hours of them lost: 99.2857, never rounded up.
    assert!(page.contains("<strong>99,28%</strong>") && page.contains("trước đó 100%"), "{page}");
    assert!(page.contains("<strong>1</strong>") && page.contains("<strong>6 giờ</strong>"), "{page}");
    assert!(page.contains("trước đó 0 trong 3 ngày có đo"), "{page}");
    assert_eq!(page.matches("class=\"gone\"").count(), 1);
    assert!(page.contains("Thường là 30 ms; cao nhất 50 ms."), "{page}");
    let page = show(1).await;
    assert!(page.contains("<strong>100%</strong>") && page.contains("<strong>0</strong>") && page.contains("Không thiết bị nào mất kết nối."), "{page}");
    // Ten of the thirty days were measured: one fault in ten days, not in thirty.
    let page = show(30).await;
    assert!(page.contains("<strong>10 ngày</strong>"), "{page}");
    // The program stood still in the middle of the loss: two pieces are drawn.
    s.db().execute("UPDATE monitor_run SET ended=?1", [t - 70 * hour]).unwrap();
    s.db().execute("INSERT INTO monitor_run(began,ended) VALUES(?1,?2)", [t - 68 * hour, t]).unwrap();
    let page = show(7).await;
    assert!(page.contains("<strong>4 giờ</strong>") || page.contains("Mất kết nối 4 giờ"), "{page}");
    assert_eq!(page.matches("class=\"gone\"").count(), 2);
}

#[tokio::test]
async fn months_of_incidents_and_risks() {
    let s = site(true, None).await;
    let (t, minute) = (now(), base::MINUTE);
    let db = s.db();
    // Level 1 has 240 minutes. One in time, one late, one open within its limit, one that was joined to another.
    for (id, began, ended, joined) in [(1, 60, Some(30), None), (2, 400, Some(10), None), (3, 5, None, None), (4, 50, Some(40), Some("1"))] {
        db.execute(
            "INSERT INTO incidents_case(id,place,severity,began,taken,taken_by,ended,joined) VALUES(?1,'x',1,?2,?2+?5,'an',?3,?4)",
            base::rusqlite::params![id, t - began * minute, ended.map(|e: i64| t - e * minute), joined, 2 * minute],
        )
        .unwrap();
    }
    let page = get(&s, "reader", "/incidents/months").await.body.replace('\u{a0}', " ");
    let all: i64 = page.split("aria-label=\"").filter_map(|p| p.split_once(" sự cố,")?.0.parse::<i64>().ok()).sum();
    assert_eq!(all, 3, "{page}");
    // In the first hours of a month the older ones are in the month before.
    if base::text::month_start(t, 0) < t - 400 * minute {
        assert!(page.contains("<td>50,00%</td>") && page.contains("<td>2 phút</td>"), "{page}");
    }
    let day = |back: u32, more: i64| base::text::local(base::text::month_start(t, back) + more * base::DAY).format("%Y-%m-%d").to_string();
    for (code, status, identified, closed) in
        [("a", "open", day(3, 1), None), ("b", "closed", day(3, 2), Some(day(1, 3))), ("c", "closed", day(14, 0), Some(day(13, 0)))]
    {
        db.execute(
            "INSERT INTO risk_item(code,title,il,ii,rl,ri,status,identified,closed) VALUES(?1,'x',3,3,2,2,?2,?3,?4)",
            base::rusqlite::params![code, status, identified, closed],
        )
        .unwrap();
    }
    let page = get(&s, "reader", "/risk/months").await.body.replace('\u{a0}', " ");
    let rows: Vec<Vec<&str>> = page.split("<tr>").skip(2).map(|r| r.split("<td>").skip(2).take(3).map(|c| c.split('<').next().unwrap()).collect()).collect();
    assert_eq!(rows[..5], [["0", "0", "1"], ["0", "1", "1"], ["0", "0", "2"], ["2", "0", "2"], ["0", "0", "0"]], "{page}");
    assert_eq!(rows.len(), 12);
}

#[tokio::test]
async fn the_page_for_auditors_tells_the_truth() {
    let s = small_network().await;
    let db = s.db();
    db.execute("UPDATE base_asset SET address='tcp://10.0.0.5:443' WHERE id=5", []).unwrap();
    db.execute(
        "INSERT INTO alert_way(kind,name,lang,shown,config,only_major,names,since) VALUES('mail','Team mail','vi','secret-place.example',x'00',0,0,1)",
        [],
    )
    .unwrap();
    let page = get(&s, "reader", "/base/auditor").await.body.replace('\u{a0}', " ");
    for text in ["group-operator", "4 thiết bị bằng ping, 1 bằng cổng, 0 bằng trang web", "Team mail", "Chỉ trên máy chủ này."] {
        assert!(page.contains(text), "{text}: {page}");
    }
    assert!(!page.contains("secret-place.example"));
    let entries = s.one("SELECT COUNT(*) FROM base_audit");
    assert!(entries > 0 && page.contains(&format!("{entries} mục từ")), "{page}");
    s.db().execute("INSERT OR REPLACE INTO base_job(name,fault) VALUES('base.copy','no room in /secret-folder')", []).unwrap();
    post(&s, "admin", "/base/setting-save", "key=copy.second&value=/secret-folder").await;
    for (who, sees) in [("reader", false), ("admin", true)] {
        let page = get(&s, who, "/base/auditor").await.body;
        assert_eq!(page.contains("secret-folder"), sees, "{who}: {page}");
        assert!(page.contains("thư mục thứ hai") && page.contains("không thành"));
    }
    assert!(get(&s, "admin", "/base/auditor").await.body.contains("secret-place.example"));
}

#[tokio::test]
async fn name_and_logo_of_the_organisation() {
    let s = site(true, None).await;
    assert_eq!(get(&s, "reader", "/base/logo").await.status, 404);
    assert!(!get(&s, "reader", "/monitor/now").await.body.contains("<img"));
    assert_eq!(post(&s, "admin", "/base/setting-save", "key=org.name&value=%3Cb%3EACME").await.status, 200);
    assert!(get(&s, "reader", "/monitor/now").await.body.contains("SR Ops Center · &lt;b&gt;ACME</b>"));
    // "<html>" and "<svg><script/></svg>".
    assert_eq!(post(&s, "admin", "/base/logo-save", "logo=PGh0bWw%2B").await.status, 422);
    assert_eq!(post(&s, "operator", "/base/logo-save", "logo=PHN2Zz48c2NyaXB0Lz48L3N2Zz4%3D").await.status, 403);
    assert_eq!(post(&s, "admin", "/base/logo-save", &format!("logo=PHN2Zz4{}", "A".repeat(400_004))).await.status, 422, "too large");
    assert_eq!(post(&s, "admin", "/base/logo-save", "logo=PHN2Zz48c2NyaXB0Lz48L3N2Zz4%3D").await.status, 200);
    assert!(get(&s, "reader", "/monitor/now").await.body.contains("<img class=\"logo\" src=\"/base/logo?"));
    let r = get(&s, "reader", "/base/logo").await;
    let head = r.head.to_lowercase();
    assert_eq!((r.status, r.body.as_str()), (200, "<svg><script/></svg>"));
    assert!(
        head.contains("image/svg+xml")
            && head.contains("attachment")
            && head.contains("nosniff")
            && head.contains("cache-control: private, max-age=")
            && head.contains("script-src 'self'"),
        "{head}"
    );
    assert_eq!(post(&s, "admin", "/base/logo-save", "logo=").await.status, 200);
    assert!(!get(&s, "reader", "/monitor/now").await.body.contains("<img"));
}

#[tokio::test]
async fn an_incident_that_a_person_opens_and_closes() {
    let s = site(true, Some("ok")).await;
    let open = async |body: &str| post(&s, "operator", "/incidents/open", body).await;
    assert_eq!(open("title=&severity=3&ago=0").await.status, 422);
    assert_eq!(open("title=x&severity=3&ago=0&device=nobody").await.status, 422);
    let name: String = s.db().query_row("SELECT name FROM base_asset LIMIT 1", [], |r| r.get(0)).unwrap();
    assert_eq!(open(&format!("title=May+in+mo&severity=3&ago=15&device={name}")).await.status, 200);
    let id = s.one("SELECT id FROM incidents_case WHERE title='May in mo'");
    assert_eq!(s.one("SELECT COUNT(*) FROM incidents_case WHERE title='May in mo' AND place<>'' AND ref IS NULL"), 1);
    assert_eq!(post(&s, "operator", "/incidents/close", &format!("id={id}&solution=")).await.status, 422);
    assert_eq!(post(&s, "operator", "/incidents/close", &format!("id={id}&solution=thay+muc")).await.status, 200);
    assert!(get(&s, "reader", "/incidents/list?state=ended").await.body.contains("May in mo"));
    assert!(!get(&s, "reader", "/incidents/list?state=open").await.body.contains("May in mo"));
}

/// A new risk as the form of the page sends it.
const RISK: &str = "code=&title=M%E1%BA%A5t+%C4%91i%E1%BB%87n+ph%C3%B2ng+m%C3%A1y&owner=an&il=5&ii=4&rl=4&ri=4&status=open&domain=&csf=recover&treatment=mitigate&review=2020-01-02";

#[tokio::test]
async fn a_risk_with_its_actions_controls_and_a_proposal() {
    let s = site(true, None).await;
    assert_eq!(post(&s, "operator", "/risk/save", &RISK.replace("title=M", "title=&x=M")).await.status, 422, "a risk without a name");
    assert_eq!(post(&s, "operator", "/risk/save", &RISK.replace("rl=4", "rl=6")).await.status, 422);
    assert_eq!(s.one("SELECT COUNT(*) FROM risk_item"), 0);
    let r = post(&s, "operator", "/risk/save", RISK).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let id = s.one("SELECT id FROM risk_item WHERE code='R-0001'");
    let page = format!("/risk/item/{id}");
    assert_eq!(post(&s, "operator", "/risk/save", &RISK.replace("code=", "code=r-0001")).await.status, 422, "a code in use");
    // The level of today moves only through a proposal that another person accepts.
    let change = format!("{}&id={id}", RISK.replace("rl=4", "rl=1"));
    assert_eq!(post(&s, "operator", "/risk/save", &change).await.status, 422);
    assert_eq!(s.one("SELECT rl FROM risk_item"), 4);
    assert!(!get(&s, "operator", &format!("/risk/edit/{id}")).await.body.contains("name=\"rl\""));
    assert!(get(&s, "admin", &format!("/risk/edit/{id}")).await.body.contains("name=\"rl\""));
    let ask = |l: u8, why: &str| format!("id={id}&rl={l}&ri=4&reason={why}");
    assert_eq!(post(&s, "operator", "/risk/propose", &ask(2, "")).await.status, 422, "no reason");
    assert_eq!(post(&s, "operator", "/risk/propose", &ask(4, "x")).await.status, 422, "the same level");
    assert_eq!(post(&s, "operator", "/risk/propose", &ask(2, "UPS")).await.status, 200);
    let which = s.one("SELECT id FROM risk_proposal WHERE decided IS NULL");
    assert_eq!(post(&s, "operator", "/risk/decide", &format!("id={which}&yes=1")).await.status, 422, "one's own");
    assert_eq!(s.one("SELECT rl FROM risk_item"), 4);
    assert_eq!(post(&s, "admin", "/risk/decide", &format!("id={which}&yes=1")).await.status, 200);
    assert_eq!(s.one("SELECT rl FROM risk_item"), 2);
    assert_eq!(post(&s, "admin", "/risk/decide", &format!("id={which}&yes=0")).await.status, 422, "decided already");
    // Two proposals from the same level: after the first one is accepted, the second one is about a level of the past.
    for l in [1, 3] {
        assert_eq!(post(&s, "operator", "/risk/propose", &ask(l, "hai")).await.status, 200);
    }
    let (first, second) = (s.one("SELECT MIN(id) FROM risk_proposal WHERE decided IS NULL"), s.one("SELECT MAX(id) FROM risk_proposal"));
    assert_eq!(post(&s, "admin", "/risk/decide", &format!("id={first}&yes=1")).await.status, 200);
    assert!(get(&s, "admin", &page).await.body.contains("chỉ còn có thể từ chối"));
    assert_eq!(post(&s, "admin", "/risk/decide", &format!("id={second}&yes=1")).await.status, 422);
    assert_eq!(s.one("SELECT rl FROM risk_item"), 1);
    assert_eq!(post(&s, "admin", "/risk/decide", &format!("id={second}&yes=0")).await.status, 200);
    assert_eq!(post(&s, "admin", "/risk/save", &format!("id={id}&rl=2")).await.status, 200);
    // An action and a control of this risk.
    let action = "risk=R-0001&title=Mua+UPS&assignee=binh&due=2020-01-02&progress=30&status=doing";
    assert_eq!(post(&s, "operator", "/risk/action-save", action).await.status, 200);
    assert_eq!(post(&s, "operator", "/risk/action-save", &action.replace("R-0001", "R-0009")).await.status, 422);
    assert_eq!(post(&s, "operator", "/risk/action-save", &action.replace("progress=30", "progress=130")).await.status, 422);
    let control = "risk=R-0001&title=M%C3%A1y+ph%C3%A1t&kind=&effectiveness=&evidence=";
    let r = post(&s, "operator", "/risk/control-save", control).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = get(&s, "reader", &page).await;
    for what in ["Mất điện phòng máy", "Mua UPS", "Máy phát", "quá hạn", "UPS", "Lịch sử"] {
        assert!(r.body.contains(what), "{what}: {}", r.body);
    }
    assert!(!r.body.contains("risk/propose") && !r.body.contains("/risk/edit/"), "a reader sees and changes nothing");
    assert!(get(&s, "reader", "/risk/actions").await.body.contains("Mua UPS"));
    assert!(get(&s, "reader", "/").await.body.contains("Mua UPS"), "it is late, so it stands on the first page");
    let has = async |path: &str, what: &str| get(&s, "reader", path).await.body.contains(what);
    assert!(has("/risk/actions?q=mua+binh", "Mua UPS").await && !has("/risk/actions?q=mua+nobody", "Mua UPS").await);
    assert!(has("/risk/controls?q=phat", "Máy phát").await && !has("/risk/controls?q=mua", "Máy phát").await);
    // Before controls it was 5 by 4, today it is 2 by 4; it belongs to the function "recover".
    assert!(has("/risk/list", "/risk/list?l=2&amp;i=4").await && has("/risk/list?map=before", "/risk/list?map=before&amp;l=5&amp;i=4").await);
    assert!(has("/risk/list?map=before&l=5&i=4", &page).await && !has("/risk/list?l=5&i=4", &page).await);
    assert!(has("/risk/list", "/risk/list?csf=5&amp;level=med").await);
    for (q, there) in [("csf=5&level=med", true), ("csf=5&level=high", false), ("csf=2", false), ("csf=none", false)] {
        assert_eq!(has(&format!("/risk/list?{q}"), &page).await, there, "{q}");
    }
    // Closed: out of the list, the actions and what is to be done.
    assert_eq!(post(&s, "operator", "/risk/save", &format!("id={id}&status=closed")).await.status, 200);
    assert_eq!(s.one("SELECT closed IS NOT NULL AND closed<>'' FROM risk_item"), 1);
    for path in ["/risk/list", "/risk/actions", "/"] {
        let r = get(&s, "reader", path).await;
        assert!(!r.body.contains("Mua UPS") && !r.body.contains(&page), "{path}: {}", r.body);
    }
    assert!(get(&s, "reader", "/risk/list?state=closed").await.body.contains(&page));
    assert_eq!(post(&s, "operator", "/risk/propose", &ask(1, "x")).await.status, 422);
}

/// Bytes as the script of the page sends a chosen file.
fn sent(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::from("book=");
    for part in bytes.chunks(3) {
        let n = part.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - part.len()));
        for i in 0..4 {
            match SIGNS[(n >> (18 - 6 * i) & 63) as usize] {
                _ if i > part.len() => out += "%3D",
                b'+' => out += "%2B",
                b'/' => out += "%2F",
                c => out.push(c as char),
            }
        }
    }
    out
}

#[tokio::test]
async fn a_workbook_is_looked_at_and_then_taken_in() {
    use sheet::{Column, Kind, Sheet};
    let s = site(true, None).await;
    let book = |heads: &[&str], rows: &[&[&str]]| {
        let columns = heads.iter().map(|h| Column { head: h.to_string(), kind: Kind::Text, need: false, wide: false }).collect();
        let rows = rows.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect();
        sent(&sheet::write(&[Sheet { name: "Risks".into(), columns, rows }], ("Notes", &[])).unwrap())
    };
    let heads = [
        "Risk ID",
        "Title",
        "Owner (username)",
        "Inherent Likelihood (1-5)",
        "Inherent Impact (1-5)",
        "Residual Likelihood (1-5)",
        "Residual Impact (1-5)",
        "Status",
    ];
    let good = book(&heads, &[&["R001", "Power", "an", "5", "5", "3", "4", "Open"], &["", "Fire", "binh", "2", "5", "1", "5", "Open"]]);
    let count = |s: &Site| s.one("SELECT COUNT(*) FROM risk_item");
    let r = post(&s, "operator", "/risk/import-look", &good).await;
    assert!(r.body.contains("Nhập 2 mục"), "{}", r.body);
    assert_eq!((count(&s), s.one("SELECT COUNT(*) FROM base_audit WHERE action LIKE 'risk.%'")), (0, 0), "a look leaves nothing");
    // One bad row and nothing is taken in, also when the look was left out.
    let bad = book(&heads, &[&["R001", "Power", "an", "5", "5", "3", "4", "Open"], &["R002", "Fire", "binh", "2", "9", "1", "5", "Open"]]);
    let r = post(&s, "operator", "/risk/import-run", &bad).await;
    assert!(r.body.contains("dòng 3") && r.body.contains("Chưa thay đổi gì"), "{}", r.body);
    assert_eq!(count(&s), 0);
    let r = post(&s, "operator", "/risk/import-run", &good).await;
    assert!(r.body.contains("Đã nhập tệp Excel"), "{}", r.body);
    assert_eq!((count(&s), s.one("SELECT COUNT(*) FROM risk_item WHERE code='R001' AND rl=3 AND ri=4")), (2, 1));
    // The same file again: the first row is known, the row without a code adds one more.
    assert!(post(&s, "operator", "/risk/import-look", &good).await.body.contains("Nhập 1 mục"));
    // A level cannot be moved by the way of a file either.
    let moved = book(&heads, &[&["R001", "Power", "an", "5", "5", "1", "1", "Open"]]);
    assert!(post(&s, "operator", "/risk/import-run", &moved).await.body.contains("đề xuất"));
    assert_eq!(s.one("SELECT rl FROM risk_item WHERE code='R001'"), 3);
    assert!(post(&s, "admin", "/risk/import-look", &moved).await.body.contains("Nhập 1 mục"));
    for wrong in ["book=", "book=%00", "book=UEsDBA", &sent(b"no workbook")] {
        assert_eq!(post(&s, "operator", "/risk/import-look", wrong).await.status, 422, "{wrong}");
    }
    let r = get(&s, "reader", "/risk/export").await;
    assert!(r.head.contains(".xlsx") && r.head.contains("nosniff"), "{}", r.head);
}

//! The working pages over HTTP: who comes in, which page or change is asked for, and the answer.

use crate::{
    Lang, Module, Result, db,
    demo::{self, Demo},
    desk::{self, Act, Answer, Done, Fields, Page, Part, Refused, View, Visit},
    html,
    html::Html,
    now, pages,
    user::{self, Person, Way, Who},
    web::{App, Shared, blocking, typed},
};
use axum::{
    Extension, Json, Router,
    body::{Body, to_bytes},
    extract::{Path, RawQuery, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};

/// The longest list of devices fits with room to spare; more is refused before it is read.
const LARGEST: usize = 10 << 20;
const COOKIE: &str = "srops";

/// What the gate found out about the caller.
#[derive(Clone, Default)]
pub struct Caller {
    pub person: Option<Person>,
    /// "https://dashboard.example"
    pub site: String,
}

pub fn router() -> Router<Shared> {
    Router::new()
        .route("/", get(home))
        .route("/enter", get(enter_page).post(enter))
        .route("/leave", axum::routing::post(leave))
        .route("/language/{code}", get(language))
        .route("/desk-files/{build}/{file}", get(file))
        .route("/{module}", get(module_page))
        .route("/{module}/{path}", get(view).post(act))
        .route("/{module}/{path}/{id}", get(view_of))
}

/// A form comes from our own page, or it is refused. Every browser sends Origin with a POST.
pub fn from_own_page(headers: &HeaderMap) -> bool {
    let one = |name: &str| {
        let mut all = headers.get_all(name).iter();
        match (all.next(), all.next()) {
            (Some(v), None) => v.to_str().ok(),
            _ => None,
        }
    };
    let (Some(host), Some(origin)) = (one("host"), one("origin")) else { return false };
    let same = origin.split_once("://").is_some_and(|(_, o)| o.eq_ignore_ascii_case(host));
    same && (!headers.contains_key("sec-fetch-site") || one("sec-fetch-site") == Some("same-origin"))
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|p| p.trim().strip_prefix(name)?.strip_prefix('=').map(String::from))
}

struct Ask {
    caller: Caller,
    secret: Option<String>,
    lang: Lang,
    sent: Fields,
    module: String,
    path: String,
    id: Option<i64>,
    /// The script of the page asks and wants JSON.
    script: bool,
}

impl Ask {
    fn new(caller: Caller, headers: &HeaderMap, module: String, path: String) -> Ask {
        Ask {
            caller,
            secret: cookie(headers, COOKIE),
            lang: Lang::parse(cookie(headers, "lang").as_deref().unwrap_or("en")),
            sent: Fields::default(),
            module,
            path,
            id: None,
            script: headers.contains_key("x-desk"),
        }
    }
}

/// Finds out who asks. A key counts before the Windows account: somebody used it on purpose.
fn who(db: &crate::rusqlite::Connection, ask: &Ask) -> Result<Option<Who>> {
    if let Some(s) = &ask.secret
        && let Some(w) = user::session(db, now(), s)?
    {
        return Ok(Some(w));
    }
    let Some(p) = &ask.caller.person else { return Ok(None) };
    Ok(user::role_of(db, p)?.map(|role| Who { name: p.name.clone(), role, way: Way::Windows }))
}

/// Asks Windows for the account a role is for. That can wait for the network, so nothing is locked meanwhile, and only an
/// administrator may ask.
fn account(app: &App, ask: &Ask) -> Result<Result<Option<user::Account>>> {
    let admin = who(&app.desk(), ask)?.is_some_and(|w| w.role >= user::Role::Admin);
    let name = ask.sent.get("name");
    Ok(if admin && !name.is_empty() { app.directory.find(name) } else { Ok(None) })
}

/// Runs `work` for the person who asks, or shows the door. Everything is read from one state of the database.
fn with(app: &App, ask: &Ask, change: bool, work: impl FnOnce(&Visit) -> Result<Response>) -> Result<Response> {
    let found = if change && (ask.module.as_str(), ask.path.as_str()) == ("base", "role-give") { account(app, ask)? } else { Ok(None) };
    let aside = change && app.modules.iter().any(|m| m.id == ask.module && m.desk.as_ref().is_some_and(|d| d.aside.iter().any(|a| a.path == ask.path)));
    let (own, shared);
    let db: &crate::rusqlite::Connection = if aside {
        let path = app.desk().path().unwrap_or_default().to_string();
        own = db::open(std::path::Path::new(&path))?;
        &own
    } else {
        shared = app.desk();
        &shared
    };
    let Some(who) = who(db, ask)? else { return Ok(door(app, ask)) };
    let kind = if change { crate::rusqlite::TransactionBehavior::Immediate } else { crate::rusqlite::TransactionBehavior::Deferred };
    let shown = if demo::real(&ask.module, &ask.path) { None } else { demo::open(db)? };
    let state = match &shown {
        Some(_) => Demo::Shown,
        None if demo::on(db)? => Demo::Behind,
        None => Demo::Off,
    };
    let data = shown.as_ref().unwrap_or(db);
    let tx = if aside { None } else { Some(crate::rusqlite::Transaction::new_unchecked(data, kind)?) };
    let mut on = Vec::new();
    for m in &app.modules {
        if db::module_on(db, m.id)? {
            on.push(m);
        }
    }
    let answer = {
        let v = Visit {
            c: crate::Ctx { db: data, now: now(), lang: ask.lang },
            who: &who,
            me: ask.caller.person.as_ref(),
            id: ask.id,
            sent: &ask.sent,
            found: &found,
            site: &ask.caller.site,
            demo: state,
            modules: &on,
            every: &app.modules,
        };
        work(&v)
    };
    // A page that shows a refusal is an answer too: only a change that went well is kept.
    if change
        && answer.as_ref().is_ok_and(|a| a.status().is_success() || a.status().is_redirection())
        && let Some(tx) = tx
    {
        tx.commit()?;
    }
    answer
}

fn part<'a>(v: &Visit<'a>, id: &str) -> Option<&'a Part> {
    if id == "base" { Some(&pages::DESK) } else { v.modules.iter().find(|m| m.id == id).and_then(|m: &&'a Module| m.desk.as_ref()) }
}

fn caught<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err(crate::anyhow!("panic")))
}

fn whole(v: &Visit, app: &App, here: &str, status: StatusCode, page: &Page) -> Result<Response> {
    Ok((status, typed("text/html; charset=utf-8", desk::frame(v, here, page, &app.files.desk)?)).into_response())
}

fn sentence(v: &Visit, app: &App, here: &str, status: StatusCode, title: (&str, &str), text: (&str, &str)) -> Result<Response> {
    let page = Page { title: v.lang.pick(title).into(), body: html!("<section class=\"card\"><p>{}</p></section>", v.lang.pick(text)), ..Page::default() };
    whole(v, app, here, status, &page)
}

const MAY_NOT: ((&str, &str), (&str, &str)) = (
    ("Bạn chưa có quyền này", "You may not do this"),
    ("Hãy nhờ người quản trị phần mềm cho quyền nếu bạn cần.", "Ask the administrator of this product if you need it."),
);

fn missing(v: &Visit, app: &App, here: &str) -> Result<Response> {
    sentence(
        v,
        app,
        here,
        StatusCode::NOT_FOUND,
        ("Không có trang này", "There is no such page"),
        ("Có thể nội dung đã được gỡ, hoặc phần này đang tắt.", "It may have been taken out, or this part is switched off."),
    )
}

fn show(app: &App, ask: &Ask) -> Result<Response> {
    with(app, ask, false, |v| {
        let here = if ask.module.is_empty() { "/".into() } else { desk::address(&ask.module, &ask.path) };
        const HOME: View = View { path: "", menu: None, need: user::Role::Reader, build: pages::overview };
        let found = if ask.module.is_empty() { Some(&HOME) } else { part(v, &ask.module).and_then(|p| p.views.iter().find(|w| w.path == ask.path)) };
        let Some(view) = found else { return missing(v, app, &here) };
        if !v.may(view.need) {
            return sentence(v, app, &here, StatusCode::FORBIDDEN, MAY_NOT.0, MAY_NOT.1);
        }
        match caught(|| (view.build)(v)) {
            Ok(Answer::Page(p)) => whole(v, app, &here, StatusCode::OK, &p),
            Ok(Answer::File { name, kind, bytes }) => {
                let name: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_')).collect();
                let name = if v.demo == Demo::Shown { format!("demo-{name}") } else { name };
                let mut answer = ([(header::CONTENT_TYPE, kind.to_string()), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\""))], bytes)
                    .into_response();
                // On every page, and a new one has a new address.
                if here == "/base/logo" {
                    answer.headers_mut().insert(header::CACHE_CONTROL, "private, max-age=31536000, immutable".parse().expect("header"));
                }
                Ok(answer)
            }
            Ok(Answer::Go(to)) => Ok(go(&to)),
            Ok(Answer::Missing) => missing(v, app, &here),
            Ok(Answer::Json(value)) => Ok(Json(value).into_response()),
            Err(e) => {
                eprintln!("{here}: {e:#}");
                sentence(
                    v,
                    app,
                    &here,
                    StatusCode::INTERNAL_SERVER_ERROR,
                    ("Trang này đang lỗi", "This page does not work"),
                    ("Lý do đã được ghi trên máy chủ. Các trang khác vẫn dùng được.", "The reason is written down on the server. The other pages still work."),
                )
            }
        }
    })
}

fn go(to: &str) -> Response {
    // Only addresses of our own, made by our own code.
    let to = if to.starts_with('/') && !to.starts_with("//") { to } else { "/" };
    (StatusCode::SEE_OTHER, [(header::LOCATION, HeaderValue::from_str(to).unwrap_or(HeaderValue::from_static("/")))]).into_response()
}

fn change(app: &App, ask: &Ask) -> Result<Response> {
    with(app, ask, true, |v| {
        let here = format!("/{}/{}", ask.module, ask.path);
        let Some(act) = part(v, &ask.module).and_then(|p| p.acts.iter().chain(p.aside).find(|a: &&Act| a.path == ask.path)) else {
            return refused(v, app, StatusCode::NOT_FOUND, "?", ask);
        };
        if !v.may(act.need) {
            return refused(v, app, StatusCode::FORBIDDEN, v.lang.pick(MAY_NOT.0), ask);
        }
        if demo::crossed(v) {
            let text = (
                "Dữ liệu demo vừa được bật hoặc tắt, nên chưa thay đổi gì. Hãy mở lại trang này.",
                "Demo data was switched on or off meanwhile, so nothing was changed. Open this page again.",
            );
            return refused(v, app, StatusCode::CONFLICT, v.lang.pick(text), ask);
        }
        // A real service does not belong among made-up ones, which nobody asks.
        if v.demo == Demo::Shown && ask.module == "probe" {
            let text = ("Đang là dữ liệu demo. Hãy tắt demo để kiểm tra dịch vụ thật.", "This is demo data. Switch it off to check real services.");
            return refused(v, app, StatusCode::UNPROCESSABLE_ENTITY, v.lang.pick(text), ask);
        }
        // The name and password of a real device do not belong into made-up data.
        if v.demo == Demo::Shown && ask.module == "connect" {
            let text = ("Đang là dữ liệu demo. Hãy tắt demo để kết nối thiết bị thật.", "This is demo data. Switch it off to connect real devices.");
            return refused(v, app, StatusCode::UNPROCESSABLE_ENTITY, v.lang.pick(text), ask);
        }
        match caught(|| (act.run)(v)) {
            Ok(Done::Go(to)) if ask.script => Ok(Json(crate::json!({"go": to})).into_response()),
            Ok(Done::Go(to)) => Ok(go(&to)),
            Ok(Done::Show(p)) if ask.script => Ok(Json(crate::json!({"page": desk::inner(v, &p).text()})).into_response()),
            Ok(Done::Show(p)) => whole(v, app, &here, StatusCode::OK, &p),
            Ok(Done::Json(value)) => Ok(Json(value).into_response()),
            Err(e) => match e.downcast_ref::<Refused>() {
                Some(r) => refused(v, app, StatusCode::UNPROCESSABLE_ENTITY, r.text(v.lang), ask),
                None => {
                    eprintln!("{here}: {e:#}");
                    let text = v.lang.pick(("Có lỗi trên máy chủ, chưa thay đổi gì.", "Something went wrong on the server. Nothing was changed."));
                    refused(v, app, StatusCode::INTERNAL_SERVER_ERROR, text, ask)
                }
            },
        }
    })
}

fn refused(v: &Visit, app: &App, status: StatusCode, text: &str, ask: &Ask) -> Result<Response> {
    if ask.script {
        return Ok((status, Json(crate::json!({"refused": text}))).into_response());
    }
    let page = Page {
        title: v.lang.pick(("Chưa làm được", "This was not done")).into(),
        body: html!(
            "<section class=\"card\"><p>{}</p><p class=\"sub\">{}</p></section>",
            text,
            v.lang.pick(("Hãy dùng nút quay lại của trình duyệt để sửa.", "Use the back button of the browser to change it."))
        ),
        ..Page::default()
    };
    whole(v, app, "", status, &page)
}

/// For everybody who is not let in. Says nothing about what is behind it.
fn door(app: &App, ask: &Ask) -> Response {
    let say = |both: (&'static str, &'static str)| ask.lang.pick(both);
    let known = ask.caller.person.as_ref();
    let status = if known.is_some() { StatusCode::FORBIDDEN } else { StatusCode::UNAUTHORIZED };
    if ask.script {
        return (
            status,
            Json(crate::json!({"refused": say(("Phiên làm việc đã hết. Hãy tải lại trang để vào lại.", "You are no longer signed in. Load the page again."))})),
        )
            .into_response();
    }
    let text = match known {
        Some(p) => html!(
            "<p>{} <b>{}</b></p><p>{}</p>",
            say(("Windows nhận ra bạn là", "Windows knows you as")),
            p.name,
            say((
                "Tài khoản này chưa được cho vào. Hãy nhờ người quản trị phần mềm thêm bạn hoặc nhóm của bạn.",
                "This account is not let in yet. Ask the administrator of this product to add you or your group."
            ))
        ),
        None => html!(
            "<p>{}</p>",
            say((
                "Trang này dùng tài khoản Windows, nhưng trình duyệt chưa gửi tài khoản nào.",
                "This page uses your Windows account, but the browser did not send one."
            ))
        ),
    };
    let body = html!(
        "<main class=\"door\"><section class=\"card\"><h1>{}</h1>{}<p><a href=\"/enter\">{}</a></p></section></main>",
        say(("Bạn chưa vào được", "You are not let in")),
        text,
        say(("Tôi có mã cài đặt hoặc khóa khẩn cấp", "I have the setup code or the emergency key"))
    );
    (status, typed("text/html; charset=utf-8", desk::document(ask.lang, say(("Đăng nhập", "Sign in")), &app.files.desk, body))).into_response()
}

fn enter_form(app: &App, ask: &Ask, status: StatusCode, note: &str) -> Response {
    let say = |both: (&'static str, &'static str)| ask.lang.pick(both);
    let note = if note.is_empty() { Html::new() } else { html!("<p class=\"banner refused\" role=\"alert\">{}</p>", note) };
    let fields = html!(
        "{}{}<div class=\"row\">{}</div>",
        note,
        desk::field(
            "key",
            say(("Mã cài đặt hoặc khóa khẩn cấp", "Setup code or emergency key")),
            "",
            say(("Chữ hoa hay thường, có gạch nối hay không đều được.", "Capitals and dashes do not matter."))
        ),
        desk::button(say(("Vào", "Come in")), true)
    );
    let body = html!(
        "<main class=\"door\"><section class=\"card\"><h1>{}</h1>{}<p class=\"sub\">{}</p></section></main>",
        say(("Vào bằng khóa", "Come in with a key")),
        desk::form("enter", fields),
        say(("Mỗi lần dùng khóa đều được ghi vào nhật ký.", "Every use of a key is written into the log."))
    );
    (status, typed("text/html; charset=utf-8", desk::document(ask.lang, say(("Vào bằng khóa", "Come in with a key")), &app.files.desk, body))).into_response()
}

// ---- handlers

fn done(result: Result<Response>) -> Response {
    result.unwrap_or_else(|e| {
        eprintln!("desk: {e:#}");
        StatusCode::INTERNAL_SERVER_ERROR.into_response()
    })
}

async fn home(State(app): State<Shared>, Extension(caller): Extension<Caller>, headers: HeaderMap) -> Response {
    let ask = Ask::new(caller, &headers, String::new(), String::new());
    done(blocking(&app, move |app| show(app, &ask)).await)
}

/// `/module` alone, for a module that has such a page.
async fn module_page(
    State(app): State<Shared>,
    Extension(caller): Extension<Caller>,
    headers: HeaderMap,
    Path(module): Path<String>,
    RawQuery(query): RawQuery,
) -> Response {
    let page = |m: &Module| m.id == module && m.desk.as_ref().is_some_and(|p| p.views.iter().any(|w| w.path.is_empty()));
    if !app.modules.iter().any(page) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mut ask = Ask::new(caller, &headers, module, String::new());
    ask.sent = Fields::parse(query.unwrap_or_default().as_bytes());
    done(blocking(&app, move |app| show(app, &ask)).await)
}

async fn view(
    State(app): State<Shared>,
    Extension(caller): Extension<Caller>,
    headers: HeaderMap,
    Path((module, path)): Path<(String, String)>,
    RawQuery(query): RawQuery,
) -> Response {
    let mut ask = Ask::new(caller, &headers, module, path);
    ask.sent = Fields::parse(query.unwrap_or_default().as_bytes());
    done(blocking(&app, move |app| show(app, &ask)).await)
}

async fn view_of(
    State(app): State<Shared>,
    Extension(caller): Extension<Caller>,
    headers: HeaderMap,
    Path((module, path, id)): Path<(String, String, String)>,
    RawQuery(query): RawQuery,
) -> Response {
    let mut ask = Ask::new(caller, &headers, module, path);
    ask.sent = Fields::parse(query.unwrap_or_default().as_bytes());
    // A number that is none finds nothing.
    ask.id = Some(id.parse().unwrap_or(-1));
    done(blocking(&app, move |app| show(app, &ask)).await)
}

async fn act(
    State(app): State<Shared>,
    Extension(caller): Extension<Caller>,
    headers: HeaderMap,
    Path((module, path)): Path<(String, String)>,
    body: Body,
) -> Response {
    let mut ask = Ask::new(caller, &headers, module, path);
    let Ok(body) = to_bytes(body, LARGEST).await else {
        let text = ask.lang.pick(("Nội dung gửi lên quá lớn.", "This is too much to send."));
        return (StatusCode::PAYLOAD_TOO_LARGE, Json(crate::json!({"refused": text}))).into_response();
    };
    ask.sent = Fields::parse(&body);
    done(blocking(&app, move |app| change(app, &ask)).await)
}

async fn enter_page(State(app): State<Shared>, Extension(caller): Extension<Caller>, headers: HeaderMap) -> Response {
    enter_form(&app, &Ask::new(caller, &headers, String::new(), String::new()), StatusCode::OK, "")
}

async fn enter(State(app): State<Shared>, Extension(caller): Extension<Caller>, headers: HeaderMap, body: Body) -> Response {
    let ask = Ask::new(caller, &headers, String::new(), String::new());
    let Ok(body) = to_bytes(body, 4096).await else { return StatusCode::PAYLOAD_TOO_LARGE.into_response() };
    done(
        blocking(&app, move |app| {
            let found = user::enter(&app.desk(), now(), Fields::parse(&body).get("key"))?;
            let Some(secret) = found else {
                let text = ask.lang.pick(("Khóa này không đúng hoặc đã hết hiệu lực.", "This key is wrong or has ended."));
                return Ok(if ask.script {
                    (StatusCode::FORBIDDEN, Json(crate::json!({"refused": text}))).into_response()
                } else {
                    enter_form(app, &ask, StatusCode::FORBIDDEN, text)
                });
            };
            let mut answer = if ask.script { Json(crate::json!({"go": "/"})).into_response() } else { go("/") };
            answer.headers_mut().insert(header::SET_COOKIE, set_cookie(&ask, &secret, None)?);
            Ok(answer)
        })
        .await,
    )
}

fn set_cookie(ask: &Ask, value: &str, lasts: Option<i64>) -> Result<HeaderValue> {
    let secure = if ask.caller.site.starts_with("https:") { "; Secure" } else { "" };
    let lasts = lasts.map(|s| format!("; Max-Age={s}")).unwrap_or_default();
    Ok(HeaderValue::from_str(&format!("{COOKIE}={value}; Path=/; HttpOnly; SameSite=Strict{secure}{lasts}"))?)
}

async fn leave(State(app): State<Shared>, Extension(caller): Extension<Caller>, headers: HeaderMap) -> Response {
    let ask = Ask::new(caller, &headers, String::new(), String::new());
    done(
        blocking(&app, move |app| {
            if let Some(s) = &ask.secret {
                user::leave(&app.desk(), s)?;
            }
            let mut answer = if ask.script { Json(crate::json!({"go": "/enter"})).into_response() } else { go("/enter") };
            answer.headers_mut().insert(header::SET_COOKIE, set_cookie(&ask, "", Some(0))?);
            Ok(answer)
        })
        .await,
    )
}

async fn language(Path(code): Path<String>) -> Response {
    let mut answer = go("/");
    let value = format!("lang={}; Path=/; Max-Age=31536000; SameSite=Lax", Lang::parse(&code).code());
    answer.headers_mut().insert(header::SET_COOKIE, HeaderValue::from_str(&value).expect("own text"));
    answer
}

pub const SCRIPT: &str = include_str!("../static/desk.js");
pub const STYLE: &str = include_str!("../static/desk.css");

async fn file(State(app): State<Shared>, Path((build, file)): Path<(String, String)>) -> Response {
    let (kind, body) = match file.as_str() {
        "desk.js" => ("text/javascript; charset=utf-8", SCRIPT),
        "desk.css" => ("text/css; charset=utf-8", STYLE),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    let keep = if build == app.files.desk { "max-age=31536000, immutable" } else { "no-store" };
    ([(header::CACHE_CONTROL, keep)], typed(kind, body.into())).into_response()
}

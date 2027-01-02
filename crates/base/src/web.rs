//! The web program: who may ask, and the addresses of the TV screens.

use crate::{Lang, MINUTE, Module, Result, SECOND, db, demo, door, net, now, screen, user::Directory, wall};
use axum::{
    Router,
    extract::{ConnectInfo, Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{Next, from_fn_with_state},
    response::{IntoResponse, Response},
    routing::get,
};
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use subtle::ConstantTimeEq;
use tokio::sync::Notify;

/// How long one picture of the data is used for every screen.
const FRESH: i64 = SECOND;

pub struct App {
    db: Mutex<Connection>,
    /// The working pages have a connection of their own: a long list or a slow answer of Windows does not stop the screens.
    desk: Mutex<Connection>,
    pub(crate) directory: Box<dyn Directory>,
    pub(crate) modules: Vec<Module>,
    /// Secret IIS sends with every request; without it the program is not behind IIS.
    pairing: Option<String>,
    boards: Mutex<HashMap<(bool, &'static str), Arc<wall::Board>>>,
    pub(crate) files: Files,
    /// Networks the administrator added, with the text they were read from.
    extra: Mutex<(String, Arc<net::Ranges>)>,
    /// When a screen was last written down as alive.
    marked: Mutex<HashMap<i64, i64>>,
    pub stop: Notify,
}

pub(crate) struct Files {
    /// Changes with every change of the page, so an open page loads itself again after an update.
    build: String,
    /// The same for the working pages.
    pub desk: String,
    script: String,
    style: String,
}

pub(crate) type Shared = Arc<App>;

fn short(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

impl App {
    /// `db` and `desk` are two connections to the same file.
    pub fn new(db: Connection, desk: Connection, modules: Vec<Module>, pairing: Option<String>, directory: Box<dyn Directory>) -> Shared {
        crate::copy::sweep(&db, crate::copy::TRIAL);
        let part = |f: fn(&wall::Part) -> &'static str| modules.iter().filter_map(|m| m.wall.as_ref()).map(f).collect::<Vec<_>>().join("\n");
        let script = format!("{}\n{}\nwall.start();\n", include_str!("../static/wall.js"), part(|p| p.script));
        let style = format!("{}\n{}", include_str!("../static/wall.css"), part(|p| p.style));
        let build = short(&format!("{script}{style}{SHELL}"));
        Arc::new(App {
            db: Mutex::new(db),
            desk: Mutex::new(desk),
            directory,
            modules,
            pairing,
            boards: Mutex::default(),
            files: Files { build, desk: short(&format!("{}{}", door::SCRIPT, door::STYLE)), script, style },
            extra: Mutex::default(),
            marked: Mutex::default(),
            stop: Notify::new(),
        })
    }

    /// A panic in another request does not make the database unusable: every write is a transaction.
    fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn desk(&self) -> MutexGuard<'_, Connection> {
        self.desk.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Reads the setting again for every request, but its text only when it has changed.
    fn networks(&self) -> Arc<net::Ranges> {
        let text = db::setting(&self.db(), "net.internal");
        let mut kept = self.extra.lock().unwrap_or_else(|e| e.into_inner());
        match text {
            Ok(t) => {
                let t = t.unwrap_or_default();
                if t != kept.0 {
                    *kept = (t.clone(), Arc::new(net::ranges(&t)));
                }
            }
            Err(e) => eprintln!("net.internal: {e:#}"),
        }
        kept.1.clone()
    }

    /// Writes down that a TV is alive, at most once a minute. Showing the wall never waits for somebody else who is writing.
    fn mark(&self, db: &Connection, at: i64, id: i64) {
        {
            let mut marked = self.marked.lock().unwrap_or_else(|e| e.into_inner());
            if marked.get(&id).is_some_and(|last| (0..MINUTE).contains(&(at - last))) {
                return;
            }
            marked.insert(id, at);
        }
        let done = db.busy_timeout(Duration::from_millis(20)).map_err(Into::into).and_then(|()| screen::seen(db, at, id));
        let back = db.busy_timeout(db::PATIENCE);
        if let Err(e) = done.and(back.map_err(Into::into)) {
            eprintln!("screen {id}: {e:#}");
        }
    }

    fn board(&self, db: &Connection, demo: bool, lang: Lang, at: i64) -> Result<Arc<wall::Board>> {
        let mut kept = self.boards.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(b) = kept.get(&(demo, lang.code())).filter(|b| (0..FRESH).contains(&(at - b.at))) {
            return Ok(b.clone());
        }
        let b = Arc::new(wall::board(db, &self.modules, lang, at)?);
        let old = kept.insert((demo, lang.code()), b.clone());
        for (page, why) in &b.faults {
            if !old.as_ref().is_some_and(|o| o.faults.iter().any(|(p, w)| p == page && w == why)) {
                eprintln!("{page}: {why}");
            }
        }
        Ok(b)
    }
}

/// The part of the base in the working pages, for tests that go through every page.
pub fn base_part() -> &'static crate::desk::Part {
    &crate::pages::DESK
}

pub fn router(app: Shared) -> Router {
    Router::new()
        .route("/tv/sw.js", get(worker))
        .route("/tv/{address}", get(page))
        .route("/tv/{address}/data", get(data))
        .route("/tv-files/{build}/{file}", get(file))
        .merge(door::router().layer(axum::middleware::from_fn(not_for_screens)))
        .layer(from_fn_with_state(app.clone(), gate))
        .route("/iisintegration", axum::routing::any(from_iis))
        .with_state(app)
}

/// No address that starts like that of a screen ever reaches a working page.
async fn not_for_screens(request: Request, next: Next) -> Response {
    if request.uri().path().starts_with("/tv") { StatusCode::NOT_FOUND.into_response() } else { next.run(request).await }
}

/// Lets only the internal network in, and only through IIS when the program was started by IIS.
async fn gate(State(app): State<Shared>, mut request: Request, next: Next) -> Response {
    let peer = request.extensions().get::<ConnectInfo<SocketAddr>>().map_or(net::NOWHERE, |c| c.0.ip());
    let ip = match &app.pairing {
        None => peer,
        Some(_) if !paired(&app, request.headers()) => return StatusCode::BAD_REQUEST.into_response(),
        Some(_) => {
            // Two headers of this name are never the work of IIS alone: nobody can tell which one it wrote.
            let mut sent = request.headers().get_all("x-forwarded-for").iter();
            match (sent.next(), sent.next()) {
                (Some(v), None) => v.to_str().ok().and_then(net::forwarded).unwrap_or(net::NOWHERE),
                _ => net::NOWHERE,
            }
        }
    };
    let wall = request.uri().path().starts_with("/tv");
    // IIS has put a handle into this process. It is closed here, whatever becomes of the request.
    let token = tokens(request.headers());
    let person = match (&app.pairing, token) {
        (Some(_), Some(token)) => blocking(&app, move |a| if wall { a.directory.close(&token).map(|()| None) } else { a.directory.person(&token).map(Some) })
            .await
            .unwrap_or_else(|e| {
                eprintln!("Windows sign-in: {e:#}");
                None
            }),
        _ => None,
    };
    let extra = blocking(&app, |a| Ok(a.networks())).await.unwrap_or_default();
    if !net::internal(ip, &extra) {
        return StatusCode::NOT_FOUND.into_response();
    }
    if request.method() != axum::http::Method::GET && request.method() != axum::http::Method::HEAD && !door::from_own_page(request.headers()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let site = site_of(&app, request.headers());
    request.extensions_mut().insert(door::Caller { person, site });
    let mut answer = next.run(request).await;
    // With "no-referrer" a browser would send "Origin: null" with our own forms.
    let (form, referrer) = if wall { ("'none'", "no-referrer") } else { ("'self'", "same-origin") };
    let policy = format!(
        "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'; worker-src 'self'; base-uri 'none'; form-action {form}; frame-ancestors 'none'"
    );
    for (name, value) in [
        (header::CONTENT_SECURITY_POLICY, policy.as_str()),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, referrer),
        (header::X_FRAME_OPTIONS, "DENY"),
    ] {
        answer.headers_mut().insert(name, value.parse().expect("header"));
    }
    answer.headers_mut().entry(header::CACHE_CONTROL).or_insert("no-store".parse().expect("header"));
    answer
}

/// How the browser wrote the address of this site.
fn site_of(app: &App, headers: &HeaderMap) -> String {
    let word = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or("");
    let scheme = if app.pairing.is_some() && word("x-forwarded-proto").eq_ignore_ascii_case("https") { "https" } else { "http" };
    format!("{scheme}://{}", word("host"))
}

/// The one token of Windows. Two of them are never the work of IIS alone, and a number that a caller made up must not close anything.
fn tokens(headers: &HeaderMap) -> Option<String> {
    let mut sent = headers.get_all("ms-aspnetcore-winauthtoken").iter();
    match (sent.next(), sent.next()) {
        (Some(one), None) => one.to_str().ok().filter(|t| !t.is_empty()).map(String::from),
        _ => None,
    }
}

fn paired(app: &App, headers: &HeaderMap) -> bool {
    let mut sent = headers.get_all("ms-aspnetcore-token").iter();
    match (&app.pairing, sent.next(), sent.next()) {
        (Some(want), Some(got), None) => bool::from(want.as_bytes().ct_eq(got.as_bytes())),
        _ => false,
    }
}

/// IIS asks the program to end with this request.
async fn from_iis(State(app): State<Shared>, headers: HeaderMap) -> StatusCode {
    if paired(&app, &headers) && headers.get("ms-aspnetcore-event").is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"shutdown")) {
        app.stop.notify_one();
        return StatusCode::ACCEPTED;
    }
    StatusCode::BAD_REQUEST
}

pub(crate) async fn blocking<T: Send + 'static>(app: &Shared, work: impl FnOnce(&App) -> Result<T> + Send + 'static) -> Result<T> {
    let app = app.clone();
    tokio::task::spawn_blocking(move || work(&app)).await?
}

const SHELL: &str = include_str!("../static/wall.html");

pub(crate) fn typed(kind: &'static str, body: String) -> Response {
    ([(header::CONTENT_TYPE, kind)], body).into_response()
}

/// The page is the same for every address, also for a wrong one: it learns from its data whether it is open.
async fn page(State(app): State<Shared>) -> Response {
    typed("text/html; charset=utf-8", SHELL.replace("{build}", &app.files.build).replace("{product}", crate::PRODUCT))
}

async fn worker() -> Response {
    typed("text/javascript; charset=utf-8", include_str!("../static/sw.js").into())
}

async fn file(State(app): State<Shared>, Path((build, file)): Path<(String, String)>) -> Response {
    let (kind, body) = match file.as_str() {
        "wall.js" => ("text/javascript; charset=utf-8", &app.files.script),
        "wall.css" => ("text/css; charset=utf-8", &app.files.style),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    // An address of another version gets today's file, but nobody keeps it.
    let keep = if build == app.files.build { "max-age=31536000, immutable" } else { "no-store" };
    ([(header::CACHE_CONTROL, keep)], typed(kind, body.clone())).into_response()
}

async fn data(State(app): State<Shared>, Path(address): Path<String>, Query(sent): Query<HashMap<String, String>>) -> Response {
    let asked = tokio::time::Instant::now();
    let found = blocking(&app, move |app| {
        let (db, at) = (app.db(), now());
        let Some(screen) = screen::find(&db, &address)? else { return Ok(None) };
        let demo = demo::open(&db)?;
        let board = app.board(demo.as_ref().unwrap_or(&db), demo.is_some(), screen.lang, at)?;
        app.mark(&db, at, screen.id);
        let mut body = board.for_screen(&app.modules, &screen, at, &app.files.build, sent.get("have").map_or("", String::as_str));
        body["demo"] = demo.is_some().into();
        Ok(Some(body))
    })
    .await;
    match found {
        Ok(Some(body)) => axum::Json(body).into_response(),
        Ok(None) => {
            // The same time for a withdrawn and for an unknown address, and no queue: a TV that was closed must hear it at
            // once, whatever others are asking. Nobody finds one of 2^60 addresses by trying.
            tokio::time::sleep_until(asked + Duration::from_millis(250)).await;
            (StatusCode::GONE, axum::Json(crate::json!({"closed": true}))).into_response()
        }
        Err(e) => {
            eprintln!("wall data: {e:#}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

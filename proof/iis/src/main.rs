//! Proof for docs/ARCHITECTURE.md: a program that is not .NET runs behind IIS through the ASP.NET Core Module
//! (out of process), knows the Windows user and the groups, streams, refuses callers that go around IIS and stops cleanly.
use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    middleware::{Next, from_fn_with_state},
    response::{IntoResponse, Response, sse::{Event, Sse}},
    routing::{any, get, post},
};
use std::{convert::Infallible, env, io::Write, sync::Arc, time::Duration};
use tokio::sync::Notify;
use tokio_stream::{Stream, StreamExt, wrappers::IntervalStream};

struct Shared {
    pairing: String,
    stop: Notify,
}

fn log(text: &str) {
    let name = env::var("PROOF_LOG").unwrap_or_else(|_| "proof.log".into());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(name) {
        let _ = writeln!(f, "{} {text}", std::process::id());
    }
}

/// Only IIS knows the pairing token it gave this process at the start.
async fn only_from_iis(State(shared): State<Arc<Shared>>, request: Request, next: Next) -> Response {
    let given = request.headers().get("ms-aspnetcore-token").and_then(|v| v.to_str().ok());
    if given != Some(&shared.pairing) {
        return (StatusCode::BAD_REQUEST, "not from IIS").into_response();
    }
    next.run(request).await
}

async fn who(headers: HeaderMap) -> String {
    let handles: Vec<_> = headers.get_all("ms-aspnetcore-winauthtoken").iter().collect();
    match handles[..] {
        [] => "user=none".into(),
        [one] => user::read(one.to_str().unwrap_or("")).unwrap_or_else(|e| format!("error={e}")),
        _ => "error=two tokens".into(),
    }
}

async fn ticks() -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let ticks = IntervalStream::new(tokio::time::interval(Duration::from_secs(1)));
    Sse::new(ticks.map(|_| Ok(Event::default().data("tick"))))
}

/// The module asks for the end with this request, then waits for shutdownTimeLimit.
async fn from_module(State(shared): State<Arc<Shared>>, headers: HeaderMap) -> StatusCode {
    if headers.get("ms-aspnetcore-event").is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"shutdown")) {
        log("asked to stop");
        shared.stop.notify_one();
        return StatusCode::ACCEPTED;
    }
    StatusCode::BAD_REQUEST
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let shared = Arc::new(Shared { pairing: env::var("ASPNETCORE_TOKEN")?, stop: Notify::new() });
    let routes = Router::new()
        .route("/who", get(who))
        .route("/slow", get(|| async { tokio::time::sleep(Duration::from_secs(3)).await; "slow done" }))
        .route("/ticks", get(ticks))
        .route("/size", post(|body: axum::body::Bytes| async move { body.len().to_string() }).layer(axum::extract::DefaultBodyLimit::disable()))
        .route("/iisintegration", any(from_module))
        .layer(from_fn_with_state(shared.clone(), only_from_iis))
        .with_state(shared.clone());
    let listener = tokio::net::TcpListener::bind(format!("127.0.0.1:{}", env::var("ASPNETCORE_PORT")?)).await?;
    log("started");
    let ended = async move { shared.stop.notified().await };
    tokio::select! {
        done = axum::serve(listener, routes).with_graceful_shutdown(ended) => done?,
        () = tokio::time::sleep(Duration::from_secs(3600)) => {}
    }
    log("stopped cleanly");
    Ok(())
}

#[cfg(not(windows))]
mod user {
    pub fn read(_: &str) -> Result<String, String> { Err("only on Windows".into()) }
}

#[cfg(windows)]
mod user {
    use std::ptr::null_mut;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE},
        Security::{GetTokenInformation, LookupAccountSidW, PSID, TOKEN_GROUPS, TOKEN_USER, TokenGroups, TokenUser},
    };

    /// The module has put a handle to the token of the user into this process; this process must close it.
    struct Token(HANDLE);
    impl Drop for Token {
        fn drop(&mut self) { unsafe { CloseHandle(self.0) }; }
    }

    pub fn read(hex: &str) -> Result<String, String> {
        let number = usize::from_str_radix(hex.trim_start_matches("0x"), 16).map_err(|e| e.to_string())?;
        let token = Token(number as HANDLE);
        let user = information(&token, TokenUser)?;
        let groups = information(&token, TokenGroups)?;
        // SAFETY: Windows filled the aligned buffers with these structures; the SIDs point into them.
        let (name, count) = unsafe {
            (account((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid), (*groups.as_ptr().cast::<TOKEN_GROUPS>()).GroupCount)
        };
        Ok(format!("user={} groups={count}", name?))
    }

    fn information(token: &Token, class: i32) -> Result<Vec<u64>, String> {
        let mut size = 0;
        unsafe { GetTokenInformation(token.0, class, null_mut(), 0, &mut size) };
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let done = unsafe { GetTokenInformation(token.0, class, buffer.as_mut_ptr().cast(), size, &mut size) };
        if done == 0 || buffer.is_empty() { Err(std::io::Error::last_os_error().to_string()) } else { Ok(buffer) }
    }

    fn account(sid: PSID) -> Result<String, String> {
        let (mut name, mut domain) = ([0u16; 256], [0u16; 256]);
        let (mut a, mut b, mut kind) = (256u32, 256u32, 0i32);
        let done = unsafe { LookupAccountSidW(std::ptr::null(), sid, name.as_mut_ptr(), &mut a, domain.as_mut_ptr(), &mut b, &mut kind) };
        if done == 0 { return Err(std::io::Error::last_os_error().to_string()) }
        Ok(format!("{}\\{}", String::from_utf16_lossy(&domain[..b as usize]), String::from_utf16_lossy(&name[..a as usize])))
    }
}

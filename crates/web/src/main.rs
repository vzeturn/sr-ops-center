//! The web program. IIS starts it and hands it a port and a secret; started by hand it listens on 127.0.0.1:3274.

#[cfg(windows)]
mod windows;

use base::{Result, db, place, user::Directory, web};
use std::{env, net::SocketAddr};

/// The list of modules; this and the same list in the service are the only places that name them.
fn modules() -> Vec<base::Module> {
    vec![
        monitor::MODULE,
        plan::MODULE,
        probe::MODULE,
        incidents::MODULE,
        alert::MODULE,
        connect::MODULE,
        history::MODULE,
        ::watch::MODULE,
        register::MODULE,
        risk::MODULE,
        review::MODULE,
        setup::MODULE,
    ]
}

#[cfg(windows)]
fn directory() -> Box<dyn Directory> {
    Box::new(windows::Windows)
}

/// On another system only the keys open the working pages.
#[cfg(not(windows))]
fn directory() -> Box<dyn Directory> {
    Box::new(base::user::Nobody)
}

#[tokio::main]
async fn main() -> Result<()> {
    let folder = place::folder();
    std::fs::create_dir_all(&folder)?;
    if cfg!(windows) && env::var_os("ASPNETCORE_TOKEN").is_some() {
        place::log_to(&folder, "web")?;
    }
    let path = folder.join("sr-ops-center.db");
    let mut file = db::open(&path)?;
    db::migrate(&mut file, &modules())?;
    let pairing = env::var("ASPNETCORE_TOKEN").ok().filter(|t| !t.is_empty());
    let port = env::var("ASPNETCORE_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(3274);
    let app = web::App::new(file, db::open(&path)?, modules(), pairing, directory());
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port))).await?;
    println!("listening on {}", listener.local_addr()?);
    let ended = app.clone();
    axum::serve(listener, web::router(app).into_make_service_with_connect_info::<SocketAddr>())
        .with_graceful_shutdown(async move {
            tokio::select! { () = ended.stop.notified() => {} _ = tokio::signal::ctrl_c() => {} }
        })
        .await?;
    Ok(())
}

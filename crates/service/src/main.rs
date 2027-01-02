//! The service: everything that must go on while nobody looks. Also the commands an administrator can use on the server.

use base::{Lang, Result, bail, copy, db, job, now, place, screen, user};
use std::{env, path::Path, sync::Arc};
use tokio::sync::watch;

#[cfg(windows)]
mod windows;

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

const HELP: &str = "sr-ops-service run                                 works until Ctrl+C
sr-ops-service screen add NAME [en|vi] [SECONDS]   makes a TV screen and shows its address once
sr-ops-service screen withdraw NUMBER              closes the address of a screen
sr-ops-service screen list
sr-ops-service old FILE [go]                       takes over the data of kuma-dash or grc-dashboard; without the word go it only looks
sr-ops-service copy                                makes a copy of the data now
sr-ops-service back FILE                           goes back to a copy; the data of now is copied first
sr-ops-service setup-code                          makes the code that opens the setup
sr-ops-service emergency-key                       makes a new emergency key; the old one ends at once";

fn data(folder: &Path) -> Result<base::rusqlite::Connection> {
    std::fs::create_dir_all(folder)?;
    let mut file = db::open(&folder.join("sr-ops-center.db"))?;
    db::migrate(&mut file, &modules())?;
    Ok(file)
}

/// Everything the service does, until it is told to stop.
fn work(stop: watch::Receiver<bool>) -> Result<()> {
    let folder = place::folder();
    drop(data(&folder)?);
    let path = folder.join("sr-ops-center.db");
    tokio::runtime::Runtime::new()?.block_on(async {
        let beside = tokio::spawn(demo::run(path.clone(), stop.clone()));
        let ended = job::run_all(path, Arc::new(modules()), stop).await;
        beside.abort();
        ended
    })
}

fn main() -> Result<()> {
    let words: Vec<String> = env::args().skip(1).collect();
    #[cfg(windows)]
    if words == ["service"] {
        place::log_to(&place::folder(), "service")?;
        return windows::serve(work);
    }
    if words == ["run"] {
        let (tell, stop) = watch::channel(false);
        std::thread::spawn(move || {
            let wait = tokio::runtime::Builder::new_current_thread().enable_all().build();
            if wait.is_ok_and(|w| w.block_on(tokio::signal::ctrl_c()).is_ok()) {
                let _ = tell.send(true);
            }
        });
        return work(stop);
    }
    if words.first().is_some_and(|w| w == "old") && !place::folder().join("sr-ops-center.db").is_file() {
        bail!("there is no data of SR Ops Center in {} yet. Install it first", place::folder().display());
    }
    // Before anything reads the data: they may be damaged.
    if let ["back", path] = words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        let at = place::folder().join("sr-ops-center.db");
        let (before, carried) = base::back::back_at(&at, &modules(), Path::new(path), now())?;
        println!("The data is that of {path} again.\nWhat was there before: {}\nNow restart the service: Restart-Service SROpsCenter", before.display());
        if !carried {
            println!("The data of before could not be read: rights, keys and screens are those of the copy. Check them");
        }
        return Ok(());
    }
    let mut file = data(&place::folder())?;
    match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["screen", "add", name, ref more @ ..] => {
            let seconds = more.get(1).map_or(Ok(20), |s| s.parse())?;
            let (id, address) = screen::create(
                &file,
                now(),
                "server console",
                &screen::Wish { name, lang: Lang::parse(more.first().unwrap_or(&"en")), pages: &[], pin: None, seconds },
            )?;
            println!("screen {id}: /tv/{address}");
            Ok(())
        }
        ["screen", "withdraw", id] => screen::withdraw(&file, now(), "server console", id.parse()?),
        ["screen", "list"] => {
            let mut all = file.prepare("SELECT id,name,CASE WHEN withdrawn IS NULL THEN 'open' ELSE 'withdrawn' END FROM base_screen ORDER BY id")?;
            for row in all.query_map([], |r| Ok(format!("{}  {}  {}", r.get::<_, i64>(0)?, r.get::<_, String>(2)?, r.get::<_, String>(1)?)))? {
                println!("{}", row?);
            }
            Ok(())
        }
        ["old", path, ref go @ ..] if matches!(go, [] | ["go"]) => {
            print!("{}", base::old::take(&mut file, &modules(), Path::new(path), &place::folder(), now(), !go.is_empty())?);
            Ok(())
        }
        ["copy"] => {
            println!("{}", copy::make(&file, &place::folder().join("copies"), now())?.display());
            Ok(())
        }
        // Whoever can write the data on the server may always come in: nobody is locked out for good.
        ["setup-code"] => {
            println!("{}", user::setup_code(&file, now(), "server console")?);
            Ok(())
        }
        ["emergency-key"] => {
            // In one step: a renewal in the browser cannot come in between.
            let tx = file.transaction_with_behavior(base::rusqlite::TransactionBehavior::Immediate)?;
            let key = user::emergency_key(&tx, now(), "server console")?;
            user::prove_emergency(&tx, now(), &key)?;
            tx.commit()?;
            println!("{key}");
            Ok(())
        }
        _ => bail!("{HELP}"),
    }
}

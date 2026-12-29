//! The service: everything that must go on while nobody looks. Also the commands an administrator can use on the server.

use base::{Lang, Result, bail, db, job, now, screen, user};
use std::{env, path::PathBuf, sync::Arc};

fn modules() -> Vec<base::Module> {
    vec![monitor::MODULE, incidents::MODULE, risk::MODULE]
}

const HELP: &str = "sr-ops-service run
sr-ops-service screen add NAME [vi|en] [SECONDS]   makes a TV screen and shows its address once
sr-ops-service screen withdraw NUMBER              closes the address of a screen
sr-ops-service screen list
sr-ops-service setup-code                          makes the code that opens the setup
sr-ops-service emergency-key                       makes a new emergency key; the old one ends at once";

#[tokio::main]
async fn main() -> Result<()> {
    let folder = PathBuf::from(env::var("SR_OPS_DATA").unwrap_or_else(|_| "data".into()));
    std::fs::create_dir_all(&folder)?;
    let path = folder.join("sr-ops-center.db");
    let mut file = db::open(&path)?;
    db::migrate(&mut file, &modules())?;
    let words: Vec<String> = env::args().skip(1).collect();
    match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["run"] => {
            drop(file);
            let (tell, stop) = tokio::sync::watch::channel(false);
            tokio::spawn(async move {
                let _ = tokio::signal::ctrl_c().await;
                let _ = tell.send(true);
            });
            job::run_all(path, Arc::new(modules()), stop).await
        }
        ["screen", "add", name, ref more @ ..] => {
            let seconds = more.get(1).map_or(Ok(20), |s| s.parse())?;
            let (id, address) = screen::create(
                &file,
                now(),
                "server console",
                &screen::Wish { name, lang: Lang::parse(more.first().unwrap_or(&"vi")), pages: &[], pin: None, seconds },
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
        // Whoever can write the data on the server may always come in: nobody is locked out for good.
        ["setup-code"] => {
            println!("{}", user::setup_code(&file, now(), "server console")?);
            Ok(())
        }
        ["emergency-key"] => {
            let key = user::emergency_key(&file, now(), "server console")?;
            user::prove_emergency(&file, now(), &key)?;
            println!("{key}");
            Ok(())
        }
        _ => bail!("{HELP}"),
    }
}

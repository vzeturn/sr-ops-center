//! Made-up people who take turns, for the demonstration.

use crate::duty::{Roster, Rota, save_person, save_rota, save_swap, who};
use base::{DAY, Result, rusqlite::Connection, text};

/// Three people in a weekly rotation and one exception in a few days.
pub fn pretend(db: &mut Connection, now: i64) -> Result<()> {
    let tx = db.transaction()?;
    let mut people = Vec::new();
    for (name, note) in [("Ann Weber", "Mạng và máy chủ · Network and servers"), ("Bình Lê", "Camera"), ("Chi Phạm", "")] {
        people.push(save_person(&tx, now, "demo", None, name, "", note)?);
    }
    let rota = Rota { name: "IT".into(), people: people[..2].to_vec(), first: text::day(now - 10 * DAY), ..Rota::default() };
    save_rota(&tx, now, "demo", None, &rota)?;
    let (from, until) = (now + 9 * DAY, now + 10 * DAY);
    if let Some(on) = who(&Roster::load(&tx)?, from).first() {
        save_swap(&tx, now, "demo", people[2], *on, from, until, "Nghỉ phép · Leave")?;
    }
    tx.commit()?;
    Ok(())
}

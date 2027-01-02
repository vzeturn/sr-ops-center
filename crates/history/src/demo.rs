//! For the demo: a believable month before the readings that are there now.

use crate::{add, store};
use base::{DAY, HOUR, Result, rusqlite::Connection};

const MADE_DAYS: i64 = 30;

/// What it was `age` days ago; `n` makes one part differ from the next.
fn before(measure: &str, now: f64, age: f64, n: u64) -> f64 {
    let rate = (n % 7) as f64;
    let wave = (age * std::f64::consts::TAU + n as f64).sin() + 0.4 * (age * 1.7 + n as f64).sin();
    match measure {
        // Used up steadily; further back than a full one it was the one before, nearly empty.
        "supply" => {
            let v = now + (0.3 + 0.25 * rate) * age;
            if v > 100.0 { (v - 95.0).clamp(0.0, 100.0) } else { v }
        }
        "disk" => (now - (0.08 + 0.07 * rate) * age).max(1.0),
        "runtime" => now + 0.04 * rate * age,
        "battery" => now,
        "clients" => (now * (1.0 + 0.3 * wave)).max(0.0).round(),
        _ => (now * (1.0 + 0.12 * wave)).clamp(0.0, 100.0),
    }
}

pub fn pretend(db: &mut Connection, now: i64) -> Result<()> {
    let tx = db.transaction()?;
    for (n, f) in (0_u64..).zip(connect::figures(&tx, now)?) {
        store(&tx, &f)?;
        // The speed of a port does not move, and there are very many.
        if f.measure == "speed" {
            continue;
        }
        let id: i64 = tx.query_row(
            "SELECT id FROM history_part WHERE link=?1 AND key=?2 AND measure=?3 AND part=?4",
            base::rusqlite::params![f.link, f.key, f.measure, f.part],
            |r| r.get(0),
        )?;
        let past = |at: i64| before(f.measure, f.value, (now - at) as f64 / DAY as f64, n);
        let today = now - now.rem_euclid(DAY);
        for day in (1..=MADE_DAYS).rev() {
            let at = today - day * DAY;
            add(&tx, "history_day", id, at, past(at + DAY / 2))?;
        }
        let this = now - now.rem_euclid(HOUR);
        for hour in (1..=7 * 24).rev() {
            let at = this - hour * HOUR;
            add(&tx, "history_hour", id, at, past(at))?;
        }
    }
    Ok(tx.commit()?)
}

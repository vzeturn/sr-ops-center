use crate::{MODULE, Outcome, forecast, keep, store};
use base::{DAY, HOUR, MINUTE, db, rusqlite::Connection};
use connect::Figure;

fn data() -> Connection {
    let mut c = Connection::open_in_memory().unwrap();
    db::migrate(&mut c, &[monitor::MODULE, connect::MODULE, MODULE]).unwrap();
    c
}

fn toner(at: i64, value: f64) -> Figure {
    let word = |s: &str| s.to_string();
    Figure {
        thing: 1,
        link: 1,
        key: word("p"),
        device: word("Printer"),
        address: word("192.0.2.9"),
        measure: "supply",
        part: word("Black"),
        value,
        unit: "%",
        at,
    }
}

fn row(c: &Connection, table: &str) -> (i64, i64, f64, f64, f64, f64) {
    c.query_row(&format!("SELECT COUNT(*),SUM(n),MIN(least),AVG(mean),MAX(most),MAX(last) FROM {table}"), [], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
    })
    .unwrap()
}

#[test]
fn a_new_toner_begins_a_new_line() {
    // Used by 4 % a day down to 12 %, then a new one used by 2 % a day.
    let old = (0..10).map(|d| (d, 48.0 - 4.0 * d as f64));
    let new = (10..17).map(|d| (d, 100.0 - 2.0 * (d - 10) as f64));
    let all: Vec<(i64, f64)> = old.chain(new).collect();
    let told = forecast(&all, false, 0.0, 16);
    assert_eq!(told.per_day, Some(-2.0));
    assert_eq!(told.outcome, Outcome::On { day: 60, sure: false });
}

#[test]
fn too_little_or_no_direction_gives_no_date() {
    let four: Vec<(i64, f64)> = (0..4).map(|d| (d, 80.0 - 5.0 * d as f64)).collect();
    assert_eq!(forecast(&four, false, 0.0, 3).outcome, Outcome::TooFew);
    let flat: Vec<(i64, f64)> = (0..20).map(|d| (d, 60.0 + (d % 2) as f64)).collect();
    assert_eq!(forecast(&flat, true, 90.0, 19).outcome, Outcome::NoDirection);
    let slow: Vec<(i64, f64)> = (0..20).map(|d| (d, 10.0 + 0.1 * d as f64)).collect();
    assert_eq!(forecast(&slow, true, 90.0, 19).outcome, Outcome::TooFar);
}

#[test]
fn hours_become_days_and_the_old_ones_go() {
    let mut c = data();
    let start = 1000 * DAY;
    for (after, value) in [(0, 50.0), (10 * MINUTE, 40.0), (HOUR, 30.0)] {
        store(&c, &toner(start + after, value)).unwrap();
    }
    assert_eq!(row(&c, "history_hour").0, 2);
    assert_eq!(row(&c, "history_day"), (1, 3, 30.0, 40.0, 50.0, 30.0));
    keep(&mut c, start + 15 * DAY).unwrap();
    assert_eq!(c.query_row("SELECT COUNT(*) FROM history_hour", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    assert_eq!(row(&c, "history_day").1, 3);
    keep(&mut c, start + 4 * 365 * DAY).unwrap();
    let left: i64 = c.query_row("SELECT (SELECT COUNT(*) FROM history_day)+(SELECT COUNT(*) FROM history_part)", [], |r| r.get(0)).unwrap();
    assert_eq!(left, 0);
}

#[test]
fn the_same_reading_counts_once_and_old_or_silent_devices_none() {
    let mut c = data();
    let now = 1000 * DAY;
    c.execute_batch(&format!(
        "INSERT INTO connect_link(id,kind,name,address,config,ran,created) VALUES(1,'snmp3','a','192.0.2.0/24',x'',{now},0);
         INSERT INTO connect_thing(link,key,name,kind,model,address,version,place,state,since,newer,detail,detailed) VALUES
           (1,'p','Printer','printer','','192.0.2.9','','','on',0,0,'{{\"supplies\":[{{\"name\":\"Black\",\"percent\":40}}]}}',{now}),
           (1,'q','Gone','printer','','192.0.2.10','','','off',0,0,'{{\"supplies\":[{{\"name\":\"Black\",\"percent\":9}}]}}',{now});"
    ))
    .unwrap();
    keep(&mut c, now).unwrap();
    keep(&mut c, now + 5 * MINUTE).unwrap();
    assert_eq!(row(&c, "history_hour"), (1, 1, 40.0, 40.0, 40.0, 40.0));
    // Long after the last reading nothing more is written.
    c.execute("UPDATE connect_thing SET detailed=detailed+1", []).unwrap();
    keep(&mut c, now + 2 * HOUR).unwrap();
    assert_eq!(row(&c, "history_day").1, 1);
}

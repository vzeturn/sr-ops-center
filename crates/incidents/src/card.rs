//! What the map says about an incident: its title, what it means, why, and what to do now.
//!
//! People write the last three as notes that begin with "Impact:", "Cause:" or "Steps:" (steps parted by ";"). The newest one counts.

use base::{Result, Value, rusqlite::Connection, serde_json::from_str};

#[derive(Default)]
pub struct Card {
    pub impact: String,
    pub cause: String,
    pub steps: Vec<String>,
}

/// An open incident that is about devices but is not a fault of the monitoring.
pub struct Open {
    pub id: i64,
    pub title: String,
    pub taken_by: Option<String>,
    /// 1 is the worst, 4 the least.
    pub level: i64,
    pub began: i64,
    /// Never empty.
    pub devices: Vec<i64>,
}

fn said(text: &str, key: &str) -> String {
    from_str::<Value>(text).ok().and_then(|all| all[key][1].as_str().map(str::to_owned)).unwrap_or_default()
}

pub fn card(db: &Connection, incident: i64) -> Result<Card> {
    let mut card = Card::default();
    let first: String = db.query_row("SELECT said FROM incidents_case WHERE id=?1", [incident], |r| r.get(0))?;
    card.steps.extend(Some(said(&first, "first")).filter(|s| !s.is_empty()));
    let mut notes = db.prepare_cached("SELECT text FROM incidents_note WHERE incident=?1 AND kind='note' ORDER BY at,id")?;
    for text in notes.query_map([incident], |r| r.get::<_, String>(0))? {
        let text: String = text?;
        let Some((word, rest)) = text.split_once(':') else { continue };
        let rest = rest.trim();
        match word.trim().to_ascii_lowercase().as_str() {
            _ if rest.is_empty() => {}
            "impact" => card.impact = rest.into(),
            "cause" => card.cause = rest.into(),
            "steps" => card.steps = rest.split([';', '\n']).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect(),
            _ => {}
        }
    }
    Ok(card)
}

pub fn open(db: &Connection) -> Result<Vec<Open>> {
    let mut found = db.prepare_cached(
        "SELECT k.id,k.title,k.said,k.taken_by,MIN(k.severity+k.low,4),k.began,d.asset FROM incidents_case k JOIN incidents_device d ON d.incident=k.id
         WHERE k.ended IS NULL AND k.joined IS NULL AND COALESCE(k.ref,'') NOT LIKE 'fault:%' ORDER BY k.id,d.asset",
    )?;
    let mut all: Vec<Open> = vec![];
    let mut rows = found.query([])?;
    while let Some(r) = rows.next()? {
        let (id, asset): (i64, i64) = (r.get(0)?, r.get(6)?);
        if let Some(last) = all.last_mut().filter(|o| o.id == id) {
            last.devices.push(asset);
            continue;
        }
        let mut title: String = r.get(1)?;
        if title.is_empty() {
            title = said(&r.get::<_, String>(2)?, "what");
        }
        all.push(Open { id, title, taken_by: r.get(3)?, level: r.get(4)?, began: r.get(5)?, devices: vec![asset] });
    }
    Ok(all)
}

/// When the newest incident that is over ended.
pub fn last_end(db: &Connection) -> Result<Option<i64>> {
    Ok(db.query_row("SELECT MAX(ended) FROM incidents_case", [], |r| r.get(0))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_fill_the_card_and_faults_stay_out() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE incidents_case(id INTEGER PRIMARY KEY,ref TEXT,title TEXT,said TEXT,taken_by TEXT,severity INT,low INT,began INT,ended INT,joined TEXT);
             CREATE TABLE incidents_device(incident INT,asset INT);
             CREATE TABLE incidents_note(id INTEGER PRIMARY KEY,incident INT,at INT,kind TEXT,text TEXT);
             INSERT INTO incidents_case VALUES(1,NULL,'Out of toner','',NULL,3,1,5,NULL,NULL),(2,'fault:9','','',NULL,1,0,5,NULL,NULL),(3,NULL,'Over','',NULL,1,0,5,9,NULL),
               (4,'probe:1','','{\"what\":[\"a\",\"Page does not open\"],\"first\":[\"b\",\"Restart the service\"]}',NULL,1,0,5,NULL,NULL);
             INSERT INTO incidents_device VALUES(1,7),(1,8),(2,7),(3,7),(4,6);
             INSERT INTO incidents_note VALUES(1,1,1,'note','Steps: old'),(2,1,2,'note','Steps: Take toner; Fit it;'),(3,1,2,'note','Cause: Empty'),(4,1,2,'note','Seen at 10:30 by me');",
        )
        .unwrap();
        let all = open(&db).unwrap();
        assert_eq!(
            all.iter().map(|o| (o.id, o.title.as_str(), o.devices.clone())).collect::<Vec<_>>(),
            [(1, "Out of toner", vec![7, 8]), (4, "Page does not open", vec![6])]
        );
        let c = card(&db, 1).unwrap();
        assert_eq!((c.impact.as_str(), c.cause.as_str(), c.steps.join("|").as_str()), ("", "Empty", "Take toner|Fit it"));
        assert_eq!(card(&db, 4).unwrap().steps, ["Restart the service"]);
    }
}

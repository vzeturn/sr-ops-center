//! The incidents of kuma-dash. There every device had one of its own.

use crate::{HIGH, NORMAL, URGENT};
use base::{
    Result, SECOND,
    old::{self, Count, Old, Seen},
    rusqlite::{Connection, OptionalExtension, params},
};

pub const KUMA: Old = Old { product: "kuma-dash", tables: &["incidents", "snow"], take };

const CHANGED: &str = "both programs have it, but they say different things, or it is of another old file. Compare them by hand";

struct Was {
    id: i64,
    name: String,
    area: String,
    severity: String,
    began: i64,
    acked: Option<i64>,
    by: String,
    owner: String,
    ticket: String,
    note: String,
    ended: Option<i64>,
    guessed: bool,
}

fn take(db: &Connection, old: &Connection, now: i64) -> Result<Vec<Count>> {
    let mut cases = Count::of("incidents", old, "incidents")?;
    let mut tickets = Count::of("ServiceNow tickets", old, "snow")?;
    let all: Vec<Was> = old
        .prepare(
            "SELECT i.id,i.name,i.area,i.severity,i.started,i.acked,COALESCE(i.acked_by,''),i.owner,
               CASE WHEN TRIM(i.ticket)='' THEN COALESCE(s.number,'') ELSE i.ticket END,i.note,i.resolved,i.estimated
             FROM incidents i LEFT JOIN snow s ON s.incident_id=i.id ORDER BY i.id",
        )?
        .query_map([], |r| {
            Ok(Was {
                id: r.get(0)?,
                name: r.get(1)?,
                area: r.get(2)?,
                severity: r.get(3)?,
                began: r.get::<_, i64>(4)? * SECOND,
                acked: r.get::<_, Option<i64>>(5)?.map(|t| t * SECOND),
                by: r.get(6)?,
                owner: r.get(7)?,
                ticket: r.get(8)?,
                note: r.get(9)?,
                ended: r.get::<_, Option<i64>>(10)?.map(|t| t * SECOND),
                guessed: r.get(11)?,
            })
        })?
        .collect::<base::rusqlite::Result<_>>()?;
    let numbers: std::collections::HashSet<i64> =
        old.prepare("SELECT incident_id FROM snow")?.query_map([], |r| r.get(0))?.collect::<base::rusqlite::Result<_>>()?;
    for w in &all {
        let ticket = numbers.contains(&w.id) as i64;
        let severity = match w.severity.trim() {
            "P1" => URGENT,
            "P2" => HIGH,
            _ => NORMAL,
        };
        let low = w.severity.trim() == "P4";
        // Who took it; an old incident may name only the person it was given to.
        let (by, owner) = (w.by.trim(), w.owner.trim());
        let who = if by.is_empty() { owner } else { by };
        let (key, ended) = (w.id.to_string(), w.ended.map(|t| t.max(w.began)));
        let moment = |t: Option<i64>| t.map_or(String::new(), |t| t.to_string());
        let (began, taken, over) = (w.began.to_string(), moment(w.acked), moment(ended));
        let content = [&w.name, &w.area, &w.severity, &began, &taken, &w.by, &w.owner, &w.ticket, &w.note, &over].map(String::as_str);
        let person = if who.is_empty() { "?" } else { who };
        let id = match old::seen(db, KUMA.product, "incidents", &key, &content)? {
            Seen::Same(_) => {
                cases.known += 1;
                tickets.known += ticket;
                continue;
            }
            // It went on in the old program. What is still open here is filled in, nothing that was written here is replaced.
            Seen::Changed(id) => (db.execute(
                "UPDATE incidents_case SET ended=COALESCE(ended,?3),ended_by=CASE WHEN ended IS NULL AND ?3 IS NOT NULL THEN 'kuma-dash' ELSE ended_by END,
                   taken=COALESCE(taken,?4),taken_by=CASE WHEN taken IS NULL AND ?4 IS NOT NULL THEN ?5 ELSE taken_by END,ticket=CASE WHEN ticket='' THEN ?6 ELSE ticket END,
                   low=CASE WHEN level_by IS NULL THEN ?9 ELSE low END,guessed=?10
                 WHERE id=?1 AND began=?2 AND title=?7 AND (severity=?8 OR level_by IS NOT NULL) AND (ended IS NULL OR ended=?3) AND (ticket='' OR ?6='' OR ticket=?6)",
                params![id, w.began, ended, w.acked, person, w.ticket.trim(), w.name, severity, low, w.guessed],
            )? > 0)
                .then_some(id),
            Seen::New => {
                let added = db.execute(
                    "INSERT OR IGNORE INTO incidents_case(ref,place,severity,began,taken,taken_by,ended,title,ticket,opened_by,ended_by,low,guessed)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,'kuma-dash',CASE WHEN ?7 IS NOT NULL THEN 'kuma-dash' END,?10,?11)",
                    params![format!("kuma-dash:{key}"), w.area, severity, w.began, w.acked, w.acked.map(|_| person), ended, w.name, w.ticket.trim(), low, w.guessed],
                )?;
                (added > 0).then(|| db.last_insert_rowid())
            }
        };
        let Some(id) = id else {
            cases.leave_one(&format!("{} ({key})", w.name), CHANGED);
            tickets.leave(ticket, "their incident is not the same in both programs");
            continue;
        };
        old::note(db, KUMA.product, "incidents", &key, &content, id, now)?;
        cases.taken += 1;
        tickets.taken += ticket;
        let at = w.acked.unwrap_or(w.began);
        let write = |at: i64, text: &str| {
            db.execute(
                "INSERT INTO incidents_note(incident,at,who,kind,text) SELECT ?1,?2,?3,'note',?4 WHERE NOT EXISTS(SELECT 1 FROM incidents_note WHERE incident=?1 AND text=?4)",
                params![id, at, if who.is_empty() { "kuma-dash" } else { who }, text],
            )
        };
        if !owner.is_empty() && owner != who {
            write(at, &format!("Người phụ trách / in charge: {owner}"))?;
        }
        if !w.note.trim().is_empty() {
            write(at, w.note.trim())?;
        }
        if let (true, Some(t)) = (w.guessed, w.ended) {
            write(t, "Giờ kết thúc là ước lượng / the end is an estimate")?;
        }
        let device: Vec<i64> = db
            .prepare_cached("SELECT id FROM base_asset WHERE removed IS NULL AND name=?1 COLLATE NOCASE LIMIT 2")?
            .query_map([&w.name], |r| r.get(0))?
            .collect::<base::rusqlite::Result<_>>()?;
        if let [one] = device[..] {
            db.execute("INSERT OR IGNORE INTO incidents_device(incident,asset) VALUES(?1,?2)", [id, one])?;
        }
    }
    let lost = tickets.there - tickets.taken - tickets.known - tickets.left.iter().map(|l| l.n).sum::<i64>();
    tickets.leave(lost, "their incident is no longer in the old data");
    let open: Option<i64> =
        db.query_row("SELECT COUNT(*) FROM incidents_case WHERE ref LIKE 'kuma-dash:%' AND ended IS NULL AND began<=?1", [now], |r| r.get(0)).optional()?;
    let open = Count { what: "  of them still open", there: open.unwrap_or(0), known: open.unwrap_or(0), ..Count::default() };
    Ok(vec![cases, open, tickets])
}

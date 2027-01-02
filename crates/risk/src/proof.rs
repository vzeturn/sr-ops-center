//! A restore test that names a control is proof of that control. The register writes the event "control.proof"; this job reads it.

use base::{
    Result, db, job,
    rusqlite::{Connection, OptionalExtension},
    text,
};

/// The most the evidence of a control can hold, as on its form.
const MOST: usize = 4000;
/// How the lines of the register begin. Only such lines are ever dropped to make room, never what a person wrote.
const OWN: &str = "Thử khôi phục ";

/// A result other than success is kept as evidence and does not move the day. A code that no control has is only told in the log.
pub(crate) fn tick(db: &mut Connection, now: i64) -> Result<()> {
    job::events(db, "risk.proof", |tx, e| {
        if e.kind != "control.proof" {
            return Ok(());
        }
        let said = |name: &str| e.data.get(name).and_then(|v| v.as_str()).unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
        let (code, day, words) = (said("control"), said("day"), said("words"));
        let found = tx
            .query_row("SELECT id,risk,COALESCE(tested,''),evidence FROM risk_control WHERE code=?1", [&code], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))
            })
            .optional()?;
        let Some((id, risk, tested, evidence)) = found else {
            return db::audit(tx, now, "service", "risk.control-unknown", "risk", &format!("{code} {day}"));
        };
        let worked = said("result") == "worked" && day.len() == 10 && text::days_until(0, &day).is_some();
        let tested_new = if worked && day > tested { day.clone() } else { tested.clone() };
        let evidence_new = with(&evidence, &words).unwrap_or_else(|| evidence.clone());
        if tested_new == tested && evidence_new == evidence {
            return Ok(());
        }
        tx.execute("UPDATE risk_control SET tested=NULLIF(?1,''), evidence=?2 WHERE id=?3", (&tested_new, &evidence_new, id))?;
        db::audit(tx, now, "service", "risk.control-proof", &format!("risk:{risk}"), &format!("{code} {day}"))
    })
}

/// The evidence with one more line, or nothing when there is no room for it even without the older lines of the register.
fn with(evidence: &str, line: &str) -> Option<String> {
    if line.is_empty() || evidence.lines().any(|l| l == line) {
        return None;
    }
    let mut lines: Vec<&str> = evidence.lines().collect();
    lines.push(line);
    while lines.iter().map(|l| l.chars().count() + 1).sum::<usize>() > MOST + 1 {
        let oldest = lines[..lines.len() - 1].iter().position(|l| l.starts_with(OWN))?;
        lines.remove(oldest);
    }
    Some(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::json;

    const T: i64 = 1_800_000_000_000;

    fn made() -> Connection {
        let db = db::for_test(&[crate::MODULE]);
        db.execute_batch(
            "INSERT INTO risk_item(id,code,title,il,ii,rl,ri,identified) VALUES(1,'R-1','Mất dữ liệu',3,3,2,2,'2026-01-01');
             INSERT INTO risk_control(id,code,risk,title,evidence) VALUES(1,'C-1',1,'Thử khôi phục định kỳ','Biên bản trong tủ.');",
        )
        .unwrap();
        db
    }

    fn told(db: &mut Connection, code: &str, day: &str, result: &str, words: &str) {
        db::event(db, T, "control.proof", code, &json!({"control": code, "day": day, "who": "NV01", "result": result, "words": words})).unwrap();
        tick(db, T).unwrap();
    }

    fn control(db: &Connection) -> (Option<String>, String) {
        db.query_row("SELECT tested,evidence FROM risk_control WHERE id=1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
    }

    fn changes(db: &Connection) -> i64 {
        db.query_row("SELECT COUNT(*) FROM base_audit WHERE action='risk.control-proof'", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_restore_that_worked_sets_the_day_and_adds_the_evidence_once() {
        let mut db = made();
        told(&mut db, "c-1", "2026-12-20", "worked", "Thử khôi phục BK-1 ngày 2026-12-20");
        told(&mut db, "C-1", "2026-12-20", "worked", "Thử khôi phục BK-1 ngày 2026-12-20");
        assert_eq!(control(&db), (Some("2026-12-20".into()), "Biên bản trong tủ.\nThử khôi phục BK-1 ngày 2026-12-20".into()));
        assert_eq!(changes(&db), 1);
    }

    #[test]
    fn a_restore_that_did_not_work_is_evidence_and_does_not_move_the_day() {
        let mut db = made();
        told(&mut db, "C-1", "2026-12-20", "failed", "Thử khôi phục BK-1: hỏng");
        told(&mut db, "C-1", "2026-12-21", "partly", "Thử khôi phục BK-2: một phần");
        let (tested, evidence) = control(&db);
        assert_eq!(tested, None);
        assert!(evidence.ends_with("BK-1: hỏng\nThử khôi phục BK-2: một phần"), "{evidence}");
    }

    #[test]
    fn an_older_proof_never_moves_the_day_back_and_an_unknown_code_changes_nothing() {
        let mut db = made();
        told(&mut db, "C-1", "2026-12-20", "worked", "Thử khôi phục mới");
        told(&mut db, "C-1", "2026-06-01", "worked", "Thử khôi phục cũ, ghi muộn");
        assert_eq!(control(&db).0.as_deref(), Some("2026-12-20"));
        let before = control(&db);
        told(&mut db, "C-9", "2026-12-30", "worked", "Thử khôi phục khác");
        assert_eq!((control(&db), changes(&db)), (before, 2));
        let log: String = db.query_row("SELECT detail FROM base_audit WHERE action='risk.control-unknown'", [], |r| r.get(0)).unwrap();
        assert_eq!(log, "C-9 2026-12-30", "but the log says it");
    }

    #[test]
    fn a_full_evidence_drops_old_lines_of_the_register_and_never_what_a_person_wrote() {
        let long = |n: u8| format!("{OWN}{n} {}", "x".repeat(1_900));
        let two = with(&with("Biên bản.", &long(1)).unwrap(), &long(2)).unwrap();
        let three = with(&two, &long(3)).unwrap();
        assert!(three.starts_with("Biên bản.\n") && !three.contains(&long(1)) && three.contains(&long(2)) && three.ends_with(&long(3)));
        assert!(three.chars().count() <= MOST);
        assert_eq!(with(&"y".repeat(MOST), &long(4)), None);
    }
}

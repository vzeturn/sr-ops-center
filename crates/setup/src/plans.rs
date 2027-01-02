//! The rows that only the register or the risk module keeps.

use crate::book;
use crate::run::{Put, Row, Run};
use base::{Result, desk::refuse};

pub(crate) fn register_row(run: &mut Run, row: &Row) -> Result<Option<Put>> {
    // Two rules the register does not check itself.
    if row.sheet() == book::DEPENDS {
        let needs = ["Cần thiết bị", "Cần cơ sở dữ liệu", "Cần ứng dụng", "Cần đám mây"];
        if needs.iter().filter(|c| !row.get(c).is_empty()).count() != 1 {
            return Err(refuse(
                "Cần thiết bị: điền đúng một trong bốn cột Cần thiết bị, Cần cơ sở dữ liệu, Cần ứng dụng, Cần đám mây.",
                "Cần thiết bị: fill in exactly one of the four columns that say what is needed.",
            ));
        }
    }
    if row.sheet() == book::THRESHOLDS && row.get("Cho loại").is_empty() && row.get("Cho thiết bị").is_empty() {
        return Err(refuse("Cho loại: điền Cho loại hoặc Cho thiết bị.", "Cho loại: fill in Cho loại (for a type) or Cho thiết bị (for a device)."));
    }
    let put = run.register(row)?;
    if row.sheet() == book::PEOPLE {
        run.remember(book::PEOPLE, &row.code, row.get("Họ tên"))?;
    }
    Ok(Some(put))
}

/// A row of the three risk sheets goes through the import of the risk module, one row at a time.
pub(crate) fn risk(run: &mut Run, row: &Row) -> Result<Option<Put>> {
    let mut cells = row.line.cells.clone();
    // People are named by their code on the other sheets; the risk register keeps names.
    for column in ["Người chịu trách nhiệm", "Người làm"] {
        if let Some(at) = row.tab.heads.iter().position(|h| h == column)
            && let Some(cell) = cells.get_mut(at)
        {
            *cell = run.person(cell)?;
        }
    }
    let v = run.v;
    let by = risk::By { level: true, who: &v.who.name, now: v.now, lang: v.lang };
    let book = [(row.sheet().to_string(), vec![row.tab.heads.clone(), cells])];
    let out = risk::import_sheets(v.db, &by, &book)?;
    if let Some(fault) = out.faults.into_iter().next() {
        let column = row.tab.def.code;
        let why = fault.why;
        // The risk module starts with the name of the column.
        let (column, why) = match why.split_once(':').and_then(|(c, rest)| row.tab.heads.iter().find(|h| *h == c).map(|h| (h, rest))) {
            Some((column, rest)) => (column.as_str(), rest.trim().to_string()),
            None => (column, why),
        };
        return Err(refuse(format!("{column}: {why}"), format!("{column}: {why}")));
    }
    let n = out.counts.iter().fold([0; 3], |sum, n| [sum[0] + n[0], sum[1] + n[1], sum[2] + n[2]]);
    Ok(Some(if n[0] > 0 {
        Put::Added
    } else if n[1] > 0 {
        Put::Changed
    } else {
        Put::Same
    }))
}

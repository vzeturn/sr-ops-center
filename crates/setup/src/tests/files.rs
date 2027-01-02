//! Workbooks made for the tests.

use super::*;
use sheet::{Column, Kind, Sheet};

/// Name, headings, rows.
type Made<'a> = (&'a str, &'a [&'a str], &'a [&'a [&'a str]]);

pub(super) fn workbook(sheets: &[Made]) -> Vec<u8> {
    let owned: Vec<Sheet> = sheets
        .iter()
        .map(|(name, heads, rows)| Sheet {
            name: name.to_string(),
            columns: heads.iter().map(|h| Column { head: h.to_string(), kind: Kind::Text, need: false, wide: false }).collect(),
            rows: rows.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect(),
        })
        .collect();
    sheet::write(&owned, ("Đọc trước", &[])).unwrap()
}

/// The sample as a real installation would send it: the same rows without the mark of an example.
pub(super) fn real_sample() -> Vec<u8> {
    let sheets: Vec<Sheet> = sheet::read_placed(SAMPLE.to_vec())
        .unwrap()
        .into_iter()
        .filter(|(name, _)| book::SHEETS.iter().any(|d| d.name == name) || book::TYPED_SHEETS.iter().any(|t| t.0 == name))
        .map(|(name, mut rows)| {
            let heads = rows.remove(0);
            Sheet {
                name,
                columns: heads.iter().map(|h| Column { head: h.clone(), kind: Kind::Text, need: false, wide: false }).collect(),
                rows: rows
                    .into_iter()
                    .filter(|r| r.iter().any(|c| !c.is_empty()))
                    .map(|r| r.into_iter().map(|c| c.replace("MẪU", "Mẫu đã sửa")).collect())
                    .collect(),
            }
        })
        .collect();
    sheet::write(&sheets, ("Đọc trước", &[])).unwrap()
}

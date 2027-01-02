//! A list as a person pastes it or a spreadsheet saves it: comma, semicolon or tab, with or without a mark at the start,
//! headings in Vietnamese or English.

use base::{
    Result,
    park::{LARGEST, cells},
    refuse,
    text::{csv_cell, fold},
};

/// A line that is not taken, with the reason in both languages.
#[derive(Debug, PartialEq)]
pub struct Refused {
    pub line: usize,
    pub why: [&'static str; 2],
}

/// The rows with their line, their values in the order of `columns`; "" where there is no such column. Each column is a
/// list of headings that mean it, folded. The first `need` columns have to be there.
pub fn read<const N: usize>(text: &str, columns: [&[&str]; N], need: usize) -> Result<Vec<(usize, [String; N])>> {
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        return Err(refuse("Chưa có nội dung nào để đọc.", "There is nothing to read yet."));
    }
    if text.contains('\u{fffd}') {
        return Err(refuse(
            "Tệp này không phải UTF-8 nên chữ có dấu bị mất. Trong Excel hãy lưu theo kiểu \"CSV UTF-8\" rồi chọn lại.",
            "This file is not UTF-8, so letters with marks are lost. Save it in Excel as \"CSV UTF-8\" and choose it again.",
        ));
    }
    let head = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let by = [';', '\t', ','].into_iter().max_by_key(|c| head.matches(*c).count()).unwrap_or(',');
    let mut rows = cells(text, by).into_iter();
    let heads: Vec<String> = rows.next().map(|(_, h)| h.iter().map(|h| fold(&h.replace(['_', '-', '(', ')'], " "))).collect()).unwrap_or_default();
    let at = columns.map(|names| heads.iter().position(|h| names.contains(&h.as_str())));
    if let Some(i) = (0..need.min(N)).find(|i| at[*i].is_none()) {
        let wanted = columns[i].join(", ");
        return Err(refuse(
            format!("Dòng đầu thiếu một cột cần có (một trong: {wanted})."),
            format!("The first line lacks a needed column (one of: {wanted})."),
        ));
    }
    let rows: Vec<_> =
        rows.map(|(line, cells)| (line, at.map(|at| at.and_then(|i| cells.get(i)).map(|c| csv_cell(c.trim()).to_string()).unwrap_or_default()))).collect();
    if rows.is_empty() {
        return Err(refuse("Chỉ có dòng tiêu đề, không có dòng nào.", "Only the heading line is there, no rows."));
    }
    if rows.len() > LARGEST {
        return Err(refuse(format!("Nhiều hơn {LARGEST} dòng."), format!("More than {LARGEST} lines.")));
    }
    Ok(rows)
}

/// A day as YYYY-MM-DD from that or from DD/MM/YYYY, with or without a time behind it. "" stays "".
pub fn day(text: &str, now: i64) -> Option<String> {
    let first = text.split([' ', 'T']).next().unwrap_or("");
    if first.is_empty() {
        return text.is_empty().then(String::new);
    }
    let parts: Vec<&str> = first.split('/').collect();
    let iso = match parts[..] {
        [d, m, y] if y.len() == 4 => format!("{y}-{m:0>2}-{d:0>2}"),
        _ => first.to_string(),
    };
    (iso.len() == 10 && base::text::days_until(now, &iso).is_some()).then_some(iso)
}

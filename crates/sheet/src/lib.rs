//! Excel files: what a module hands out as a workbook, and what it reads from one.

use anyhow::{Result, bail};
use calamine::{Data, Reader, Xlsx};
use rust_xlsxwriter::{Color, DataValidation, DataValidationRule, ExcelDateTime, Format, FormatAlign, Workbook};
use std::io::Cursor;

pub enum Kind {
    Text,
    /// A whole number between the two.
    Number(i32, i32),
    /// "2026-12-28"
    Day,
    One(Vec<String>),
}

pub struct Column {
    pub head: String,
    pub kind: Kind,
    pub need: bool,
    pub wide: bool,
}

pub struct Sheet {
    pub name: String,
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<String>>,
}

/// The largest workbook that is read, unpacked. A small file can unpack to more than a server has memory for.
const LARGEST: u64 = 64 << 20;
const ROWS: usize = 20_000;

pub fn write(sheets: &[Sheet], guide: (&str, &[(&str, &str)])) -> Result<Vec<u8>> {
    let mut book = Workbook::new();
    let head =
        Format::new().set_bold().set_background_color(Color::RGB(0x1F2933)).set_font_color(Color::White).set_text_wrap().set_align(FormatAlign::VerticalCenter);
    let must = head.clone().set_background_color(Color::RGB(0x8A5A00));
    let day = Format::new().set_num_format("yyyy-mm-dd");
    for s in sheets {
        let page = book.add_worksheet().set_name(&s.name)?;
        page.set_freeze_panes(1, 1)?.set_row_height(0, 32)?;
        let last = (s.rows.len() as u32 + 500).max(1000);
        for (i, c) in s.columns.iter().enumerate() {
            let i = i as u16;
            page.write_string_with_format(0, i, &c.head, if c.need { &must } else { &head })?.set_column_width(i, if c.wide { 40 } else { 18 })?;
            match &c.kind {
                Kind::Number(from, to) => {
                    page.add_data_validation(1, i, last, i, &DataValidation::new().allow_whole_number(DataValidationRule::Between(*from, *to)))?;
                }
                Kind::One(all) => {
                    page.add_data_validation(1, i, last, i, &DataValidation::new().allow_list_strings(all)?)?;
                }
                Kind::Day => {
                    page.set_column_format(i, &day)?;
                }
                Kind::Text => {}
            }
        }
        for (r, row) in s.rows.iter().enumerate() {
            let r = r as u32 + 1;
            for (i, (text, c)) in row.iter().zip(&s.columns).enumerate().filter(|(_, (t, _))| !t.is_empty()) {
                let i = i as u16;
                // Text is always written as text, never as a formula.
                match (&c.kind, text.parse::<f64>(), ExcelDateTime::parse_from_str(text)) {
                    (Kind::Number(..), Ok(n), _) => page.write_number(r, i, n)?,
                    (Kind::Day, _, Ok(d)) => page.write_datetime_with_format(r, i, &d, &day)?,
                    _ => page.write_string(r, i, text)?,
                };
            }
        }
        page.autofilter(0, 0, s.rows.len().max(1) as u32, s.columns.len().max(1) as u16 - 1)?;
    }
    let page = book.add_worksheet().set_name(guide.0)?;
    page.set_column_width(0, 26)?.set_column_width(1, 90)?;
    for (r, (what, text)) in guide.1.iter().enumerate() {
        page.write_string_with_format(r as u32, 0, *what, &Format::new().set_bold().set_align(FormatAlign::Top))?;
        page.write_string_with_format(r as u32, 1, *text, &Format::new().set_text_wrap())?;
    }
    Ok(book.save_to_buffer()?)
}

/// Every sheet with the text of its cells; a day comes as "2026-12-28".
pub fn read(bytes: Vec<u8>) -> Result<Vec<(String, Vec<Vec<String>>)>> {
    let mut file = zip::ZipArchive::new(Cursor::new(&bytes))?;
    let mut size = 0;
    for i in 0..file.len() {
        size += file.by_index_raw(i)?.size();
    }
    if size > LARGEST {
        bail!("the workbook is too large");
    }
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(bytes))?;
    let names = book.sheet_names();
    let mut out = Vec::new();
    for name in names {
        let range = book.worksheet_range(&name)?;
        if range.height() > ROWS || range.width() > 200 {
            bail!("the sheet {name} is too large");
        }
        out.push((name, range.rows().map(|r| r.iter().map(cell).collect()).collect()));
    }
    Ok(out)
}

fn cell(d: &Data) -> String {
    match d {
        Data::Empty => String::new(),
        Data::String(s) => s.trim().to_string(),
        Data::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", *f as i64),
        Data::DateTime(t) => {
            let (y, m, d, ..) = t.to_ymd_hms_milli();
            format!("{y:04}-{m:02}-{d:02}")
        }
        Data::DateTimeIso(t) => t.chars().take(10).collect(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_again() {
        let column = |head: &str, kind| Column { head: head.into(), kind, need: false, wide: false };
        let rows = vec![
            vec!["=1+1".to_string(), "3".into(), "2026-02-28".into(), "Đã đóng".into()],
            vec!["Tên dài".into(), String::new(), String::new(), String::new()],
        ];
        let sheet = Sheet {
            name: "Rủi ro".into(),
            columns: vec![
                column("Tên", Kind::Text),
                column("Điểm", Kind::Number(1, 5)),
                column("Ngày", Kind::Day),
                column("Trạng thái", Kind::One(vec!["Đang mở".into(), "Đã đóng".into()])),
            ],
            rows: rows.clone(),
        };
        let all = read(write(&[sheet], ("Hướng dẫn", &[("a", "b")])).unwrap()).unwrap();
        assert_eq!(all.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["Rủi ro", "Hướng dẫn"]);
        assert_eq!(all[0].1[0], ["Tên", "Điểm", "Ngày", "Trạng thái"]);
        assert_eq!(all[0].1[1..], rows, "a text that looks like a formula stays a text");
        assert!(read(b"not a workbook".to_vec()).is_err());
    }
}

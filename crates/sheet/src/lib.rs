//! Excel files: what a module hands out as a workbook, and what it reads from one.

use anyhow::{Result, bail};
use calamine::{Data, Reader, Xlsx, XlsxError};
use rust_xlsxwriter::{Color, DataValidation, DataValidationRule, ExcelDateTime, Format, FormatAlign, Workbook};
use std::io::{Cursor, Read};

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
const LARGEST: u64 = 32 << 20;
const ROWS: usize = 20_000;
const COLUMNS: usize = 200;
/// Of all sheets together.
const FIELDS: usize = 1_000_000;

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

/// Every sheet with the text of its cells, from the first row and column in use on; a day comes as "2026-12-28".
/// A small file can stand for gigabytes, so everything is counted while it is read and never believed from the file.
pub fn read(bytes: Vec<u8>) -> Result<Vec<(String, Vec<Vec<String>>)>> {
    let mut file = zip::ZipArchive::new(Cursor::new(&bytes))?;
    let mut room = LARGEST;
    for i in 0..file.len() {
        room -= std::io::copy(&mut file.by_index(i)?.take(room + 1), &mut std::io::sink())?.min(room);
        if room == 0 {
            bail!("the workbook is too large");
        }
    }
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(bytes))?;
    let (mut fields, mut text) = (0, 0);
    let mut out = Vec::new();
    for name in book.sheet_names() {
        let mut all = Vec::new();
        let (mut top, mut left, mut bottom, mut right) = (usize::MAX, usize::MAX, 0, 0);
        let mut cells = match book.worksheet_cells_reader(&name) {
            Ok(cells) => cells,
            // A sheet that is only a chart has no cells.
            Err(XlsxError::NotAWorksheet(_)) => {
                out.push((name, Vec::new()));
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        while let Some(c) = cells.next_cell()? {
            let (row, column) = c.get_position();
            let (row, column) = (row as usize, column as usize);
            let words = cell(&c.get_value().clone().into());
            if words.is_empty() {
                continue;
            }
            (top, left, bottom, right) = (top.min(row), left.min(column), bottom.max(row), right.max(column));
            text += words.len() as u64;
            if bottom - top >= ROWS || right - left >= COLUMNS || text > LARGEST {
                bail!("the sheet {name} is too large");
            }
            all.push((row, column, words));
        }
        let mut rows = Vec::new();
        if !all.is_empty() {
            let (height, width) = (bottom - top + 1, right - left + 1);
            fields += height * width;
            if fields > FIELDS {
                bail!("the sheet {name} is too large");
            }
            rows = vec![vec![String::new(); width]; height];
            for (row, column, words) in all {
                rows[row - top][column - left] = words;
            }
        }
        out.push((name, rows));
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

    #[test]
    fn a_sheet_that_is_only_a_chart_does_not_spoil_the_others() {
        let mut book = Workbook::new();
        book.add_worksheet().set_name("Numbers").unwrap().write_number(0, 0, 5).unwrap();
        let mut chart = rust_xlsxwriter::Chart::new(rust_xlsxwriter::ChartType::Column);
        chart.add_series().set_values("Numbers!$A$1:$A$1");
        book.add_chartsheet().set_name("Picture").unwrap().insert_chart(0, 0, &chart).unwrap();
        let all = read(book.save_to_buffer().unwrap()).unwrap();
        assert_eq!(all, [("Numbers".to_string(), vec![vec!["5".to_string()]]), ("Picture".to_string(), vec![])]);
    }

    #[test]
    fn a_small_file_that_stands_for_much_is_refused_before_it_takes_the_memory() {
        let book = |cells: &[(u32, u16, &str)]| {
            let mut b = Workbook::new();
            let page = b.add_worksheet();
            for (row, column, text) in cells {
                page.write_string(*row, *column, *text).unwrap();
            }
            b.save_to_buffer().unwrap()
        };
        assert!(read(book(&[(0, 0, "a"), (1_048_575, 9, "b")])).unwrap_err().to_string().contains("too large"));
        assert!(read(book(&[(0, 0, "a"), (0, 16_383, "b")])).is_err());
        assert_eq!(read(book(&[(1_000_000, 300, "a"), (1_000_001, 301, "b")])).unwrap()[0].1, [["a", ""], ["", "b"]], "it is the used part that counts");
        assert!(read(book(&[])).unwrap()[0].1.is_empty());
        // Many sheets that are each small enough.
        let mut many = Workbook::new();
        for _ in 0..4 {
            many.add_worksheet().write_string(0, 0, "a").unwrap().write_string(19_000, 20, "b").unwrap();
        }
        assert!(read(many.save_to_buffer().unwrap()).is_err());
        // One long text that very many cells point to.
        let long = "x".repeat(32_000);
        let cells: Vec<_> = (0..1100).map(|row| (row, 0, long.as_str())).collect();
        assert!(read(book(&cells)).is_err());
        // Much more in it than its size says.
        let mut packed = zip::ZipWriter::new(Cursor::new(Vec::new()));
        packed.start_file("xl/workbook.xml", zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated)).unwrap();
        std::io::copy(&mut std::io::repeat(b' ').take(LARGEST + 1), &mut packed).unwrap();
        let packed = packed.finish().unwrap().into_inner();
        assert!(packed.len() < 100_000);
        assert_eq!(read(packed).unwrap_err().to_string(), "the workbook is too large");
    }
}

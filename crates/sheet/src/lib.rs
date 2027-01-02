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
    cells(bytes, false)
}

/// Like `read`, but every cell stays where it stands in the file (rows and columns count from the first
/// ones), and a date that has a time of day keeps it: "2027-01-16 22:00", or "22:00" alone.
pub fn read_placed(bytes: Vec<u8>) -> Result<Vec<(String, Vec<Vec<String>>)>> {
    cells(bytes, true)
}

fn cells(bytes: Vec<u8>, placed: bool) -> Result<Vec<(String, Vec<Vec<String>>)>> {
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
            let words = cell(&c.get_value().clone().into(), placed);
            if words.is_empty() {
                continue;
            }
            (top, left, bottom, right) = (top.min(row), left.min(column), bottom.max(row), right.max(column));
            if placed {
                (top, left) = (0, 0);
            }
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

fn cell(d: &Data, times: bool) -> String {
    match d {
        Data::Empty => String::new(),
        Data::String(s) => s.trim().to_string(),
        Data::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", *f as i64),
        Data::DateTime(t) => {
            let (y, m, d, ..) = t.to_ymd_hms_milli();
            let date = format!("{y:04}-{m:02}-{d:02}");
            let minutes = (t.as_f64().fract() * 1440.0).round() as i64;
            let time = format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60);
            match (times, t.as_f64() < 1.0, minutes % 1440) {
                (true, true, _) => time,
                (true, false, 1..) => format!("{date} {time}"),
                _ => date,
            }
        }
        Data::DateTimeIso(t) if times && t.len() > 10 => t.chars().take(16).map(|c| if c == 'T' { ' ' } else { c }).collect(),
        Data::DateTimeIso(t) => t.chars().take(10).collect(),
        other => other.to_string(),
    }
}

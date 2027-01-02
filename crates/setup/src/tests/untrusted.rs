//! A file from anywhere: size, kind, formulas, codes, circles, dates.

use super::*;
use files::workbook;
use std::io::Write;

const DEVICE: &[&str] = &["Mã", "Tên", "Địa chỉ", "Nối qua", "Mã máy chủ chứa"];

#[test]
fn too_large_not_a_workbook_and_a_zip_that_grows_are_refused() {
    assert!(book::read(vec![0; book::LARGEST + 1]).is_err());
    assert!(book::read(b"Ma;Ten\n1;x".to_vec()).is_err());
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("xl/worksheets/sheet1.xml", zip::write::SimpleFileOptions::default()).unwrap();
    for _ in 0..40 {
        zip.write_all(&[b' '; 1 << 20]).unwrap();
    }
    let bomb = zip.finish().unwrap().into_inner();
    assert!(bomb.len() < 1 << 20);
    assert!(book::read(bomb).is_err());
    // Sheets of a workbook that has none of ours: refused, not "nothing to do".
    assert!(book::read(workbook(&[("Sheet1", &["a"], &[&["b"]])])).is_err());
}

#[test]
fn a_formula_gives_its_stored_value_only() {
    let mut out = rust_xlsxwriter::Workbook::new();
    let page = out.add_worksheet().set_name("Thiết bị").unwrap();
    for (i, head) in ["Mã", "Tên", "Địa chỉ"].iter().enumerate() {
        page.write_string(0, i as u16, *head).unwrap();
    }
    page.write_string(1, 0, "A").unwrap();
    page.write_formula(1, 1, rust_xlsxwriter::Formula::new("=\"do not\"&\" work out\"").set_result("Stored")).unwrap();
    page.write_string(1, 2, "192.0.2.1").unwrap();
    let book = book::read(out.save_to_buffer().unwrap()).unwrap();
    let tab = book.tab("Thiết bị").unwrap();
    assert_eq!(tab.get(&tab.lines[0], "Tên"), "Stored");
}

#[test]
fn circles_are_errors_of_their_rows() {
    let s = site("circles");
    let file = workbook(&[(
        "Thiết bị",
        DEVICE,
        &[
            &["A", "One", "192.0.2.1", "B", ""],
            &["B", "Two", "192.0.2.2", "A", ""],
            &["C", "Three", "192.0.2.3", "", "D"],
            &["D", "Four", "192.0.2.4", "", "C"],
        ],
    )]);
    let all = faults(&s.db, &file);
    for (row, column) in [(2, "Nối qua"), (3, "Nối qua"), (4, "Mã máy chủ chứa"), (5, "Mã máy chủ chứa")] {
        assert!(all.contains(&("Thiết bị".to_string(), row, column.to_string())), "{row} {column}: {all:?}");
    }
}

#[test]
fn hours_of_a_date_are_kept_and_another_way_of_writing_it_is_an_error() {
    let s = site("dates");
    let devices = workbook(&[("Thiết bị", &["Mã", "Tên", "Địa chỉ"], &[&["A", "Server", "192.0.2.1"]])]);
    take(&s.db, NOW, Demo::Off, &devices, true, None).unwrap();
    let head: &[&str] = &["Mã", "Tên việc", "Bắt đầu", "Kết thúc", "Lặp lại"];
    let on: &[&str] = &["Mã bảo trì", "Mã thiết bị"];
    let good = workbook(&[
        ("Bảo trì", head, &[&["M1", "Update", "2027-02-01 22:30", "2027-02-01 23:30", "một lần"]]),
        ("Bảo trì - thiết bị", on, &[&["M1", "A"]]),
    ]);
    let page = take(&s.db, NOW, Demo::Off, &good, true, None).unwrap();
    assert!(page.contains("Imported:"), "{page}");
    assert_eq!(one(&s.db, "SELECT began FROM base_work"), base::text::parse_local("2027-02-01T22:30").unwrap());
    let bad = workbook(&[
        ("Bảo trì", head, &[&["M2", "Other", "31/12/2027 22:00", "2027-12-31 23:00", "một lần"]]),
        ("Bảo trì - thiết bị", on, &[&["M2", "A"]]),
    ]);
    let all = faults(&s.db, &bad);
    assert!(all.iter().any(|f| f.0 == "Bảo trì" && f.1 == 2), "{all:?}");
}

#[test]
fn a_limit_of_a_module_is_an_error_of_the_row() {
    let s = site("limits");
    let file = workbook(&[("Tòa nhà", &["Mã", "Tên", "Rộng (m)"], &[&["T1", "Too wide", "99999"]])]);
    let before = snapshot(&s.db);
    let all = faults(&s.db, &file);
    assert!(all.iter().any(|f| f.0 == "Tòa nhà" && f.1 == 2), "{all:?}");
    assert_eq!(snapshot(&s.db), before);
}

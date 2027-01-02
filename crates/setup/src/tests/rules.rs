//! The rules of behaviour: trial, import, import again, by hand, copy and way back.

use super::*;
use files::{real_sample, workbook};

const DEVICE: &[&str] = &["Mã", "Tên", "Địa chỉ", "Hãng", "Model"];

#[test]
fn the_sample_is_tried_without_a_trace_imported_and_a_second_time_adds_nothing() {
    let s = site("sample");
    let before = snapshot(&s.db);
    let page = take(&s.db, NOW, Demo::Shown, SAMPLE, false, None).unwrap();
    assert!(page.contains("A trial, nothing written"), "{page}");
    assert_eq!(snapshot(&s.db), before);
    let page = take(&s.db, NOW, Demo::Shown, SAMPLE, true, None).unwrap();
    assert!(page.contains("Imported:"), "{page}");
    let after = snapshot(&s.db);
    assert_ne!(after, before);
    let page = take(&s.db, NOW + MINUTE, Demo::Shown, SAMPLE, true, None).unwrap();
    assert!(page.contains("Imported: 0 added, 0 changed"), "{page}");
    assert_eq!(snapshot(&s.db), after);
    assert_eq!(one(&s.db, "SELECT COUNT(*) FROM setup_run"), 0);
}

#[test]
fn each_sheet_alone_takes_what_the_ones_before_brought() {
    let s = site("alone");
    let there = book::read(SAMPLE.to_vec()).unwrap();
    for def in book::SHEETS.iter().filter(|d| there.tab(d.name).is_some()) {
        let page = take(&s.db, NOW, Demo::Shown, SAMPLE, true, Some(&[def.name])).unwrap();
        assert!(page.contains("Imported:"), "{}: {page}", def.name);
    }
    let page = take(&s.db, NOW, Demo::Shown, SAMPLE, true, None).unwrap();
    assert!(page.contains("Imported: 0 added, 0 changed"), "{page}");
}

#[test]
fn example_rows_stop_a_real_installation_and_every_error_is_listed() {
    let s = site("examples");
    let before = snapshot(&s.db);
    let all = faults(&s.db, SAMPLE);
    assert!(all.len() > 100, "{}", all.len());
    let page = take(&s.db, NOW, Demo::Off, SAMPLE, true, None).unwrap();
    assert!(page.contains("Nothing was written") && page.contains("MẪU"), "{page}");
    assert_eq!(snapshot(&s.db), before);
    assert_eq!(one(&s.db, "SELECT COUNT(*) FROM setup_run"), 0);
    assert_eq!(copies(&s), 0, "neither a copy nor a trial is left");
}

#[test]
fn one_wrong_cell_writes_nothing_of_the_other_rows() {
    let s = site("one-wrong");
    let file = workbook(&[(
        "Thiết bị",
        DEVICE,
        &[&["A", "Good", "192.0.2.1", "", ""], &["B", "Range", "192.0.2.2-20", "", ""], &["A", "Twice", "192.0.2.3", "", ""]],
    )]);
    let before = snapshot(&s.db);
    let all = faults(&s.db, &file);
    let at = |row, column: &str| all.contains(&("Thiết bị".to_string(), row, column.to_string()));
    assert!(at(3, "Địa chỉ") && at(4, "Mã"), "{all:?}");
    take(&s.db, NOW, Demo::Off, &file, true, None).unwrap();
    assert_eq!(snapshot(&s.db), before);
}

#[test]
fn a_range_in_any_form_is_not_an_address() {
    let s = site("ranges");
    let cells = ["192.0.2.0/24", "192.0.2.1, 192.0.2.2", "https://192.0.2.1-9/", "tcp://192.0.2.0/24", "192.0.2.*"];
    for cell in cells {
        let file = workbook(&[("Thiết bị", DEVICE, &[&["A", "One", cell, "", ""]])]);
        let all = faults(&s.db, &file);
        assert!(all.contains(&("Thiết bị".to_string(), 2, "Địa chỉ".to_string())), "{cell}: {all:?}");
    }
    let file = workbook(&[("Thiết bị", DEVICE, &[&["A", "Page", "https://192.0.2.1/x", "", ""], &["B", "Port", "tcp://192.0.2.2:502", "", ""]])]);
    assert!(faults(&s.db, &file).is_empty());
}

#[test]
fn hand_edits_stay_empty_cells_keep_and_nothing_is_deleted() {
    let s = site("by-hand");
    let first = workbook(&[("Thiết bị", DEVICE, &[&["A", "Switch", "192.0.2.1", "Maker", ""], &["B", "Server", "192.0.2.2", "", ""]])]);
    let page = take(&s.db, NOW, Demo::Off, &first, true, None).unwrap();
    assert!(page.contains("Imported: 2 added"), "{page}");
    let id = |name: &str| plan::all(&s.db).unwrap().into_iter().find(|d| d.name == name).map(|d| d.id);
    let sent = Fields(vec![("id".into(), id("Switch").unwrap()), ("name".into(), "By hand".into())]);
    plan::save(&s.db, NOW, "admin", &sent).unwrap();
    let page = take(&s.db, NOW + MINUTE, Demo::Off, &first, true, None).unwrap();
    assert!(page.contains("Imported: 0 added, 0 changed"), "{page}");
    assert!(id("By hand").is_some() && id("Switch").is_none());
    let less = workbook(&[("Thiết bị", DEVICE, &[&["A", "Switch", "192.0.2.1", "", "M1"]])]);
    let page = take(&s.db, NOW + 2 * MINUTE, Demo::Off, &less, true, None).unwrap();
    assert!(page.contains("Imported: 0 added, 1 changed"), "{page}");
    let all = plan::all(&s.db).unwrap();
    assert_eq!(all.len(), 2);
    assert!(all.iter().any(|d| d.maker == "Maker" && d.model == "M1"), "{all:?}");
}

#[test]
fn typed_sheets_and_unknown_things_are_listed_and_no_password_is_read() {
    let s = site("typed");
    let file = workbook(&[
        ("Thiết bị", &["Mã", "Tên", "Địa chỉ", "Cột lạ"], &[&["A", "Switch", "192.0.2.1", "x"]]),
        ("Kết nối đọc", &["Mã", "Mật khẩu"], &[&["K1", "word-that-stays-in-the-file"]]),
        ("Trang lạ", &["Mã"], &[&["1"]]),
    ]);
    let page = take(&s.db, NOW, Demo::Off, &file, true, None).unwrap();
    for said in ["Imported:", "href=\"/connect/links\"", "Trang lạ", "Cột lạ"] {
        assert!(page.contains(said), "{said}: {page}");
    }
    assert!(!page.contains("word-that-stays-in-the-file"));
    assert!(!format!("{:?}", snapshot(&s.db)).contains("word-that-stays-in-the-file"));
}

#[test]
fn the_way_back_puts_every_table_back_as_it_was() {
    let mut s = site("back");
    let before = snapshot(&s.db);
    let page = take(&s.db, NOW, Demo::Off, &real_sample(), true, None).unwrap();
    assert!(page.contains("Imported:"), "{page}");
    assert_ne!(snapshot(&s.db), before);
    // Without the confirmation nothing is asked.
    act(&s.db, NOW + MINUTE, Demo::Off, "back", &[]).unwrap();
    assert_eq!(one(&s.db, "SELECT COUNT(*) FROM setup_back"), 0);
    act(&s.db, NOW + MINUTE, Demo::Off, "back", &sure(&s.db)).unwrap();
    assert!(take(&s.db, NOW + MINUTE, Demo::Off, &real_sample(), true, None).is_err());
    back::tick(&mut s.db, &modules(), NOW + MINUTE + 2_000).unwrap();
    assert_eq!(snapshot(&s.db), before);
    assert_eq!(one(&s.db, "SELECT COUNT(*) FROM setup_back WHERE done IS NOT NULL"), 1);
    // The state that was left is kept as a copy; a second turn of the job does nothing.
    let kept = std::fs::read_dir(s.dir.join("copies")).unwrap().count();
    assert!(kept >= 2, "{kept}");
    back::tick(&mut s.db, &modules(), NOW + 2 * MINUTE).unwrap();
    assert_eq!(std::fs::read_dir(s.dir.join("copies")).unwrap().count(), kept);
}

#[test]
fn a_wish_to_go_back_that_waited_ten_minutes_is_void() {
    let mut s = site("void");
    take(&s.db, NOW, Demo::Off, &real_sample(), true, None).unwrap();
    let after = snapshot(&s.db);
    act(&s.db, NOW, Demo::Off, "back", &sure(&s.db)).unwrap();
    back::tick(&mut s.db, &modules(), NOW + 11 * MINUTE).unwrap();
    assert_eq!(snapshot(&s.db), after);
    assert_eq!(one(&s.db, "SELECT COUNT(*) FROM setup_back WHERE fault='void'"), 1);
}

#[test]
fn without_a_copy_nothing_is_written_and_the_demo_has_neither() {
    let s = site("no-copy");
    std::fs::write(s.dir.join("copies"), b"a file where the folder should be").unwrap();
    let before = snapshot(&s.db);
    assert!(take(&s.db, NOW, Demo::Off, &real_sample(), true, None).is_err());
    assert_eq!(snapshot(&s.db), before);
    std::fs::remove_file(s.dir.join("copies")).unwrap();
    let page = take(&s.db, NOW, Demo::Shown, SAMPLE, true, None).unwrap();
    assert_eq!((copies(&s), one(&s.db, "SELECT COUNT(*) FROM setup_run")), (0, 0));
    assert!(page.contains("no copy and there is no way back"), "{page}");
    assert!(act(&s.db, NOW, Demo::Shown, "back", &[("sure", "1".into())]).is_err());
}

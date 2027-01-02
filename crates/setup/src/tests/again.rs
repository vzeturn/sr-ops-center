//! Which device or place a row is: by its code, then its name, then its address.

use super::*;
use files::workbook;

const DEVICE: &[&str] = &["Mã", "Tên", "Địa chỉ"];

fn add(s: &Site, name: &str, address: &str) -> String {
    plan::save(&s.db, NOW, "admin", &Fields(vec![("name".into(), name.into()), ("address".into(), address.into())])).unwrap()
}

fn name_of(s: &Site, id: &str) -> String {
    plan::device(&s.db, id).unwrap().unwrap().name
}

#[test]
fn what_is_there_is_taken_over_once_and_a_second_time_makes_no_copy() {
    let s = site("take-over");
    add(&s, "Switch", "192.0.2.1");
    let file = workbook(&[("Thiết bị", DEVICE, &[&["A", "Switch", "192.0.2.1"]])]);
    let page = take(&s.db, NOW, Demo::Off, &file, true, None).unwrap();
    assert!(page.contains("Imported: 0 added, 1 changed"), "{page}");
    assert_eq!((copies(&s), one(&s.db, "SELECT COUNT(*) FROM setup_run")), (1, 1));
    let page = take(&s.db, NOW + MINUTE, Demo::Off, &file, true, None).unwrap();
    assert!(page.contains("Imported: 0 added, 0 changed, 1 the same"), "{page}");
    assert_eq!((copies(&s), one(&s.db, "SELECT COUNT(*) FROM setup_run")), (1, 1));
}

#[test]
fn the_names_of_all_rows_come_before_an_address() {
    let s = site("names-first");
    let beta = add(&s, "Beta", "192.0.2.2");
    let file = workbook(&[("Thiết bị", DEVICE, &[&["A", "Gamma", "192.0.2.2"], &["B", "Beta", "192.0.2.3"]])]);
    let page = take(&s.db, NOW, Demo::Off, &file, true, None).unwrap();
    assert!(page.contains("Imported: 1 added, 1 changed"), "{page}");
    let now = plan::device(&s.db, &beta).unwrap().unwrap();
    assert_eq!((now.name.as_str(), now.address.as_str()), ("Beta", "192.0.2.3"));
}

#[test]
fn a_name_that_another_device_has_is_refused_with_what_to_do() {
    let s = site("swap");
    let first = workbook(&[("Thiết bị", DEVICE, &[&["A", "One", "192.0.2.1"], &["B", "Two", "192.0.2.2"], &["C", "Three", ""], &["D", "Four", ""]])]);
    take(&s.db, NOW, Demo::Off, &first, true, None).unwrap();
    let before = snapshot(&s.db);
    let swapped = workbook(&[("Thiết bị", DEVICE, &[&["A", "Two", "192.0.2.1"], &["B", "One", "192.0.2.2"], &["C", "Four", ""], &["D", "Five", ""]])]);
    let page = take(&s.db, NOW + MINUTE, Demo::Off, &swapped, true, None).unwrap();
    assert!(page.contains("the device with the code B has the name Two") && page.contains("the device with the code D has the name Four"), "{page}");
    assert_eq!(snapshot(&s.db), before);
    // The way it says: a name for the time between.
    let a = one(&s.db, "SELECT id FROM base_asset WHERE name='One'");
    for (n, names) in [["Between", "One"], ["Two", "One"]].iter().enumerate() {
        let file = workbook(&[("Thiết bị", DEVICE, &[&["B", names[1], "192.0.2.2"], &["A", names[0], "192.0.2.1"]])]);
        let file = if n == 0 { workbook(&[("Thiết bị", DEVICE, &[&["A", names[0], "192.0.2.1"], &["B", names[1], "192.0.2.2"]])]) } else { file };
        let page = take(&s.db, NOW + (n as i64 + 2) * MINUTE, Demo::Off, &file, true, None).unwrap();
        assert!(page.contains("Imported: 0 added"), "{page}");
    }
    assert_eq!(name_of(&s, &format!("a{a}")), "Two");
}

#[test]
fn two_long_codes_that_begin_alike_stay_two() {
    let s = site("long-codes");
    let (a, b) = (format!("{}-1", "X".repeat(110)), format!("{}-2", "X".repeat(110)));
    let file = workbook(&[
        ("Tòa nhà", &["Mã", "Tên"], &[&[&a, "First"], &[&b, "Second"]]),
        ("Thiết bị", DEVICE, &[&[&a, "One", "192.0.2.1"], &[&b, "Two", "192.0.2.2"]]),
    ]);
    let page = take(&s.db, NOW, Demo::Off, &file, true, None).unwrap();
    assert!(page.contains("Imported: 4 added"), "{page}");
    assert_eq!(plan::current(&s.db).unwrap().1.buildings.len(), 2);
    let page = take(&s.db, NOW + MINUTE, Demo::Off, &file, true, None).unwrap();
    assert!(page.contains("Imported: 0 added, 0 changed"), "{page}");
}

#[test]
fn each_device_that_does_not_fit_is_named_and_the_others_are_not() {
    let s = site("halves");
    let heads = ["Mã", "Tên", "Địa chỉ", "Loại", "Mã tủ rack", "Mặt tủ", "U dưới cùng"];
    let text: Vec<[String; 7]> = (1..=9)
        .map(|n| {
            [
                format!("D{n}"),
                format!("Device {n}"),
                format!("192.0.2.{n}"),
                "switch".into(),
                "R1".into(),
                "front".into(),
                if n == 4 || n == 9 { "42".into() } else { n.to_string() },
            ]
        })
        .collect();
    let rows: Vec<Vec<&str>> = text.iter().map(|r| r.iter().map(String::as_str).collect()).collect();
    let rows: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
    let file = workbook(&[
        ("Tòa nhà", &["Mã", "Tên"], &[&["T1", "House"]]),
        ("Tầng", &["Mã", "Tên", "Mã tòa nhà"], &[&["F1", "Floor", "T1"]]),
        ("Phòng", &["Mã", "Tên", "Mã tầng"], &[&["P1", "Room", "F1"]]),
        ("Tủ rack", &["Mã", "Tên", "Mã phòng", "Số U"], &[&["R1", "Rack", "P1", "20"]]),
        ("Thiết bị", &heads, &rows),
    ]);
    let lines: Vec<usize> = faults(&s.db, &file).iter().map(|f| f.1).collect();
    assert_eq!(lines, [5, 10]);
}

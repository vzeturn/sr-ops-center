//! The workbook as the import sees it: which sheet goes where, and what is never read from a file.

use base::{Result, refuse, text::fold};

/// A sheet that is imported. `heads` are the columns the import itself reads; those of the register kind of the
/// same name are read as well.
pub(crate) struct Def {
    pub name: &'static str,
    pub code: &'static str,
    pub heads: &'static [&'static str],
}

const fn sheet(name: &'static str) -> Def {
    Def { name, code: "Mã", heads: &[] }
}

const fn of(name: &'static str, code: &'static str, heads: &'static [&'static str]) -> Def {
    Def { name, code, heads }
}

pub(crate) const PEOPLE: &str = "Người phụ trách";
pub(crate) const BUILDINGS: &str = "Tòa nhà";
pub(crate) const FLOORS: &str = "Tầng";
pub(crate) const ROOMS: &str = "Phòng";
pub(crate) const RACKS: &str = "Tủ rack";
pub(crate) const DEVICES: &str = "Thiết bị";
pub(crate) const CHECKS: &str = "Kiểm dịch vụ";
pub(crate) const DEPENDS: &str = "Phụ thuộc";
pub(crate) const THRESHOLDS: &str = "Ngưỡng mong muốn";
pub(crate) const ROTA: &str = "Lịch trực";
pub(crate) const WORK: &str = "Bảo trì";
pub(crate) const WORK_ON: &str = "Bảo trì - thiết bị";
pub(crate) const RULES: &str = "Luật nhật ký";
pub(crate) const SETTINGS: &str = "Cài đặt chung";
pub(crate) const RISKS: [&str; 3] = ["Rủi ro", "Việc cần làm", "Biện pháp"];

/// In the order they are imported: what is named by a code comes before what names it.
pub(crate) const SHEETS: &[Def] = &[
    sheet(PEOPLE),
    sheet("Nhà cung cấp"),
    sheet("Hợp đồng"),
    of(BUILDINGS, "Mã", &["Tên", "Tên ngắn", "X (m)", "Y (m)", "Rộng (m)", "Sâu (m)"]),
    of(FLOORS, "Mã", &["Mã tòa nhà", "Tên", "Tên ngắn", "Mức"]),
    of(ROOMS, "Mã", &["Mã tầng", "Tên", "Loại phòng", "X (m)", "Y (m)", "Rộng (m)", "Sâu (m)"]),
    of(RACKS, "Mã", &["Tên", "Mã phòng", "Số U", "X (m)", "Y (m)", "Hướng quay", "Hãng", "Model", "Số sê-ri"]),
    sheet("VLAN"),
    sheet("Dải IP"),
    of(
        DEVICES,
        "Mã",
        &[
            "Tên",
            "Loại",
            "Địa chỉ",
            "Mã phòng",
            "Mã tủ rack",
            "U dưới cùng",
            "Mặt tủ",
            "Số U chiếm",
            "X (m)",
            "Y (m)",
            "Hãng",
            "Model",
            "Số sê-ri",
            "Nối qua",
            "Cổng nối qua",
            "Mã máy chủ chứa",
            "Nền ảo hóa",
            "Quan trọng",
            "Hỏi mỗi (giây)",
            "Số lần hỏng",
            "Tạm dừng",
            "Người phụ trách",
            "Ghi chú",
        ],
    ),
    sheet("Đường internet"),
    sheet("Nối cổng"),
    of("Máy chủ và máy ảo", "Mã thiết bị", &[]),
    sheet("Sao lưu"),
    sheet("Lưu trữ"),
    of("UPS", "Mã thiết bị", &[]),
    sheet("Cấp điện"),
    sheet("Cảm biến và IoT"),
    of("Máy in", "Mã thiết bị", &[]),
    of("Camera", "Mã thiết bị", &[]),
    sheet("Wi-Fi"),
    sheet("Ứng dụng"),
    sheet("Cơ sở dữ liệu"),
    sheet("Đám mây"),
    sheet(DEPENDS),
    of(
        CHECKS,
        "Mã",
        &[
            "Tên",
            "Loại kiểm",
            "Kiểm tra gì",
            "Cổng",
            "Nội dung phải có",
            "Mã HTTP",
            "Máy chủ tên",
            "Bản ghi",
            "Chứng chỉ nội bộ",
            "Mã thiết bị",
            "Hỏi mỗi (giây)",
            "Bật",
        ],
    ),
    sheet("AD DNS DHCP"),
    sheet("Tên miền"),
    sheet("Bản quyền"),
    sheet(THRESHOLDS),
    of(ROTA, "Mã", &["Mã người", "Thứ trong tuần", "Từ giờ", "Đến giờ", "Từ ngày", "Đến ngày"]),
    of(WORK, "Mã", &["Tên việc", "Bắt đầu", "Kết thúc", "Lặp lại", "Người làm", "Ảnh hưởng"]),
    of(WORK_ON, "Mã bảo trì", &["Mã thiết bị"]),
    of(RULES, "Mã luật", &["Bật", "Số lần"]),
    of(SETTINGS, "Khóa", &["Giá trị"]),
    of(
        RISKS[0],
        "Mã",
        &[
            "Rủi ro",
            "Mô tả",
            "Nguyên nhân",
            "Hậu quả",
            "Lĩnh vực",
            "Chức năng NIST CSF",
            "Nơi",
            "Người chịu trách nhiệm",
            "Khả năng xảy ra trước kiểm soát",
            "Tác động trước kiểm soát",
            "Khả năng xảy ra hiện nay",
            "Tác động hiện nay",
            "Cách xử lý",
            "Trạng thái",
            "Ngày nhận ra",
            "Ngày soát lại",
            "Ngày đóng",
            "Phiếu liên quan",
        ],
    ),
    of(RISKS[1], "Mã", &["Mã rủi ro", "Việc cần làm", "Người làm", "Hạn", "Tiến độ %", "Trạng thái", "Ghi chú"]),
    of(RISKS[2], "Mã", &["Mã rủi ro", "Biện pháp", "Loại", "Hiệu quả", "Lần thử gần nhất", "Bằng chứng"]),
];

/// Typed on a page by hand, never read from a file: the sheet, or the column of a sheet, and that page.
pub(crate) const TYPED_SHEETS: &[(&str, &str)] = &[("Kết nối đọc", "/connect/links"), ("Kênh cảnh báo", "/alert/ways")];
pub(crate) const TYPED_COLUMNS: &[(&str, &str, &str)] = &[
    (PEOPLE, "Tài khoản Windows", "/base/access"),
    (PEOPLE, "Quyền trong phần mềm", "/base/access"),
    (FLOORS, "File ảnh mặt bằng", "/plan"),
    (DEVICES, "Mã kết nối đọc", "/connect/links"),
];

/// Sheets of the template that hold help, not data.
const GUIDES: &[&str] = &["Hướng dẫn", "Câu lệnh cho AI", "Từ điển cột", "Danh mục", "Tự kiểm", "Tự kiểm chi tiết"];

/// The largest file that is taken.
pub(crate) const LARGEST: usize = 7 << 20;

pub(crate) struct Line {
    /// The row as Excel counts it.
    pub no: usize,
    pub cells: Vec<String>,
}

pub(crate) struct Tab {
    pub def: &'static Def,
    pub heads: Vec<String>,
    pub lines: Vec<Line>,
}

impl Tab {
    /// The cell of a line under a head; "" when the sheet has no such column.
    pub fn get<'a>(&self, line: &'a Line, head: &str) -> &'a str {
        self.heads.iter().position(|h| h == head).and_then(|i| line.cells.get(i)).map_or("", String::as_str)
    }
}

#[derive(Default)]
pub(crate) struct Book {
    pub tabs: Vec<Tab>,
    /// Sheets nobody here knows, with how many rows they have.
    pub unknown: Vec<(String, usize)>,
    /// Typed sheets and columns that have something in them: where, how many rows, and the page.
    pub typed: Vec<(String, usize, &'static str)>,
}

impl Book {
    pub fn tab(&self, name: &str) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.def.name == name)
    }
}

/// The head as the product writes it, when only the writing differs.
fn known(def: &Def, head: &str) -> String {
    let want = fold(head);
    let kind = register::kind(def.name).into_iter().flat_map(|k| k.fields.iter().map(|f| f.vi));
    [def.code]
        .into_iter()
        .chain(def.heads.iter().copied())
        .chain(kind)
        .chain(TYPED_COLUMNS.iter().filter(|t| t.0 == def.name).map(|t| t.1))
        .find(|k| fold(k) == want)
        .map_or_else(|| head.split_whitespace().collect::<Vec<_>>().join(" "), str::to_string)
}

pub(crate) fn read(bytes: Vec<u8>) -> Result<Book> {
    if bytes.len() > LARGEST {
        return Err(refuse("Tệp lớn quá 7 MB.", "The file is larger than 7 MB."));
    }
    let sheets = sheet::read_placed(bytes).map_err(|_| {
        refuse(
            "Không đọc được tệp này. Hãy dùng tệp Excel dạng .xlsx làm từ tệp mẫu của trang này.",
            "This file cannot be read. Use an Excel file (.xlsx) made from the sample of this page.",
        )
    })?;
    let mut book = Book::default();
    for (name, rows) in sheets {
        let want = fold(&name);
        let filled = |r: &[String]| r.iter().any(|c| !c.is_empty());
        let mut rows = rows.into_iter().enumerate().filter(|(_, r)| filled(r));
        let head = rows.next().map(|(_, r)| r);
        let lines: Vec<Line> = rows.map(|(i, cells)| Line { no: i + 1, cells }).collect();
        if GUIDES.iter().any(|g| fold(g) == want) {
            continue;
        }
        if let Some((typed, page)) = TYPED_SHEETS.iter().find(|t| fold(t.0) == want) {
            if !lines.is_empty() {
                book.typed.push((typed.to_string(), lines.len(), page));
            }
            continue;
        }
        let Some(def) = SHEETS.iter().find(|d| fold(d.name) == want) else {
            book.unknown.push((name, lines.len()));
            continue;
        };
        if book.tab(def.name).is_some() {
            return Err(refuse(format!("Tệp có hai trang {}.", def.name), format!("The file has the sheet {} twice.", def.name)));
        }
        let heads: Vec<String> = head.unwrap_or_default().iter().map(|h| if h.is_empty() { String::new() } else { known(def, h) }).collect();
        if let Some(twice) = heads.iter().enumerate().find(|(i, h)| !h.is_empty() && heads[..*i].contains(h)) {
            let (sheet, column) = (def.name, twice.1);
            return Err(refuse(format!("Trang {sheet} có hai cột {column}."), format!("The sheet {sheet} has the column {column} twice.")));
        }
        let tab = Tab { def, heads, lines };
        for (_, column, page) in TYPED_COLUMNS.iter().filter(|t| t.0 == def.name) {
            let n = tab.lines.iter().filter(|l| !tab.get(l, column).is_empty()).count();
            if n > 0 {
                book.typed.push((format!("{} · {column}", def.name), n, page));
            }
        }
        book.tabs.push(tab);
    }
    if book.tabs.is_empty() {
        return Err(refuse(
            "Tệp này không có trang nào của tệp mẫu để nhập.",
            "This file has none of the sheets of the sample that can be imported.",
        ));
    }
    Ok(book)
}

//! For auditors: what this installation is, who may do what, what leaves the server and what is kept. Figures come from the running
//! installation; the rest describes how the product is built.

use crate::{Result, brand, copy, db, desk::*, html, html::Html, say, user};
use rusqlite::OptionalExtension;

fn lines(all: Vec<(String, String)>) -> Html {
    all.into_iter().map(|(what, how)| html!("<dt>{}</dt><dd>{}</dd>", what, how)).collect()
}

fn facts(title: String, all: Vec<(String, String)>) -> Html {
    card(&title, html!("<dl>{}</dl>", lines(all)))
}

pub fn page(v: &Visit) -> Result<Answer> {
    let version = env!("CARGO_PKG_VERSION");
    let one = |sql: &str| -> Result<i64> { Ok(v.db.query_row(sql, [], |r| r.get(0))?) };

    // Auditors come in as readers, and who may do what is their first question: names and roles are here for every reader, paths are not.
    let grants = user::grants(v.db)?;
    let rows = grants
        .iter()
        .map(|g| {
            let kind = if g.group { say!(v, "Nhóm Windows", "Windows group") } else { say!(v, "Tài khoản Windows", "Windows account") };
            row(&[two(plain(&g.name), &kind), plain(v.lang.pick(g.role.name()))])
        })
        .collect();
    let heads = [say!(v, "Ai", "Who"), say!(v, "Quyền", "Role")];
    let made: Option<(i64, Option<i64>)> =
        v.db.query_row("SELECT made,proven FROM base_key WHERE kind='emergency'", [], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let key = match made {
        None => say!(v, "Chưa có.", "There is none."),
        Some((at, None)) => {
            let at = moment(v, at);
            say!(v, "Tạo {at}, chưa thử lại.", "Made {at}, not tried yet.")
        }
        Some((at, Some(_))) => {
            let at = moment(v, at);
            say!(v, "Tạo {at}, đã thử lại.", "Made {at} and tried.")
        }
    };
    let used: Option<i64> = v.db.query_row("SELECT MAX(at) FROM base_audit WHERE who=?1", [user::name_of("emergency")], |r| r.get(0))?;
    let used = used
        .map(|t| moment(v, t))
        .map(|t| say!(v, " Thao tác gần nhất bằng khóa khẩn cấp: {t}.", " Last change made with an emergency key: {t}."))
        .unwrap_or_default();
    let screens = one("SELECT COUNT(*) FROM base_screen WHERE withdrawn IS NULL")?;
    let people = card(
        &say!(v, "Ai được làm gì", "Who may do what"),
        html!(
            "{}<dl>{}</dl>",
            table(&heads.each_ref().map(String::as_str), rows, &say!(v, "Chưa có ai.", "Nobody yet.")),
            lines(vec![
                (
                    say!(v, "Đăng nhập", "Sign-in"),
                    say!(
                        v,
                        "Bằng tài khoản Windows, qua IIS. Phần mềm không giữ mật khẩu của ai. Quyền được kiểm trên máy chủ ở mỗi trang và mỗi thao tác; quyền bị thu hồi mất hiệu lực ngay ở lần bấm tiếp theo.",
                        "With the Windows account, through IIS. The software keeps nobody's password. The role is checked at the server for every page and every change; one that is taken back ends with the next click."
                    )
                ),
                (say!(v, "Khóa khẩn cấp", "Emergency key"), format!("{key}{used}")),
                (
                    say!(v, "Màn hình TV", "TV screens"),
                    say!(
                        v,
                        "{screens} màn hình đang dùng. Mỗi màn hình có địa chỉ riêng, chỉ đọc, chỉ mở được trong mạng nội bộ, không hiện địa chỉ thiết bị hay tài khoản nào.",
                        "{screens} in use. Each has an address of its own that only reads, opens only from the internal network and shows no address of a device and no account."
                    )
                ),
            ])
        ),
    );

    let (mut told, failed) = v.gather(|p| p.facts.map(|f| f(v)));
    let mut out = vec![(
        say!(v, "Nói chung", "In general"),
        say!(
            v,
            "Phần mềm không tự gọi Internet, không gửi số liệu về nhà sản xuất, không tự tải bản mới. Chỉ có những kết nối dưới đây, do người có quyền nhập.",
            "The software calls nothing on the internet by itself, reports nothing to its maker and loads no update. There are only the connections below, entered by people with the right to do so."
        ),
    )];
    out.extend(told.extract_if(.., |f| f.goes_out).map(|f| (f.what, f.text)));
    let second = db::setting(v.db, copy::SECOND)?.unwrap_or_default();
    out.push((
        say!(v, "Bản sao dữ liệu", "Copies of the data"),
        if second.is_empty() {
            say!(v, "Chỉ trên máy chủ này.", "On this server only.")
        } else if v.may(user::Role::Admin) {
            say!(v, "Cả ở thư mục thứ hai: {second}", "Also in a second folder: {second}")
        } else {
            say!(v, "Cả ở một thư mục thứ hai.", "Also in a second folder.")
        },
    ));
    if !failed.is_empty() {
        let which = failed.join(", ");
        out.push((say!(v, "Không đọc được", "Could not be read"), say!(v, "Thiếu phần của: {which}", "Missing here: {which}")));
    }

    let (entries, first): (i64, Option<i64>) = v.db.query_row("SELECT COUNT(*),MIN(at) FROM base_audit", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let since = first.map(|t| moment(v, t)).unwrap_or_default();
    let (fine, mut copies) = copy::state(v)?;
    // The reason can name a folder.
    if !fine && !v.may(user::Role::Admin) {
        copies = say!(
            v,
            "Lần sao lưu gần nhất không thành hoặc đã quá lâu. Quản trị viên xem được lý do.",
            "The last copy failed or is too old. An administrator can see why."
        );
    }
    let mut kept = vec![(
        say!(v, "Nhật ký thao tác", "Audit log"),
        if entries == 0 {
            say!(v, "Chưa có mục nào.", "No entry yet.")
        } else {
            say!(
                v,
                "{entries} mục từ {since}. Phần mềm không có cách sửa hay xóa một mục; chính cơ sở dữ liệu cũng từ chối.",
                "{entries} entries since {since}. The software has no way to change or delete one, and the database refuses it too."
            )
        },
    )];
    kept.extend(told.into_iter().map(|f| (f.what, f.text)));
    kept.push((
        say!(v, "Mật khẩu của hệ thống khác", "Passwords of other systems"),
        say!(
            v,
            "Được Windows khóa theo máy chủ này (DPAPI), không hiện lại, không nằm trong nhật ký.",
            "Sealed by Windows for this server (DPAPI), never shown again and not in any log."
        ),
    ));
    kept.push((say!(v, "Sao lưu", "Copies"), copies));

    let built = vec![
        (
            say!(v, "Hai chương trình", "Two programs"),
            say!(
                v,
                "Trang web chạy sau IIS. Một dịch vụ Windows đo thiết bị, gửi cảnh báo và sao lưu, kể cả khi không ai mở trang. Cả hai dùng một tệp dữ liệu SQLite trên máy chủ này.",
                "The pages run behind IIS. A Windows service asks the devices, sends alerts and makes the copies, also when nobody has a page open. Both use one SQLite file on this server."
            ),
        ),
        (
            say!(v, "Tài khoản", "Accounts"),
            say!(
                v,
                "Bộ cài tạo tài khoản riêng cho dịch vụ và cho trang web, không phải quản trị viên. Chỉ hai tài khoản này và quản trị viên máy chủ mở được thư mục dữ liệu.",
                "The installer gives the service and the pages accounts of their own that are not administrators. Only these two and the administrators of the server open the data folder."
            ),
        ),
        (
            say!(v, "Kết nối vào", "Incoming"),
            say!(
                v,
                "Chỉ qua IIS, ở địa chỉ và cổng của trang này. Chỉ nhận máy trong mạng nội bộ.",
                "Only through IIS, at the address and port of this site, and only from machines in the internal network."
            ),
        ),
        (
            say!(v, "Cập nhật", "Updates"),
            say!(
                v,
                "Quản trị viên chạy bộ cài bản mới. Bộ cài sao lưu dữ liệu trước và tự trở về bản cũ nếu bản mới không chạy. Mỗi bản phát hành có mã SHA-256 và chứng thực nơi tạo ra.",
                "An administrator runs the new installer. It copies the data first and goes back by itself if the new version does not run. Every release has its SHA-256 and a proof of where it was built."
            ),
        ),
        (
            say!(v, "Gỡ bỏ", "Removal"),
            say!(
                v,
                "Bộ gỡ không đụng đến trang khác trên IIS. Dữ liệu được giữ, trừ khi quản trị viên yêu cầu xóa.",
                "The uninstaller leaves the other sites of IIS alone. The data stays unless the administrator asks to delete it."
            ),
        ),
    ];
    let mut body = facts(say!(v, "Cách hoạt động", "How it works"), built);
    body.push(people);
    body.push(facts(say!(v, "Điều gì rời máy chủ", "What leaves the server"), out));
    body.push(facts(say!(v, "Điều gì được giữ", "What is kept"), kept));
    let (org, at) = (db::setting(v.db, brand::NAME)?.unwrap_or_default(), moment(v, v.now));
    let head = say!(v, "Phiên bản {version}, xem lúc {at}. In trang này để đưa vào hồ sơ.", "Version {version}, seen {at}. Print this page for the file.");
    Ok(Answer::Page(Page {
        title: say!(v, "Cho kiểm toán", "For auditors"),
        sub: plain(&if org.is_empty() { head } else { format!("{org}. {head}") }),
        right: link_button("/base/log", &say!(v, "Nhật ký thao tác", "Audit log")),
        body,
        ..Page::default()
    }))
}

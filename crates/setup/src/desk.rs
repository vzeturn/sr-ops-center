//! The page "Set up from Excel": the file, what would happen, the import and the way back.

use crate::book::{self, Book};
use crate::run::{self, Fault, Report};
use crate::{back, copies};
use base::{
    Result,
    db,
    demo::Demo,
    desk::{Act, Answer, Done, Page, Part, View, Visit, bytes, card, form, hidden, link, link_button, plain, refuse, row, table},
    html::Html,
    html,
    rusqlite::OptionalExtension,
    say, text,
    user::Role,
};

pub(crate) const DESK: Part = Part {
    group: ("Vận hành", "Operations"),
    views: &[
        View { path: "", menu: Some(("Nhập hạ tầng", "Set up from Excel")), need: Role::Admin, build: front },
        View { path: "sample", menu: None, need: Role::Admin, build: sample },
        View { path: "empty", menu: None, need: Role::Admin, build: empty },
        View { path: "back", menu: None, need: Role::Admin, build: sure },
    ],
    acts: &[Act { path: "take", need: Role::Admin, run: take }, Act { path: "back", need: Role::Admin, run: go_back }],
    ..Part::EMPTY
};

const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

fn file(name: &str, bytes: &[u8]) -> Result<Answer> {
    Ok(Answer::File { name: name.into(), kind: XLSX, bytes: bytes.to_vec() })
}

fn sample(_: &Visit) -> Result<Answer> {
    file("mau-ha-tang.xlsx", include_bytes!("../static/mau-ha-tang.xlsx"))
}

fn empty(_: &Visit) -> Result<Answer> {
    file("ha-tang-trong.xlsx", include_bytes!("../static/ha-tang-trong.xlsx"))
}

fn stamp(ms: i64) -> String {
    text::local(ms).format("%Y-%m-%d %H:%M").to_string()
}

fn typed_page(v: &Visit, page: &str) -> String {
    match page {
        "/connect/links" => say!(v, "Kết nối đọc thiết bị", "Links that read devices"),
        "/alert/ways" => say!(v, "Kênh cảnh báo", "Alert channels"),
        "/base/access" => say!(v, "Người dùng và quyền", "Users and rights"),
        _ => say!(v, "Sơ đồ mặt bằng", "Floor plan"),
    }
}

/// The last import and the copy made before it, if the copy is still there.
fn last(v: &Visit) -> Result<Option<(i64, String, String)>> {
    let run: Option<(i64, String, String)> = v
        .db
        .query_row("SELECT at,who,copy FROM setup_run ORDER BY id DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?;
    Ok(run.filter(|r| std::path::Path::new(&r.2).is_file()))
}

fn pick(v: &Visit) -> Html {
    let label = say!(v, "Tệp Excel (.xlsx) đã điền, tối đa 7 MB", "The filled Excel file (.xlsx), 7 MB at most");
    form(
        "setup/take",
        html!(
            "<label for=\"file\">{}</label><input id=\"file\" type=\"file\" accept=\".xlsx\" data-into=\"book\" data-as=\"bytes\"><textarea id=\"book\" name=\"book\" hidden></textarea><button class=\"btn main\" name=\"go\" value=\"0\">{}</button>",
            label,
            say!(v, "Xem sẽ có gì", "See what would happen")
        ),
    )
}

fn no_way_back(v: &Visit) -> String {
    say!(
        v,
        "Đây là bản dùng thử: khi nhập không có bản sao và không có nút quay lại.",
        "This is the demo: an import makes no copy and there is no way back."
    )
}

fn front(v: &Visit) -> Result<Answer> {
    let mut body = Vec::new();
    let how = say!(
        v,
        "Tải tệp mẫu về, điền dữ liệu của mình, rồi chọn tệp ở đây. Chưa có gì được ghi cho đến khi bạn bấm Nhập. Tên trang và tên cột trong tệp là tiếng Việt, kể cả khi dùng trang này bằng tiếng Anh.",
        "Download the sample, fill in your own data, then choose the file here. Nothing is written before you press Import. The names of the sheets and columns in the file are Vietnamese, also when this page is in English."
    );
    body.push(card(
        &say!(v, "1. Tệp mẫu", "1. The workbook"),
        html!(
            "<p>{}</p>{} {}",
            how,
            link_button("/setup/sample", &say!(v, "Tệp mẫu có ví dụ", "Sample with examples")),
            link_button("/setup/empty", &say!(v, "Tệp trống", "Empty file"))
        ),
    ));
    body.push(card(&say!(v, "2. Chọn tệp", "2. Choose the file"), pick(v)));
    let typed = say!(
        v,
        "Mật khẩu và khóa không bao giờ được đọc từ tệp. Những phần này gõ trực tiếp trên trang:",
        "No password or key is ever read from a file. These are typed on their own pages:"
    );
    let pages: Html = ["/connect/links", "/alert/ways", "/base/access", "/plan"]
        .iter()
        .map(|p| html!("<li>{}</li>", link(p, &typed_page(v, p))))
        .collect();
    body.push(card(&say!(v, "Gõ bằng tay", "Typed by hand"), html!("<p>{}</p><ul>{}</ul>", typed, pages)));
    if v.demo != Demo::Off {
        body.push(html!("<p class=\"sub\">{}</p>", no_way_back(v)));
    } else {
        body.push(card(&say!(v, "Quay lại", "Way back"), way_back(v)?));
    }
    Ok(Answer::Page(Page {
        title: say!(v, "Nhập hạ tầng", "Set up from Excel"),
        body: body.into_iter().collect(),
        ..Page::default()
    }))
}

fn way_back(v: &Visit) -> Result<Html> {
    let mut out = Vec::new();
    let wish: Option<(i64, Option<i64>, Option<String>)> =
        v.db.query_row("SELECT at,done,fault FROM setup_back WHERE id=1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
    if let Some((at, done, fault)) = wish {
        let asked = stamp(at);
        let what = match (done, fault.as_deref()) {
            (Some(done), _) => {
                let done = stamp(done);
                say!(v, "Đã quay lại lúc {done}.", "The data was taken back at {done}.")
            }
            (_, Some("void")) => say!(
                v,
                "Yêu cầu quay lại lúc {asked} đã quá 10 phút nên bỏ. Hãy kiểm tra dịch vụ đang chạy rồi bấm lại.",
                "The wish to go back of {asked} was older than 10 minutes and is void. Check that the service runs, then ask again."
            ),
            (_, Some(fault)) => say!(v, "Không quay lại được: {fault}", "Going back did not work: {fault}"),
            _ if back::waiting(v.db, v.now)? => say!(
                v,
                "Đang chờ dịch vụ đưa dữ liệu về, yêu cầu lúc {asked}. Tải lại trang sau vài giây.",
                "Waiting for the service to take the data back, asked at {asked}. Reload the page in a few seconds."
            ),
            _ => say!(v, "Yêu cầu quay lại lúc {asked} đã quá 10 phút nên bỏ.", "The wish to go back of {asked} is older than 10 minutes and void."),
        };
        out.push(html!("<p>{}</p>", what));
    }
    match last(v)? {
        Some((at, who, _)) => {
            let at = stamp(at);
            let text = say!(v, "Lần nhập gần nhất: {at}, người nhập: {who}.", "Last import: {at}, by {who}.");
            out.push(html!("<p>{}</p>{}", text, link_button("/setup/back", &say!(v, "Quay lại trước lần nhập này", "Go back to before this import"))));
        }
        None => out.push(html!("<p class=\"sub\">{}</p>", say!(v, "Chưa có lần nhập nào để quay lại.", "There is no import to go back from."))),
    }
    Ok(out.into_iter().collect())
}

fn sure(v: &Visit) -> Result<Answer> {
    if v.demo != Demo::Off {
        return Ok(Answer::Missing);
    }
    let Some((at, _, _)) = last(v)? else { return Ok(Answer::Missing) };
    let at = stamp(at);
    let warning = say!(
        v,
        "Mọi dữ liệu trở lại như trước lần nhập lúc {at}. Tất cả những gì được ghi từ đó đến nay cũng mất theo: cả những sửa bằng tay, sự cố, số đo. Trạng thái hiện tại được giữ trước thành một bản sao.",
        "All data returns to what it was before the import of {at}. Everything written since then goes back too: changes by hand, incidents, measurements. The present state is kept as a copy first."
    );
    let button = html!("<button class=\"btn main\">{}</button>", say!(v, "Đồng ý, quay lại", "Yes, go back"));
    Ok(Answer::Page(Page {
        title: say!(v, "Quay lại trước lần nhập", "Go back to before the import"),
        body: card(&say!(v, "Xác nhận", "Confirm"), html!("<p>{}</p>{}", warning, form("setup/back", html!("{}{}", hidden("sure", "1"), button)))),
        ..Page::default()
    }))
}

fn go_back(v: &Visit) -> Result<Done> {
    if v.demo != Demo::Off {
        return Err(refuse(no_way_back(v), no_way_back(v)));
    }
    if v.sent.get("sure") != "1" {
        return Ok(Done::Go("/setup/back".into()));
    }
    let Some((_, _, copy)) = last(v)? else {
        return Err(refuse("Không còn bản sao để quay lại.", "There is no copy to go back to any more."));
    };
    back::ask(v.db, v.now, &v.who.name, &copy)?;
    Ok(Done::Go("/setup".into()))
}

fn take(v: &Visit) -> Result<Done> {
    let sent = v.sent.get("book");
    if sent.is_empty() {
        return Err(refuse("Hãy chọn tệp .xlsx trước.", "Choose the .xlsx file first."));
    }
    let data = bytes(sent).ok_or_else(|| refuse("Tệp gửi lên bị hỏng. Hãy chọn lại.", "The file arrived broken. Choose it again."))?;
    let book = book::read(data)?;
    let picked = v.sent.get("picked") == "1";
    let names: Vec<&str> = v.sent.0.iter().filter(|(k, _)| k == "s").map(|(_, n)| n.as_str()).collect();
    let ticked = |name: &str| !picked || names.contains(&name);
    let go = v.sent.get("go") == "1";
    if go && back::waiting(v.db, v.now)? {
        return Err(refuse(
            "Đang chờ quay lại lần nhập trước. Hãy đợi xong rồi nhập.",
            "A way back is waiting to be done. Import after it.",
        ));
    }
    // The trial is the import itself, taken back at the end.
    v.db.execute_batch("SAVEPOINT setup_take")?;
    let done = run::run(v, &book, &ticked).and_then(|report| {
        let keep = go && report.faults.is_empty();
        if keep {
            copies::keep(v)?;
            let [added, changed, same] = report.total();
            db::audit(v.db, v.now, &v.who.name, "setup.import", "setup", &format!("added {added}, changed {changed}, same {same}"))?;
        }
        Ok((report, keep))
    });
    let keep = matches!(done, Ok((_, true)));
    v.db.execute_batch(if keep { "RELEASE setup_take" } else { "ROLLBACK TO setup_take; RELEASE setup_take" })?;
    let (report, written) = done?;
    Ok(Done::Show(result(v, &book, &report, &ticked, written, sent)))
}

fn faults(v: &Visit, all: &[Fault]) -> Html {
    let heads = [say!(v, "Trang", "Sheet"), say!(v, "Dòng", "Row"), say!(v, "Cột", "Column"), say!(v, "Cần làm gì", "What to do")];
    let rows = all.iter().map(|f| row(&[plain(&f.sheet), plain(&f.row.to_string()), plain(&f.column), plain(&f.what)])).collect();
    table(&heads.each_ref().map(String::as_str), rows, "")
}

fn result(v: &Visit, book: &Book, report: &Report, ticked: &dyn Fn(&str) -> bool, written: bool, sent: &str) -> Page {
    let mut body = Vec::new();
    let [added, changed, same] = report.total();
    let errors = report.faults.len();
    let summary = if written {
        say!(v, "Đã nhập: {added} thêm mới, {changed} thay đổi, {same} giữ nguyên.", "Imported: {added} added, {changed} changed, {same} the same.")
    } else if errors > 0 {
        say!(v, "Chưa ghi gì: có {errors} lỗi cần sửa trong tệp.", "Nothing was written: {errors} errors in the file need to be repaired.")
    } else {
        say!(v, "Xem thử, chưa ghi gì: {added} thêm mới, {changed} thay đổi, {same} giữ nguyên.", "A trial, nothing written: {added} added, {changed} changed, {same} the same.")
    };
    body.push(html!("<p role=\"status\"><strong>{}</strong></p>", summary));
    if errors > 0 {
        body.push(card(&say!(v, "Lỗi", "Errors"), faults(v, &report.faults)));
    }
    if !report.warnings.is_empty() {
        body.push(card(&say!(v, "Lưu ý", "Warnings"), faults(v, &report.warnings)));
    }

    // The sheets of the file with their ticks; the file goes along, so that it is not chosen again.
    let heads = [say!(v, "Trang", "Sheet"), say!(v, "Dòng", "Rows"), say!(v, "Thêm mới", "Added"), say!(v, "Thay đổi", "Changed"), say!(v, "Giữ nguyên", "Same")];
    let rows = book
        .tabs
        .iter()
        .map(|t| {
            let name = t.def.name;
            let n = report.tally.iter().find(|n| n.0 == name).map_or([0; 3], |n| n.1);
            let tick = html!(
                "<label><input type=\"checkbox\" name=\"s\" value=\"{}\"{}> {}</label>",
                name,
                if ticked(name) { html!(" checked") } else { html!("") },
                name
            );
            row(&[tick, plain(&t.lines.len().to_string()), plain(&n[0].to_string()), plain(&n[1].to_string()), plain(&n[2].to_string())])
        })
        .collect();
    let again = say!(v, "Xem lại", "See again");
    let import = say!(v, "Nhập các trang đã đánh dấu", "Import the ticked sheets");
    body.push(card(
        &say!(v, "Các trang", "Sheets"),
        form(
            "setup/take",
            html!(
                "{}{}<textarea name=\"book\" hidden>{}</textarea><button class=\"btn\" name=\"go\" value=\"0\">{}</button> <button class=\"btn main\" name=\"go\" value=\"1\">{}</button>",
                table(&heads.each_ref().map(String::as_str), rows, ""),
                hidden("picked", "1"),
                sent,
                again,
                import
            ),
        ),
    ));

    if !book.typed.is_empty() {
        let heads = [say!(v, "Trong tệp", "In the file"), say!(v, "Dòng", "Rows"), say!(v, "Gõ ở trang", "Type it on")];
        let rows = book.typed.iter().map(|(what, n, page)| row(&[plain(what), plain(&n.to_string()), link(page, &typed_page(v, page))])).collect();
        body.push(card(&say!(v, "Không nhập từ tệp: gõ bằng tay", "Not imported: type it by hand"), table(&heads.each_ref().map(String::as_str), rows, "")));
    }
    let mut unused: Vec<Html> = book
        .unknown
        .iter()
        .map(|(name, n)| row(&[plain(name), plain(&say!(v, "cả trang", "the whole sheet")), plain(&n.to_string())]))
        .collect();
    unused.extend(report.unused.iter().map(|(sheet, column, n)| row(&[plain(sheet), plain(column), plain(&n.to_string())])));
    if !unused.is_empty() {
        let heads = [say!(v, "Trang", "Sheet"), say!(v, "Cột", "Column"), say!(v, "Dòng", "Rows")];
        body.push(card(&say!(v, "Không dùng đến", "Not used"), table(&heads.each_ref().map(String::as_str), unused, "")));
    }
    if v.demo != Demo::Off {
        body.push(html!("<p class=\"sub\">{}</p>", no_way_back(v)));
    }
    Page { title: say!(v, "Nhập hạ tầng", "Set up from Excel"), right: link_button("/setup", &say!(v, "Tệp khác", "Another file")), body: body.into_iter().collect(), ..Page::default() }
}

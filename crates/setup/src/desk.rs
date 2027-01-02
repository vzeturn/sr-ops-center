//! The page "Set up from Excel": the file, what would happen, the import and the way back.

use crate::back;
use crate::book::{self, Book};
use crate::run::{self, Fault, Report};
use base::{
    Ctx, Result, copy, db,
    demo::Demo,
    desk::{Act, Answer, Done, Page, Part, View, Visit, bytes, card, form, hidden, link, link_button, plain, refuse, row, table},
    html,
    html::Html,
    rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params},
    say, text,
    user::Role,
};
use std::path::PathBuf;

pub(crate) const DESK: Part = Part {
    group: ("Vận hành", "Operations"),
    views: &[
        View { path: "", menu: Some(("Nhập hạ tầng", "Set up from Excel")), need: Role::Admin, build: front },
        View { path: "sample", menu: None, need: Role::Admin, build: sample },
        View { path: "empty", menu: None, need: Role::Admin, build: empty },
        View { path: "back", menu: None, need: Role::Admin, build: sure },
    ],
    acts: &[Act { path: "back", need: Role::Admin, run: go_back }],
    // Its trial may take long; nobody else waits for that.
    aside: &[Act { path: "take", need: Role::Admin, run: take }],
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
    say!(v, "Đây là bản dùng thử: khi nhập không có bản sao và không có nút quay lại.", "This is the demo: an import makes no copy and there is no way back.")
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
    let pages: Html = ["/connect/links", "/alert/ways", "/base/access", "/plan"].iter().map(|p| html!("<li>{}</li>", link(p, &typed_page(v, p)))).collect();
    body.push(card(&say!(v, "Gõ bằng tay", "Typed by hand"), html!("<p>{}</p><ul>{}</ul>", typed, pages)));
    if v.demo == Demo::Shown {
        body.push(html!("<p class=\"sub\">{}</p>", no_way_back(v)));
    } else {
        body.push(card(&say!(v, "Quay lại", "Way back"), way_back(v)?));
    }
    Ok(Answer::Page(Page { title: say!(v, "Nhập hạ tầng", "Set up from Excel"), body: body.into_iter().collect(), ..Page::default() }))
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
    match back::last(v.db)? {
        Some(back::Import { at, who, .. }) => {
            let at = stamp(at);
            let text = say!(v, "Lần nhập gần nhất: {at}, người nhập: {who}.", "Last import: {at}, by {who}.");
            out.push(html!("<p>{}</p>{}", text, link_button("/setup/back", &say!(v, "Quay lại trước lần nhập này", "Go back to before this import"))));
        }
        None => out.push(html!("<p class=\"sub\">{}</p>", say!(v, "Chưa có lần nhập nào để quay lại.", "There is no import to go back from."))),
    }
    Ok(out.into_iter().collect())
}

fn sure(v: &Visit) -> Result<Answer> {
    if v.demo == Demo::Shown {
        return Ok(Answer::Missing);
    }
    let Some(run) = back::last(v.db)? else { return Ok(Answer::Missing) };
    let at = stamp(run.at);
    let warning = say!(
        v,
        "Mọi dữ liệu trở lại như trước lần nhập lúc {at}. Tất cả những gì được ghi từ phút đó đến nay cũng mất theo: cả những sửa bằng tay, sự cố, số đo. Trạng thái hiện tại được giữ trước thành một bản sao.",
        "All data returns to what it was before the import of {at}. Everything written since that minute goes back too: changes by hand, incidents, measurements. The present state is kept as a copy first."
    );
    let stays = say!(
        v,
        "Giữ như hiện nay: quyền của mọi người, khóa, màn hình treo tường, kênh cảnh báo và kết nối đã tắt, khóa của các kết nối. Sau đó mọi người phải đăng nhập lại.",
        "These stay as they are now: the rights of everybody, keys, wall screens, alert channels and links that are switched off, the keys of the links. Afterwards everybody has to sign in again."
    );
    let button = html!("<button class=\"btn main\">{}</button>", say!(v, "Đồng ý, quay lại", "Yes, go back"));
    Ok(Answer::Page(Page {
        title: say!(v, "Quay lại trước lần nhập", "Go back to before the import"),
        body: card(
            &say!(v, "Xác nhận", "Confirm"),
            html!(
                "<p>{}</p><p>{}</p>{}",
                warning,
                stays,
                form("setup/back", html!("{}{}{}{}", hidden("sure", "1"), hidden("run", &run.id.to_string()), hidden("run_at", &run.at.to_string()), button))
            ),
        ),
        ..Page::default()
    }))
}

fn go_back(v: &Visit) -> Result<Done> {
    if v.demo == Demo::Shown {
        return Err(refuse(no_way_back(v), no_way_back(v)));
    }
    if v.sent.get("sure") != "1" {
        return Ok(Done::Go("/setup/back".into()));
    }
    // Pressed twice: the first wish is being served.
    if back::waiting(v.db, v.now)? {
        return Ok(Done::Go("/setup".into()));
    }
    let Some(run) = back::last(v.db)? else {
        return Err(refuse("Không còn bản sao để quay lại.", "There is no copy to go back to any more."));
    };
    // A number alone is not enough: after a way back the next import gets the same one again.
    if v.sent.get("run") != run.id.to_string() || v.sent.get("run_at") != run.at.to_string() {
        return Err(refuse(
            "Trang xác nhận này không thuộc lần nhập gần nhất, nên chưa làm gì. Hãy mở lại trang Nhập hạ tầng và xem lại.",
            "This confirmation does not belong to the last import, so nothing was done. Open the page Set up from Excel again and look.",
        ));
    }
    back::ask(v.db, v.now, &v.who.name, &run)?;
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
        return Err(refuse("Đang chờ quay lại lần nhập trước. Hãy đợi xong rồi nhập.", "A way back is waiting to be done. Import after it."));
    }
    let began = state(v.db)?;
    let report = tried(v, &book, &ticked)?;
    let written = go && report.faults.is_empty();
    if written {
        import(v, &book, &ticked, &report, &began)?;
    }
    Ok(Done::Show(result(v, &book, &report, &ticked, written, sent)))
}

/// The trial is the import itself, done on a copy of the data that is thrown away.
pub(crate) fn tried(v: &Visit, book: &Book, ticked: &dyn Fn(&str) -> bool) -> Result<Report> {
    let trial = copy::Trial::of(v.db).map_err(|e| {
        eprintln!("setup: no trial: {e:#}");
        refuse(
            "Không làm được bản xem thử, chưa ghi gì. Hãy kiểm tra chỗ trống trên đĩa và quyền ghi vào thư mục copies.",
            "No trial could be made, nothing was written. Check the free space on the disk and the right to write into the folder copies.",
        )
    })?;
    let tx = trial.unchecked_transaction()?;
    run::run(&Visit { c: Ctx { db: &tx, now: v.now, lang: v.lang }, ..*v }, book, ticked)
}

/// The last import, and the wish to go back with what came of it.
pub(crate) type State = (Option<(i64, i64)>, Option<(i64, Option<i64>, Option<String>)>);

/// What tells that somebody imported or asked for the way back meanwhile.
pub(crate) fn state(db: &Connection) -> Result<State> {
    let run = db.query_row("SELECT id,at FROM setup_run ORDER BY id DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    Ok((run, db.query_row("SELECT at,done,fault FROM setup_back WHERE id=1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?))
}

/// Writes what the trial found good. Before it a copy is made, if anything is going to change.
pub(crate) fn import(v: &Visit, book: &Book, ticked: &dyn Fn(&str) -> bool, tried: &Report, began: &State) -> Result<()> {
    let [added, changed, same] = tried.total();
    let kept = if v.demo == Demo::Shown || added + changed == 0 { None } else { Some(keep(v)?) };
    let done = (|| {
        let tx = Transaction::new_unchecked(v.db, TransactionBehavior::Immediate)?;
        if back::waiting(v.db, v.now)? || state(v.db)? != *began {
            return Err(meanwhile());
        }
        let report = run::run(v, book, ticked)?;
        if !report.faults.is_empty() || report.tally != tried.tally {
            return Err(meanwhile());
        }
        if let Some(kept) = &kept {
            v.db.execute("INSERT INTO setup_run(at,who,copy) VALUES(?1,?2,?3)", params![v.now, v.who.name, kept.display().to_string()])?;
        }
        db::audit(v.db, v.now, &v.who.name, "setup.import", "setup", &format!("added {added}, changed {changed}, same {same}"))?;
        Ok(tx.commit()?)
    })();
    if done.is_err()
        && let Some(kept) = kept
        && let Err(e) = std::fs::remove_file(&kept)
    {
        eprintln!("{}: {e}", kept.display());
    }
    done
}

fn meanwhile() -> base::Error {
    refuse(
        "Dữ liệu vừa được người khác thay đổi trong lúc nhập, nên chưa ghi gì. Hãy bấm Xem lại rồi nhập.",
        "Somebody else changed the data during this import, so nothing was written. Press See again, then import.",
    )
}

/// Without a copy there is no import.
fn keep(v: &Visit) -> Result<PathBuf> {
    let made = copy::folder(v.db).ok_or_else(|| base::anyhow!("no folder")).and_then(|folder| copy::make(v.db, &folder, v.now));
    made.map_err(|e| {
        eprintln!("setup: no copy: {e:#}");
        refuse(
            "Không làm được bản sao trước khi nhập, nên chưa ghi gì. Hãy kiểm tra chỗ trống trên đĩa.",
            "No copy could be made before the import, so nothing was written. Check the free space on the disk.",
        )
    })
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
        say!(
            v,
            "Xem thử, chưa ghi gì: {added} thêm mới, {changed} thay đổi, {same} giữ nguyên.",
            "A trial, nothing written: {added} added, {changed} changed, {same} the same."
        )
    };
    body.push(html!("<p role=\"status\"><strong>{}</strong></p>", summary));
    if errors > 0 {
        body.push(card(&say!(v, "Lỗi", "Errors"), faults(v, &report.faults)));
    }
    if !report.warnings.is_empty() {
        body.push(card(&say!(v, "Lưu ý", "Warnings"), faults(v, &report.warnings)));
    }

    // The sheets of the file with their ticks; the file goes along, so that it is not chosen again.
    let heads =
        [say!(v, "Trang", "Sheet"), say!(v, "Dòng", "Rows"), say!(v, "Thêm mới", "Added"), say!(v, "Thay đổi", "Changed"), say!(v, "Giữ nguyên", "Same")];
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
    let mut unused: Vec<Html> =
        book.unknown.iter().map(|(name, n)| row(&[plain(name), plain(&say!(v, "cả trang", "the whole sheet")), plain(&n.to_string())])).collect();
    unused.extend(report.unused.iter().map(|(sheet, column, n)| row(&[plain(sheet), plain(column), plain(&n.to_string())])));
    if !unused.is_empty() {
        let heads = [say!(v, "Trang", "Sheet"), say!(v, "Cột", "Column"), say!(v, "Dòng", "Rows")];
        body.push(card(&say!(v, "Không dùng đến", "Not used"), table(&heads.each_ref().map(String::as_str), unused, "")));
    }
    if v.demo == Demo::Shown {
        body.push(html!("<p class=\"sub\">{}</p>", no_way_back(v)));
    }
    Page {
        title: say!(v, "Nhập hạ tầng", "Set up from Excel"),
        right: link_button("/setup", &say!(v, "Tệp khác", "Another file")),
        body: body.into_iter().collect(),
        ..Page::default()
    }
}

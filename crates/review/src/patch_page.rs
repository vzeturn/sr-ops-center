//! "Bản vá và lỗ hổng": which devices lack important updates, the ones that matter first.

use crate::{
    desk::page,
    patches::{self, Line, State},
    script,
};
use base::{Result, desk::*, html, html::Html, say, user::Role};

const TITLE: (&str, &str) = ("Bản vá và lỗ hổng", "Patches and weaknesses");

fn state(v: &Visit, line: &Line) -> Html {
    let limit = line.limit;
    let (look, words) = match line.state {
        State::OverUnknown => (Look::Bad, say!(v, "Thiếu bản vá, không rõ ngày vá", "Missing updates, last patch not known")),
        State::Over(days) => (Look::Bad, say!(v, "Quá hạn {days} ngày", "{days} day(s) over")),
        State::Unknown => (Look::Warn, say!(v, "Không rõ", "Not known")),
        State::Within => (Look::Info, say!(v, "Còn trong hạn {limit} ngày", "Within the {limit} days")),
        State::Good => (Look::Good, say!(v, "Đủ bản vá", "Nothing missing")),
    };
    Mark(look, words).html()
}

fn listed(v: &Visit, lines: &[Line]) -> Html {
    let rows = lines
        .iter()
        .map(|l| {
            let data = l.row.as_ref();
            let weight = if l.critical { say!(v, "Quan trọng", "Critical") } else { String::new() };
            let missing = data.and_then(|r| r.missing).map_or_else(|| "?".into(), |n| n.to_string());
            let patched = data.and_then(|r| r.patched.clone()).unwrap_or_else(|| "?".into());
            let looked = data.map_or_else(|| "?".into(), |r| r.looked.clone());
            let cves = data.map_or("", |r| &r.cves);
            let silent = data.and_then(|r| r.silent.as_ref()).map_or_else(String::new, |d| say!(v, "Không trả lời ngày {d}", "No answer on {d}"));
            row(&[
                two(link(&format!("/base/device?id={}", l.asset), &l.name), &weight),
                state(v, l),
                two(plain(&missing), cves),
                plain(&patched),
                two(plain(&looked), &silent),
            ])
        })
        .collect();
    let heads = [
        say!(v, "Thiết bị", "Device"),
        say!(v, "Tình trạng", "State"),
        say!(v, "Thiếu", "Missing"),
        say!(v, "Vá lần cuối", "Last patch"),
        say!(v, "Ngày xem", "Looked"),
    ];
    table(&heads.each_ref().map(String::as_str), rows, &say!(v, "Chưa có thiết bị nào.", "No devices yet."))
}

fn strangers(v: &Visit) -> Result<Option<Html>> {
    let rows: Vec<Html> =
        v.db.prepare("SELECT machine,missing,looked FROM review_stranger ORDER BY machine LIMIT 500")?
            .query_map([], |r| {
                let (machine, missing, looked): (String, Option<i64>, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
                Ok(row(&[plain(&machine), plain(&missing.map_or_else(|| "?".into(), |n| n.to_string())), plain(&looked)]))
            })?
            .collect::<std::result::Result<_, _>>()?;
    if rows.is_empty() {
        return Ok(None);
    }
    let heads = [say!(v, "Máy", "Machine"), say!(v, "Thiếu", "Missing"), say!(v, "Ngày xem", "Looked")];
    Ok(Some(card(&say!(v, "Không tìm thấy trong danh sách thiết bị", "Not found among the devices"), table(&heads.each_ref().map(String::as_str), rows, ""))))
}

pub fn view(v: &Visit) -> Result<Answer> {
    let lines = patches::lines(v.db, v.now)?;
    let mut body = card(&say!(v, "Thiết bị", "Devices"), listed(v, &lines));
    if let Some(card) = strangers(v)? {
        body.push(card);
    }
    if v.may(Role::Operator) {
        let fields = html!(
            "<p>{}</p><textarea readonly spellcheck=\"false\">{}</textarea><p class=\"hint\">{}</p><label for=\"file\">{}</label><input id=\"file\" type=\"file\" accept=\".csv,.txt\" data-into=\"text\">{}<div class=\"row\">{}</div>",
            say!(
                v,
                "Chạy lệnh PowerShell này (chỉ đọc) trên từng máy hoặc với danh sách tên máy, rồi chọn tệp patches.csv.",
                "Run this PowerShell (it only reads) on each machine or for a list of names, then choose the file patches.csv."
            ),
            script::PATCHES,
            say!(
                v,
                "Cột: máy, ngày vá gần nhất, số bản vá quan trọng còn thiếu, mã CVE (để trống được), ngày xem.",
                "Columns: machine, day of the last patch, missing important updates, CVE ids (may be empty), day of the look."
            ),
            say!(v, "Tệp", "File"),
            area("text", &say!(v, "Nội dung", "Content"), ""),
            button(&say!(v, "Xem trước", "Look first"), true)
        );
        body.push(card(&say!(v, "Lấy danh sách mới", "Take in a new list"), form("review/patch-look", fields)));
    }
    Ok(page(v.lang.pick(TITLE).to_string(), body))
}

pub fn look(v: &Visit) -> Result<Done> {
    let input = v.sent.raw("text");
    let seen = patches::look(v.db, input, v.now)?;
    let (changed, same, older, unknown, refused) = (seen.changed.len(), seen.same, seen.older, seen.strangers.len(), seen.refused.len());
    let mut body = html!(
        "<p>{}</p>",
        say!(
            v,
            "Mới hơn: {changed}. Như cũ: {same}. Cũ hơn dữ liệu đã có (không nhận): {older}. Không tìm thấy: {unknown}. Dòng không nhận: {refused}.",
            "Newer: {changed}. The same: {same}. Older than what is known (not taken): {older}. Not found: {unknown}. Refused lines: {refused}."
        )
    );
    if !seen.strangers.is_empty() {
        let names: Vec<&str> = seen.strangers.iter().map(|r| r.machine.as_str()).collect();
        let names = names.join(", ");
        body.push(html!("<p>{}</p>", say!(v, "Không phải thiết bị nào: {names}.", "No device of these names: {names}.")));
    }
    if !seen.refused.is_empty() {
        let rows = seen.refused.iter().map(|r| row(&[plain(&r.line.to_string()), plain(v.lang.pick((r.why[0], r.why[1])))])).collect();
        let heads = [say!(v, "Dòng", "Line"), say!(v, "Lý do", "Reason")];
        body.push(card(&say!(v, "Dòng không nhận", "Refused lines"), table(&heads.each_ref().map(String::as_str), rows, "")));
    }
    let run =
        html!("<textarea name=\"text\" hidden>{}</textarea><div class=\"row\">{}</div>", input, button(&say!(v, "Nhập danh sách", "Take the list in"), true));
    body.push(form("review/patch-take", run));
    body.push(html!("<p>{}</p>", link("/review/patches", &say!(v, "Quay lại", "Back"))));
    Ok(Done::Show(Page { title: say!(v, "Xem trước bản vá", "A look at the patches"), body, ..Page::default() }))
}

pub fn take(v: &Visit) -> Result<Done> {
    patches::take(v.db, v.now, &v.who.name, v.sent.raw("text"))?;
    Ok(Done::Go("/review/patches".into()))
}

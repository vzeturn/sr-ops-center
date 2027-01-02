//! "Rà soát quyền". Account names are personal data: this page shows them to an operator or more, a reader sees numbers.

use crate::{
    desk::page,
    due,
    rights::{self, Member, Members, Run},
    script,
};
use base::{Result, desk::*, html, html::Html, refuse, say, text, user::Role};
use std::collections::BTreeMap;

const TITLE: (&str, &str) = ("Rà soát quyền", "Review of rights");

fn status(v: &Visit, runs: &[Run]) -> Result<Html> {
    let now_quarter = rights::quarter(v.now);
    let done = runs.iter().find_map(|r| r.closed.filter(|_| r.quarter == now_quarter));
    let (mark, words) = match (done, due::due_at(v.db)?) {
        (_, None) => (Look::Quiet, say!(v, "Chưa có danh sách nào.", "No list yet.")),
        (_, Some(at)) if v.now >= at => {
            let day = text::day(at);
            (Look::Bad, say!(v, "Quá hạn rà soát từ ngày {day}.", "The review is overdue since {day}."))
        }
        (Some(at), _) => {
            let day = text::day(at);
            (Look::Good, say!(v, "Quý {now_quarter} đã rà soát ngày {day}.", "{now_quarter} was reviewed on {day}."))
        }
        (None, Some(at)) => {
            let day = text::day(at);
            (Look::Warn, say!(v, "Quý {now_quarter} chưa rà soát. Hạn: {day}.", "{now_quarter} is not reviewed yet. Due: {day}."))
        }
    };
    Ok(html!("<p>{} {}</p>", Mark(mark, now_quarter.clone()).html(), words))
}

fn enabled(v: &Visit, m: &Member) -> String {
    match m.enabled {
        Some(true) => say!(v, "Đang bật", "Enabled"),
        Some(false) => say!(v, "Đã tắt", "Disabled"),
        None => "?".into(),
    }
}

fn cells(v: &Visit, m: &Member) -> Vec<Html> {
    let seen = if m.seen.is_empty() { "?".to_string() } else { m.seen.clone() };
    vec![plain(&m.grp), two(plain(&m.account), &m.name), plain(&enabled(v, m)), plain(&seen)]
}

fn heads(v: &Visit) -> [String; 4] {
    [say!(v, "Nhóm", "Group"), say!(v, "Tài khoản", "Account"), say!(v, "Trạng thái", "State"), say!(v, "Đăng nhập lần cuối", "Last sign-in")]
}

fn member_table(v: &Visit, all: &[&Member], nothing: &str) -> Html {
    let heads = heads(v);
    table(&heads.each_ref().map(String::as_str), all.iter().map(|m| row(&cells(v, m))).collect(), nothing)
}

fn numbers(v: &Visit, members: &Members) -> Html {
    let mut groups: BTreeMap<&str, usize> = BTreeMap::new();
    for m in members.values() {
        *groups.entry(&m.grp).or_default() += 1;
    }
    let rows = groups.into_iter().map(|(g, n)| row(&[plain(g), plain(&n.to_string())])).collect();
    let heads = [say!(v, "Nhóm", "Group"), say!(v, "Số tài khoản", "Accounts")];
    table(&heads.each_ref().map(String::as_str), rows, &say!(v, "Chưa có danh sách nào.", "No list yet."))
}

fn review(v: &Visit, run: &Run, members: &Members) -> Result<Html> {
    let marks = rights::marks(v.db, run.id)?;
    let mut heads = heads(v).to_vec();
    heads.push(say!(v, "Trả lời", "Answer"));
    let (keep, remove) = (say!(v, "Giữ", "Keep"), say!(v, "Gỡ", "Remove"));
    let mut left = 0;
    let rows = members
        .iter()
        .map(|(key, m)| {
            let mark = marks.get(key);
            left += usize::from(mark.is_none());
            let told = match mark {
                Some(a) if a.keep => Mark(Look::Good, keep.clone()).html(),
                Some(_) => Mark(Look::Bad, remove.clone()).html(),
                None => Mark(Look::Warn, say!(v, "Chưa trả lời", "No answer")).html(),
            };
            let now = mark.map_or("", |a| if a.keep { "keep" } else { "remove" });
            let fields = html!(
                "{}{}<div class=\"row\">{}{}{}</div>",
                hidden("run", run.id),
                hidden("key", key),
                choice(
                    "keep",
                    &say!(v, "Quyết định", "Decision"),
                    now,
                    [(String::new(), "…"), ("keep".into(), keep.as_str()), ("remove".into(), remove.as_str())]
                ),
                field("reason", &say!(v, "Lý do", "Reason"), mark.map_or("", |a| a.reason.as_str()), ""),
                button(&say!(v, "Ghi", "Save"), false)
            );
            let mut cells = cells(v, m);
            cells.push(html!("{}{}", told, form("review/mark", fields)));
            row(&cells)
        })
        .collect();
    let close = html!(
        "<p>{}</p>{}{}<div class=\"row\">{}</div>",
        say!(
            v,
            "Còn {left} dòng chưa trả lời. Chỉ đóng được khi mọi dòng đã có câu trả lời.",
            "{left} line(s) without an answer. A review closes only when every line has one."
        ),
        hidden("run", run.id),
        field(
            "control",
            &say!(v, "Mã biện pháp kiểm soát", "Code of the control"),
            "",
            &say!(
                v,
                "Đúng mã trong sổ rủi ro; để trống được. Có mã thì đợt này là bằng chứng.",
                "Exactly the code in the risk register; may be empty. With a code this review is a proof."
            )
        ),
        button(&say!(v, "Đóng đợt rà soát", "Close the review"), true)
    );
    let since = text::day(run.opened);
    let title = say!(v, "Đợt rà soát đang mở từ ngày {since}", "The review open since {since}");
    let mut body = card(&title, table(&heads.iter().map(String::as_str).collect::<Vec<_>>(), rows, ""));
    body.push(card(&say!(v, "Đóng", "Close"), form("review/close", close)));
    Ok(body)
}

fn import(v: &Visit) -> Html {
    let fields = html!(
        "<p>{}</p><textarea readonly spellcheck=\"false\">{}</textarea><p class=\"hint\">{}</p><label for=\"file\">{}</label><input id=\"file\" type=\"file\" accept=\".csv,.txt\" data-into=\"text\">{}<div class=\"row\">{}</div>",
        say!(
            v,
            "Chạy lệnh PowerShell này (chỉ đọc) trên máy có công cụ Active Directory, rồi chọn tệp high-rights.csv. Phần mềm không tự đăng nhập vào AD.",
            "Run this PowerShell (it only reads) on a machine with the Active Directory tools, then choose the file high-rights.csv. The software does not sign in to AD."
        ),
        script::MEMBERS,
        say!(
            v,
            "Cột: nhóm, tài khoản, tên, đang bật, đăng nhập lần cuối. Nhóm không có trong danh sách mới thì giữ nguyên thành viên cũ; một dòng chỉ có tên nhóm nghĩa là nhóm trống.",
            "Columns: group, account, name, enabled, last sign-in. A group that is not in the new list keeps its members; a line with only the group name says it is empty."
        ),
        say!(v, "Tệp", "File"),
        area("text", &say!(v, "Nội dung", "Content"), ""),
        button(&say!(v, "Xem trước", "Look first"), true)
    );
    card(&say!(v, "Lấy danh sách mới", "Take in a new list"), form("review/look", fields))
}

pub fn view(v: &Visit) -> Result<Answer> {
    let runs = rights::runs(v.db)?;
    let members = rights::current(v.db)?;
    let tasks = rights::open_tasks(v.db)?;
    let title = v.lang.pick(TITLE).to_string();
    let mut body = card(&say!(v, "Quý này", "This quarter"), status(v, &runs)?);
    if !v.may(Role::Operator) {
        let n = tasks.len();
        body.push(card(&say!(v, "Số liệu", "Numbers"), numbers(v, &members)));
        body.push(html!("<p>{}</p>", say!(v, "Đang chờ gỡ: {n}.", "Waiting to be removed: {n}.")));
        return Ok(page(title, body));
    }
    let new: Vec<&Member> = due::alarms(v.db, "new")?.iter().flat_map(|(_, about)| about.split('\n')).filter_map(|k| members.get(k)).collect();
    if !new.is_empty() {
        let mut first = card(&say!(v, "Thành viên mới trong nhóm quyền cao", "New members of groups with high rights"), member_table(v, &new, ""));
        first.push(body);
        body = first;
    }
    let open = runs.iter().find(|r| r.closed.is_none());
    match open {
        Some(run) => body.push(review(v, run, &members)?),
        None if !members.is_empty() => {
            let start = html!("<div class=\"row\">{}</div>", button(&say!(v, "Mở đợt rà soát", "Open a review"), true));
            let mut list = form("review/open", start);
            let all: Vec<&Member> = members.values().collect();
            list.push(member_table(v, &all, ""));
            body.push(card(&say!(v, "Ai đang có quyền cao", "Who holds high rights"), list));
        }
        None => {}
    }
    if !tasks.is_empty() {
        let heads = [say!(v, "Nhóm", "Group"), say!(v, "Tài khoản", "Account"), say!(v, "Lý do", "Reason"), say!(v, "Từ ngày", "Since")];
        let rows = tasks.iter().map(|t| row(&[plain(&t.grp), plain(&t.account), plain(&t.reason), plain(&text::day(t.opened))])).collect();
        body.push(card(&say!(v, "Việc phải gỡ", "To be removed"), table(&heads.each_ref().map(String::as_str), rows, "")));
    }
    body.push(import(v));
    let closed: Vec<Html> = runs
        .iter()
        .filter_map(|r| r.closed.map(|at| (r, at)))
        .map(|(r, at)| {
            row(&[plain(&r.quarter), plain(&text::day(at)), plain(&r.closed_by), plain(&r.control), link(&format!("/review/csv?id={}", r.id), "CSV")])
        })
        .collect();
    let heads =
        [say!(v, "Quý", "Quarter"), say!(v, "Ngày đóng", "Closed"), say!(v, "Người đóng", "By"), say!(v, "Biện pháp", "Control"), say!(v, "Tệp", "File")];
    let nothing = say!(v, "Chưa đóng đợt nào.", "No review closed yet.");
    body.push(card(&say!(v, "Các đợt đã đóng", "Closed reviews"), table(&heads.each_ref().map(String::as_str), closed, &nothing)));
    Ok(page(title, body))
}

pub fn csv(v: &Visit) -> Result<Answer> {
    let runs = rights::runs(v.db)?;
    let Some(run) = runs.iter().find(|r| Some(r.id) == v.id && r.closed.is_some()) else { return Ok(Answer::Missing) };
    let heads = [
        say!(v, "Quý", "Quarter"),
        say!(v, "Nhóm", "Group"),
        say!(v, "Tài khoản", "Account"),
        say!(v, "Tên", "Name"),
        say!(v, "Đang bật", "Enabled"),
        say!(v, "Đăng nhập lần cuối", "Last sign-in"),
        say!(v, "Quyết định", "Decision"),
        say!(v, "Lý do", "Reason"),
        say!(v, "Người trả lời", "Answered by"),
        say!(v, "Ngày trả lời", "Answered on"),
        say!(v, "Người đóng", "Closed by"),
        say!(v, "Ngày đóng", "Closed on"),
    ];
    let bytes = rights::export(v.db, run, &heads.each_ref().map(String::as_str))?.into_bytes();
    Ok(Answer::File { name: format!("review-{}-{}.csv", run.quarter, run.id), kind: "text/csv; charset=utf-8", bytes })
}

pub fn look(v: &Visit) -> Result<Done> {
    let input = v.sent.raw("text");
    let seen = rights::look(v.db, input, v.now)?;
    let (new, gone, same, refused) = (seen.new.len(), seen.gone.len(), seen.same, seen.refused.len());
    let mut body = html!(
        "<p>{}</p>",
        say!(
            v,
            "Mới: {new}. Không còn: {gone}. Như cũ: {same}. Dòng không nhận: {refused}.",
            "New: {new}. Gone: {gone}. The same: {same}. Refused lines: {refused}."
        )
    );
    let none = say!(v, "Không có.", "None.");
    body.push(card(&say!(v, "Mới", "New"), member_table(v, &seen.new.iter().collect::<Vec<_>>(), &none)));
    body.push(card(&say!(v, "Không còn", "Gone"), member_table(v, &seen.gone.iter().collect::<Vec<_>>(), &none)));
    if !seen.silent.is_empty() {
        let names = seen.silent.join(", ");
        body.push(html!("<p>{}</p>", say!(v, "Không có trong danh sách này, giữ như cũ: {names}.", "Not named in this list, kept as they were: {names}.")));
    }
    if !seen.refused.is_empty() {
        let rows = seen.refused.iter().map(|r| row(&[plain(&r.line.to_string()), plain(v.lang.pick((r.why[0], r.why[1])))])).collect();
        let heads = [say!(v, "Dòng", "Line"), say!(v, "Lý do", "Reason")];
        body.push(card(&say!(v, "Dòng không nhận", "Refused lines"), table(&heads.each_ref().map(String::as_str), rows, "")));
    }
    if seen.nothing {
        body.push(html!("<p>{}</p>", say!(v, "Không có gì thay đổi.", "Nothing would change.")));
    } else {
        let run = html!(
            "<textarea name=\"text\" hidden>{}</textarea><div class=\"row\">{}</div>",
            input,
            button(&say!(v, "Nhập danh sách", "Take the list in"), true)
        );
        body.push(form("review/take", run));
    }
    body.push(html!("<p>{}</p>", link("/review", &say!(v, "Quay lại", "Back"))));
    Ok(Done::Show(Page { title: say!(v, "Xem trước danh sách", "A look at the list"), body, ..Page::default() }))
}

pub fn take(v: &Visit) -> Result<Done> {
    rights::take(v.db, v.now, &v.who.name, v.sent.raw("text"))?;
    Ok(Done::Go("/review".into()))
}

pub fn open(v: &Visit) -> Result<Done> {
    rights::open(v.db, v.now, &v.who.name)?;
    Ok(Done::Go("/review".into()))
}

fn run_of(v: &Visit) -> Result<i64> {
    v.sent.get("run").parse().map_err(|_| refuse("Thiếu đợt rà soát.", "The review is missing."))
}

pub fn mark(v: &Visit) -> Result<Done> {
    let keep = match v.sent.get("keep") {
        "keep" => true,
        "remove" => false,
        _ => return Err(refuse("Hãy chọn giữ hoặc gỡ.", "Choose keep or remove.")),
    };
    rights::mark(v.db, v.now, &v.who.name, run_of(v)?, v.sent.raw("key"), keep, v.sent.get("reason"))?;
    Ok(Done::Go("/review".into()))
}

pub fn close(v: &Visit) -> Result<Done> {
    rights::close(v.db, v.now, &v.who.name, v.who.role, run_of(v)?, v.sent.get("control"))?;
    Ok(Done::Go("/review".into()))
}

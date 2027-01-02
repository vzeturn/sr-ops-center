//! The working pages: the overview, the list of a kind, the deadlines and the restore tests.

use crate::{
    devices::Devices,
    due::{self, DAYS, RESTORE_DAYS},
    form::{self, asked, label, shown},
    kinds::{KINDS, Kind, Type},
    restore::{self, Proof, RESULTS},
    share::{self, row_path, when},
    store::{self, Row},
};
use base::{
    Result,
    desk::*,
    html,
    html::Html,
    say,
    text::{self, csv_line, fold},
    user::Role,
};
use std::collections::HashMap;

pub const DESK: Part = Part {
    group: ("Vận hành", "Operations"),
    views: &[
        View { path: "", menu: Some(("Sổ hạ tầng", "Infrastructure register")), need: Role::Reader, build: overview },
        View { path: "list", menu: None, need: Role::Reader, build: list },
        View { path: "csv", menu: None, need: Role::Reader, build: csv },
        View { path: "row", menu: None, need: Role::Reader, build: form::item },
        View { path: "new", menu: None, need: Role::Operator, build: form::new },
        View { path: "deadlines", menu: Some(("Sắp đến hạn", "Deadlines")), need: Role::Reader, build: deadlines },
        View { path: "restore", menu: None, need: Role::Reader, build: restores },
        View { path: "restore-csv", menu: None, need: Role::Reader, build: restore_csv },
    ],
    acts: &[
        Act { path: "save", need: Role::Operator, run: form::save },
        Act { path: "remove", need: Role::Operator, run: form::remove },
        Act { path: "prove", need: Role::Operator, run: prove },
        Act { path: "aside", need: Role::Operator, run: aside },
    ],
    todo: Some(share::todo),
    about: Some(share::about),
    search: Some(share::search),
    settings: &[
        Setting {
            key: DAYS,
            name: ("Nhắc trước hạn (ngày)", "Remind before a deadline (days)"),
            help: (
                "Dùng cho dòng không ghi số ngày riêng trong Sổ hạ tầng. Từ 1 đến 365.",
                "Used for a row of the register that has no number of its own. From 1 to 365.",
            ),
            usual: "30",
            valid: |s| s.parse::<i64>().is_ok_and(|n| (1..=365).contains(&n)),
        },
        Setting {
            key: RESTORE_DAYS,
            name: ("Thử khôi phục sao lưu mỗi (ngày)", "Test a restore of a backup every (days)"),
            help: (
                "Bản sao lưu không có lần thử khôi phục thành công trong chừng ấy ngày thì đến hạn. Từ 1 đến 3650.",
                "A backup without a successful restore test in so many days is due. From 1 to 3650.",
            ),
            usual: "180",
            valid: |s| s.parse::<i64>().is_ok_and(|n| (1..=3650).contains(&n)),
        },
    ],
    ..Part::EMPTY
};

fn page(title: String, right: Html, body: Html) -> Answer {
    Answer::Page(Page { title, right, body, ..Default::default() })
}

fn file(name: String, text: String) -> Answer {
    Answer::File { name, kind: "text/csv; charset=utf-8", bytes: text.into_bytes() }
}

fn overview(v: &Visit) -> Result<Answer> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    for r in store::rows(v.db, None)? {
        *count.entry(r.kind.id).or_default() += 1;
    }
    let lines = KINDS
        .iter()
        .map(|k| {
            let to = format!("/register/list?kind={}", k.id);
            row(&[link(&to, v.lang.pick((k.vi, k.en))), plain(&count.get(k.id).copied().unwrap_or(0).to_string())])
        })
        .collect();
    let heads = [say!(v, "Loại", "Kind"), say!(v, "Số dòng", "Rows")];
    let title = say!(v, "Sổ hạ tầng", "Infrastructure register");
    let right = link_button("/register/deadlines", &say!(v, "Sắp đến hạn", "Deadlines"));
    Ok(page(title, right, html!("<section class=\"card\">{}</section>", table(&[&heads[0], &heads[1]], lines, ""))))
}

/// The rows of the asked kind that fit the search, in the asked order. A column is a key, "" for the code.
fn listed(v: &Visit, kind: &'static Kind, devices: &Devices) -> Result<Vec<(Row, Vec<String>)>> {
    let words = fold(v.sent.get("q"));
    let mut out: Vec<(Row, Vec<String>)> = store::seen(v, Some(kind))?
        .into_iter()
        .map(|r| {
            let values: Vec<String> = kind.fields.iter().map(|f| shown(v.lang, devices, f, r.get(f.key))).collect();
            (r, values)
        })
        .filter(|(r, values)| {
            let all = fold(&format!("{} {}", r.code, values.join(" ")));
            words.split(' ').all(|w| all.contains(w))
        })
        .collect();
    if let Some(at) = kind.fields.iter().position(|f| f.key == v.sent.get("sort")) {
        let number = matches!(kind.fields[at].kind, Type::Number { .. });
        out.sort_by_cached_key(|(_, values)| {
            let n = if number { values[at].parse::<f64>().ok() } else { None };
            // No column holds more than two decimals, so whole hundredths keep the order.
            (n.map(|n| (n * 100.0).round() as i64), fold(&values[at]))
        });
    }
    if v.sent.get("down") == "1" {
        out.reverse();
    }
    Ok(out)
}

fn list(v: &Visit) -> Result<Answer> {
    let kind = asked(v)?;
    let devices = Devices::load(v.db)?;
    let (q, sort, down) = (v.sent.get("q"), v.sent.get("sort"), v.sent.get("down"));
    let head = |key: &str, text: &str| {
        let next = if sort == key && down != "1" { "1" } else { "" };
        let to = format!("/register/list?{}", query(&[("kind", kind.id), ("q", q), ("sort", key), ("down", next)]));
        let arrow = match (sort == key, down == "1") {
            (false, _) => "",
            (true, false) => " ↑",
            (true, true) => " ↓",
        };
        html!("<th scope=\"col\"><a href=\"{}\">{}{}</a></th>", to, text, arrow)
    };
    let code_head = if kind.of_device() { say!(v, "Mã thiết bị", "Device code") } else { say!(v, "Mã", "Code") };
    let heads: Html = std::iter::once(head("", &code_head)).chain(kind.fields.iter().map(|f| head(f.key, label(v.lang, kind, f)))).collect();
    let lines: Vec<Html> = listed(v, kind, &devices)?
        .into_iter()
        .map(|(r, values)| {
            let cells: Vec<Html> = std::iter::once(link(&row_path(r.id), &r.code)).chain(values.iter().map(|x| plain(x))).collect();
            row(&cells)
        })
        .collect();
    let found = if lines.is_empty() {
        html!("<p class=\"sub\">{}</p>", say!(v, "Không có dòng nào.", "There is no row."))
    } else {
        let lines: Html = lines.into_iter().collect();
        html!("<div class=\"wide\"><table><thead><tr>{}</tr></thead><tbody>{}</tbody></table></div>", heads, lines)
    };
    let search = html!(
        "<form class=\"inline\" method=\"get\" action=\"/register/list\">{}{}{}</form>",
        hidden("kind", kind.id),
        field("q", &say!(v, "Tìm", "Search"), q, ""),
        button(&say!(v, "Tìm", "Search"), false)
    );
    let mut right = vec![
        link_button("/register", &say!(v, "Các loại", "All kinds")),
        link_button(&format!("/register/csv?{}", query(&[("kind", kind.id), ("q", q)])), "CSV"),
    ];
    if v.may(Role::Operator) {
        right.push(link_button(&format!("/register/new?kind={}", kind.id), &say!(v, "Thêm", "Add")));
    }
    let name = v.lang.pick((kind.vi, kind.en));
    Ok(page(name.into(), right.into_iter().collect(), html!("<section class=\"card\">{}{}</section>", search, found)))
}

fn csv(v: &Visit) -> Result<Answer> {
    let kind = asked(v)?;
    let devices = Devices::load(v.db)?;
    let code_head = if kind.of_device() { say!(v, "Mã thiết bị", "Device code") } else { say!(v, "Mã", "Code") };
    let heads: Vec<&str> = std::iter::once(code_head.as_str()).chain(kind.fields.iter().map(|f| label(v.lang, kind, f))).collect();
    let mut out = String::from("\u{feff}") + &csv_line(&heads);
    for (r, values) in listed(v, kind, &devices)? {
        let cells: Vec<&str> = std::iter::once(r.code.as_str()).chain(values.iter().map(String::as_str)).collect();
        out += &csv_line(&cells);
    }
    Ok(file(format!("register-{}-{}.csv", kind.id, text::day(v.now)), out))
}

fn deadlines(v: &Visit) -> Result<Answer> {
    let may = v.may(Role::Operator);
    let lines = due::all(v.db, v.now)?
        .into_iter()
        .filter(|d| d.left <= d.lead)
        .map(|d| {
            let (name, _) = due::words(d.what);
            let aside = if d.aside {
                Mark(Look::Quiet, say!(v, "đã bỏ nhắc", "reminder set aside")).html()
            } else if may {
                let fields = [hidden("row", d.row.id), hidden("what", d.what), hidden("due", d.due.as_str())];
                let stop = button(&say!(v, "Bỏ nhắc", "Set aside"), false);
                form("register/aside", fields.into_iter().chain([stop]).collect())
            } else {
                Html::new()
            };
            let of = format!("{} {}", v.lang.pick((d.row.kind.vi, d.row.kind.en)), d.row.code);
            row(&[when(v, d.left).html(), plain(v.lang.pick(name)), two(link(&row_path(d.row.id), &of), &d.title), plain(&d.due), plain(&d.who), aside])
        })
        .collect();
    let heads = [
        say!(v, "Tình trạng", "State"),
        say!(v, "Việc", "What"),
        say!(v, "Dòng", "Row"),
        say!(v, "Ngày", "Day"),
        say!(v, "Người phụ trách", "Responsible"),
        say!(v, "Nhắc", "Reminder"),
    ];
    let heads: Vec<&str> = heads.iter().map(String::as_str).collect();
    let nothing = say!(v, "Không có gì sắp đến hạn.", "Nothing is due soon.");
    let title = say!(v, "Sắp đến hạn", "Deadlines");
    let right = link_button("/register/restore", &say!(v, "Thử khôi phục", "Restore tests"));
    Ok(page(title, right, html!("<section class=\"card\">{}</section>", table(&heads, lines, &nothing))))
}

fn result_name(v: &Visit, result: &str) -> &'static str {
    RESULTS.iter().find(|r| r.0 == result).map_or("", |r| v.lang.pick(r.1))
}

/// The code of every backup by its row, removed ones too: a test is kept for ever.
fn backups(v: &Visit) -> Result<HashMap<i64, String>> {
    Ok(v.db
        .prepare_cached("SELECT id,code FROM register_row WHERE kind='backup'")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<std::result::Result<_, _>>()?)
}

fn restore_heads(v: &Visit) -> [String; 8] {
    [
        say!(v, "Ngày thử", "Day of the test"),
        say!(v, "Bản sao lưu", "Backup"),
        say!(v, "Người thử", "Tested by"),
        say!(v, "Kết quả", "Result"),
        say!(v, "Đã khôi phục gì", "What was restored"),
        say!(v, "Ghi chú", "Note"),
        say!(v, "Mã biện pháp", "Control code"),
        say!(v, "Người ghi", "Written by"),
    ]
}

fn restores(v: &Visit) -> Result<Answer> {
    let backup = match v.id {
        None => None,
        Some(id) => match store::one(v.db, id)?.filter(|r| r.kind.id == "backup") {
            Some(r) => Some(r),
            None => return Ok(Answer::Missing),
        },
    };
    let codes = backups(v)?;
    let lines = restore::tests(v.db, v.id)?
        .into_iter()
        .map(|t| {
            let code = codes.get(&t.backup).map_or("", String::as_str);
            row(&[
                plain(&t.day),
                link(&format!("/register/restore/{}", t.backup), code),
                plain(&t.tester),
                plain(result_name(v, &t.result)),
                plain(&t.restored),
                plain(&t.note),
                plain(&t.control),
                two(plain(&t.login), &moment(&v.c, t.at)),
            ])
        })
        .collect();
    let heads = restore_heads(v);
    let heads: Vec<&str> = heads.iter().map(String::as_str).collect();
    let nothing = say!(v, "Chưa có lần thử khôi phục nào.", "No restore test yet.");
    let history = card(&say!(v, "Các lần thử khôi phục", "Restore tests"), table(&heads, lines, &nothing));
    let csv = match v.id {
        Some(id) => format!("/register/restore-csv/{id}"),
        None => "/register/restore-csv".into(),
    };
    let mut right = vec![link_button(&csv, "CSV")];
    let mut add = Html::new();
    let mut title = say!(v, "Thử khôi phục", "Restore tests");
    if let Some(b) = &backup {
        title = format!("{title}: {}", b.code);
        right.push(link_button(&row_path(b.id), &say!(v, "Về bản sao lưu", "Back to the backup")));
        if v.may(Role::Operator) {
            let results = RESULTS.iter().map(|r| (r.0.to_string(), v.lang.pick(r.1)));
            let fields: Html = [
                hidden("backup", b.id),
                field("day", &say!(v, "Ngày thử *", "Day of the test *"), &text::day(v.now), "2027-01-31"),
                field("tester", &say!(v, "Người thử *", "Tested by *"), &v.who.name, ""),
                choice("result", &say!(v, "Kết quả *", "Result *"), "", std::iter::once((String::new(), "—")).chain(results)),
                field("restored", &say!(v, "Đã khôi phục gì *", "What was restored *"), "", ""),
                area("note", &say!(v, "Ghi chú", "Note"), ""),
                field(
                    "control",
                    &say!(v, "Mã biện pháp", "Control code"),
                    "",
                    &say!(
                        v,
                        "Viết đúng mã của biện pháp trong Sổ rủi ro; có thể để trống. Mã không có ở đó thì lần thử vẫn được lưu nhưng không thành bằng chứng.",
                        "Exactly the code of the control in the risk register; may be empty. With a code that is not there the test is kept but is no proof."
                    ),
                ),
                html!(
                    "<p class=\"hint\">{}</p>",
                    say!(
                        v,
                        "Đã ghi thì giữ mãi, không sửa được. Không ghi mật khẩu ở đây.",
                        "What is written here is kept for ever and cannot be changed. Do not write passwords here."
                    )
                ),
                button(&say!(v, "Ghi lại", "Write down"), true),
            ]
            .into_iter()
            .collect();
            add = card(&say!(v, "Ghi một lần thử", "Write down a test"), form("register/prove", fields));
        }
    }
    Ok(page(title, right.into_iter().collect(), html!("{}{}", add, history)))
}

fn restore_csv(v: &Visit) -> Result<Answer> {
    let codes = backups(v)?;
    let heads = restore_heads(v);
    let heads: Vec<&str> = heads.iter().map(String::as_str).collect();
    let mut out = String::from("\u{feff}") + &csv_line(&heads);
    for t in restore::tests(v.db, v.id)? {
        let code = codes.get(&t.backup).map_or("", String::as_str);
        let by = format!("{} {}", t.login, text::day(t.at));
        out += &csv_line(&[&t.day, code, &t.tester, result_name(v, &t.result), &t.restored, &t.note, &t.control, &by]);
    }
    Ok(file(format!("restore-tests-{}.csv", text::day(v.now)), out))
}

fn prove(v: &Visit) -> Result<Done> {
    let backup = v.number("backup")?;
    let get = |name: &str| v.sent.get(name).to_string();
    let test = Proof {
        day: get("day"),
        tester: get("tester"),
        result: get("result"),
        restored: get("restored"),
        note: get("note"),
        control: get("control"),
        ..Default::default()
    };
    restore::prove(v.db, v.now, &v.who.name, backup, &test)?;
    Ok(Done::Go(format!("/register/restore/{backup}")))
}

fn aside(v: &Visit) -> Result<Done> {
    due::set_aside(v.db, v.now, &v.who.name, v.number("row")?, v.sent.get("what"), v.sent.get("due"))?;
    Ok(Done::Go("/register/deadlines".into()))
}

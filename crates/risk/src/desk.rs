//! The working pages of the register: list and map, one risk with everything that belongs to it, and the workbook.

use crate::{
    LEVELS, Level, Register,
    book::{self, ACTIONS, ALL, By, CONTROLS, CSF, Did, Field, Kind, Outcome, RISKS, Row, Thing, one, rows, save, word},
    register::Due,
};
use base::{
    DAY, Result, db,
    desk::*,
    html,
    html::Html,
    refuse,
    rusqlite::{OptionalExtension, params},
    say,
    text::{self, days_until, fold},
    user::Role,
};
use std::collections::HashMap;

pub const DESK: Part = Part {
    group: ("Rủi ro và kiểm soát", "Risks and controls"),
    views: &[
        View { path: "list", menu: Some(("Sổ rủi ro", "Risk register")), need: Role::Reader, build: list },
        View { path: "item", menu: None, need: Role::Reader, build: item },
        View { path: "edit", menu: None, need: Role::Operator, build: |v| edit(v, &RISKS) },
        View { path: "months", menu: None, need: Role::Reader, build: months },
        View { path: "actions", menu: Some(("Việc cần làm", "Actions")), need: Role::Reader, build: actions },
        View { path: "action", menu: None, need: Role::Operator, build: |v| edit(v, &ACTIONS) },
        View { path: "controls", menu: Some(("Biện pháp", "Controls")), need: Role::Reader, build: controls },
        View { path: "control", menu: None, need: Role::Operator, build: |v| edit(v, &CONTROLS) },
        View { path: "export", menu: None, need: Role::Reader, build: |v| workbook(v, false) },
        View { path: "template", menu: None, need: Role::Reader, build: |v| workbook(v, true) },
        View { path: "import", menu: None, need: Role::Operator, build: import },
    ],
    acts: &[
        Act { path: "save", need: Role::Operator, run: |v| keep(v, &RISKS) },
        Act { path: "action-save", need: Role::Operator, run: |v| keep(v, &ACTIONS) },
        Act { path: "control-save", need: Role::Operator, run: |v| keep(v, &CONTROLS) },
        Act { path: "propose", need: Role::Operator, run: propose },
        Act { path: "decide", need: Role::Operator, run: decide },
        Act { path: "import-look", need: Role::Operator, run: |v| take_in(v, false) },
        Act { path: "import-run", need: Role::Operator, run: |v| take_in(v, true) },
    ],
    todo: Some(todo),
    figures: Some(figures),
    search: Some(search),
    settings: &[
        Setting { key: LEVELS[0].0, name: ("Rủi ro vừa, từ điểm", "Medium risk from"), help: LEVEL_HELP, usual: "5", valid: level_valid },
        Setting { key: LEVELS[1].0, name: ("Rủi ro cao, từ điểm", "High risk from"), help: LEVEL_HELP, usual: "10", valid: level_valid },
        Setting { key: LEVELS[2].0, name: ("Rủi ro rất cao, từ điểm", "Critical risk from"), help: LEVEL_HELP, usual: "20", valid: level_valid },
    ],
    ..Part::EMPTY
};

const LEVEL_HELP: book::Both = ("Điểm là khả năng xảy ra nhân với tác động, từ 1 đến 25.", "The score is likelihood times impact, from 1 to 25.");

fn level_valid(t: &str) -> bool {
    t.parse::<i64>().is_ok_and(|n| (1..=25).contains(&n))
}

fn level_name(v: &Visit, level: Level) -> &'static str {
    v.lang.pick(match level {
        Level::Critical => ("Rất cao", "Critical"),
        Level::High => ("Cao", "High"),
        Level::Medium => ("Vừa", "Medium"),
        Level::Low => ("Thấp", "Low"),
    })
}

fn look(level: Level) -> Look {
    match level {
        Level::Critical => Look::Bad,
        Level::High => Look::Warn,
        Level::Medium => Look::Info,
        Level::Low => Look::Good,
    }
}

fn score(row: &Row, l: &str, i: &str) -> (i64, i64) {
    let n = |k| row[k].parse().unwrap_or(1);
    (n(l), n(i))
}

fn level_mark(v: &Visit, r: &Register, at: (i64, i64)) -> Html {
    let level = r.level(at);
    Mark(look(level), format!("{} {}", level_name(v, level), at.0 * at.1)).html()
}

/// "in 3 days", "4 days late", or nothing.
fn due_text(v: &Visit, day: &str) -> String {
    match days_until(v.now, day) {
        None => String::new(),
        Some(0) => say!(v, "hôm nay", "today"),
        Some(n) if n < 0 => {
            let n = v.lang.count(-n, ("ngày", "day"));
            say!(v, "quá hạn {n}", "{n} late")
        }
        Some(n) => {
            let n = v.lang.count(n, ("ngày", "day"));
            say!(v, "còn {n}", "in {n}")
        }
    }
}

fn day_cell(v: &Visit, day: &str, open: bool) -> Html {
    let Some(left) = days_until(v.now, day) else { return plain("–") };
    if !open {
        return plain(day);
    }
    let text = due_text(v, day);
    let below = if left < 0 { Mark(Look::Bad, text).html() } else { html!("<span class=\"sub\">{}</span>", text) };
    html!("{}<br>{}", day, below)
}

fn named(thing: &Thing, key: &str) -> &'static Field {
    thing.fields.iter().find(|f| f.key == key).expect("a field of the list")
}

fn risk_link(id: i64, row: &Row) -> Html {
    link(&format!("/risk/item/{id}"), &row["title"])
}

/// The risks the filter lets through, the worst first.
fn chosen(v: &Visit, r: &Register) -> Result<Vec<(i64, Row)>> {
    let state = v.sent.get("state");
    let words = fold(v.sent.get("q"));
    let level = v.sent.get("level");
    let field: Option<(i64, i64)> = v.sent.get("l").parse().ok().zip(v.sent.get("i").parse().ok());
    let (l_key, i_key) = if before(v) { ("il", "ii") } else { ("rl", "ri") };
    let csf = v.sent.get("csf");
    let mut all = rows(v.db, &RISKS, "1 ORDER BY t.code", "")?;
    all.retain(|(_, x)| {
        let at = score(x, "rl", "ri");
        let text = || fold(&["code", "title", "description", "owner", "area", "domain", "ticket"].map(|k| x[k].as_str()).join(" "));
        (match state {
            "closed" => x["status"] == "closed",
            "all" => true,
            _ => x["status"] != "closed",
        }) && (level.is_empty() || r.level(at).class() == level)
            && field.is_none_or(|f| f == score(x, l_key, i_key))
            && (csf.is_empty() || x["csf"] == csf || csf == NO_CSF && x["csf"].is_empty())
            && (words.is_empty() || {
                let text = text();
                words.split(' ').all(|w| text.contains(w))
            })
    });
    all.sort_by_key(|(_, x)| {
        let (l, i) = score(x, "rl", "ri");
        std::cmp::Reverse((l * i, i))
    });
    Ok(all)
}

/// The map shows the risks as they were before controls instead of as they are today.
fn before(v: &Visit) -> bool {
    v.sent.get("map") == "before"
}

/// A risk that names no function of the framework.
const NO_CSF: &str = "none";

/// Open risks by the function of the framework and by level. None names one: nothing to show.
fn functions(v: &Visit, r: &Register) -> Html {
    if r.open().all(|i| i.csf.is_none()) {
        return Html::new();
    }
    let mut heads = vec![say!(v, "Chức năng", "Function")];
    heads.extend(Level::ALL.iter().map(|l| level_name(v, *l).to_string()));
    let all = CSF.iter().enumerate().map(|(n, (key, name))| (Some(n), *key, v.lang.pick(*name).to_string()));
    let lines = all
        .chain([(None, NO_CSF, say!(v, "Chưa ghi", "Not said"))])
        .filter(|(n, ..)| n.is_some() || r.open().any(|i| i.csf.is_none()))
        .map(|(n, key, name)| {
            let mut cells = vec![plain(&name)];
            cells.extend(Level::ALL.iter().map(|level| match r.open().filter(|i| i.csf == n && r.level(i.after) == *level).count() {
                0 => plain("–"),
                many => link(&format!("/risk/list?{}", query(&[("csf", key), ("level", level.class())])), &many.to_string()),
            }));
            row(&cells)
        })
        .collect();
    card(
        &say!(v, "Rủi ro chưa đóng theo chức năng NIST CSF", "Risks not closed by NIST CSF function"),
        table(&heads.iter().map(String::as_str).collect::<Vec<_>>(), lines, ""),
    )
}

/// The rows in which every word is found, as the box above the table asks.
fn found(v: &Visit, all: &mut Vec<(i64, Row)>, keys: &[&str]) {
    let words = fold(v.sent.get("q"));
    if !words.is_empty() {
        all.retain(|(_, x)| {
            let text = fold(&keys.iter().map(|k| x[*k].as_str()).collect::<Vec<_>>().join(" "));
            words.split(' ').all(|w| text.contains(w))
        });
    }
}

fn find_box(v: &Visit, state: &str) -> Html {
    html!(
        "<form method=\"get\" class=\"inline\"><div>{}</div>{}{}</form>",
        field("q", &say!(v, "Tìm", "Find"), v.sent.get("q"), ""),
        if state.is_empty() { Html::new() } else { hidden("state", state) },
        button(&say!(v, "Lọc", "Filter"), false)
    )
}

fn map(v: &Visit, r: &Register) -> Html {
    let past = before(v);
    let counts = r.map(if past { |i| i.before } else { |i| i.after });
    let which = if past { "map=before&" } else { "" };
    let body: Html = (1..=5)
        .rev()
        .map(|l| {
            let cells: Html = (1..=5)
                .map(|i| {
                    let class = match look(r.level((l, i))) {
                        Look::Bad => "bad",
                        Look::Warn => "warn",
                        Look::Info => "info",
                        _ => "ok",
                    };
                    let inside = match counts.get(&(l, i)) {
                        Some(n) => link(&format!("/risk/list?{which}l={l}&i={i}"), &n.to_string()),
                        None => Html::new(),
                    };
                    html!("<td class=\"{}\">{}</td>", class, inside)
                })
                .collect();
            html!("<tr><th scope=\"row\">{}</th>{}</tr>", l.to_string(), cells)
        })
        .collect();
    let foot: Html = (1..=5).map(|i| html!("<th scope=\"col\">{}</th>", i.to_string())).collect();
    let other = if past {
        link("/risk/list", &say!(v, "Xem mức hiện nay", "Show the level of today"))
    } else {
        link("/risk/list?map=before", &say!(v, "Xem mức trước kiểm soát", "Show the level before controls"))
    };
    html!(
        "<table class=\"map\"><tbody>{}</tbody><tfoot><tr><td></td>{}</tr></tfoot></table><p class=\"sub\">{} {}</p>",
        body,
        foot,
        say!(
            v,
            "Dọc: khả năng xảy ra. Ngang: tác động. Bấm vào số để xem các rủi ro đó.",
            "Up: likelihood. Across: impact. Choose a number to see those risks."
        ),
        other
    )
}

/// New, closed and open risks at the end of each of the last twelve months.
fn months(v: &Visit) -> Result<Answer> {
    let day = |t: i64| text::local(t).format("%Y-%m-%d").to_string();
    let mut by = Vec::new();
    for back in 0..12 {
        let from = text::month_start(v.now, back);
        let until = if back == 0 { v.now + DAY } else { text::month_start(v.now, back - 1) };
        let (new, closed, open): (i64, i64, i64) = v.db.query_row(
            "SELECT COUNT(*) FILTER(WHERE identified>=?1 AND identified<?2),COUNT(*) FILTER(WHERE status='closed' AND closed>=?1 AND closed<?2),
               COUNT(*) FILTER(WHERE identified<?2 AND (status<>'closed' OR closed>=?2)) FROM risk_item",
            [day(from), day(until)],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        by.push((from, new, closed, open));
    }
    let most = by.iter().map(|m| m.3).max().unwrap_or(0).max(1) as f64;
    let empty = by.iter().all(|m| m.1 + m.2 + m.3 == 0);
    let rows = by
        .into_iter()
        .filter(|_| !empty)
        .map(|(from, new, closed, open)| {
            row(&[
                plain(&text::local(from).format("%m/%Y").to_string()),
                plain(&new.to_string()),
                plain(&closed.to_string()),
                plain(&open.to_string()),
                strip(&say!(v, "{open} rủi ro đang mở", "{open} open risks"), [(0.0, open as f64 / most * 1000.0, "low")].into_iter()),
            ])
        })
        .collect();
    let heads = [
        say!(v, "Tháng", "Month"),
        say!(v, "Mới", "New"),
        say!(v, "Đã đóng", "Closed"),
        say!(v, "Đang mở cuối tháng", "Open at its end"),
        say!(v, "So với tháng nhiều nhất", "Against the highest month"),
    ];
    Ok(Answer::Page(Page {
        title: say!(v, "Rủi ro theo tháng", "Risks by month"),
        sub: plain(&say!(
            v,
            "12 tháng gần nhất, tháng này tính đến hôm nay. Rủi ro được mở lại tính là đang mở từ khi nhận diện",
            "The last 12 months, this one until today. A risk that was opened again counts as open since it was found"
        )),
        right: link_button("/risk/list", &say!(v, "Sổ rủi ro", "Risk register")),
        body: html!(
            "<section class=\"card\">{}</section>",
            table(&heads.each_ref().map(String::as_str), rows, &say!(v, "Chưa có rủi ro nào.", "There is no risk yet."))
        ),
        ..Page::default()
    }))
}

fn list(v: &Visit) -> Result<Answer> {
    let r = Register::load(&v.c)?;
    let all = chosen(v, &r)?;
    let lines = all
        .iter()
        .map(|(id, x)| {
            row(&[
                level_mark(v, &r, score(x, "rl", "ri")),
                level_mark(v, &r, score(x, "il", "ii")),
                two(
                    risk_link(*id, x),
                    &[x["code"].as_str(), &word(v.lang, named(&RISKS, "domain"), &x["domain"]), &x["area"]]
                        .iter()
                        .filter(|t| !t.is_empty())
                        .copied()
                        .collect::<Vec<_>>()
                        .join(" · "),
                ),
                plain(&x["owner"]),
                plain(&word(v.lang, named(&RISKS, "status"), &x["status"])),
                day_cell(v, &x["review"], x["status"] != "closed"),
            ])
        })
        .collect();
    let states = [("", say!(v, "Chưa đóng", "Not closed")), ("closed", say!(v, "Đã đóng", "Closed")), ("all", say!(v, "Tất cả", "All"))];
    let mut levels = vec![(String::new(), say!(v, "Mọi mức", "Every level"))];
    levels.extend(Level::ALL.iter().map(|l| (l.class().to_string(), level_name(v, *l).to_string())));
    let find = html!(
        "<form method=\"get\" class=\"inline\"><div>{}</div><div>{}</div><div>{}</div>{}</form>",
        field("q", &say!(v, "Tìm", "Find"), v.sent.get("q"), ""),
        choice("state", &say!(v, "Trạng thái", "State"), v.sent.get("state"), states.iter().map(|(k, t)| (k.to_string(), t.as_str()))),
        choice("level", &say!(v, "Mức", "Level"), v.sent.get("level"), levels.iter().map(|(k, t)| (k.clone(), t.as_str()))),
        button(&say!(v, "Lọc", "Filter"), false)
    );
    let (open, high, late) = (r.open().count(), r.high(|i| i.after), r.overdue(Due::Review));
    let numbers: Html = [
        (open, say!(v, "rủi ro chưa đóng", "risks not closed")),
        (high, say!(v, "mức cao và rất cao", "high and critical")),
        (r.overdue(Due::Action), say!(v, "việc quá hạn", "actions late")),
        (late, say!(v, "quá hạn soát lại", "reviews late")),
        (r.proposals, say!(v, "đề xuất chờ quyết định", "proposals to decide")),
    ]
    .iter()
    .map(|(n, t)| html!("<div><strong>{}</strong>{}</div>", n.to_string(), t))
    .collect();
    let heads = [
        say!(v, "Mức hiện nay", "Level today"),
        say!(v, "Trước kiểm soát", "Before controls"),
        say!(v, "Rủi ro", "Risk"),
        say!(v, "Người chịu trách nhiệm", "Owner"),
        say!(v, "Trạng thái", "State"),
        say!(v, "Soát lại", "Review"),
    ];
    let nothing = if r.items.is_empty() {
        say!(v, "Sổ rủi ro còn trống. Hãy thêm rủi ro đầu tiên hoặc nhập từ Excel.", "The register is empty. Add the first risk or take in an Excel file.")
    } else {
        say!(v, "Không có rủi ro nào khớp.", "No risk fits.")
    };
    let mut right = link_button("/risk/months", &say!(v, "Theo tháng", "By month"));
    right.push(link_button("/risk/export", &say!(v, "Xuất Excel", "Export to Excel")));
    if v.may(Role::Operator) {
        right.push(link_button("/risk/import", &say!(v, "Nhập từ Excel", "Take in from Excel")));
        right.push(html!("<a class=\"btn main\" href=\"/risk/edit\">{}</a>", say!(v, "Thêm rủi ro", "Add a risk")));
    }
    let n = all.len();
    Ok(Answer::Page(Page {
        title: say!(v, "Sổ rủi ro", "Risk register"),
        sub: plain(&say!(v, "Đang hiện {n} rủi ro, mức cao nhất ở trên", "Showing {n} risks, the highest level first")),
        right,
        body: html!(
            "<div class=\"grid g2\">{}<div>{}{}</div></div><section class=\"card\">{}</section><section class=\"card\">{}</section>",
            card(
                &if before(v) {
                    say!(v, "Bản đồ rủi ro trước kiểm soát", "The map before controls")
                } else {
                    say!(v, "Bản đồ rủi ro hiện nay", "The map of today")
                },
                map(v, &r)
            ),
            card(&say!(v, "Con số chính", "Main numbers"), html!("<div class=\"now\">{}</div>", numbers)),
            functions(v, &r),
            find,
            table(&heads.each_ref().map(String::as_str), lines, &nothing)
        ),
        ..Page::default()
    }))
}

fn action_rows(v: &Visit, all: &[(i64, Row)], with_risk: bool) -> Vec<Html> {
    all.iter()
        .map(|(id, x)| {
            let open = !matches!(x["status"].as_str(), "done" | "cancelled");
            let title = if v.may(Role::Operator) { link(&format!("/risk/action/{id}"), &x["title"]) } else { plain(&x["title"]) };
            let below = if with_risk { format!("{} · {}", x["code"], x["risk"]) } else { x["code"].clone() };
            row(&[
                two(title, &below),
                plain(&x["assignee"]),
                day_cell(v, &x["due"], open),
                plain(&if x["progress"].is_empty() { String::new() } else { format!("{}%", x["progress"]) }),
                plain(&word(v.lang, named(&ACTIONS, "status"), &x["status"])),
            ])
        })
        .collect()
}

fn action_heads(v: &Visit) -> [String; 5] {
    [
        say!(v, "Việc cần làm", "Action"),
        say!(v, "Người làm", "Assigned to"),
        say!(v, "Hạn", "Due"),
        say!(v, "Tiến độ", "Progress"),
        say!(v, "Trạng thái", "State"),
    ]
}

fn control_rows(v: &Visit, all: &[(i64, Row)], with_risk: bool) -> Vec<Html> {
    all.iter()
        .map(|(id, x)| {
            let title = if v.may(Role::Operator) { link(&format!("/risk/control/{id}"), &x["title"]) } else { plain(&x["title"]) };
            let below = if with_risk { format!("{} · {}", x["code"], x["risk"]) } else { x["code"].clone() };
            let effect = named(&CONTROLS, "effectiveness");
            row(&[
                two(title, &below),
                plain(&word(v.lang, named(&CONTROLS, "kind"), &x["kind"])),
                plain(&word(v.lang, effect, &x["effectiveness"])),
                plain(if x["tested"].is_empty() { "–" } else { &x["tested"] }),
                if x["evidence"].is_empty() {
                    Mark(Look::Warn, say!(v, "Chưa có", "None yet")).html()
                } else {
                    html!("<span class=\"said\">{}</span>", x["evidence"])
                },
            ])
        })
        .collect()
}

fn control_heads(v: &Visit) -> [String; 5] {
    [
        say!(v, "Biện pháp", "Control"),
        say!(v, "Loại", "Type"),
        say!(v, "Hiệu quả", "Effect"),
        say!(v, "Lần thử gần nhất", "Last tested"),
        say!(v, "Bằng chứng", "Evidence"),
    ]
}

fn actions(v: &Visit) -> Result<Answer> {
    let closed = v.sent.get("state") == "all";
    let which =
        if closed { "1" } else { "t.status NOT IN ('done','cancelled') AND EXISTS(SELECT 1 FROM risk_item i WHERE i.id=t.risk AND i.status<>'closed')" };
    let mut all = rows(v.db, &ACTIONS, &format!("{which} ORDER BY t.due IS NULL,t.due,t.code"), "")?;
    found(v, &mut all, &["code", "title", "risk", "assignee", "notes"]);
    let n = all.len();
    let (to, name) = if closed {
        ("/risk/actions", say!(v, "Chỉ việc chưa xong", "Only what is open"))
    } else {
        ("/risk/actions?state=all", say!(v, "Xem cả việc đã xong", "With what is done"))
    };
    Ok(Answer::Page(Page {
        title: say!(v, "Việc cần làm", "Actions"),
        sub: plain(&if closed {
            say!(v, "{n} việc, kể cả đã xong", "{n} actions, with what is done")
        } else {
            say!(v, "{n} việc chưa xong, hạn gần nhất ở trên", "{n} open actions, the next due first")
        }),
        right: link_button(to, &name),
        body: html!(
            "<section class=\"card\">{}</section><section class=\"card\">{}</section>",
            find_box(v, v.sent.get("state")),
            table(&action_heads(v).each_ref().map(String::as_str), action_rows(v, &all, true), &say!(v, "Không có việc nào.", "No actions."))
        ),
        ..Page::default()
    }))
}

fn controls(v: &Visit) -> Result<Answer> {
    let mut all = rows(v.db, &CONTROLS, "EXISTS(SELECT 1 FROM risk_item i WHERE i.id=t.risk AND i.status<>'closed') ORDER BY TRIM(t.evidence)<>'',t.code", "")?;
    found(v, &mut all, &["code", "title", "risk", "evidence"]);
    let (n, proven) = (all.len(), all.iter().filter(|(_, x)| !x["evidence"].is_empty()).count());
    Ok(Answer::Page(Page {
        title: say!(v, "Biện pháp kiểm soát", "Controls"),
        sub: plain(&say!(
            v,
            "{n} biện pháp cho các rủi ro chưa đóng, {proven} có bằng chứng",
            "{n} controls of risks that are not closed, {proven} with evidence"
        )),
        body: html!(
            "<section class=\"card\">{}</section><section class=\"card\">{}</section>",
            find_box(v, ""),
            table(&control_heads(v).each_ref().map(String::as_str), control_rows(v, &all, true), &say!(v, "Chưa có biện pháp nào.", "No controls yet."))
        ),
        ..Page::default()
    }))
}

fn item(v: &Visit) -> Result<Answer> {
    let Some(id) = v.id else { return Ok(Answer::Missing) };
    let Some(x) = one(v.db, &RISKS, id)? else { return Ok(Answer::Missing) };
    let r = Register::load(&v.c)?;
    let may = v.may(Role::Operator);
    let open = x["status"] != "closed";
    let mut left = Html::new();
    let texts = ["description", "cause", "consequence"].map(|k| (named(&RISKS, k), &x[k]));
    let texts: Html = texts.iter().filter(|(_, t)| !t.is_empty()).map(|(f, t)| html!("<h3>{}</h3><p class=\"said\">{}</p>", v.lang.pick(f.name), t)).collect();
    if !texts.is_empty() {
        left.push(card(&say!(v, "Nội dung", "What it is about"), texts));
    }
    let own = |thing: &Thing| rows(v.db, thing, "t.risk=CAST(?1 AS INTEGER) ORDER BY t.code", &id.to_string());
    let add =
        |path: &str, name: String| if may && open { html!("<p>{}</p>", link_button(&format!("/risk/{path}?risk={}", x["code"]), &name)) } else { Html::new() };
    let of = own(&ACTIONS)?;
    left.push(card(
        &say!(v, "Việc cần làm", "Actions"),
        html!(
            "{}{}",
            table(&action_heads(v).each_ref().map(String::as_str), action_rows(v, &of, false), &say!(v, "Chưa có việc nào.", "No actions yet.")),
            add("action", say!(v, "Thêm việc", "Add an action"))
        ),
    ));
    let of = own(&CONTROLS)?;
    left.push(card(
        &say!(v, "Biện pháp kiểm soát", "Controls"),
        html!(
            "{}{}",
            table(&control_heads(v).each_ref().map(String::as_str), control_rows(v, &of, false), &say!(v, "Chưa có biện pháp nào.", "No controls yet.")),
            add("control", say!(v, "Thêm biện pháp", "Add a control"))
        ),
    ));
    let story: Html = db::story(v.db, &format!("risk:{id}"), 50)?
        .iter()
        .map(|(at, who, action, detail)| {
            html!(
                "<li><span class=\"sub\">{}</span> <b>{}</b> {}<br><span class=\"said\">{}</span></li>",
                moment(v, *at),
                who,
                action_name(v.lang, action),
                detail
            )
        })
        .collect();
    if !story.is_empty() {
        left.push(card(&say!(v, "Lịch sử", "History"), html!("<ul class=\"log\">{}</ul>", story)));
    }

    let mut facts = html!(
        "<dt>{}</dt><dd>{}</dd><dt>{}</dt><dd>{}</dd>",
        say!(v, "Mức hiện nay", "Level today"),
        level_mark(v, &r, score(&x, "rl", "ri")),
        say!(v, "Trước kiểm soát", "Before controls"),
        level_mark(v, &r, score(&x, "il", "ii"))
    );
    for key in ["status", "owner", "domain", "csf", "area", "treatment", "identified", "review", "closed", "ticket"] {
        let f = named(&RISKS, key);
        if !x[key].is_empty() {
            let value = if key == "review" { day_cell(v, &x[key], open) } else { plain(&word(v.lang, f, &x[key])) };
            facts.push(html!("<dt>{}</dt><dd>{}</dd>", v.lang.pick(f.name), value));
        }
    }
    let mut right = proposals(v, &r, id)?;
    right.push(card(&say!(v, "Thông tin", "Facts"), html!("<dl>{}</dl>", facts)));
    if may && open {
        let (l, i) = score(&x, "rl", "ri");
        right.push(card(
            &say!(v, "Đề xuất đổi mức", "Propose another level"),
            form(
                "risk/propose",
                html!(
                    "{}{}{}{}{}",
                    hidden("id", id),
                    scale(v, "rl", l),
                    scale(v, "ri", i),
                    area("reason", &say!(v, "Lý do", "Reason"), ""),
                    button(&say!(v, "Gửi đề xuất", "Propose"), false)
                ),
            ),
        ));
    }
    Ok(Answer::Page(Page {
        title: x["title"].clone(),
        sub: plain(&x["code"]),
        mark: if open { level_mark(v, &r, score(&x, "rl", "ri")) } else { Mark(Look::Quiet, say!(v, "Đã đóng", "Closed")).html() },
        right: if may { link_button(&format!("/risk/edit/{id}"), &say!(v, "Sửa", "Change")) } else { Html::new() },
        body: html!("<div class=\"grid g3\"><div>{}</div><div>{}</div></div>", left, right),
        ..Page::default()
    }))
}

const LIKELIHOOD: [book::Both; 5] = [
    ("1 · hiếm", "1 · rare"),
    ("2 · khó xảy ra", "2 · unlikely"),
    ("3 · có thể", "3 · possible"),
    ("4 · dễ xảy ra", "4 · likely"),
    ("5 · gần như chắc chắn", "5 · almost certain"),
];
const IMPACT: [book::Both; 5] =
    [("1 · nhỏ", "1 · minor"), ("2 · hạn chế", "2 · limited"), ("3 · vừa", "3 · moderate"), ("4 · lớn", "4 · major"), ("5 · nghiêm trọng", "5 · severe")];

fn scale(v: &Visit, key: &str, now: i64) -> Html {
    let must = if now == 0 { " *" } else { "" };
    let f = named(&RISKS, key);
    let words = if key.ends_with('l') { LIKELIHOOD } else { IMPACT };
    let now = if now == 0 { String::new() } else { now.to_string() };
    let empty = now.is_empty().then(|| (String::new(), "–"));
    choice(
        key,
        &format!("{}{must}", v.lang.pick(f.name)),
        &now,
        empty.into_iter().chain(words.iter().enumerate().map(|(i, w)| ((i + 1).to_string(), v.lang.pick(*w)))),
    )
}

/// Whether nothing happened to the risk since somebody proposed another level for it.
const STANDS: &str = "(i.status<>'closed' AND i.rl IS p.was_rl AND i.ri IS p.was_ri)";

fn proposals(v: &Visit, r: &Register, risk: i64) -> Result<Html> {
    type Row = (i64, i64, i64, String, i64, String, bool);
    let all: Vec<Row> = v
        .db
        .prepare_cached(&format!(
            "SELECT p.id,p.rl,p.ri,p.reason,p.at,p.by,{STANDS} FROM risk_proposal p JOIN risk_item i ON i.id=p.risk WHERE p.risk=?1 AND p.decided IS NULL ORDER BY p.id"
        ))?
        .query_map([risk], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))?
        .collect::<base::rusqlite::Result<_>>()?;
    Ok(all
        .into_iter()
        .map(|(id, l, i, reason, at, by, stands)| {
            let own = by == v.who.name && !v.may(Role::Admin);
            let buttons = if own {
                html!("<p class=\"sub\">{}</p>", say!(v, "Người khác sẽ quyết định đề xuất của bạn.", "Somebody else decides on your proposal."))
            } else if v.may(Role::Operator) {
                let one = |yes: &str, name: String, main| form("risk/decide", html!("{}{}{}", hidden("id", id), hidden("yes", yes), button(&name, main)));
                let refuse = one("0", say!(v, "Không đồng ý", "Refuse"), false);
                if stands {
                    html!("<div class=\"row\">{}{}</div>", one("1", say!(v, "Đồng ý", "Accept"), true), refuse)
                } else {
                    let why = say!(
                        v,
                        "Sau khi có đề xuất này, rủi ro đã đóng hoặc mức đã đổi, nên chỉ còn có thể từ chối.",
                        "The risk was closed or its level was changed after this proposal, so it can only be refused."
                    );
                    html!("<p class=\"sub\">{}</p><div class=\"row\">{}</div>", why, refuse)
                }
            } else {
                Html::new()
            };
            let when = moment(v, at);
            card(
                &say!(v, "Đề xuất chờ quyết định", "Proposal to decide"),
                html!(
                    "<p>{} {}</p><p class=\"said\">{}</p><p class=\"sub\">{}, {}</p>{}",
                    say!(v, "Mức mới:", "New level:"),
                    level_mark(v, r, (l, i)),
                    reason,
                    by,
                    when,
                    buttons
                ),
            )
        })
        .collect())
}

/// The form of a risk, an action or a control, from the list of its fields.
fn edit(v: &Visit, thing: &'static Thing) -> Result<Answer> {
    let now = match v.id {
        Some(id) => match one(v.db, thing, id)? {
            Some(x) => Some(x),
            None => return Ok(Answer::Missing),
        },
        None => None,
    };
    let risk = v.sent.get("risk").to_string();
    let is_risk = thing.table == RISKS.table;
    if !is_risk && now.is_none() && risk.is_empty() {
        return Ok(Answer::Missing);
    }
    let value = |key: &str| match &now {
        Some(x) => x[key].clone(),
        None if key == "risk" => risk.clone(),
        None if key == "status" => "open".into(),
        None if key == "identified" => text::day(v.now),
        None => String::new(),
    };
    let (mut fields, mut pairs) = (Html::new(), Html::new());
    if let Some(id) = v.id {
        fields.push(hidden("id", id));
    }
    for f in thing.fields {
        let (name, value) = (v.lang.pick(f.name), value(f.key));
        let name = if f.need { format!("{name} *") } else { name.to_string() };
        let one = match &f.kind {
            _ if f.key == "code" => match &now {
                Some(_) => Html::new(),
                None => field("code", &name, "", &say!(v, "Để trống thì phần mềm đặt mã.", "Leave it empty and the software gives one.")),
            },
            _ if f.key == "risk" => hidden("risk", &value),
            // Its day is set when the state becomes closed.
            _ if f.key == "closed" && now.is_none() => Html::new(),
            Kind::Score if now.is_some() && f.key.starts_with('r') && !v.may(Role::Admin) => Html::new(),
            Kind::Score => scale(v, f.key, value.parse().unwrap_or(0)),
            Kind::Long => area(f.key, &name, &value),
            Kind::Day => html!("<label for=\"{}\">{}</label><input type=\"date\" id=\"{}\" name=\"{}\" value=\"{}\">", f.key, name, f.key, f.key, value),
            Kind::Percent => field(f.key, &name, &value, &say!(v, "Từ 0 đến 100. Việc đã xong luôn là 100.", "From 0 to 100. What is done is always 100.")),
            Kind::One(all) => {
                let empty = (!f.need).then(|| (String::new(), "–"));
                choice(f.key, &name, &value, empty.into_iter().chain(all.iter().map(|(k, n)| (k.to_string(), v.lang.pick(*n)))))
            }
            Kind::Line => field(f.key, &name, &value, ""),
        };
        if f.key == "risk" {
            fields.push(one);
        } else if !one.is_empty() {
            pairs.push(html!("<div class=\"{}\">{}</div>", if matches!(f.kind, Kind::Long) || f.key == "title" { "wide" } else { "" }, one));
        }
    }
    fields.push(html!("<div class=\"pairs\">{}</div>", pairs));
    let act = match thing.letter {
        "R" => "risk/save",
        "A" => "risk/action-save",
        _ => "risk/control-save",
    };
    let back = match (&now, is_risk) {
        (Some(_), true) => format!("/risk/item/{}", v.id.unwrap_or_default()),
        (None, true) => "/risk/list".into(),
        _ => {
            let id: Option<i64> = v.db.query_row("SELECT id FROM risk_item WHERE code=?1", [value("risk")], |r| r.get(0)).optional()?;
            let Some(id) = id else { return Ok(Answer::Missing) };
            format!("/risk/item/{id}")
        }
    };
    fields.push(html!("<div class=\"row\">{}{}</div>", link_button(&back, &say!(v, "Quay lại", "Back")), button(&say!(v, "Lưu", "Save"), true)));
    let title = match (thing.letter, now.is_some()) {
        ("R", false) => say!(v, "Thêm rủi ro", "Add a risk"),
        ("R", true) => say!(v, "Sửa rủi ro", "Change the risk"),
        ("A", false) => say!(v, "Thêm việc cần làm", "Add an action"),
        ("A", true) => say!(v, "Sửa việc cần làm", "Change the action"),
        (_, false) => say!(v, "Thêm biện pháp", "Add a control"),
        (_, true) => say!(v, "Sửa biện pháp", "Change the control"),
    };
    let sub = now.map_or(risk, |x| if is_risk { x["code"].clone() } else { format!("{} · {}", x["code"], x["risk"]) });
    Ok(Answer::Page(Page { title, sub: plain(&sub), body: html!("<section class=\"card\">{}</section>", form(act, fields)), ..Page::default() }))
}

fn by<'a>(v: &'a Visit) -> By<'a> {
    By { level: v.may(Role::Admin), who: &v.who.name, now: v.now, lang: v.lang }
}

fn keep(v: &Visit, thing: &'static Thing) -> Result<Done> {
    let id = if v.sent.get("id").is_empty() { None } else { Some(v.number("id")?) };
    let came = |key: &str| v.sent.0.iter().any(|(k, _)| k == key);
    let sent: HashMap<&str, String> = thing.fields.iter().filter(|f| came(f.key)).map(|f| (f.key, v.sent.get(f.key).to_string())).collect();
    if let (None, Some(code)) = (id, sent.get("code").map(|c| c.trim().to_uppercase()).filter(|c| !c.is_empty())) {
        let used: bool = v.db.query_row(&format!("SELECT EXISTS(SELECT 1 FROM {} WHERE code=?1)", thing.table), [&code], |r| r.get(0))?;
        if used {
            return Err(refuse(format!("Mã {code} đã dùng rồi."), format!("The code {code} is in use.")));
        }
    }
    let (Did::Added(id) | Did::Changed(id) | Did::Nothing(id)) = save(v.db, &by(v), thing, id, &sent)?;
    let risk: i64 = if thing.table == RISKS.table { id } else { v.db.query_row(&format!("SELECT risk FROM {} WHERE id=?1", thing.table), [id], |r| r.get(0))? };
    Ok(Done::Go(format!("/risk/item/{risk}")))
}

fn propose(v: &Visit) -> Result<Done> {
    let id = v.number("id")?;
    let x = one(v.db, &RISKS, id)?.filter(|x| x["status"] != "closed").ok_or_else(|| refuse("Rủi ro này đã đóng.", "This risk is closed."))?;
    let (l, i) = (v.number("rl")?, v.number("ri")?);
    let reason = v.sent.get("reason").trim();
    if !(1..=5).contains(&l) || !(1..=5).contains(&i) {
        return Err(refuse("Hãy chọn khả năng xảy ra và tác động.", "Choose likelihood and impact."));
    }
    if reason.is_empty() || reason.chars().count() > 2000 {
        return Err(refuse("Hãy ghi lý do, dài nhất 2000 chữ.", "Write the reason, at most 2000 characters."));
    }
    if score(&x, "rl", "ri") == (l, i) {
        return Err(refuse("Mức này giống mức hiện nay.", "This is the level of today."));
    }
    let (was_l, was_i) = score(&x, "rl", "ri");
    v.db.execute(
        "INSERT INTO risk_proposal(risk,rl,ri,reason,at,by,was_rl,was_ri) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![id, l, i, reason, v.now, v.who.name, was_l, was_i],
    )?;
    db::audit(v.db, v.now, &v.who.name, "risk.propose", &format!("risk:{id}"), &format!("{} {l} × {i}: {reason}", x["code"]))?;
    Ok(Done::Go(format!("/risk/item/{id}")))
}

fn decide(v: &Visit) -> Result<Done> {
    let (id, yes) = (v.number("id")?, v.sent.get("yes") == "1");
    let found: Option<(i64, i64, i64, String, bool)> =
        v.db.query_row(
            &format!("SELECT p.risk,p.rl,p.ri,p.by,{STANDS} FROM risk_proposal p JOIN risk_item i ON i.id=p.risk WHERE p.id=?1 AND p.decided IS NULL"),
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let (risk, l, i, who, stands) = found.ok_or_else(|| refuse("Đề xuất này đã được quyết định.", "This proposal is decided already."))?;
    if who == v.who.name && !v.may(Role::Admin) {
        return Err(refuse("Người khác phải quyết định đề xuất của bạn.", "Somebody else has to decide on your proposal."));
    }
    if yes && !stands {
        return Err(refuse(
            "Sau khi có đề xuất này, rủi ro đã đóng hoặc mức đã đổi. Hãy từ chối và lập đề xuất mới nếu vẫn cần.",
            "The risk was closed or its level was changed after this proposal. Refuse it, and make a new one if it is still needed.",
        ));
    }
    v.db.execute("UPDATE risk_proposal SET decided=?2,accepted=?3,decided_by=?4 WHERE id=?1", params![id, v.now, yes, v.who.name])?;
    if yes {
        save(v.db, &By { level: true, ..by(v) }, &RISKS, Some(risk), &HashMap::from([("rl", l.to_string()), ("ri", i.to_string())]))?;
    }
    db::audit(v.db, v.now, &v.who.name, if yes { "risk.accept" } else { "risk.refuse" }, &format!("risk:{risk}"), &format!("{l} × {i}, {who}"))?;
    Ok(Done::Go(format!("/risk/item/{risk}")))
}

// ---- the workbook

fn workbook(v: &Visit, empty: bool) -> Result<Answer> {
    let name = if empty {
        v.lang.pick(("mau-so-rui-ro.xlsx", "risk-register-template.xlsx")).to_string()
    } else {
        format!("{}-{}.xlsx", v.lang.pick(("so-rui-ro", "risk-register")), text::day(v.now))
    };
    Ok(Answer::File { name, kind: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", bytes: book::workbook(v.db, v.lang, empty)? })
}

fn import(v: &Visit) -> Result<Answer> {
    let fields = html!(
        "<p>{}</p><label for=\"file\">{}</label><input id=\"file\" type=\"file\" accept=\".xlsx\" data-into=\"book\" data-as=\"bytes\"><textarea id=\"book\" name=\"book\" hidden></textarea><p class=\"hint\">{}</p><div class=\"row\">{}{}</div>",
        say!(
            v,
            "Dùng tệp mẫu hoặc tệp đã xuất từ đây. Tệp Excel của grc-dashboard cũng đọc được. Dòng có mã đã dùng sẽ sửa mục đó, dòng không có mã sẽ thêm mục mới.",
            "Use the template or a file exported here. The workbooks of grc-dashboard can be read as well. A row with a code in use changes that entry, a row without a code adds one."
        ),
        say!(v, "Tệp Excel (.xlsx)", "Excel file (.xlsx)"),
        say!(v, "Bước này chỉ xem trước, chưa thay đổi gì.", "This step only looks; nothing is changed yet."),
        link_button("/risk/list", &say!(v, "Quay lại", "Back")),
        button(&say!(v, "Xem trước", "Look first"), true)
    );
    Ok(Answer::Page(Page {
        title: say!(v, "Nhập từ Excel", "Take in from Excel"),
        right: link_button("/risk/template", &say!(v, "Tải tệp mẫu", "Get the template")),
        body: html!("<section class=\"card\">{}</section>", form("risk/import-look", fields)),
        ..Page::default()
    }))
}

/// Looks and takes in with the same code. Without `go`, or with a single fault, everything is taken back.
fn take_in(v: &Visit, go: bool) -> Result<Done> {
    let sent = v.sent.get("book");
    if sent.is_empty() {
        return Err(refuse("Hãy chọn tệp Excel.", "Choose the Excel file."));
    }
    let bytes = base::desk::bytes(sent).ok_or_else(|| refuse("Không đọc được tệp này.", "This file cannot be read."))?;
    v.db.execute_batch("SAVEPOINT book")?;
    let done = book::import(v.db, &by(v), bytes);
    let keep = go && done.as_ref().is_ok_and(|o| o.faults.is_empty());
    v.db.execute_batch(if keep { "RELEASE book" } else { "ROLLBACK TO book; RELEASE book" })?;
    let o = done?;
    let Outcome { counts, faults } = &o;
    let lines = ALL
        .iter()
        .zip(counts)
        .map(|(t, n)| row(&[plain(v.lang.pick(t.sheet)), plain(&n[0].to_string()), plain(&n[1].to_string()), plain(&n[2].to_string())]))
        .collect();
    let heads = [say!(v, "Trang", "Sheet"), say!(v, "Thêm mới", "Added"), say!(v, "Sửa", "Changed"), say!(v, "Giữ nguyên", "The same")];
    let mut body = card(&say!(v, "Kết quả", "Outcome"), table(&heads.each_ref().map(String::as_str), lines, ""));
    let (n, k) = (counts.iter().map(|c| c[0] + c[1]).sum::<usize>(), faults.len());
    if k > 0 {
        let list: Html = faults
            .iter()
            .take(100)
            .map(|f| {
                let (name, line, why) = (&f.sheet, f.line, &f.why);
                html!("<li>{}</li>", say!(v, "Trang {name}, dòng {line}: {why}", "Sheet {name}, row {line}: {why}"))
            })
            .collect();
        body.push(card(&say!(v, "Cần sửa trong tệp: {k} chỗ", "To correct in the file: {k}"), html!("<ul>{}</ul>", list)));
    }
    let another = link_button("/risk/import", &say!(v, "Chọn tệp khác", "Another file"));
    let (title, sub, right) = if keep {
        db::audit(
            v.db,
            v.now,
            &v.who.name,
            "risk.import",
            "risk",
            &counts.iter().map(|c| format!("+{} ~{} ={}", c[0], c[1], c[2])).collect::<Vec<_>>().join(", "),
        )?;
        (
            say!(v, "Đã nhập tệp Excel", "The file was taken in"),
            say!(v, "Đã thêm hoặc sửa {n} mục.", "Entries added or changed: {n}."),
            link_button("/risk/list", &say!(v, "Xem sổ rủi ro", "See the register")),
        )
    } else if k > 0 {
        (
            say!(v, "Tệp có lỗi", "The file has faults"),
            say!(
                v,
                "Chưa thay đổi gì. Hãy sửa các chỗ dưới đây rồi chọn lại tệp.",
                "Nothing was changed. Correct what is named below and choose the file again."
            ),
            another,
        )
    } else if n == 0 {
        (say!(v, "Xem trước tệp Excel", "What the file would do"), say!(v, "Tệp này không thay đổi gì.", "This file changes nothing."), another)
    } else {
        let go = form("risk/import-run", html!("<textarea name=\"book\" hidden>{}</textarea>{}", sent, button(&say!(v, "Nhập ({n})", "Take in ({n})"), true)));
        (
            say!(v, "Xem trước tệp Excel", "What the file would do"),
            say!(v, "Chưa thay đổi gì. Hãy xem kỹ rồi bấm nhập.", "Nothing is changed yet. Look at it, then take it in."),
            html!("{}{}", another, go),
        )
    };
    Ok(Done::Show(Page { title, sub: plain(&sub), right, body, ..Page::default() }))
}

// ---- what the base asks for

fn todo(v: &Visit) -> Result<Vec<Todo>> {
    let mut out = Vec::new();
    let at = |day: &str| days_until(v.now, day).map(|n| text::day_start(v.now, 0) + (n + 1) * DAY);
    let mark = |v: &Visit, day: &str| {
        if days_until(v.now, day).is_some_and(|n| n < 0) {
            Mark(Look::Warn, say!(v, "Quá hạn", "Late"))
        } else {
            Mark(Look::Info, say!(v, "Sắp đến hạn", "Due soon"))
        }
    };
    // A week ahead; what is later is on the page of the actions.
    let soon = text::day(v.now + 7 * DAY);
    let ids: HashMap<String, i64> =
        v.db.prepare_cached("SELECT code,id FROM risk_item")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<base::rusqlite::Result<_>>()?;
    let open =
        "t.status NOT IN ('done','cancelled') AND t.due<=?1 AND EXISTS(SELECT 1 FROM risk_item i WHERE i.id=t.risk AND i.status<>'closed') ORDER BY t.due";
    for (_, x) in rows(v.db, &ACTIONS, open, &soon)? {
        let (code, risk) = (&x["code"], &x["risk"]);
        out.push(Todo {
            mark: mark(v, &x["due"]),
            what: x["title"].clone(),
            sub: say!(v, "Việc {code} của rủi ro {risk}", "Action {code} of risk {risk}"),
            link: format!("/risk/item/{}", ids[risk]),
            due: at(&x["due"]),
            due_text: due_text(v, &x["due"]),
            who: x["assignee"].clone(),
        });
    }
    for (id, x) in rows(v.db, &RISKS, "t.status<>'closed' AND t.review<>'' AND t.review<=?1 ORDER BY t.review", &soon)? {
        let code = &x["code"];
        out.push(Todo {
            mark: mark(v, &x["review"]),
            what: x["title"].clone(),
            sub: say!(v, "Soát lại rủi ro {code}", "Review risk {code}"),
            link: format!("/risk/item/{id}"),
            due: at(&x["review"]),
            due_text: due_text(v, &x["review"]),
            who: x["owner"].clone(),
        });
    }
    for (id, x) in rows(v.db, &RISKS, "t.status<>'closed' AND EXISTS(SELECT 1 FROM risk_proposal p WHERE p.risk=t.id AND p.decided IS NULL)", "")? {
        let code = &x["code"];
        out.push(Todo {
            mark: Mark(Look::Warn, say!(v, "Chờ quyết định", "To decide")),
            what: x["title"].clone(),
            sub: say!(v, "Có đề xuất đổi mức rủi ro {code}", "Another level is proposed for risk {code}"),
            link: format!("/risk/item/{id}"),
            due: None,
            due_text: String::new(),
            who: x["owner"].clone(),
        });
    }
    Ok(out)
}

fn figures(v: &Visit) -> Result<Vec<Figure>> {
    let r = Register::load(&v.c)?;
    if r.items.is_empty() {
        return Ok(vec![]);
    }
    let (high, open) = (r.high(|i| i.after), r.open().count());
    let late = r.overdue(Due::Action);
    Ok(vec![Figure {
        value: format!("{high}/{open}"),
        name: say!(v, "rủi ro mức cao trở lên", "risks high or critical"),
        sub: if late > 0 { say!(v, "{late} việc quá hạn", "{late} actions late") } else { say!(v, "không có việc quá hạn", "no action is late") },
        link: Some("/risk/list".into()),
    }])
}

fn search(v: &Visit, words: &str) -> Result<Vec<Hit>> {
    let fits = |x: &Row, keys: &[&str]| {
        let text = fold(&keys.iter().map(|k| x[k].as_str()).collect::<Vec<_>>().join(" "));
        words.split(' ').all(|w| text.contains(w))
    };
    let mut out = Vec::new();
    let mut ids = HashMap::new();
    for (id, x) in rows(v.db, &RISKS, "1 ORDER BY t.status='closed',t.code", "")? {
        ids.insert(x["code"].clone(), id);
        if fits(&x, &["code", "title", "description", "owner", "area", "ticket"]) {
            out.push(Hit { kind: say!(v, "Rủi ro", "Risk"), text: x["title"].clone(), sub: x["code"].clone(), link: format!("/risk/item/{id}") });
        }
    }
    for (thing, kind) in [(&ACTIONS, say!(v, "Việc cần làm", "Action")), (&CONTROLS, say!(v, "Biện pháp", "Control"))] {
        for (_, x) in rows(v.db, thing, "1 ORDER BY t.code", "")? {
            if fits(&x, &["code", "title"]) || (thing.letter == "A" && fits(&x, &["assignee"])) {
                out.push(Hit {
                    kind: kind.clone(),
                    text: x["title"].clone(),
                    sub: format!("{} · {}", x["code"], x["risk"]),
                    link: format!("/risk/item/{}", ids[&x["risk"]]),
                });
            }
        }
    }
    out.truncate(40);
    Ok(out)
}

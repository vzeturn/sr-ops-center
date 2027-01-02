//! The pages where an administrator says who is told, and sees whether it works.

use crate::{
    EVERY, NEVER, ON, ONLY_ALL, ONLY_MAJOR, PROXY, SITE, SNOW, TIMES, WAIT, duty_desk, open, queue,
    send::{Config, KINDS, Kind, Text, check, kind, names},
    snow::{NO_MARK, NOT_KNOWN},
    ticket::{forget_tickets, newest_kept, turn},
};
use base::{
    DAY, Lang, Result, db,
    desk::{
        Act, Answer, Done, Fact, Look, Mark, Page, Part, Setting, Talk, Todo, View, Visit, button, card, choice, field, form, hidden, link, link_button,
        moment, plain, refuse, row, table, two,
    },
    html,
    html::Html,
    rusqlite::{OptionalExtension, params},
    say, secret, serde_json,
    user::Role,
};

/// An address without an account in it: a setting can be read by every administrator.
fn address(t: &str) -> bool {
    t.is_empty() || (t.starts_with("https://") || t.starts_with("http://")) && t.len() <= 300 && !t.contains(['@', ' ', '"', '\\', '\r', '\n'])
}

pub const DESK: Part = Part {
    group: ("Vận hành", "Operations"),
    views: &[
        View { path: "ways", menu: Some(("Cảnh báo", "Alerts")), need: Role::Admin, build: ways },
        View { path: "new", menu: None, need: Role::Admin, build: new },
        View { path: "way", menu: None, need: Role::Admin, build: way },
        View { path: "duty", menu: Some(("Trực", "On duty")), need: Role::Reader, build: duty_desk::duty_page },
        View { path: "duty-person", menu: None, need: Role::Admin, build: duty_desk::person_page },
        View { path: "duty-rota", menu: None, need: Role::Admin, build: duty_desk::rota_page },
        View { path: "duty-file", menu: None, need: Role::Reader, build: duty_desk::file },
    ],
    acts: &[
        Act { path: "save", need: Role::Admin, run: save },
        Act { path: "test", need: Role::Admin, run: test },
        Act { path: "switch", need: Role::Admin, run: switch },
        Act { path: "remove", need: Role::Admin, run: remove },
        Act { path: "duty-person", need: Role::Admin, run: duty_desk::save_person },
        Act { path: "duty-person-remove", need: Role::Admin, run: duty_desk::remove_person },
        Act { path: "duty-rota", need: Role::Admin, run: duty_desk::save_rota },
        Act { path: "duty-rota-remove", need: Role::Admin, run: duty_desk::remove_rota },
        Act { path: "duty-swap", need: Role::Operator, run: duty_desk::save_swap },
        Act { path: "duty-swap-remove", need: Role::Operator, run: duty_desk::remove_swap },
    ],
    todo: Some(todos),
    on_duty: Some(duty_desk::now_on),
    facts: Some(facts),
    talks: Some(talks),
    settings: &[
        Setting {
            key: WAIT.0,
            name: ("Chờ bao nhiêu phút rồi mới báo", "Minutes to wait before telling"),
            help: (
                "Mất kết nối ngắn hơn thời gian này thì không ai bị làm phiền. Từ 0 đến 60.",
                "Nobody is disturbed by a loss that is shorter than this. From 0 to 60.",
            ),
            usual: "1",
            valid: |t| t.parse::<u8>().is_ok_and(|n| n <= 60),
        },
        Setting {
            key: SITE,
            name: ("Địa chỉ của SR Ops Center trong tin nhắn", "Address of SR Ops Center in the message"),
            help: (
                "Người nhận bấm vào là mở được. Để trống thì tin nhắn không có địa chỉ.",
                "Whoever gets the message can open it. Empty: the message has no address.",
            ),
            usual: "",
            valid: address,
        },
        Setting {
            key: PROXY,
            name: ("Proxy để ra Internet", "Proxy to the internet"),
            help: (
                "Ví dụ http://proxy.example:8080. Dùng cho Teams, Telegram và webhook. Để trống nếu máy chủ ra thẳng.",
                "For example http://proxy.example:8080. For Teams, Telegram and webhooks. Empty if the server goes out directly.",
            ),
            usual: "",
            valid: address,
        },
    ],
    ..Part::EMPTY
};

struct Row {
    id: i64,
    kind: String,
    name: String,
    lang: String,
    shown: String,
    config: Vec<u8>,
    /// EVERY, ONLY_MAJOR, ONLY_ALL or NEVER.
    least: i64,
    /// Minutes of its own.
    wait: Option<i64>,
    sites: Vec<i64>,
    names: bool,
    /// Only while nobody has taken the incident.
    untaken: bool,
    /// Minutes after which it is said again. 0: never.
    again: i64,
    /// Used only while this person is on duty.
    person: Option<i64>,
    active: bool,
    /// Why the tickets could not be read at last.
    unread: Option<String>,
}

const WAY: &str = "SELECT id,kind,name,lang,shown,config,only_major,names,active,unread,wait,sites,untaken,again,person FROM alert_way";

fn one(r: &base::rusqlite::Row) -> base::rusqlite::Result<Row> {
    Ok(Row {
        id: r.get(0)?,
        kind: r.get(1)?,
        name: r.get(2)?,
        lang: r.get(3)?,
        shown: r.get(4)?,
        config: r.get(5)?,
        least: r.get(6)?,
        names: r.get(7)?,
        active: r.get(8)?,
        unread: r.get(9)?,
        wait: r.get(10)?,
        sites: base::serde_json::from_str(&r.get::<_, String>(11)?).unwrap_or_default(),
        untaken: r.get(12)?,
        again: r.get(13)?,
        person: r.get(14)?,
    })
}

fn find(v: &Visit, id: i64) -> Result<Option<Row>> {
    Ok(v.db.query_row(&format!("{WAY} WHERE id=?1"), [id], one).optional()?)
}

fn all(v: &Visit) -> Result<Vec<Row>> {
    Ok(v.db.prepare(&format!("{WAY} ORDER BY name"))?.query_map([], one)?.collect::<Result<_, _>>()?)
}

/// How it is with a way, and why.
fn state(v: &Visit, w: &Row) -> Result<(Mark, String)> {
    if !w.active {
        return Ok((Mark(Look::Quiet, say!(v, "Đang tắt", "Switched off")), String::new()));
    }
    if let Err(e) = open(&w.config) {
        return Ok((Mark(Look::Bad, say!(v, "Không gửi được", "Cannot send")), reason(v, &e.to_string())));
    }
    // The newest message that was tried says how it is.
    let last: Option<(Option<i64>, Option<String>)> =
        v.db.query_row(
            "SELECT sent,why FROM alert_message WHERE way=?1 AND (sent IS NOT NULL OR (why IS NOT NULL AND only IS NULL)) ORDER BY id DESC LIMIT 1",
            [w.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(match last {
        None => (Mark(Look::Info, say!(v, "Chưa gửi tin nào", "Nothing sent yet")), String::new()),
        Some((Some(at), Some(why))) => {
            let at = moment(v, at);
            (Mark(Look::Warn, say!(v, "Gửi được một phần, lần cuối {at}", "Works in part, last at {at}")), reason(v, &why))
        }
        Some((Some(_), None)) if one_waits(v, w.id)?.is_some() => {
            let why = one_waits(v, w.id)?.unwrap_or_default();
            (Mark(Look::Warn, say!(v, "Có phiếu chưa tạo hoặc chưa ghi được", "A ticket could not be made or changed yet")), reason(v, &why))
        }
        Some((Some(_), None)) if newest_kept(v.db, w.id)? == Some(false) => {
            (Mark(Look::Warn, say!(v, "Tài khoản thiếu quyền", "The account lacks a right")), reason(v, NO_MARK))
        }
        Some((Some(_), None)) if w.unread.is_some() => {
            (Mark(Look::Warn, say!(v, "Không đọc được trạng thái phiếu", "The state of tickets cannot be read")), reason(v, w.unread.as_deref().unwrap_or("")))
        }
        Some((Some(at), None)) => {
            let at = moment(v, at);
            (Mark(Look::Good, say!(v, "Gửi được, lần cuối {at}", "Works, last at {at}")), String::new())
        }
        Some((None, why)) => (Mark(Look::Bad, say!(v, "Không gửi được", "Cannot send")), reason(v, &why.unwrap_or_default())),
    })
}

/// Why a ticket waits while others go through, or why there is none since yesterday.
fn one_waits(v: &Visit, way: i64) -> Result<Option<String>> {
    let ask = "SELECT m.why FROM alert_message m LEFT JOIN alert_ticket t ON t.mark=m.mark
               WHERE m.way=?1 AND m.mark IS NOT NULL AND m.why IS NOT NULL AND m.sent IS NULL AND (m.given_up IS NULL OR m.given_up>?2 AND t.number='') ORDER BY m.id LIMIT 1";
    Ok(v.db.query_row(ask, params![way, v.now - DAY], |r| r.get(0)).optional()?)
}

/// The reason as it is stored, in the language of the reader. What a server says itself stays as it is.
fn reason(v: &Visit, why: &str) -> String {
    const SAID: [(&str, &str); 18] = [
        ("ServiceNow does not take the account or its password", "ServiceNow không nhận tài khoản hoặc mật khẩu này"),
        (NO_MARK, "ServiceNow không lưu hoặc không cho xem correlation_id của phiếu: tài khoản cần quyền ghi và đọc trường này"),
        (NOT_KNOWN, "chưa rõ ServiceNow đã tạo phiếu này chưa: hãy xem bên đó trước, rồi bấm lại nút ở trang sự cố"),
        ("it is not known whether ServiceNow made this ticket: it is being looked for", "chưa rõ ServiceNow đã tạo phiếu này chưa: đang tìm lại"),
        ("the ticket is closed: nothing was written into it", "phiếu đã đóng: không ghi thêm được"),
        ("ServiceNow answers 429: too many questions", "ServiceNow trả lời 429: hỏi quá nhiều lần"),
        ("ServiceNow answers", "ServiceNow trả lời"),
        ("the ticket is not there any more", "không còn thấy phiếu này trong ServiceNow"),
        ("the other side does not answer as ServiceNow does", "địa chỉ này không trả lời như ServiceNow"),
        ("not taken:", "không nhận:"),
        ("this server cannot read what was typed in: type it in again", "máy chủ này không đọc được thông tin đã lưu: hãy nhập lại"),
        ("the other side answers", "nơi nhận trả lời"),
        ("no answer within", "không có trả lời sau"),
        ("the name of the server is not known", "không tìm thấy tên máy chủ"),
        ("the proxy refuses the connection", "proxy từ chối kết nối"),
        ("the address of the proxy is not right", "địa chỉ proxy không đúng"),
        ("no connection:", "không kết nối được:"),
        ("not sent:", "không gửi được:"),
    ];
    match SAID.iter().find(|(en, _)| why.starts_with(en)) {
        Some((en, vi)) if v.lang == Lang::Vi => why.replacen(en, vi, 1),
        _ => why.to_string(),
    }
}

fn todos(v: &Visit) -> Result<Vec<Todo>> {
    let mut out = duty_desk::todo(v)?;
    out.extend(todo(v)?);
    Ok(out)
}

fn todo(v: &Visit) -> Result<Vec<Todo>> {
    if !v.may(Role::Admin) {
        return Ok(Vec::new());
    }
    let ways = all(v)?;
    let item = |mark, what, sub, link| Todo { mark, what, sub, link, due: None, due_text: String::new(), who: String::new() };
    if !ways.iter().any(|w| w.active) {
        return Ok(vec![item(
            Mark(Look::Info, say!(v, "Nên làm", "Suggested")),
            say!(v, "Chưa ai nhận cảnh báo khi có sự cố", "Nobody is told when something fails"),
            say!(v, "Thêm thư điện tử, Teams, Telegram hoặc webhook.", "Add e-mail, Teams, Telegram or a webhook."),
            "/alert/ways".into(),
        )]);
    }
    let mut out = Vec::new();
    for w in &ways {
        let (mark, why) = state(v, w)?;
        if mark.0 == Look::Bad {
            let name = &w.name;
            out.push(item(mark, say!(v, "Cảnh báo qua \"{name}\" không gửi được", "Alerts by \"{name}\" cannot be sent"), why, format!("/alert/way/{}", w.id)));
        }
    }
    Ok(out)
}

fn kind_name(v: &Visit, id: &str) -> String {
    kind(id).map_or(id, |k| v.lang.pick(k.name)).to_string()
}

fn talks(v: &Visit) -> Result<Vec<Talk>> {
    let one = |w: Row| Talk {
        comes: false,
        to: w.shown,
        how: if w.kind == "mail" { "SMTP".into() } else { "HTTPS, TCP 443".into() },
        every: say!(v, "Khi có cảnh báo", "When there is an alert"),
        why: format!("{}: {}", kind_name(v, &w.kind), w.name),
    };
    Ok(all(v)?.into_iter().filter(|w| w.active).map(one).collect())
}

/// Who gets messages. Readers see the names, administrators also where it goes.
fn facts(v: &Visit) -> Result<Vec<Fact>> {
    let mut out = Vec::new();
    for w in all(v)? {
        let mut text = kind_name(v, &w.kind);
        if v.may(Role::Admin) {
            text += &format!(": {}", w.shown);
        }
        if !w.active {
            text += &say!(v, ", đang tắt", ", switched off");
        }
        out.push(Fact { goes_out: true, what: say!(v, "Cảnh báo", "Alerts"), text: format!("{} ({text})", w.name) });
    }
    if out.is_empty() {
        out.push(Fact { goes_out: true, what: say!(v, "Cảnh báo", "Alerts"), text: say!(v, "Chưa đặt cách báo nào.", "No way to alert is set up.") });
    } else {
        let text = say!(
            v,
            "Nơi có lỗi, số thiết bị và giờ. Tên thiết bị chỉ khi quản trị viên chọn. Phiếu ServiceNow còn có ghi chú và cách khắc phục mà người viết chọn gửi. Không có địa chỉ, tài khoản hay mật khẩu.",
            "The place of the fault, the number of devices and the time. Names of devices only if an administrator chose so. A ticket in ServiceNow also has the notes and solutions that their writer chose to send. No address, account or password."
        );
        out.push(Fact { goes_out: true, what: say!(v, "Trong tin cảnh báo có", "An alert contains"), text });
    }
    Ok(out)
}

const SHOWN: i64 = 50;
/// Minutes that a way can be told to wait.
const LONGEST: i64 = 1440;

/// The buildings with devices, and the ones that were chosen before.
fn sites(v: &Visit, chosen: &[i64]) -> Result<Vec<(i64, String)>> {
    Ok(v.db
        .prepare_cached("SELECT id,name FROM base_site s WHERE EXISTS(SELECT 1 FROM base_zone z JOIN base_asset a ON a.zone=z.id WHERE z.site=s.id AND a.removed IS NULL) OR id IN (SELECT value FROM json_each(?1)) ORDER BY pos,name")?
        .query_map([base::serde_json::to_string(chosen)?], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?)
}

fn ways(v: &Visit) -> Result<Answer> {
    let mut rows = Vec::new();
    let people = crate::duty::people(v.db)?;
    for w in all(v)? {
        let (mark, why) = state(v, &w)?;
        let what = match w.least {
            EVERY => say!(v, "Mọi sự cố", "Every fault"),
            NEVER => say!(v, "Khi có người bấm nút", "When somebody presses the button"),
            ONLY_ALL => say!(v, "Chỉ khi mất toàn bộ mạng", "Only when the whole network is lost"),
            _ => say!(v, "Chỉ sự cố lớn", "Major faults only"),
        };
        let mut less: Vec<String> = sites(v, &w.sites)?.into_iter().filter(|(id, _)| w.sites.contains(id)).map(|(_, name)| name).collect();
        if let (Some(n), true) = (w.wait, w.least != NEVER) {
            less.push(say!(v, "sau {n} phút", "after {n} min"));
        }
        if w.untaken {
            less.push(say!(v, "nếu chưa ai nhận xử lý", "if nobody has taken it"));
        }
        if let n @ 1.. = w.again {
            less.push(say!(v, "nhắc lại mỗi {n} phút", "again every {n} min"));
        }
        if let Some(p) = people.iter().find(|p| Some(p.id) == w.person) {
            let name = &p.name;
            less.push(say!(v, "khi {name} trực", "while {name} is on duty"));
        }
        rows.push(row(&[
            two(link(&format!("/alert/way/{}", w.id), &w.name), &kind_name(v, &w.kind)),
            plain(&w.shown),
            two(plain(&what), &less.join(", ")),
            two(mark.html(), &why),
        ]));
    }
    let one = all(v)?.iter().any(|w| w.kind == SNOW);
    let add: Html = KINDS.iter().filter(|k| k.id != SNOW || !one).map(|k| link_button(&format!("/alert/new?kind={}", k.id), v.lang.pick(k.name))).collect();
    type Sent = (String, i64, String, String, Option<i64>, Option<i64>, i64, Option<String>);
    let sent: Vec<Sent> = v
        .db
        .prepare(
            "SELECT w.name,m.made,m.subject,m.body,m.sent,m.given_up,m.next,m.why FROM alert_message m JOIN alert_way w ON w.id=m.way ORDER BY m.id DESC LIMIT ?1",
        )?
        .query_map([SHOWN], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)))?
        .collect::<Result<_, _>>()?;
    let messages = sent
        .iter()
        .map(|(way, made, subject, body, sent, given_up, next, why)| {
            let mark = match (sent, given_up) {
                (Some(at), _) => {
                    let at = moment(v, *at);
                    Mark(if why.is_some() { Look::Warn } else { Look::Good }, say!(v, "Đã gửi {at}", "Sent {at}"))
                }
                (None, Some(_)) => Mark(Look::Bad, say!(v, "Bỏ sau một ngày", "Given up after a day")),
                (None, None) if why.is_some() => {
                    let at = moment(v, *next);
                    Mark(Look::Warn, say!(v, "Thử lại lúc {at}", "Next try at {at}"))
                }
                (None, None) => Mark(Look::Info, say!(v, "Đang chờ gửi", "Waiting")),
            };
            row(&[
                plain(&moment(v, *made)),
                two(plain(subject), body.lines().next().unwrap_or("")),
                plain(way),
                two(mark.html(), &reason(v, why.as_deref().unwrap_or(""))),
            ])
        })
        .collect();
    let heads = [say!(v, "Tên", "Name"), say!(v, "Gửi tới", "Goes to"), say!(v, "Báo khi", "Tells about"), say!(v, "Tình trạng", "State")];
    let of = [say!(v, "Lúc", "When"), say!(v, "Tin", "Message"), say!(v, "Qua", "By"), say!(v, "Tình trạng", "State")];
    Ok(Answer::Page(Page {
        title: say!(v, "Cảnh báo", "Alerts"),
        sub: plain(&say!(
            v,
            "Ai được báo khi thiết bị mất kết nối, khi sự cố lan rộng và khi đã có lại kết nối.",
            "Who is told when devices are lost, when a fault becomes major and when the connection is back."
        )),
        right: link_button("/base/settings", &say!(v, "Thiết lập", "Settings")),
        body: html!(
            "<section class=\"card\">{}</section>{}{}",
            table(
                &heads.each_ref().map(String::as_str),
                rows,
                &say!(v, "Chưa có ai được báo. Chọn một cách bên dưới.", "Nobody is told yet. Choose a way below.")
            ),
            card(&say!(v, "Thêm cách báo", "Add a way"), html!("<div class=\"row\">{}</div>", add)),
            card(
                &say!(v, "Tin gần đây", "Latest messages"),
                table(&of.each_ref().map(String::as_str), messages, &say!(v, "Chưa có tin nào.", "No message yet."))
            )
        ),
        ..Page::default()
    }))
}

fn new(v: &Visit) -> Result<Answer> {
    let Some(k) = kind(v.sent.get("kind")) else { return Ok(Answer::Missing) };
    let name = v.lang.pick(k.name);
    Ok(Answer::Page(Page { title: say!(v, "Thêm cách báo: {name}", "Add a way: {name}"), body: edit(v, k, None)?, ..Page::default() }))
}

fn way(v: &Visit) -> Result<Answer> {
    let Some(w) = v.id.map(|id| find(v, id)).transpose()?.flatten() else { return Ok(Answer::Missing) };
    let Some(k) = kind(&w.kind) else { return Ok(Answer::Missing) };
    let (mark, why) = state(v, &w)?;
    let ask = say!(v, "Xóa cách báo này? Các tin đã gửi qua đó cũng mất khỏi danh sách.", "Remove this way? The messages sent by it leave the list too.");
    let small = |act: &str, more: Html, text: String| form(act, html!("{}{}{}", hidden("id", w.id), more, button(&text, false)));
    let switch = if w.active { ("off", say!(v, "Tắt", "Switch off")) } else { ("on", say!(v, "Bật lại", "Switch on")) };
    let act = html!(
        "<div class=\"row\">{}{}<form method=\"post\" action=\"/alert/remove\" data-ask=\"{}\">{}{}</form></div>",
        if w.active {
            small("alert/test", Html::new(), if w.kind == SNOW { say!(v, "Thử kết nối", "Test the connection") } else { say!(v, "Gửi tin thử", "Send a test") })
        } else {
            Html::new()
        },
        small("alert/switch", hidden("to", switch.0), switch.1),
        ask,
        hidden("id", w.id),
        button(&say!(v, "Xóa", "Remove"), false)
    );
    Ok(Answer::Page(Page {
        title: w.name.clone(),
        sub: html!("{} {}", kind_name(v, &w.kind), why),
        mark: mark.html(),
        right: act,
        body: edit(v, k, Some(&w))?,
        ..Page::default()
    }))
}

/// A field whose content is never sent back to the browser.
fn covered(name: &str, label: &str, hint: &str) -> Html {
    html!(
        "<label for=\"{}\">{}</label><input id=\"{}\" name=\"{}\" type=\"password\" autocomplete=\"new-password\" aria-describedby=\"{}-hint\"><p class=\"hint\" id=\"{}-hint\">{}</p>",
        name,
        label,
        name,
        name,
        name,
        name,
        hint
    )
}

fn tick(name: &str, on: bool, text: &str) -> Html {
    html!("<label class=\"tick\"><input type=\"checkbox\" name=\"{}\" value=\"1\"{}>{}</label>", name, if on { html!(" checked") } else { Html::new() }, text)
}

fn edit(v: &Visit, k: &Kind, w: Option<&Row>) -> Result<Html> {
    let had = w.and_then(|w| open(&w.config).ok()).unwrap_or_default();
    let mut fields = Html::new();
    for f in k.fields {
        let (label, hint) = (v.lang.pick(f.name), v.lang.pick(f.hint));
        let label = if f.need { label.to_string() } else { say!(v, "{label} (không bắt buộc)", "{label} (optional)") };
        let now = had.get(f.key).map_or("", String::as_str);
        let shown = if w.is_none() || f.need && now.is_empty() { f.usual } else { now };
        fields.push(if !f.choices.is_empty() {
            choice(f.key, &label, shown, f.choices.iter().map(|(one, name)| (one.to_string(), v.lang.pick(*name))))
        } else if f.secret {
            let keep =
                if now.is_empty() { String::new() } else { say!(v, " Đã lưu; để trống để giữ nguyên.", " Stored; leave it empty to keep it.") };
            covered(f.key, &label, &format!("{hint}{keep}"))
        } else {
            field(f.key, &label, shown, hint)
        });
    }
    let lang = w.map_or(v.lang.code(), |w| &w.lang);
    let about = html!(
        "{}{}<fieldset><legend>{}</legend>{}{}</fieldset>",
        field(
            "name",
            &say!(v, "Tên để nhận ra", "Name to recognise it"),
            w.map_or("", |w| &w.name),
            &say!(v, "Ví dụ: Nhóm trực IT.", "For example: IT on duty.")
        ),
        choice("lang", &say!(v, "Ngôn ngữ của tin", "Language of the message"), lang, [("en".into(), "English"), ("vi".into(), "Tiếng Việt")]),
        say!(v, "Nội dung", "Content"),
        if k.id == SNOW {
            Html::new()
        } else {
            let now = match w.map(|w| w.least) {
                Some(ONLY_MAJOR) => "major",
                Some(ONLY_ALL) => "all",
                _ => "every",
            };
            let (every, major, all) = (
                say!(v, "Mọi sự cố", "Every fault"),
                say!(v, "Chỉ sự cố lớn", "Major faults only"),
                say!(v, "Chỉ khi mất toàn bộ mạng", "Only when the whole network is lost"),
            );
            let choices = [("every".into(), every.as_str()), ("major".into(), major.as_str()), ("all".into(), all.as_str())];
            choice("when", &say!(v, "Báo khi nào", "When to tell"), now, choices)
        },
        tick("names", w.is_some_and(|w| w.names), &say!(v, "Nêu tên thiết bị trong tin", "Name the devices in the message"))
    );
    let usual = db::setting_or(v.db, WAIT.0, WAIT.1)?;
    let mut about = html!(
        "{}{}",
        about,
        field(
            "wait",
            &say!(v, "Chờ bao nhiêu phút rồi mới báo", "Minutes to wait before telling"),
            &w.and_then(|w| w.wait).map_or_else(String::new, |n| n.to_string()),
            &say!(v, "Để trống thì theo cài đặt chung, đang là {usual} phút.", "Empty: as in the settings for all, which is {usual} min now."),
        )
    );
    if k.id != SNOW {
        about.push(tick(
            "untaken",
            w.is_some_and(|w| w.untaken),
            &say!(
                v,
                "Chỉ báo nếu lúc đó chưa ai nhận xử lý (bước tiếp theo khi trực)",
                "Tell only if nobody has taken the incident by then (the next step on call)"
            ),
        ));
        about.push(field(
            "again",
            &say!(v, "Nhắc lại sau mỗi bao nhiêu phút", "Minutes after which to tell again"),
            &w.filter(|w| w.again > 0).map_or_else(String::new, |w| w.again.to_string()),
            &say!(
                v,
                "Cho đến khi có người nhận xử lý, tối đa {TIMES} tin. Để trống thì không nhắc.",
                "Until somebody takes the incident, at most {TIMES} messages. Empty: never."
            ),
        ));
    }
    let people = crate::duty::people(v.db)?;
    if k.id != SNOW && !people.is_empty() {
        let nobody = say!(v, "Không của riêng ai: lúc nào cũng dùng", "Nobody's own: always used");
        let all = std::iter::once((String::new(), nobody.as_str())).chain(people.iter().map(|p| (p.id.to_string(), p.name.as_str())));
        let now = w.and_then(|w| w.person).map_or_else(String::new, |p| p.to_string());
        about.push(choice("person", &say!(v, "Kênh riêng của ai (chỉ dùng khi người đó trực)", "Whose own way (used only while on duty)"), &now, all));
    }
    let there = sites(v, w.map_or(&[], |w| &w.sites))?;
    if there.len() > 1 {
        let on = |id: &i64| w.is_some_and(|w| w.sites.contains(id));
        let ticks: Html = there
            .iter()
            .map(|(id, name)| {
                html!(
                    "<label class=\"check\"><input type=\"checkbox\" name=\"site\" value=\"{}\"{}> {}</label>",
                    id,
                    if on(id) { html!(" checked") } else { Html::new() },
                    name
                )
            })
            .collect();
        about.push(html!(
            "<details{}><summary>{}</summary><div class=\"ticks\">{}</div></details>",
            if there.iter().any(|s| on(&s.0)) { html!(" open") } else { Html::new() },
            say!(v, "Chỉ báo cho một số tòa nhà (không chọn gì là tất cả)", "Only for some buildings (none chosen means all)"),
            ticks
        ));
    }
    let note = say!(
        v,
        "Tin nhắn nêu khu vực, số thiết bị và giờ. Nó đi qua dịch vụ bên ngoài, nên chỉ nêu tên thiết bị nếu bạn chọn.",
        "The message names the area, the number of devices and the time. It goes through a service outside, so devices are named only if you choose so."
    );
    let note = if k.id == SNOW {
        say!(
            v,
            "Mỗi sự cố có một phiếu. Lần thử chỉ đọc bảng incident, không tạo phiếu nào.",
            "Each incident has one ticket. The test only reads the table incident and makes no ticket."
        )
    } else {
        note
    };
    let after = match w {
        Some(_) => say!(v, "Lưu", "Save"),
        None if k.id == SNOW => say!(v, "Lưu và thử kết nối", "Save and test the connection"),
        None => say!(v, "Lưu và gửi tin thử", "Save and send a test"),
    };
    Ok(html!(
        "<section class=\"card\">{}</section>",
        form(
            "alert/save",
            html!(
                "{}{}<div class=\"grid g2\"><div>{}</div><div>{}<p class=\"hint\">{}</p></div></div><div class=\"row\">{}{}</div>",
                hidden("id", w.map_or(0, |w| w.id)),
                hidden("kind", k.id),
                fields,
                about,
                note,
                button(&after, true),
                link_button("/alert/ways", &say!(v, "Quay lại", "Back"))
            )
        )
    ))
}

/// Puts what was typed in over what is stored. A stored secret stays only while it goes to the same place as before:
/// otherwise somebody could send it to a server of their own.
fn merge(k: &Kind, had: &Config, typed: impl Fn(&str) -> String) -> std::result::Result<Config, (&'static str, &'static str)> {
    let mut c = Config::new();
    for f in k.fields {
        c.insert(f.key.into(), typed(f.key));
    }
    if k.id == "mail" && c["user"].is_empty() {
        c.insert("password".into(), String::new());
        return Ok(c);
    }
    let same = match k.id {
        "mail" => ["host", "port", "tls", "user"].iter().all(|key| had.get(*key) == c.get(*key)),
        "webhook" => c["url"].is_empty() || had.get("url") == c.get("url"),
        SNOW => ["url", "user", "sign"].iter().all(|key| had.get(*key) == c.get(*key)),
        _ => true,
    };
    for f in k.fields.iter().filter(|f| f.secret) {
        if let (true, Some(old)) = (c[f.key].is_empty(), had.get(f.key).filter(|t| !t.is_empty())) {
            if same {
                c.insert(f.key.into(), old.clone());
            } else if k.id == "mail" || k.id == SNOW {
                return Err(("Máy chủ hoặc tài khoản đã đổi: hãy nhập lại mật khẩu.", "The server or the account changed: type in the password again."));
            }
        }
    }
    Ok(c)
}

fn save(v: &Visit) -> Result<Done> {
    let old = match v.number("id")? {
        0 => None,
        id => Some(find(v, id)?.ok_or_else(|| refuse("Cách báo này không còn nữa.", "This way is no longer there."))?),
    };
    let id = old.as_ref().map_or(v.sent.get("kind"), |w| &w.kind);
    let k = kind(id).ok_or_else(|| refuse("Trang này đã cũ. Hãy tải lại trang.", "This page is out of date. Load it again."))?;
    let name = v.sent.get("name");
    if name.is_empty() || name.chars().count() > 80 {
        return Err(refuse("Hãy đặt tên, tối đa 80 ký tự.", "Give it a name of at most 80 characters."));
    }
    let taken: bool =
        v.db.query_row("SELECT EXISTS(SELECT 1 FROM alert_way WHERE name=?1 AND id<>?2)", params![name, old.as_ref().map_or(0, |w| w.id)], |r| r.get(0))?;
    if taken {
        return Err(refuse("Tên này đã được dùng.", "This name is in use."));
    }
    // With two of them, one incident would have two tickets.
    if k.id == SNOW && old.is_none() && v.db.query_row("SELECT EXISTS(SELECT 1 FROM alert_way WHERE kind=?1)", [SNOW], |r| r.get::<_, bool>(0))? {
        return Err(refuse("Đã có một ServiceNow. Hãy sửa hoặc xóa cái đang có.", "There is a ServiceNow already. Change or remove that one."));
    }
    let had = old.as_ref().and_then(|w| open(&w.config).ok()).unwrap_or_default();
    let config = merge(k, &had, |key| v.sent.get(key).to_string()).map_err(|(vi, en)| refuse(vi, en))?;
    let shown = check(k, &config).map_err(|(vi, en)| refuse(vi, en))?;
    let sealed = secret::seal(&serde_json::to_string(&config)?)?;
    let least = match v.sent.get("when") {
        "never" if k.id == SNOW => NEVER,
        "major" => ONLY_MAJOR,
        "all" => ONLY_ALL,
        _ => EVERY,
    };
    let wait = match v.sent.get("wait") {
        "" => None,
        n => Some(n.parse::<i64>().ok().filter(|n| (0..=LONGEST).contains(n)).ok_or_else(|| {
            refuse("Thời gian chờ là số phút từ 0 đến 1440, hoặc để trống.", "The time to wait is a number of minutes from 0 to 1440, or empty.")
        })?),
    };
    let again = match v.sent.get("again") {
        _ if k.id == SNOW => 0,
        "" => 0,
        n => n
            .parse::<i64>()
            .ok()
            .filter(|n| *n == 0 || (5..=LONGEST).contains(n))
            .ok_or_else(|| refuse("Nhắc lại sau 5 đến 1440 phút, hoặc để trống.", "Telling again takes 5 to 1440 minutes, or leave it empty."))?,
    };
    let untaken = k.id != SNOW && v.sent.get("untaken") == "1";
    let there = sites(v, old.as_ref().map_or(&[], |w| &w.sites))?;
    let mut only: Vec<i64> = v.sent.all("site").filter_map(|s| s.parse().ok()).filter(|id| there.iter().any(|s| s.0 == *id)).collect();
    only.sort_unstable();
    only.dedup();
    // All of them named is the same as none, and a new building is then heard of too.
    if only.len() == there.len() {
        only.clear();
    }
    let only = base::serde_json::to_string(&only)?;
    let (lang, named) = (Lang::parse(v.sent.get("lang")).code(), v.sent.get("names") == "1");
    let id = match &old {
        Some(w) => {
            v.db.execute(
                "UPDATE alert_way SET name=?2,lang=?3,shown=?4,config=?5,only_major=?6,names=?7,wait=?8,sites=?9,untaken=?10,again=?11 WHERE id=?1",
                params![w.id, name, lang, shown, sealed, least, named, wait, only, untaken, again],
            )?;
            // Somebody who was taken out of the list gets nothing any more, also not what still waits.
            let mut waits = v.db.prepare("SELECT id,only FROM alert_message WHERE way=?1 AND only IS NOT NULL AND sent IS NULL AND given_up IS NULL")?;
            for one in waits.query_map([w.id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?.collect::<Result<Vec<_>, _>>()? {
                if !names(&config, &one.1) {
                    v.db.execute("UPDATE alert_message SET given_up=?2 WHERE id=?1", [one.0, v.now])?;
                }
            }
            // What waits is tried at once with what was typed in now.
            try_now(v, w.id)?;
            w.id
        }
        None => {
            v.db.execute(
                "INSERT INTO alert_way(kind,name,lang,shown,config,only_major,names,since,wait,sites,untaken,again) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
                params![k.id, name, lang, shown, sealed, least, named, v.now, wait, only, untaken, again],
            )?;
            let id = v.db.last_insert_rowid();
            greet(v, id, lang)?;
            id
        }
    };
    let person = match v.sent.get("person") {
        _ if k.id == SNOW => None,
        "" => None,
        id => Some(id.parse().map_err(|_| refuse("Không còn người này.", "This person is gone."))?),
    };
    if person != old.as_ref().and_then(|w| w.person) {
        crate::duty::give_way(v.db, v.now, &v.who.name, name, person)?;
    }
    offer(v)?;
    db::audit(v.db, v.now, &v.who.name, if old.is_some() { "alert.change" } else { "alert.add" }, &format!("alert:{id}"), name)?;
    Ok(Done::Go(format!("/alert/way/{id}")))
}

/// Says to the other modules whether tickets can be made.
fn offer(v: &Visit) -> Result<()> {
    let on: bool = v.db.query_row("SELECT EXISTS(SELECT 1 FROM alert_way WHERE kind=?1 AND active)", [SNOW], |r| r.get(0))?;
    db::set(v.db, ON, if on { "1" } else { "" })
}

fn try_now(v: &Visit, id: i64) -> Result<()> {
    v.db.execute("UPDATE alert_message SET next=?2 WHERE way=?1 AND sent IS NULL AND given_up IS NULL", [id, v.now])?;
    v.db.execute("UPDATE alert_way SET tries=0,next=0 WHERE id=?1", [id])?;
    Ok(())
}

fn greet(v: &Visit, id: i64, lang: &str) -> Result<()> {
    let who = &v.who.name;
    let both =
        (format!("Tin thử do {who} gửi. Khi có sự cố, tin cũng đến đây."), format!("A test sent by {who}. When something fails, the message comes here too."));
    let lang = Lang::parse(lang);
    let subject = lang.pick(("SR Ops Center: tin thử", "SR Ops Center: a test")).to_string();
    queue(v.db, id, &Text { kind: "test".into(), subject, body: lang.pick((&both.0, &both.1)).to_string(), at: v.now, level: 3, ..Text::default() })
}

fn known(v: &Visit) -> Result<Row> {
    find(v, v.number("id")?)?.ok_or_else(|| refuse("Cách báo này không còn nữa.", "This way is no longer there."))
}

fn test(v: &Visit) -> Result<Done> {
    let w = known(v)?;
    if !w.active {
        return Err(refuse("Cách báo này đang tắt.", "This way is switched off."));
    }
    // Pressing the button again while one waits only tries that one now.
    let waits: bool =
        v.db.query_row("SELECT EXISTS(SELECT 1 FROM alert_message WHERE way=?1 AND kind='test' AND sent IS NULL AND given_up IS NULL)", [w.id], |r| r.get(0))?;
    if !waits {
        greet(v, w.id, &w.lang)?;
    }
    try_now(v, w.id)?;
    db::audit(v.db, v.now, &v.who.name, "alert.test", &format!("alert:{}", w.id), &w.name)?;
    Ok(Done::Go("/alert/ways".into()))
}

fn switch(v: &Visit) -> Result<Done> {
    let w = known(v)?;
    let on = v.sent.get("to") == "on";
    if on != w.active {
        turn(v.db, v.now, w.id, on)?;
        db::audit(v.db, v.now, &v.who.name, if on { "alert.on" } else { "alert.off" }, &format!("alert:{}", w.id), &w.name)?;
        offer(v)?;
    }
    Ok(Done::Go(format!("/alert/way/{}", w.id)))
}

fn remove(v: &Visit) -> Result<Done> {
    let w = known(v)?;
    forget_tickets(v.db, v.now, w.id)?;
    v.db.execute("DELETE FROM alert_way WHERE id=?1", [w.id])?;
    offer(v)?;
    db::audit(v.db, v.now, &v.who.name, "alert.remove", &format!("alert:{}", w.id), &w.name)?;
    Ok(Done::Go("/alert/ways".into()))
}

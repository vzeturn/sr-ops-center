//! The pages: the list, one check with its last day, and the changes. Nothing here reaches out to the network;
//! "Test now" only writes the wish down and the service does it.

use base::{
    Lang, Result, db,
    desk::{
        Act, Answer, Done, Fact, Look, Mark, Page, Part, Talk, Todo, View, Visit, button, card, choice, field, form, hidden, link, link_button, moment, plain,
        refuse, row, table,
    },
    html,
    html::Html,
    rusqlite::{self, OptionalExtension, params},
    say, serde_json,
    user::Role,
};

use crate::{dns, forget, reach};

pub(crate) const DESK: Part = Part {
    group: ("Vận hành", "Operations"),
    views: &[
        View { path: "checks", menu: Some(("Dịch vụ", "Services")), need: Role::Reader, build: list },
        View { path: "check", menu: None, need: Role::Reader, build: one },
        View { path: "new", menu: None, need: Role::Admin, build: new },
        View { path: "edit", menu: None, need: Role::Admin, build: edit },
    ],
    // What decides where the service connects needs what connecting a device needs; looking once more does not.
    acts: &[
        Act { path: "add", need: Role::Admin, run: add },
        Act { path: "save", need: Role::Admin, run: save },
        Act { path: "remove", need: Role::Admin, run: remove },
        Act { path: "test", need: Role::Operator, run: test },
    ],
    todo: Some(todo),
    facts: Some(facts),
    talks: Some(talks),
    ..Part::EMPTY
};

const KINDS: [(&str, &str, &str); 4] = [
    ("web", "Trang web", "Web page"),
    ("port", "Cổng của chương trình", "Port of a program"),
    ("dns", "Tên DNS", "DNS name"),
    ("cert", "Chứng chỉ", "Certificate"),
];

struct Row {
    id: i64,
    name: String,
    kind: String,
    target: String,
    port: u16,
    expect: String,
    status: u16,
    server: String,
    record: String,
    own: bool,
    asset: Option<i64>,
    every: i64,
    on: bool,
    next: i64,
    up: Option<bool>,
    since: Option<i64>,
    last_at: Option<i64>,
    last_ms: Option<i64>,
    note: String,
    cert_ends: Option<i64>,
}

fn rows(v: &Visit, id: Option<i64>) -> Result<Vec<Row>> {
    let mut read = v.db.prepare(
        "SELECT c.id,c.name,c.kind,c.target,c.port,c.expect,c.status,c.server,c.record,c.own,c.asset,c.every,c.\"on\",c.next,
                s.up,s.since,s.last_at,s.last_ms,COALESCE(s.note,''),s.cert_ends
         FROM probe_check c LEFT JOIN probe_state s ON s.check_id=c.id WHERE ?1 IS NULL OR c.id=?1
         ORDER BY COALESCE(s.up,2),c.name",
    )?;
    let rows = read.query_map([id], |r: &rusqlite::Row| {
        Ok(Row {
            id: r.get(0)?,
            name: r.get(1)?,
            kind: r.get(2)?,
            target: r.get(3)?,
            port: r.get(4)?,
            expect: r.get(5)?,
            status: r.get(6)?,
            server: r.get(7)?,
            record: r.get(8)?,
            own: r.get(9)?,
            asset: r.get(10)?,
            every: r.get(11)?,
            on: r.get(12)?,
            next: r.get(13)?,
            up: r.get(14)?,
            since: r.get(15)?,
            last_at: r.get(16)?,
            last_ms: r.get(17)?,
            note: r.get(18)?,
            cert_ends: r.get(19)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

impl Row {
    /// Days the certificate has left, and how bad that is.
    fn certificate(&self, v: &Visit) -> Option<(Look, String)> {
        let left = reach::days(self.cert_ends?, v.now);
        let look = match left {
            l if l < reach::CRITICAL_DAYS => Look::Bad,
            l if l < reach::WARN_DAYS => Look::Warn,
            _ => Look::Good,
        };
        let text = if left < 0 { say!(v, "Đã hết hạn", "Has run out") } else { say!(v, "Còn {left} ngày", "{left} days left") };
        Some((look, text))
    }

    /// What was last seen is only good while it is fresh.
    fn stale(&self, v: &Visit) -> bool {
        self.last_at.is_none_or(|at| v.now - at > (3 * self.every).max(300) * 1000)
    }

    fn mark(&self, v: &Visit) -> Mark {
        let (look, text) = match self.up {
            _ if !self.on => (Look::Quiet, say!(v, "Đang tắt", "Switched off")),
            None => (Look::Quiet, say!(v, "Chưa kiểm tra", "Not looked at yet")),
            Some(false) => (Look::Bad, say!(v, "Không chạy", "Down")),
            Some(true) if self.stale(v) => (Look::Warn, say!(v, "Không có tin mới", "No news")),
            Some(true) => match self.certificate(v) {
                Some((look @ (Look::Bad | Look::Warn), _)) => (look, say!(v, "Chứng chỉ sắp hết hạn", "Certificate runs out")),
                _ => (Look::Good, say!(v, "Đang chạy", "Working")),
            },
        };
        Mark(look, text)
    }

    /// The target as a person reads it.
    fn aim(&self) -> String {
        match self.kind.as_str() {
            "port" | "cert" => format!("{}:{}", self.target, self.port),
            "dns" => format!("{} {}", self.record, self.target),
            _ => self.target.clone(),
        }
    }

    /// Why the last look failed, in the language of the reader.
    fn why(&self, v: &Visit) -> String {
        let both: Option<(String, String)> = serde_json::from_str(&self.note).ok();
        both.map_or_else(String::new, |(vi, en)| if v.lang == Lang::Vi { vi } else { en })
    }
}

fn list(v: &Visit) -> Result<Answer> {
    let lines = rows(v, None)?
        .iter()
        .map(|c| {
            let days = c.certificate(v).map_or_else(Html::new, |(look, text)| Mark(look, text).html());
            row(&[
                c.mark(v).html(),
                link(&format!("/probe/check/{}", c.id), &c.name),
                plain(&c.aim()),
                plain(&c.last_ms.map_or_else(String::new, |ms| format!("{ms} ms"))),
                plain(&c.since.map_or_else(String::new, |at| moment(v, at))),
                days,
            ])
        })
        .collect();
    let heads = [
        say!(v, "Tình trạng", "State"),
        say!(v, "Tên", "Name"),
        say!(v, "Kiểm tra", "Target"),
        say!(v, "Trả lời sau", "Answer time"),
        say!(v, "Từ lúc", "Since"),
        say!(v, "Chứng chỉ", "Certificate"),
    ];
    let heads: Vec<&str> = heads.iter().map(String::as_str).collect();
    let nothing = say!(v, "Chưa có kiểm tra nào.", "No checks yet.");
    let right = if v.may(Role::Admin) { choose(v) } else { Html::new() };
    Ok(Answer::Page(Page {
        title: say!(v, "Dịch vụ", "Services"),
        sub: plain(&say!(
            v,
            "Trang web, cổng, tên DNS và chứng chỉ có còn trả lời không. Bấm một nút để thêm.",
            "Whether web pages, ports, names and certificates still answer. Press a button to add one."
        )),
        right,
        body: table(&heads, lines, &nothing),
        ..Page::default()
    }))
}

fn one(v: &Visit) -> Result<Answer> {
    let Some(c) = v.id.map(|id| rows(v, Some(id))).transpose()?.and_then(|mut all| all.pop()) else { return Ok(Answer::Missing) };
    let mut facts = vec![(say!(v, "Kiểm tra", "Target"), c.aim())];
    if c.next == 0 && c.on {
        let text = say!(
            v,
            "Đã yêu cầu; dịch vụ sẽ kiểm tra trong vài giây. Hãy tải lại trang.",
            "Asked for; the service looks within a few seconds. Load the page again."
        );
        facts.push((say!(v, "Thử ngay", "Test now"), text));
    }
    let never = say!(v, "Chưa", "Never");
    facts.push((say!(v, "Kiểm tra lần cuối", "Last looked at"), c.last_at.map_or(never, |at| moment(v, at))));
    if let Some(ms) = c.last_ms {
        facts.push((say!(v, "Trả lời sau", "Answer time"), format!("{ms} ms")));
    }
    if let Some(at) = c.since {
        facts.push((say!(v, "Tình trạng này từ", "In this state since"), moment(v, at)));
    }
    let why = c.why(v);
    if !why.is_empty() {
        facts.push((say!(v, "Lần cuối không được vì", "The last look failed"), why));
    }
    if let (Some(ends), Some((_, left))) = (c.cert_ends, c.certificate(v)) {
        facts.push((say!(v, "Chứng chỉ hết hạn", "Certificate ends"), format!("{} ({left})", moment(v, ends))));
    }
    let facts: Html = facts.iter().map(|(name, value)| row(&[plain(name), plain(value)])).collect();

    let mut read = v.db.prepare("SELECT hour,sent,lost,avg_ms,max_ms FROM probe_hour WHERE check_id=?1 AND hour>?2 ORDER BY hour DESC")?;
    let hours: Vec<Html> = read
        .query_map(params![c.id, v.now - 24 * base::HOUR], |r| {
            let ms = |n: Option<f64>| n.map_or_else(String::new, |n| format!("{n:.0} ms"));
            Ok(row(&[
                plain(&moment(v, r.get(0)?)),
                plain(&r.get::<_, i64>(1)?.to_string()),
                plain(&r.get::<_, i64>(2)?.to_string()),
                plain(&ms(r.get(3)?)),
                plain(&ms(r.get(4)?)),
            ]))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let heads =
        [say!(v, "Giờ", "Hour"), say!(v, "Số lần", "Looks"), say!(v, "Không được", "Failed"), say!(v, "Trung bình", "Average"), say!(v, "Lâu nhất", "Longest")];
    let heads: Vec<&str> = heads.iter().map(String::as_str).collect();
    let nothing = say!(v, "Chưa có số liệu.", "No figures yet.");

    let mut right = Html::new();
    if v.may(Role::Operator) && c.on {
        right = form("probe/test", html!("{}{}", hidden("id", c.id), button(&say!(v, "Thử ngay", "Test now"), false)));
    }
    if v.may(Role::Admin) {
        let ask = say!(v, "Xóa kiểm tra này cùng số liệu của nó?", "Remove this check with its figures?");
        right = html!(
            "<div class=\"row\">{}{}<form method=\"post\" action=\"/probe/remove\" data-ask=\"{}\">{}{}</form></div>",
            right,
            link_button(&format!("/probe/edit/{}", c.id), &say!(v, "Sửa", "Change")),
            ask,
            hidden("id", c.id),
            button(&say!(v, "Xóa", "Remove"), false)
        );
    }
    let body = html!(
        "{}{}",
        card(&say!(v, "Bây giờ", "Now"), table(&["", ""], vec![facts], "")),
        card(&say!(v, "24 giờ qua", "The last 24 hours"), table(&heads, hours, &nothing))
    );
    Ok(Answer::Page(Page { title: c.name.clone(), mark: c.mark(v).html(), right, body, ..Page::default() }))
}

fn tick(name: &str, text: &str, on: bool) -> Html {
    let checked = if on { html!(" checked") } else { Html::new() };
    html!("<label class=\"tick\"><input type=\"checkbox\" name=\"{}\" value=\"1\"{}>{}</label>", name, checked, text)
}

/// The form of a new check, or of one there is.
/// Only what counts for this kind of check is asked.
fn fields(v: &Visit, kind: &str, c: Option<&Row>) -> Result<Html> {
    let text = |of: fn(&Row) -> &String| c.map(of).cloned().unwrap_or_default();
    let number = |n: u16| if n == 0 { String::new() } else { n.to_string() };
    let mut read = v.db.prepare("SELECT id,name FROM base_asset WHERE removed IS NULL ORDER BY name")?;
    let assets: Vec<(String, String)> = read.query_map([], |r| Ok((r.get::<_, i64>(0)?.to_string(), r.get(1)?)))?.collect::<std::result::Result<_, _>>()?;
    let none = say!(v, "Không gắn với thiết bị nào", "Not tied to a device");
    let assets = std::iter::once((String::new(), none.as_str())).chain(assets.iter().map(|(id, name)| (id.clone(), name.as_str())));
    let asset = c.and_then(|c| c.asset).map_or_else(String::new, |a| a.to_string());
    let (target, hint) = match kind {
        "web" => (say!(v, "Địa chỉ trang", "Address of the page"), say!(v, "http://… hoặc https://…", "http://… or https://…")),
        "dns" => (say!(v, "Tên cần hỏi", "Name to ask for"), String::new()),
        _ => (say!(v, "Máy", "Machine"), say!(v, "Tên hoặc địa chỉ.", "A name or an address.")),
    };
    let port = |hint: &str| field("port", &say!(v, "Cổng", "Port"), &number(c.map_or(0, |c| c.port)), hint);
    let expect = |label: &str, hint: &str| field("expect", label, &text(|c| &c.expect), hint);
    let own = || {
        tick(
            "own",
            &say!(
                v,
                "Chứng chỉ của tổ chức mình hoặc tự ký: chỉ xét ngày và tên",
                "The certificate is from our own authority or self-signed: only its date and name count"
            ),
            c.is_some_and(|c| c.own),
        )
    };
    let special = match kind {
        "web" => html!(
            "{}{}{}",
            expect(&say!(v, "Chữ phải có trên trang", "Text that must be on the page"), &say!(v, "Có thể để trống.", "May be empty.")),
            field(
                "status",
                &say!(v, "Mã HTTP cần có", "HTTP status expected"),
                &number(c.map_or(0, |c| c.status)),
                &say!(v, "Để trống là 200 đến 399.", "Empty means 200 to 399.")
            ),
            own()
        ),
        "dns" => html!(
            "{}{}{}",
            choice("record", &say!(v, "Bản ghi", "Record"), &text(|c| &c.record), dns::RECORDS.map(|r| (r.to_owned(), r))),
            expect(&say!(v, "Giá trị phải có", "Value that must be in the answer"), &say!(v, "Có thể để trống.", "May be empty.")),
            field(
                "server",
                &say!(v, "Máy chủ tên", "Name server"),
                &text(|c| &c.server),
                &say!(v, "Địa chỉ; để trống là máy chủ của hệ thống.", "An address; empty means the one of this system.")
            )
        ),
        "cert" => html!("{}{}", port(&say!(v, "Để trống là 443.", "Empty means 443.")), own()),
        _ => port(""),
    };
    Ok(html!(
        "{}{}{}{}{}{}{}",
        hidden("kind", kind),
        field(
            "name",
            &say!(v, "Tên", "Name"),
            &text(|c| &c.name),
            &say!(v, "Hiện trong cảnh báo và sự cố; đừng ghi địa chỉ hay mật khẩu.", "Shown in alerts and incidents; no addresses or passwords.")
        ),
        field("target", &target, &text(|c| &c.target), &hint),
        special,
        choice("asset", &say!(v, "Thiết bị", "Device"), &asset, assets),
        field(
            "every",
            &say!(v, "Cách nhau (giây)", "Every (seconds)"),
            &c.map_or(60, |c| c.every).to_string(),
            &say!(v, "Từ 30 đến 86400.", "From 30 to 86400.")
        ),
        tick("on", &say!(v, "Đang bật", "Switched on"), c.is_none_or(|c| c.on))
    ))
}

/// One button for each kind; the first one is the usual.
fn choose(v: &Visit) -> Html {
    let mut all = Html::new();
    for (kind, vi, en) in KINDS {
        all.push(link_button(&format!("/probe/new?kind={kind}"), v.lang.pick((vi, en))));
    }
    all
}

fn new(v: &Visit) -> Result<Answer> {
    let kind = KINDS.iter().find(|(k, ..)| *k == v.sent.get("kind"));
    let Some((kind, vi, en)) = kind else {
        let title = say!(v, "Kiểm tra gì?", "What should be checked?");
        return Ok(Answer::Page(Page { title, right: choose(v), ..Page::default() }));
    };
    let body = card("", form("probe/add", html!("{}{}", fields(v, kind, None)?, button(&say!(v, "Thêm", "Add"), true))));
    let (kind, title) = (v.lang.pick((vi, en)), say!(v, "Thêm kiểm tra", "Add a check"));
    Ok(Answer::Page(Page { title: format!("{title}: {kind}"), body, ..Page::default() }))
}

fn edit(v: &Visit) -> Result<Answer> {
    let Some(c) = v.id.map(|id| rows(v, Some(id))).transpose()?.and_then(|mut all| all.pop()) else { return Ok(Answer::Missing) };
    let body = card("", form("probe/save", html!("{}{}{}", hidden("id", c.id), fields(v, &c.kind, Some(&c))?, button(&say!(v, "Lưu", "Save"), true))));
    Ok(Answer::Page(Page { title: c.name.clone(), body, ..Page::default() }))
}

/// A check as typed, its shape looked at. Whether the address may be asked is decided when connecting.
struct Typed {
    name: String,
    kind: String,
    target: String,
    port: u16,
    expect: String,
    status: u16,
    server: String,
    record: String,
    own: bool,
    asset: Option<i64>,
    every: i64,
    on: bool,
}

/// A number that may be left empty.
fn number(text: &str, empty: i64, from: i64, to: i64) -> Option<i64> {
    if text.is_empty() { Some(empty) } else { text.parse().ok().filter(|n| (from..=to).contains(n)) }
}

fn host(text: &str) -> bool {
    (1..=253).contains(&text.len()) && text.chars().all(|c| c.is_ascii_alphanumeric() || ".-_:".contains(c))
}

fn typed(v: &Visit, id: i64) -> Result<Typed> {
    let get = |name| v.sent.get(name).to_owned();
    let (name, kind, mut target) = (get("name"), get("kind"), get("target"));
    if name.is_empty() || name.chars().count() > 80 {
        return Err(refuse("Tên dài từ 1 đến 80 ký tự.", "A name has 1 to 80 characters."));
    }
    if v.db.query_row("SELECT EXISTS(SELECT 1 FROM probe_check WHERE name=?1 AND id<>?2)", params![name, id], |r| r.get(0))? {
        return Err(refuse("Đã có kiểm tra tên này.", "There is a check of this name already."));
    }
    if !KINDS.iter().any(|(k, ..)| *k == kind) {
        return Err(refuse("Hãy chọn loại kiểm tra.", "Choose a kind of check."));
    }
    let wrong = || refuse("Phần 'Kiểm tra gì' không đúng dạng.", "The target is not well formed.");
    let never = || {
        refuse(
            "Địa chỉ này không được phép kiểm tra: chính máy chủ này, địa chỉ tự cấp hoặc địa chỉ nhóm. Hãy ghi địa chỉ hoặc tên trong mạng.",
            "This address must not be checked: this server itself, a link-local or a group address. Enter its address or name in the network.",
        )
    };
    let usual = if kind == "cert" { 443 } else { 0 };
    let port = number(&get("port"), usual, 1, 65_535).ok_or_else(|| refuse("Cổng là số từ 1 đến 65535.", "A port is a number from 1 to 65535."))?;
    match kind.as_str() {
        "web" => {
            // No name and password in the address: it is shown on pages.
            let rest = target.strip_prefix("http://").or_else(|| target.strip_prefix("https://")).ok_or_else(wrong)?;
            let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
            if authority.is_empty() || authority.contains(['@', ' ', '\\']) || target.len() > 500 {
                return Err(wrong());
            }
            // The port stands behind the last colon, but not one inside the brackets of IPv6.
            let host = match authority.rsplit_once(':') {
                Some((host, _)) if !host.starts_with('[') || host.ends_with(']') => host,
                _ => authority,
            };
            if !reach::may_ask(host) {
                return Err(never());
            }
        }
        "dns" if dns::query(0, &target, 1).is_none() => return Err(wrong()),
        "dns" => {}
        _ => {
            target = target.trim_start_matches('[').trim_end_matches(']').to_owned();
            if !host(&target) {
                return Err(wrong());
            }
            if !reach::may_ask(&target) {
                return Err(never());
            }
            if port == 0 {
                return Err(refuse("Hãy ghi cổng.", "Enter the port."));
            }
        }
    }
    let status = number(&get("status"), 0, 100, 599).ok_or_else(|| refuse("Mã HTTP là số từ 100 đến 599.", "An HTTP status is a number from 100 to 599."))?;
    let (expect, server) = (get("expect"), get("server"));
    if expect.chars().count() > 200 {
        return Err(refuse("Nội dung cần có dài tối đa 200 ký tự.", "The expected content has at most 200 characters."));
    }
    if !server.is_empty() && dns::server(&server).is_none() {
        return Err(refuse("Máy chủ tên phải là một địa chỉ.", "The name server must be an address."));
    }
    let record = get("record");
    let record = dns::RECORDS.iter().find(|r| **r == record).copied().unwrap_or("A").to_owned();
    let every = number(&get("every"), 60, 30, 86_400).ok_or_else(|| refuse("Cách nhau từ 30 đến 86400 giây.", "Every 30 to 86400 seconds."))?;
    let asset = match get("asset").as_str() {
        "" => None,
        _ => {
            let asset = v.number("asset")?;
            let there: bool = v.db.query_row("SELECT EXISTS(SELECT 1 FROM base_asset WHERE id=?1 AND removed IS NULL)", [asset], |r| r.get(0))?;
            there.then_some(asset)
        }
    };
    let (own, on) = (get("own") == "1", get("on") == "1");
    Ok(Typed { name, kind, target, port: port as u16, expect, status: status as u16, server, record, own, asset, every, on })
}

fn note(v: &Visit, action: &str, id: i64, detail: &str) -> Result<()> {
    db::audit(v.db, v.now, &v.who.name, action, &format!("probe:{id}"), detail)
}

fn known(v: &Visit) -> Result<Row> {
    rows(v, Some(v.number("id")?))?.pop().ok_or_else(|| refuse("Kiểm tra này không còn nữa.", "This check is no longer there."))
}

fn add(v: &Visit) -> Result<Done> {
    let t = typed(v, 0)?;
    v.db.execute(
        "INSERT INTO probe_check(name,kind,target,port,expect,status,server,record,own,asset,every,\"on\",made_by,made_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
        params![t.name, t.kind, t.target, t.port, t.expect, t.status, t.server, t.record, t.own, t.asset, t.every, t.on, v.who.name, v.now],
    )?;
    let id = v.db.last_insert_rowid();
    note(v, "probe.add", id, &t.name)?;
    Ok(Done::Go(format!("/probe/check/{id}")))
}

fn save(v: &Visit) -> Result<Done> {
    let c = known(v)?;
    let t = typed(v, c.id)?;
    let asks_other = (&c.kind, &c.target, c.port, &c.expect, c.status) != (&t.kind, &t.target, t.port, &t.expect, t.status)
        || (&c.server, &c.record, c.own, c.on) != (&t.server, &t.record, t.own, t.on);
    // What was found out belongs to the old question, or to the old name in the open trouble.
    if asks_other {
        forget(v.db, v.now, c.id)?;
    }
    v.db.execute(
        "UPDATE probe_check SET name=?2,kind=?3,target=?4,port=?5,expect=?6,status=?7,server=?8,record=?9,own=?10,asset=?11,every=?12,\"on\"=?13,
         next=0,rev=rev+1 WHERE id=?1",
        params![c.id, t.name, t.kind, t.target, t.port, t.expect, t.status, t.server, t.record, t.own, t.asset, t.every, t.on],
    )?;
    note(v, "probe.save", c.id, &t.name)?;
    Ok(Done::Go(format!("/probe/check/{}", c.id)))
}

fn remove(v: &Visit) -> Result<Done> {
    let c = known(v)?;
    forget(v.db, v.now, c.id)?;
    v.db.execute("DELETE FROM probe_check WHERE id=?1", [c.id])?;
    note(v, "probe.remove", c.id, &c.name)?;
    Ok(Done::Go("/probe/checks".into()))
}

fn test(v: &Visit) -> Result<Done> {
    let id = v.number("id")?;
    let on: Option<bool> = v.db.query_row("SELECT \"on\" FROM probe_check WHERE id=?1", [id], |r| r.get(0)).optional()?;
    if on != Some(true) {
        return Err(refuse("Kiểm tra này đang tắt hoặc không còn nữa.", "This check is switched off or no longer there."));
    }
    // The wish: due now. An answer that is still under way belongs to before the wish.
    v.db.execute("UPDATE probe_check SET next=0,rev=rev+1 WHERE id=?1", [id])?;
    note(v, "probe.test", id, "")?;
    Ok(Done::Go(format!("/probe/check/{id}")))
}

fn todo(v: &Visit) -> Result<Vec<Todo>> {
    let mut out = Vec::new();
    for c in rows(v, None)?.iter().filter(|c| c.on) {
        let mark = c.mark(v);
        if !matches!(mark.0, Look::Bad | Look::Warn) {
            continue;
        }
        let sub = match c.certificate(v) {
            Some((_, left)) if c.up == Some(true) => left,
            _ => c.why(v),
        };
        let link = format!("/probe/check/{}", c.id);
        out.push(Todo { mark, what: c.name.clone(), sub, link, due: None, due_text: String::new(), who: String::new() });
    }
    Ok(out)
}

fn talks(v: &Visit) -> Result<Vec<Talk>> {
    let all = rows(v, None)?;
    let one = |c: &Row| {
        let every = c.every;
        let (to, how) = match c.kind.as_str() {
            "port" => (c.target.clone(), format!("TCP {}", c.port)),
            "cert" => (c.target.clone(), format!("TLS, TCP {}", c.port)),
            "dns" => {
                let server = if c.server.is_empty() { say!(v, "DNS của máy chủ này", "DNS of this server") } else { c.server.clone() };
                (server, format!("DNS, UDP/TCP 53: {} {}", c.record, c.target))
            }
            _ => (c.target.clone(), "HTTP/HTTPS".into()),
        };
        Talk { comes: false, to, how, every: say!(v, "{every} giây", "{every} s"), why: c.name.clone() }
    };
    Ok(all.iter().filter(|c| c.on).map(one).collect())
}

fn facts(v: &Visit) -> Result<Vec<Fact>> {
    let all = rows(v, None)?;
    if all.is_empty() {
        return Ok(Vec::new());
    }
    let aims: Vec<String> = all.iter().filter(|c| c.on).map(Row::aim).collect();
    Ok(vec![Fact {
        goes_out: true,
        what: say!(v, "Kiểm tra dịch vụ", "Checks of services"),
        text: format!(
            "{} {}",
            say!(
                v,
                "Dịch vụ nền hỏi các địa chỉ đã ghi (chỉ đọc; không gửi tài khoản, không lưu nội dung nhận được):",
                "The service asks the addresses that were entered (it only reads; no account is sent, nothing received is kept):"
            ),
            aims.join(", ")
        ),
    }])
}

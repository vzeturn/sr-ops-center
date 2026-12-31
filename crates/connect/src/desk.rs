//! The pages where an administrator adds an account of a device, and where everybody sees what it says.

use crate::{
    CERTIFICATE, EVERY, OLD, UNREADABLE,
    make::{Config, KINDS, Kind, State, Tried, kind},
    open, place, reach,
};
use base::{
    Lang, MINUTE, Result, Value, db,
    desk::{
        Act, Answer, Done, Fact, Hit, Line, Look, Mark, Page, Part, Todo, View, Visit, button, card, field, form, hidden, link, link_button, moment, plain,
        refuse, row, table, two,
    },
    html,
    html::Html,
    rusqlite::{self, OptionalExtension, params},
    say, secret, serde_json, text,
    user::Role,
};

pub const DESK: Part = Part {
    group: ("Vận hành", "Operations"),
    views: &[
        View { path: "things", menu: Some(("Mạng và Wi-Fi", "Network and Wi-Fi")), need: Role::Reader, build: things },
        View { path: "thing", menu: None, need: Role::Reader, build: thing },
        View { path: "links", menu: Some(("Kết nối thiết bị", "Device connections")), need: Role::Admin, build: links },
        View { path: "new", menu: None, need: Role::Admin, build: new },
        View { path: "link", menu: None, need: Role::Admin, build: one_link },
    ],
    acts: &[
        Act { path: "save", need: Role::Admin, run: save },
        Act { path: "test", need: Role::Admin, run: test },
        Act { path: "trust", need: Role::Admin, run: trust },
        Act { path: "switch", need: Role::Admin, run: switch },
        Act { path: "remove", need: Role::Admin, run: remove },
    ],
    todo: Some(todo),
    about: Some(about),
    search: Some(search),
    facts: Some(facts),
    ..Part::EMPTY
};

struct Row {
    id: i64,
    kind: String,
    name: String,
    address: String,
    config: Vec<u8>,
    pin: Option<String>,
    offered: Option<String>,
    active: bool,
    ran: Option<i64>,
    failed: Option<i64>,
    why: Option<String>,
    stopped: bool,
    version: String,
    clients: Option<i64>,
}

const LINK: &str = "SELECT id,kind,name,address,config,pin,offered,active,ran,failed,why,stopped IS NOT NULL,version,clients FROM connect_link";

fn one(r: &rusqlite::Row) -> rusqlite::Result<Row> {
    Ok(Row {
        id: r.get(0)?,
        kind: r.get(1)?,
        name: r.get(2)?,
        address: r.get(3)?,
        config: r.get(4)?,
        pin: r.get(5)?,
        offered: r.get(6)?,
        active: r.get(7)?,
        ran: r.get(8)?,
        failed: r.get(9)?,
        why: r.get(10)?,
        stopped: r.get(11)?,
        version: r.get(12)?,
        clients: r.get(13)?,
    })
}

fn find(v: &Visit, id: i64) -> Result<Option<Row>> {
    Ok(v.db.query_row(&format!("{LINK} WHERE id=?1"), [id], one).optional()?)
}

fn all(v: &Visit) -> Result<Vec<Row>> {
    Ok(v.db.prepare(&format!("{LINK} ORDER BY name"))?.query_map([], one)?.collect::<Result<_, _>>()?)
}

/// Why it does not go, in the language of the reader.
fn reason(v: &Visit, why: &str) -> String {
    const SAID: &[(&str, &str)] = &[
        (UNREADABLE, "máy chủ này không đọc được thông tin đã lưu: hãy nhập lại"),
        (CERTIFICATE, "chứng chỉ đang chờ một người xác nhận"),
        (reach::NO_ANSWER, "không có trả lời"),
        (reach::NO_NAME, "không tìm thấy tên này"),
        (reach::NEAR, "địa chỉ này là của chính máy chủ hoặc không phải của thiết bị"),
        (reach::NO_TLS, "không tạo được kết nối bảo mật"),
        (reach::STRANGE, "trả lời không giống loại thiết bị này"),
        ("the API key is refused", "API key bị từ chối"),
        ("the API key may not read this", "API key không có quyền đọc"),
        ("the account or its password is refused", "tài khoản hoặc mật khẩu bị từ chối"),
        ("the REST interface is switched off for this account or address", "giao diện REST đang tắt với tài khoản hoặc địa chỉ này"),
        ("the account may not read this", "tài khoản không có quyền đọc"),
        ("the account or key has signs that cannot be sent", "tài khoản hoặc key có ký tự không gửi được"),
        ("it is asked too often", "thiết bị báo bị hỏi quá nhiều lần"),
        ("more devices than can be read", "nhiều thiết bị hơn mức đọc được"),
        ("it answers", "thiết bị trả lời"),
    ];
    match SAID.iter().find(|(en, _)| why.starts_with(en)) {
        Some((en, vi)) if v.lang == Lang::Vi => why.replacen(en, vi, 1),
        _ => why.to_string(),
    }
}

fn state(v: &Visit, w: &Row) -> (Mark, String) {
    let why = w.why.as_deref().map(|t| reason(v, t)).unwrap_or_default();
    if !w.active {
        return (Mark(Look::Quiet, say!(v, "Đang tắt", "Switched off")), String::new());
    }
    match (&w.offered, w.ran) {
        (Some(_), _) if w.pin.is_some() => (
            Mark(Look::Bad, say!(v, "Chứng chỉ đã đổi", "The certificate changed")),
            say!(v, "Không gửi tài khoản cho đến khi có người xác nhận.", "The account is not sent until a person confirms it."),
        ),
        (Some(_), _) => (Mark(Look::Warn, say!(v, "Chờ xác nhận chứng chỉ", "Confirm the certificate")), String::new()),
        _ if w.stopped => (Mark(Look::Bad, say!(v, "Đã dừng", "Stopped")), why),
        (_, Some(at)) if w.failed.is_none() || v.now - at <= OLD => {
            let at = moment(v, at);
            (Mark(if w.failed.is_some() { Look::Warn } else { Look::Good }, say!(v, "Đọc lúc {at}", "Read at {at}")), why)
        }
        _ if w.failed.is_some() => (Mark(Look::Bad, say!(v, "Không đọc được", "Cannot be read")), why),
        _ => (Mark(Look::Info, say!(v, "Đang đọc lần đầu", "First reading")), say!(v, "Tải lại trang sau vài giây.", "Load the page again in a few seconds.")),
    }
}

fn tried(v: &Visit, k: &Kind) -> String {
    match k.tried {
        Tried::Sample => say!(v, "Đã thử với câu trả lời mẫu, chưa thử trên thiết bị thật.", "Tried with sample answers, not yet on a real device."),
    }
}

fn todo(v: &Visit) -> Result<Vec<Todo>> {
    let item = |mark, what, sub, link| Todo { mark, what, sub, link, due: None, due_text: String::new(), who: String::new() };
    let mut out = Vec::new();
    for w in all(v)?.iter().filter(|w| w.active) {
        let name = &w.name;
        let (mark, why) = state(v, w);
        if v.may(Role::Admin) && (w.offered.is_some() || mark.0 == Look::Bad) {
            out.push(item(
                mark,
                say!(v, "Kết nối \"{name}\" cần người xem", "The connection \"{name}\" needs a person"),
                why,
                format!("/connect/link/{}", w.id),
            ));
        }
        let (off, first): (i64, Option<String>) =
            v.db.query_row("SELECT count(*),min(name) FROM connect_thing WHERE link=?1 AND state='off'", [w.id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        // Old news is no alarm.
        if let (true, Some(first)) = (w.ran.is_some_and(|at| v.now - at <= OLD), first) {
            let what = if off == 1 {
                say!(v, "{name} báo {first} mất kết nối", "{name} says that {first} is offline")
            } else {
                say!(v, "{name} báo {off} thiết bị mất kết nối", "{name} says that {off} devices are offline")
            };
            out.push(item(Mark(Look::Bad, say!(v, "Mất kết nối", "Offline")), what, String::new(), "/connect/things".into()));
        }
    }
    Ok(out)
}

struct Thing {
    id: i64,
    link: String,
    name: String,
    kind: String,
    model: String,
    address: String,
    version: String,
    place: String,
    state: State,
    since: i64,
    cpu: Option<f64>,
    memory: Option<f64>,
    uptime: Option<i64>,
    newer: bool,
    detail: Value,
    detailed: Option<i64>,
    ran: Option<i64>,
}

const THING: &str =
    "SELECT t.id,l.name,t.name,t.kind,t.model,t.address,t.version,t.place,t.state,t.since,t.cpu,t.memory,t.uptime,t.newer,t.detail,t.detailed,l.ran
  FROM connect_thing t JOIN connect_link l ON l.id=t.link";

fn one_thing(r: &rusqlite::Row) -> rusqlite::Result<Thing> {
    Ok(Thing {
        id: r.get(0)?,
        link: r.get(1)?,
        name: r.get(2)?,
        kind: r.get(3)?,
        model: r.get(4)?,
        address: r.get(5)?,
        version: r.get(6)?,
        place: r.get(7)?,
        state: State::of(&r.get::<_, String>(8)?),
        since: r.get(9)?,
        cpu: r.get(10)?,
        memory: r.get(11)?,
        uptime: r.get(12)?,
        newer: r.get(13)?,
        detail: r.get::<_, Option<String>>(14)?.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default(),
        detailed: r.get(15)?,
        ran: r.get(16)?,
    })
}

impl Thing {
    fn mark(&self, v: &Visit) -> Mark {
        if self.ran.is_none_or(|at| v.now - at > OLD) {
            return Mark(Look::Quiet, say!(v, "Tin cũ", "Old news"));
        }
        match self.state {
            State::On => Mark(Look::Good, say!(v, "Đang chạy", "Online")),
            State::Off => Mark(Look::Bad, say!(v, "Mất kết nối", "Offline")),
            State::Busy => Mark(Look::Info, say!(v, "Đang khởi động hoặc cập nhật", "Starting or updating")),
            State::Unknown => Mark(Look::Quiet, say!(v, "Không rõ", "Not known")),
        }
    }
    fn what(&self, v: &Visit) -> &'static str {
        v.lang.pick(match self.kind.as_str() {
            "ap" => ("Access point", "Access point"),
            "switch" => ("Switch", "Switch"),
            "gateway" => ("Gateway", "Gateway"),
            _ => ("Router", "Router"),
        })
    }
    fn load(&self, v: &Visit) -> String {
        let part = |name: String, n: Option<f64>| n.map(|n| format!("{name} {n:.0} %"));
        [part("CPU".into(), self.cpu), part(say!(v, "bộ nhớ", "memory"), self.memory)].into_iter().flatten().collect::<Vec<_>>().join(", ")
    }
    /// Ports with a link, and all of them.
    fn ports(&self) -> Option<(usize, usize)> {
        let all = self.detail["ports"].as_array().filter(|p| !p.is_empty())?;
        Some((all.iter().filter(|p| p["up"] == true).count(), all.len()))
    }
}

fn things(v: &Visit) -> Result<Answer> {
    let all: Vec<Thing> =
        v.db.prepare(&format!("{THING} WHERE l.active ORDER BY t.state<>'off',l.name,t.place,t.kind,t.name"))?
            .query_map([], one_thing)?
            .collect::<Result<_, _>>()?;
    let rows = all.iter().map(|t| {
        let ports = t.ports().map(|(up, of)| say!(v, "{up} trên {of} cổng có tín hiệu", "{up} of {of} ports up")).unwrap_or_default();
        let since = moment(v, t.since);
        row(&[
            two(link(&format!("/connect/thing/{}", t.id), &t.name), &[t.what(v), &t.model].join(" ")),
            two(plain(&t.link), &t.place),
            two(t.mark(v).html(), &say!(v, "từ {since}", "since {since}")),
            two(plain(&t.load(v)), &ports),
            two(plain(&t.version), &if t.newer { say!(v, "Có firmware mới", "Newer firmware") } else { String::new() }),
        ])
    });
    let heads = [
        say!(v, "Thiết bị", "Device"),
        say!(v, "Kết nối", "Connection"),
        say!(v, "Trạng thái", "State"),
        say!(v, "Tải", "Load"),
        say!(v, "Phiên bản", "Version"),
    ];
    let nothing = if v.may(Role::Admin) {
        say!(
            v,
            "Chưa có gì. Thêm một tài khoản chỉ đọc ở trang Kết nối thiết bị.",
            "Nothing yet. Add an account that only reads on the page Device connections."
        )
    } else {
        say!(v, "Chưa có gì. Quản trị viên thêm kết nối.", "Nothing yet. An administrator adds connections.")
    };
    let clients: Option<i64> = v.db.query_row("SELECT sum(clients) FROM connect_link WHERE active AND ran>=?1", [v.now - OLD], |r| r.get(0))?;
    Ok(Answer::Page(Page {
        title: say!(v, "Mạng và Wi-Fi", "Network and Wi-Fi"),
        sub: clients.map_or_else(Html::new, |n| plain(&say!(v, "{n} máy đang kết nối", "{n} clients connected"))),
        right: if v.may(Role::Admin) { link_button("/connect/links", &say!(v, "Kết nối", "Connections")) } else { Html::new() },
        body: card(
            &say!(v, "Theo hệ thống của nhà sản xuất", "As the system of the maker says"),
            table(&heads.each_ref().map(String::as_str), rows.collect(), &nothing),
        ),
        ..Page::default()
    }))
}

fn long(v: &Visit, seconds: i64) -> String {
    let (days, hours, minutes) = (seconds / 86_400, seconds / 3600 % 24, seconds / 60 % 60);
    if days > 0 { say!(v, "{days} ngày {hours} giờ", "{days} d {hours} h") } else { say!(v, "{hours} giờ {minutes} phút", "{hours} h {minutes} min") }
}

fn thing(v: &Visit) -> Result<Answer> {
    let Some(id) = v.id else { return Ok(Answer::Missing) };
    let Some(t) = v.db.query_row(&format!("{THING} WHERE t.id=?1"), [id], one_thing).optional()? else { return Ok(Answer::Missing) };
    let mut facts = vec![
        (say!(v, "Loại", "Kind"), t.what(v).to_string()),
        (say!(v, "Model", "Model"), t.model.clone()),
        (say!(v, "Địa chỉ", "Address"), t.address.clone()),
        (say!(v, "Phiên bản", "Version"), t.version.clone()),
        (say!(v, "Nơi", "Site"), t.place.clone()),
        (say!(v, "Tải", "Load"), t.load(v)),
        (say!(v, "Chạy liên tục", "Running for"), t.uptime.map(|s| long(v, s)).unwrap_or_default()),
        (say!(v, "Trạng thái từ", "State since"), moment(v, t.since)),
        (say!(v, "Chi tiết đọc lúc", "Details read at"), t.detailed.map(|at| moment(v, at)).unwrap_or_default()),
    ];
    facts.retain(|f| !f.1.is_empty());
    let facts = facts.iter().map(|(name, value)| row(&[plain(name), plain(value)])).collect();
    let none = Vec::new();
    let ports = t.detail["ports"].as_array().unwrap_or(&none).iter().map(|p| {
        let mark = match p["up"].as_bool() {
            Some(true) => Mark(Look::Good, say!(v, "Có tín hiệu", "Link up")),
            Some(false) => Mark(Look::Quiet, say!(v, "Không có tín hiệu", "No link")),
            None => Mark(Look::Quiet, say!(v, "Không rõ", "Not known")),
        };
        let speed = p["speed"].as_i64().filter(|_| p["up"] == true).map(|n| format!("{n} Mbps")).unwrap_or_default();
        let more = match p["poe"].as_str() {
            Some("up") => say!(v, "đang cấp PoE", "gives PoE"),
            Some("limited") => say!(v, "PoE bị giới hạn", "PoE limited"),
            _ => p["type"].as_str().unwrap_or("").to_string(),
        };
        let about: Vec<&str> = [speed.as_str(), &more].into_iter().filter(|s| !s.is_empty()).collect();
        row(&[plain(p["name"].as_str().unwrap_or("")), mark.html(), plain(&about.join(", "))])
    });
    let ports: Vec<Html> = ports.collect();
    let radios = t.detail["radios"].as_array().unwrap_or(&none).iter().filter_map(|r| {
        let retries = r["retries"].as_f64().map(|n| format!("{n:.0} %")).unwrap_or_default();
        Some(row(&[plain(&format!("{} GHz", r["band"].as_f64()?)), plain(&retries)]))
    });
    let radios: Vec<Html> = radios.collect();
    let mut body = card(&say!(v, "Thiết bị", "Device"), table(&[&say!(v, "Mục", "Item"), &say!(v, "Giá trị", "Value")], facts, ""));
    if !radios.is_empty() {
        body.push(card(&say!(v, "Sóng Wi-Fi", "Radios"), table(&[&say!(v, "Băng tần", "Band"), &say!(v, "Phải gửi lại", "Sent again")], radios, "")));
    }
    if !ports.is_empty() {
        body.push(card(
            &say!(v, "Cổng", "Ports"),
            table(&[&say!(v, "Cổng", "Port"), &say!(v, "Trạng thái", "State"), &say!(v, "Chi tiết", "Details")], ports, ""),
        ));
    }
    let from = &t.link;
    Ok(Answer::Page(Page { title: t.name.clone(), sub: plain(&say!(v, "Theo {from}", "As {from} says")), mark: t.mark(v).html(), body, ..Page::default() }))
}

/// What the maker says about a device of the list, found by its address.
fn about(v: &Visit, asset: i64) -> Result<Vec<Line>> {
    let address: Option<String> = v.db.query_row("SELECT address FROM base_asset WHERE id=?1", [asset], |r| r.get(0)).optional()?;
    let host = match address.as_deref().and_then(base::asset::way) {
        Some(base::asset::Way::Ping(h) | base::asset::Way::Port { host: h, .. } | base::asset::Way::Web { host: h, .. }) => h.to_string(),
        None => return Ok(Vec::new()),
    };
    let all: Vec<Thing> = v.db.prepare_cached(&format!("{THING} WHERE l.active AND t.address=?1"))?.query_map([host], one_thing)?.collect::<Result<_, _>>()?;
    Ok(all
        .iter()
        .map(|t| Line {
            kind: t.link.clone(),
            text: format!("{} {}", t.what(v), t.model),
            sub: [t.load(v), t.version.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "),
            link: Some(format!("/connect/thing/{}", t.id)),
            mark: Some(t.mark(v)),
        })
        .collect())
}

fn search(v: &Visit, wanted: &str) -> Result<Vec<Hit>> {
    let all: Vec<Thing> = v.db.prepare_cached(&format!("{THING} WHERE l.active ORDER BY t.name"))?.query_map([], one_thing)?.collect::<Result<_, _>>()?;
    let hit = |t: &&Thing| [&t.name, &t.model, &t.address].iter().any(|s| text::fold(s).contains(wanted));
    Ok(all
        .iter()
        .filter(hit)
        .take(20)
        .map(|t| Hit { kind: t.what(v).into(), text: t.name.clone(), sub: format!("{} {}", t.model, t.address), link: format!("/connect/thing/{}", t.id) })
        .collect())
}

fn facts(v: &Visit) -> Result<Vec<Fact>> {
    let mut out: Vec<Fact> = all(v)?
        .iter()
        .map(|w| {
            let kind = kind(&w.kind).map_or("", |k| k.name);
            let off = if w.active { String::new() } else { say!(v, ", đang tắt", ", switched off") };
            Fact { goes_out: false, what: say!(v, "Đọc từ thiết bị", "Read from devices"), text: format!("{} ({kind}{off})", w.name) }
        })
        .collect();
    if !out.is_empty() {
        let text = say!(
            v,
            "Tài khoản được mã hóa, không hiện lại, và chỉ gửi tới chứng chỉ mà quản trị viên đã xác nhận. Chỉ đọc. Chỉ lưu số máy đang kết nối, không lưu đó là máy của ai.",
            "Accounts are encrypted, never shown again, and only sent to the certificate that an administrator confirmed. It only reads. The number of clients is kept, not who they are."
        );
        out.push(Fact { goes_out: false, what: say!(v, "Tài khoản của thiết bị", "Accounts of devices"), text });
    }
    Ok(out)
}

fn links(v: &Visit) -> Result<Answer> {
    let rows = all(v)?.into_iter().map(|w| {
        let (mark, why) = state(v, &w);
        let count: i64 = v.db.query_row("SELECT count(*) FROM connect_thing WHERE link=?1", [w.id], |r| r.get(0))?;
        Ok(row(&[
            two(link(&format!("/connect/link/{}", w.id), &w.name), kind(&w.kind).map_or("", |k| k.name)),
            plain(&w.address),
            plain(&count.to_string()),
            two(mark.html(), &why),
        ]))
    });
    let rows = rows.collect::<Result<Vec<_>>>()?;
    let heads = [say!(v, "Kết nối", "Connection"), say!(v, "Địa chỉ", "Address"), say!(v, "Thiết bị", "Devices"), say!(v, "Trạng thái", "State")];
    let kinds = KINDS.iter().map(|k| {
        row(&[two(plain(k.name), &tried(v, k)), plain(v.lang.pick(k.sees)), link_button(&format!("/connect/new?kind={}", k.id), &say!(v, "Thêm", "Add"))])
    });
    let of = [say!(v, "Loại", "Kind"), say!(v, "Thấy thêm gì", "What is seen"), String::new()];
    Ok(Answer::Page(Page {
        title: say!(v, "Kết nối thiết bị", "Device connections"),
        sub: plain(&say!(
            v,
            "Thêm một tài khoản chỉ đọc để thấy nhiều hơn là có trả lời hay không.",
            "Add an account that only reads, to see more than whether it answers."
        )),
        body: html!(
            "{}{}",
            card(&say!(v, "Đang có", "In use"), table(&heads.each_ref().map(String::as_str), rows, &say!(v, "Chưa có kết nối nào.", "No connection yet."))),
            card(&say!(v, "Thêm kết nối", "Add a connection"), table(&of.each_ref().map(String::as_str), kinds.collect(), ""))
        ),
        ..Page::default()
    }))
}

fn new(v: &Visit) -> Result<Answer> {
    let Some(k) = kind(v.sent.get("kind")) else { return Ok(Answer::Missing) };
    let name = k.name;
    Ok(Answer::Page(Page {
        title: say!(v, "Kết nối tới {name}", "Connect to {name}"), sub: plain(&tried(v, k)), body: edit(v, k, None), ..Page::default()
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

fn edit(v: &Visit, k: &Kind, w: Option<&Row>) -> Html {
    let had = w.and_then(|w| open(&w.config).ok()).unwrap_or_default();
    let fields: Html = k
        .fields
        .iter()
        .map(|f| {
            let label = v.lang.pick(f.name);
            match (f.secret, had.get(f.key)) {
                (false, now) => field(f.key, label, now, ""),
                (true, "") => covered(f.key, label, &say!(v, "Được mã hóa khi lưu và không hiện lại.", "Encrypted when it is stored, and never shown again.")),
                (true, _) => covered(f.key, label, &say!(v, "Đã lưu; để trống để giữ nguyên.", "Stored; leave it empty to keep it.")),
            }
        })
        .collect();
    let body = html!(
        "{}{}{}{}{}{}",
        w.map_or_else(|| hidden("id", 0), |w| hidden("id", w.id)),
        hidden("kind", k.id),
        field(
            "name",
            &say!(v, "Tên để nhận ra", "Name to recognise it"),
            w.map_or("", |w| &w.name),
            &say!(v, "Ví dụ: Wi-Fi tòa nhà chính.", "For example: Wi-Fi main building.")
        ),
        field(
            "address",
            &say!(v, "Địa chỉ", "Address"),
            w.map_or("https://", |w| &w.address),
            &say!(
                v,
                "Bắt đầu bằng https://. Đổi địa chỉ thì phải nhập lại tài khoản.",
                "It begins with https://. After a change of the address the account is typed in again."
            )
        ),
        fields,
        button(&if w.is_some() { say!(v, "Lưu", "Save") } else { say!(v, "Lưu và thử kết nối", "Save and test") }, true)
    );
    html!(
        "{}{}",
        card(&say!(v, "Tài khoản cần có", "The account it needs"), html!("<p>{}</p><p class=\"sub\">{}</p>", v.lang.pick(k.account), v.lang.pick(k.sees))),
        card(&say!(v, "Kết nối", "Connection"), form("connect/save", body))
    )
}

fn one_link(v: &Visit) -> Result<Answer> {
    let Some(w) = v.id.map(|id| find(v, id)).transpose()?.flatten() else { return Ok(Answer::Missing) };
    let Some(k) = kind(&w.kind) else { return Ok(Answer::Missing) };
    let (mark, why) = state(v, &w);
    let small = |act: &str, more: Html, text: String| form(act, html!("{}{}{}", hidden("id", w.id), more, button(&text, false)));
    let ask = say!(v, "Xóa kết nối này cùng tài khoản đã lưu và những gì đã đọc?", "Remove this connection with its stored account and what was read?");
    let turn = if w.active { ("off", say!(v, "Tắt", "Switch off")) } else { ("on", say!(v, "Bật lại", "Switch on")) };
    let right = html!(
        "<div class=\"row\">{}{}<form method=\"post\" action=\"/connect/remove\" data-ask=\"{}\">{}{}</form></div>",
        if w.active && w.offered.is_none() { small("connect/test", Html::new(), say!(v, "Thử kết nối", "Test connection")) } else { Html::new() },
        small("connect/switch", hidden("to", turn.0), turn.1),
        ask,
        hidden("id", w.id),
        button(&say!(v, "Xóa", "Remove"), false)
    );
    let mut body = Html::new();
    if let Some(print) = &w.offered {
        let says = if w.pin.is_some() {
            say!(
                v,
                "Thiết bị đưa ra chứng chỉ khác với lần đã xác nhận. Nếu không ai thay chứng chỉ, có thể có máy khác đứng giữa. Hãy so sánh trước khi xác nhận.",
                "The device shows another certificate than the one that was confirmed. If nobody replaced it, another machine may stand in between. Compare it before you confirm."
            )
        } else {
            say!(
                v,
                "Hãy so sánh dấu vân tay này với chứng chỉ mà trình duyệt hiện khi mở trang của thiết bị. Tài khoản chỉ được gửi sau khi bạn xác nhận.",
                "Compare this fingerprint with the certificate that a browser shows on the page of the device. The account is sent only after you confirm."
            )
        };
        body.push(card(
            &say!(v, "Chứng chỉ của thiết bị", "Certificate of the device"),
            html!(
                "<p>{}</p><p class=\"sub\">SHA-256</p><p>{}</p>{}",
                says,
                print,
                form(
                    "connect/trust",
                    html!("{}{}{}", hidden("id", w.id), hidden("print", print), button(&say!(v, "Đúng là thiết bị này", "This is the device"), true))
                )
            ),
        ));
    }
    if w.ran.is_some() {
        let count: i64 = v.db.query_row("SELECT count(*) FROM connect_thing WHERE link=?1", [w.id], |r| r.get(0))?;
        let mut read = vec![(say!(v, "Phiên bản", "Version"), w.version.clone()), (say!(v, "Thiết bị", "Devices"), count.to_string())];
        read.extend(w.clients.map(|n| (say!(v, "Máy đang kết nối", "Clients"), n.to_string())));
        read.extend(w.pin.clone().map(|p| (say!(v, "Chứng chỉ đã xác nhận", "Confirmed certificate"), p)));
        let rows = read.iter().map(|(a, b)| row(&[plain(a), plain(b)])).collect();
        body.push(card(
            &say!(v, "Đã đọc", "What was read"),
            html!(
                "{}{}",
                table(&[&say!(v, "Mục", "Item"), &say!(v, "Giá trị", "Value")], rows, ""),
                link_button("/connect/things", &say!(v, "Xem thiết bị", "Show the devices"))
            ),
        ));
    }
    body.push(edit(v, k, Some(&w)));
    let (minutes, kind) = (EVERY / MINUTE, k.name);
    let pace = say!(v, "{kind}, đọc mỗi {minutes} phút. {why}", "{kind}, read every {minutes} min. {why}");
    Ok(Answer::Page(Page { title: w.name.clone(), sub: plain(pace.trim()), mark: mark.html(), right, body }))
}

fn save(v: &Visit) -> Result<Done> {
    let old = match v.number("id")? {
        0 => None,
        id => Some(find(v, id)?.ok_or_else(gone)?),
    };
    let k = kind(old.as_ref().map_or(v.sent.get("kind"), |w| &w.kind))
        .ok_or_else(|| refuse("Trang này đã cũ. Hãy tải lại trang.", "This page is out of date. Load it again."))?;
    let name = v.sent.get("name");
    if name.is_empty() || name.chars().count() > 80 {
        return Err(refuse("Hãy đặt tên, tối đa 80 ký tự.", "Give it a name of at most 80 characters."));
    }
    let id = old.as_ref().map_or(0, |w| w.id);
    if v.db.query_row("SELECT EXISTS(SELECT 1 FROM connect_link WHERE name=?1 AND id<>?2)", params![name, id], |r| r.get(0))? {
        return Err(refuse("Tên này đã được dùng.", "This name is in use."));
    }
    let address = v.sent.get("address").trim_end_matches('/');
    let to = place(address).ok_or_else(|| {
        refuse("Địa chỉ phải có dạng https://tên-hoặc-IP, có thể thêm :cổng.", "The address must look like https://name-or-IP, with :port if needed.")
    })?;
    let moved = old.as_ref().is_some_and(|w| place(&w.address) != Some(to));
    let had = old.as_ref().and_then(|w| open(&w.config).ok()).unwrap_or_default();
    let mut config = Config::default();
    for f in k.fields {
        // A space at the end of a password belongs to it; at the end of a copied key it does not.
        let said = if f.key == "password" { v.sent.raw(f.key) } else { v.sent.get(f.key) };
        if said.chars().count() > 500 || said.chars().any(char::is_control) || f.key == "user" && said.contains(':') {
            return Err(refuse("Tài khoản hoặc key có ký tự không dùng được.", "The account or key has signs that cannot be used."));
        }
        config.0.insert(f.key.into(), said.into());
    }
    // A stored secret never goes to another address or with another account.
    let same = !moved && k.fields.iter().filter(|f| !f.secret).all(|f| had.get(f.key) == config.get(f.key));
    let typed = k.fields.iter().any(|f| f.secret && !config.get(f.key).is_empty());
    for f in k.fields {
        if f.secret && config.get(f.key).is_empty() && same {
            config.0.insert(f.key.into(), had.get(f.key).into());
        }
        if config.get(f.key).is_empty() {
            return Err(if f.secret && old.is_some() {
                refuse(
                    "Địa chỉ hoặc tài khoản đã đổi: hãy nhập lại mật khẩu hoặc key.",
                    "The address or the account changed: type in the password or key again.",
                )
            } else {
                refuse("Hãy điền đủ tài khoản.", "Fill in the whole account.")
            });
        }
    }
    let sealed = secret::seal(&serde_json::to_string(&config.0)?)?;
    let id = match &old {
        // Another name is no reason to ask again after a refusal.
        Some(w) if same && !typed => {
            v.db.execute("UPDATE connect_link SET name=?2,address=?3 WHERE id=?1", params![w.id, name, address])?;
            w.id
        }
        Some(w) => {
            v.db.execute(
                "UPDATE connect_link SET name=?2,address=?3,config=?4,rev=rev+1,next=0,stopped=NULL,why=NULL,failed=NULL,offered=NULL,pin=CASE WHEN ?5 THEN NULL ELSE pin END WHERE id=?1",
                params![w.id, name, address, sealed, moved],
            )?;
            if moved {
                v.db.execute("DELETE FROM connect_thing WHERE link=?1", [w.id])?;
                v.db.execute("UPDATE connect_link SET ran=NULL,version='',clients=NULL WHERE id=?1", [w.id])?;
            }
            w.id
        }
        None => {
            v.db.execute("INSERT INTO connect_link(kind,name,address,config,created) VALUES(?1,?2,?3,?4,?5)", params![k.id, name, address, sealed, v.now])?;
            v.db.last_insert_rowid()
        }
    };
    note(v, if old.is_some() { "connect.change" } else { "connect.add" }, id, &format!("{name}, {address}"))?;
    Ok(Done::Go(format!("/connect/link/{id}")))
}

fn gone() -> base::Error {
    refuse("Kết nối này không còn nữa.", "This connection is no longer there.")
}

fn known(v: &Visit) -> Result<Row> {
    find(v, v.number("id")?)?.ok_or_else(gone)
}

fn note(v: &Visit, action: &str, id: i64, detail: &str) -> Result<()> {
    db::audit(v.db, v.now, &v.who.name, action, &format!("connect:{id}"), detail)
}

/// A person looked at it, so it may ask once more.
fn test(v: &Visit) -> Result<Done> {
    let w = known(v)?;
    if !w.active {
        return Err(refuse("Kết nối này đang tắt.", "This connection is switched off."));
    }
    v.db.execute("UPDATE connect_link SET next=0,stopped=NULL,rev=rev+1 WHERE id=?1 AND offered IS NULL", [w.id])?;
    note(v, "connect.test", w.id, &w.name)?;
    Ok(Done::Go(format!("/connect/link/{}", w.id)))
}

fn trust(v: &Visit) -> Result<Done> {
    let w = known(v)?;
    // Only what stood on the page is confirmed, not what came after it.
    let print = v.sent.get("print");
    if w.offered.as_deref() != Some(print) {
        return Err(refuse("Trang này đã cũ. Hãy tải lại trang.", "This page is out of date. Load it again."));
    }
    v.db.execute("UPDATE connect_link SET pin=offered,offered=NULL,stopped=NULL,why=NULL,failed=NULL,next=0,rev=rev+1 WHERE id=?1", [w.id])?;
    note(v, "connect.trust", w.id, &format!("{}, SHA-256 {print}", w.name))?;
    Ok(Done::Go(format!("/connect/link/{}", w.id)))
}

fn switch(v: &Visit) -> Result<Done> {
    let w = known(v)?;
    let on = v.sent.get("to") == "on";
    if on != w.active {
        v.db.execute("UPDATE connect_link SET active=?2,next=0,rev=rev+1 WHERE id=?1", params![w.id, on])?;
        note(v, if on { "connect.on" } else { "connect.off" }, w.id, &w.name)?;
    }
    Ok(Done::Go(format!("/connect/link/{}", w.id)))
}

fn remove(v: &Visit) -> Result<Done> {
    let w = known(v)?;
    v.db.execute("DELETE FROM connect_link WHERE id=?1", [w.id])?;
    note(v, "connect.remove", w.id, &w.name)?;
    Ok(Done::Go("/connect/links".into()))
}

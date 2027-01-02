//! The pages where an administrator adds an account of a device, and where everybody sees what it says.

mod things;

use crate::{
    CERTIFICATE, EVERY, OLD, UNREADABLE,
    make::{By, Config, KINDS, Kind, Tried, kind, snmp},
    open, place, reach,
};
use base::{
    Lang, MINUTE, Result, db,
    desk::{
        Act, Answer, Done, Fact, Look, Mark, Page, Part, Talk, Todo, View, Visit, area, button, card, choice, field, form, hidden, link, link_button, moment,
        plain, refuse, row, table, two,
    },
    html,
    html::Html,
    rusqlite::{self, OptionalExtension, params},
    say, secret, serde_json,
    user::Role,
};

use things::{LISTED, Thing, about, by, each, gear, search, thing, things};

pub const DESK: Part = Part {
    group: ("Vận hành", "Operations"),
    views: &[
        View { path: "things", menu: Some(("Mạng và Wi-Fi", "Network and Wi-Fi")), need: Role::Reader, build: things },
        View { path: "gear", menu: Some(("Máy chủ, máy in, UPS, khác", "Servers, printers, UPS")), need: Role::Reader, build: gear },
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
    talks: Some(talks),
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
        (reach::NO_RANGE, "việc hỏi cả dải đang tắt"),
        (reach::NEAR, "địa chỉ này là của chính máy chủ hoặc không phải của thiết bị"),
        (reach::NO_TLS, "không tạo được kết nối bảo mật"),
        (reach::UNTRUSTED, "chứng chỉ của dịch vụ cloud không hợp lệ trên máy chủ này"),
        (reach::STRANGE, "trả lời không giống loại thiết bị này"),
        (crate::talk::REFUSED, "người dùng hoặc mật khẩu bị từ chối"),
        ("the Omada ID is not known", "Omada ID không đúng"),
        ("the application in Omada is not of the mode Client", "ứng dụng trong Omada không phải kiểu Client"),
        ("the client ID or its secret is refused", "Client ID hoặc Client Secret bị từ chối"),
        ("the API key is refused", "API key bị từ chối"),
        ("the access token is refused", "access token bị từ chối"),
        ("this server may not ask; Home Assistant may have blocked its address", "máy chủ này không được hỏi; có thể Home Assistant đã chặn địa chỉ của nó"),
        ("it is starting", "hệ thống đang khởi động"),
        ("the API key may not read this", "API key không có quyền đọc"),
        ("the key sees no organization whose API is on", "API key không thấy tổ chức nào đang bật API"),
        ("the account or its password is refused", "tài khoản hoặc mật khẩu bị từ chối"),
        ("the REST interface is switched off for this account or address", "giao diện REST đang tắt với tài khoản hoặc địa chỉ này"),
        ("the account may not read this", "tài khoản không có quyền đọc"),
        ("the account or key has signs that cannot be sent", "tài khoản hoặc key có ký tự không gửi được"),
        ("it is asked too often", "thiết bị báo bị hỏi quá nhiều lần"),
        ("more devices than can be read", "nhiều thiết bị hơn mức đọc được"),
        ("the answer is too large or did not come whole", "trả lời quá lớn hoặc bị đứt giữa chừng"),
        ("it answers", "thiết bị trả lời"),
    ];
    match SAID.iter().find(|(en, _)| why.starts_with(en)) {
        Some((en, vi)) if v.lang == Lang::Vi => why.replacen(en, vi, 1),
        _ => why.to_string(),
    }
}

fn state(v: &Visit, w: &Row) -> (Mark, String) {
    let mut why = w.why.as_deref().map(|t| reason(v, t)).unwrap_or_default();
    // By SNMP a device does not say that a word is wrong.
    if w.kind.starts_with("snmp") && w.why.as_deref() == Some(reach::NO_ANSWER) {
        why = say!(
            v,
            "không có trả lời: SNMP đang tắt, máy chủ này không được phép hỏi, hoặc community hay mật khẩu mã hóa sai",
            "no answer: SNMP is off, this server may not ask, or the community or the privacy password is wrong"
        );
    }
    // What a good reading still has to say.
    if why.is_empty()
        && let Some((_, said)) = w.version.split_once('\n')
    {
        why = reason(v, said);
    }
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
        // What hangs on a controller has a space in its key, and the controller says that it is lost.
        let (off, first, told): (i64, Option<String>, Option<bool>) =
            v.db.query_row("SELECT count(*),min(name),max(instr(key,' ')>0) FROM connect_thing WHERE link=?1 AND state='off'", [w.id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?;
        // Old news is no alarm.
        if let (true, Some(first)) = (w.ran.is_some_and(|at| v.now - at <= OLD), first) {
            let what = if off == 1 {
                if by(&w.kind) == By::Snmp && told != Some(true) {
                    say!(v, "{first} không trả lời SNMP", "{first} does not answer SNMP")
                } else {
                    say!(v, "{name} báo {first} mất kết nối", "{name} says that {first} is offline")
                }
            } else {
                say!(v, "{name} báo {off} thiết bị mất kết nối", "{name} says that {off} devices are offline")
            };
            let page = if by(&w.kind) == By::Snmp && told != Some(true) { "/connect/gear" } else { "/connect/things" };
            out.push(item(Mark(Look::Bad, say!(v, "Mất kết nối", "Offline")), what, String::new(), page.into()));
        }
    }
    // The worst first, and never a list that nobody reads.
    let mut needing: Vec<(Mark, Thing)> = each(v, "l.active AND t.state='on'", [])?.into_iter().filter_map(|t| Some((t.need(v)?, t))).collect();
    needing.sort_by_key(|(mark, _)| mark.0 != Look::Bad);
    let rest = needing.len().saturating_sub(LISTED);
    for (mark, t) in needing.into_iter().take(LISTED) {
        out.push(item(mark, t.name.clone(), t.notes(v), format!("/connect/thing/{}", t.id)));
    }
    if rest > 0 {
        let what = say!(v, "{rest} thiết bị khác cần xử lý", "{rest} more devices need attention");
        out.push(item(Mark(Look::Warn, say!(v, "Cần xử lý", "Needs attention")), what, String::new(), "/connect/gear".into()));
    }
    Ok(out)
}

fn talks(v: &Visit) -> Result<Vec<Talk>> {
    let (minutes, ranges) = (EVERY / MINUTE, base::net::ranges_on(v.db)?);
    let mut out = Vec::new();
    for w in all(v)?.into_iter().filter(|w| w.active) {
        let named = kind(&w.kind).map_or("", |k| k.name);
        let mut add = |to: String, how: String| {
            out.push(Talk {
                comes: false,
                to,
                how,
                every: say!(v, "{minutes} phút", "{minutes} min"),
                why: say!(v, "Đọc trạng thái: {named}", "Reads the state: {named}"),
            });
        };
        if by(&w.kind) == By::Snmp {
            let met =
                v.db.prepare_cached("SELECT key FROM connect_thing WHERE link=?1 AND (detailed IS NOT NULL OR state IN ('on','off'))")?
                    .query_map([w.id], |r| r.get(0))?
                    .collect::<std::result::Result<_, _>>()?;
            let all = snmp::allowed(snmp::targets(&w.address).unwrap_or_default(), ranges, &met, false);
            for (host, port) in all.iter().map(snmp::Target::place) {
                add(host.into(), format!("SNMP, UDP {port}"));
            }
        } else {
            let port = crate::place(&w.address).map_or(443, |p| p.1);
            add(w.address, format!("HTTPS, TCP {port}"));
        }
    }
    Ok(out)
}

fn facts(v: &Visit) -> Result<Vec<Fact>> {
    let mut out: Vec<Fact> = all(v)?
        .iter()
        .map(|w| {
            let kind = kind(&w.kind).map_or("", |k| k.name);
            let off = if w.active { String::new() } else { say!(v, ", đang tắt", ", switched off") };
            let goes_out = matches!(by(&w.kind), By::Cloud(_));
            Fact { goes_out, what: say!(v, "Đọc từ thiết bị", "Read from devices"), text: format!("{} ({kind}{off})", w.name) }
        })
        .collect();
    if !out.is_empty() {
        let text = say!(
            v,
            "Tài khoản được mã hóa khi lưu và không hiện lại. Qua HTTPS, chỉ gửi tới chứng chỉ mà quản trị viên đã xác nhận, hoặc tới địa chỉ của hãng có chứng chỉ hợp lệ; SNMP 3 được ký và mã hóa; SNMP 1 và 2c gửi community không mã hóa. Chỉ đọc. Chỉ lưu số máy đang kết nối, không lưu đó là máy của ai.",
            "Accounts are stored encrypted and never shown again. By HTTPS they only go to the certificate that an administrator confirmed, or to an address of the maker with a valid certificate; SNMP 3 is signed and encrypted; SNMP 1 and 2c send the community unencrypted. It only reads. The number of clients is kept, not who they are."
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
            plain(&short(&w.address)),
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

/// A long list of addresses would push everything else off the page.
fn short(t: &str) -> String {
    if t.chars().count() <= 60 { t.to_string() } else { format!("{}…", t.chars().take(59).collect::<String>()) }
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
                (false, now) if !f.choice.is_empty() => choice(f.key, label, now, f.choice.iter().map(|c| (c.to_string(), *c))),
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
        if k.by == By::Snmp {
            let hint = say!(
                v,
                "Tối đa 254 địa chỉ hoặc tên, cách nhau bằng dấu phẩy; được dùng dải, ví dụ 192.168.1.31, 192.168.1.40-60. Đổi địa chỉ thì phải nhập lại tài khoản.",
                "At most 254 addresses or names with commas between; ranges are allowed, for example 192.168.1.31, 192.168.1.40-60. After a change of the addresses the account is typed in again."
            );
            html!("{}<p class=\"hint\">{}</p>", area("address", &say!(v, "Các địa chỉ", "Addresses"), w.map_or("", |w| &w.address)), hint)
        } else if let By::Cloud(all) = k.by {
            let now = w.map_or("", |w| &w.address);
            html!(
                "{}<p class=\"hint\">{}</p>",
                choice("address", &say!(v, "Địa chỉ của hãng", "Address of the maker"), now, all.iter().map(|a| (a.to_string(), *a))),
                say!(
                    v,
                    "Theo nước ghi trong Dashboard. Đổi địa chỉ thì phải nhập lại key.",
                    "By the country that the Dashboard names. After a change of the address the key is typed in again."
                )
            )
        } else {
            field(
                "address",
                &say!(v, "Địa chỉ", "Address"),
                w.map_or("https://", |w| &w.address),
                &say!(
                    v,
                    "Bắt đầu bằng https://. Đổi địa chỉ thì phải nhập lại tài khoản.",
                    "It begins with https://. After a change of the address the account is typed in again."
                ),
            )
        },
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
        let mut read =
            vec![(say!(v, "Phiên bản", "Version"), w.version.lines().next().unwrap_or("").to_string()), (say!(v, "Thiết bị", "Devices"), count.to_string())];
        read.retain(|r| !r.1.is_empty());
        read.extend(w.clients.map(|n| (say!(v, "Máy đang kết nối", "Clients"), n.to_string())));
        read.extend(w.pin.clone().map(|p| (say!(v, "Chứng chỉ đã xác nhận", "Confirmed certificate"), p)));
        let rows = read.iter().map(|(a, b)| row(&[plain(a), plain(b)])).collect();
        body.push(card(
            &say!(v, "Đã đọc", "What was read"),
            html!(
                "{}{}",
                table(&[&say!(v, "Mục", "Item"), &say!(v, "Giá trị", "Value")], rows, ""),
                link_button(if k.by == By::Snmp { "/connect/gear" } else { "/connect/things" }, &say!(v, "Xem thiết bị", "Show the devices"))
            ),
        ));
    }
    body.push(edit(v, k, Some(&w)));
    let (minutes, kind) = (EVERY / MINUTE, k.name);
    let pace = say!(v, "{kind}, đọc mỗi {minutes} phút. {why}", "{kind}, read every {minutes} min. {why}");
    Ok(Answer::Page(Page { title: w.name.clone(), sub: plain(pace.trim()), mark: mark.html(), right, body, ..Page::default() }))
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
    let to = where_to(k, address).ok_or_else(|| match k.by {
        By::Https => {
            refuse("Địa chỉ phải có dạng https://tên-hoặc-IP, có thể thêm :cổng.", "The address must look like https://name-or-IP, with :port if needed.")
        }
        By::Cloud(_) => refuse("Hãy chọn một địa chỉ trong danh sách.", "Choose one of the addresses in the list."),
        By::Snmp => refuse(
            "Hãy ghi từ 1 đến 254 địa chỉ, ví dụ 192.168.1.31, 192.168.1.40-60.",
            "Write between 1 and 254 addresses, for example 192.168.1.31, 192.168.1.40-60.",
        ),
    })?;
    let moved = old.as_ref().is_some_and(|w| where_to(k, &w.address).as_ref() != Some(&to));
    if k.by == By::Snmp && (old.is_none() || moved) && snmp::wide(address) && !base::net::ranges_on(v.db)? {
        return Err(refuse(
            "Việc hỏi cả dải đang tắt. Hãy ghi từng địa chỉ, hoặc bật trong Thiết lập > Mạng.",
            "Asking whole ranges is switched off. Write the single addresses, or switch it on in Settings > Network.",
        ));
    }
    let had = old.as_ref().and_then(|w| open(&w.config).ok()).unwrap_or_default();
    let mut config = Config::default();
    for f in k.fields {
        // A space at the end of a password belongs to it; at the end of a copied key it does not.
        let said = if matches!(f.key, "password" | "privacy") { v.sent.raw(f.key) } else { v.sent.get(f.key) };
        if said.chars().count() > 500
            || said.chars().any(char::is_control)
            || f.key == "user" && said.contains(':')
            || !f.choice.is_empty() && !f.choice.contains(&said)
        {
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
            // Of a list only what is no longer in it goes, with the next reading.
            if moved && k.by == By::Https {
                v.db.execute("DELETE FROM connect_thing WHERE link=?1", [w.id])?;
                v.db.execute("UPDATE connect_link SET ran=NULL,version='',clients=NULL WHERE id=?1", [w.id])?;
            }
            again(v, w.id)?;
            w.id
        }
        None => {
            v.db.execute("INSERT INTO connect_link(kind,name,address,config,created) VALUES(?1,?2,?3,?4,?5)", params![k.id, name, address, sealed, v.now])?;
            v.db.last_insert_rowid()
        }
    };
    note(v, if old.is_some() { "connect.change" } else { "connect.add" }, id, &format!("{name}, {}", short(address)))?;
    Ok(Done::Go(format!("/connect/link/{id}")))
}

/// Where the account goes, however it was written.
fn where_to(k: &Kind, address: &str) -> Option<Vec<String>> {
    match k.by {
        By::Https => place(address).map(|(host, port)| vec![format!("{host}:{port}")]),
        By::Cloud(all) => all.contains(&address).then(|| vec![address.to_string()]),
        By::Snmp if address.len() > 5000 => None,
        By::Snmp => snmp::targets(address).map(|all| all.into_iter().map(|t| t.key).collect()),
    }
}

/// A person looked, so the devices that refused are asked once more.
fn again(v: &Visit, link: i64) -> Result<()> {
    v.db.execute("UPDATE connect_thing SET state='unknown',since=?2 WHERE link=?1 AND state='refused'", [link, v.now])?;
    Ok(())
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
    again(v, w.id)?;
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
        crate::worry::forget(v.db, v.now, w.id)?;
        v.db.execute("UPDATE connect_link SET active=?2,next=0,rev=rev+1 WHERE id=?1", params![w.id, on])?;
        note(v, if on { "connect.on" } else { "connect.off" }, w.id, &w.name)?;
    }
    Ok(Done::Go(format!("/connect/link/{}", w.id)))
}

fn remove(v: &Visit) -> Result<Done> {
    let w = known(v)?;
    crate::worry::forget(v.db, v.now, w.id)?;
    v.db.execute("DELETE FROM connect_link WHERE id=?1", [w.id])?;
    note(v, "connect.remove", w.id, &w.name)?;
    Ok(Done::Go("/connect/links".into()))
}

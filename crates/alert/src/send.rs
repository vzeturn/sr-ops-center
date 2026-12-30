//! The ways a message takes out of the house, or to a server in it.

use crate::{SNOW, Sent, snow};
use base::{Result, Value, bail, json};
use lettre::{
    Message, SmtpTransport, Transport,
    address::Envelope,
    message::{Mailbox, header::ContentType},
    transport::smtp::{
        authentication::Credentials,
        client::{Tls, TlsParameters},
    },
};
use std::{collections::BTreeMap, time::Duration};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// What a person typed in for one way, by the name of the field.
pub type Config = BTreeMap<String, String>;

/// A field of a way. A secret one is never shown again.
pub struct Field {
    pub key: &'static str,
    pub name: (&'static str, &'static str),
    pub hint: (&'static str, &'static str),
    pub need: bool,
    pub secret: bool,
    /// What stands in it at the beginning.
    pub usual: &'static str,
    /// One of these has to be chosen.
    pub choices: &'static [(&'static str, (&'static str, &'static str))],
}

const FIELD: Field = Field { key: "", name: NONE, hint: NONE, need: false, secret: false, usual: "", choices: &[] };

pub struct Kind {
    pub id: &'static str,
    pub name: (&'static str, &'static str),
    pub fields: &'static [Field],
}

const NONE: (&str, &str) = ("", "");

pub const KINDS: [Kind; 5] = [
    Kind {
        id: "mail",
        name: ("Thư điện tử", "E-mail"),
        fields: &[
            Field {
                key: "to",
                name: ("Người nhận", "To"),
                hint: ("Nhiều địa chỉ cách nhau bằng dấu phẩy.", "Several addresses with commas between them."),
                need: true,
                ..FIELD
            },
            Field { key: "from", name: ("Người gửi", "From"), need: true, ..FIELD },
            Field { key: "host", name: ("Máy chủ thư (SMTP)", "Mail server (SMTP)"), need: true, ..FIELD },
            Field {
                key: "port", usual: "587", name: ("Cổng", "Port"), hint: ("Thường là 587, 465 hoặc 25.", "Usually 587, 465 or 25."), need: true, ..FIELD
            },
            Field {
                key: "tls",
                name: ("Mã hóa", "Encryption"),
                usual: "starttls",
                choices: &[
                    ("starttls", ("STARTTLS (thường dùng)", "STARTTLS (usual)")),
                    ("tls", ("TLS", "TLS")),
                    ("none", ("Không mã hóa, chỉ trong mạng nội bộ", "None, only inside the network")),
                ],
                need: true,
                ..FIELD
            },
            Field {
                key: "user",
                name: ("Tài khoản", "Account"),
                hint: ("Để trống nếu máy chủ thư không hỏi.", "Empty if the mail server does not ask."),
                ..FIELD
            },
            Field { key: "password", name: ("Mật khẩu", "Password"), secret: true, ..FIELD },
        ],
    },
    Kind {
        id: "teams",
        name: ("Microsoft Teams", "Microsoft Teams"),
        fields: &[Field {
            key: "url",
            name: ("Địa chỉ webhook", "Webhook address"),
            hint: (
                "Trong Teams: Workflows, chọn mẫu \"Post to a channel when a webhook request is received\", rồi chép địa chỉ được tạo ra.",
                "In Teams: Workflows, the template \"Post to a channel when a webhook request is received\"; copy the address it makes.",
            ),
            need: true,
            secret: true,
            ..FIELD
        }],
    },
    Kind {
        id: "telegram",
        name: ("Telegram", "Telegram"),
        fields: &[
            Field {
                key: "token",
                name: ("Mã của bot", "Token of the bot"),
                hint: ("BotFather đưa ra khi tạo bot.", "BotFather gives it when the bot is made."),
                need: true,
                secret: true,
                ..FIELD
            },
            Field {
                key: "chat",
                name: ("Mã cuộc trò chuyện", "Number of the chat"),
                hint: ("Nhóm có mã bắt đầu bằng dấu trừ.", "The number of a group begins with a minus."),
                need: true,
                ..FIELD
            },
        ],
    },
    Kind {
        id: "webhook",
        name: ("Webhook", "Webhook"),
        fields: &[
            Field {
                key: "url",
                name: ("Địa chỉ", "Address"),
                hint: ("Nhận JSON bằng POST: kind, subject, text, at.", "Receives JSON by POST: kind, subject, text, at."),
                need: true,
                secret: true,
                ..FIELD
            },
            Field {
                key: "token",
                name: ("Mã truy cập", "Access token"),
                hint: ("Gửi ở đầu Authorization: Bearer. Có thể để trống.", "Sent as Authorization: Bearer. May be empty."),
                secret: true,
                ..FIELD
            },
        ],
    },
    Kind {
        id: SNOW,
        name: ("ServiceNow", "ServiceNow"),
        fields: &[
            Field {
                key: "url",
                name: ("Địa chỉ ServiceNow", "Address of ServiceNow"),
                hint: ("Ví dụ https://congty.service-now.com", "For example https://company.service-now.com"),
                need: true,
                ..FIELD
            },
            Field {
                key: "sign",
                name: ("Cách đăng nhập", "Sign-in"),
                need: true,
                usual: "basic",
                choices: &[
                    ("basic", ("Tài khoản và mật khẩu", "Account and password")),
                    ("oauth", ("OAuth: Client ID và Client Secret", "OAuth: client ID and client secret")),
                ],
                ..FIELD
            },
            Field {
                key: "user",
                name: ("Tài khoản hoặc Client ID", "Account or client ID"),
                hint: ("Cần quyền đọc, tạo và sửa bảng incident.", "It needs the right to read, create and change the table incident."),
                need: true,
                ..FIELD
            },
            Field { key: "password", name: ("Mật khẩu hoặc Client Secret", "Password or client secret"), need: true, secret: true, ..FIELD },
            Field {
                key: "group",
                name: ("Nhóm xử lý", "Assignment group"),
                hint: ("Tên đúng như trong ServiceNow.", "The name as it is in ServiceNow."),
                ..FIELD
            },
            Field {
                key: "caller",
                name: ("Người báo", "Caller"),
                hint: ("Tên đúng như trong ServiceNow. Nhiều nơi bắt buộc có.", "The name as it is in ServiceNow. Many places demand it."),
                ..FIELD
            },
            Field {
                key: "when",
                name: ("Tạo phiếu khi nào", "When to make a ticket"),
                need: true,
                usual: "major",
                choices: &[
                    ("never", ("Chỉ khi có người bấm nút ở sự cố", "Only when somebody presses the button of an incident")),
                    ("all", ("Tự tạo chỉ khi mất toàn bộ mạng", "By itself only when the whole network is lost")),
                    ("major", ("Tự tạo khi có sự cố lớn", "By itself for a major fault")),
                    ("every", ("Tự tạo cho mọi sự cố", "By itself for every fault")),
                ],
                ..FIELD
            },
            Field {
                key: "after",
                name: ("Khi có lại kết nối", "When the connection is back"),
                need: true,
                usual: "note",
                choices: &[
                    ("note", ("Ghi chú vào phiếu, để người đóng phiếu", "Write a note; a person closes the ticket")),
                    ("resolve", ("Chuyển phiếu sang đã khắc phục", "Set the ticket to resolved")),
                ],
                ..FIELD
            },
            Field {
                key: "code",
                name: ("Mã đóng phiếu", "Close code"),
                hint: ("Phải có trong danh sách của ServiceNow.", "It has to be in the list of ServiceNow."),
                need: true,
                usual: "Solution provided",
                ..FIELD
            },
        ],
    },
];

pub fn kind(id: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.id == id)
}

/// What is said to the person who typed it: Vietnamese and English.
type Wrong = (&'static str, &'static str);

fn addresses(text: &str) -> Option<Vec<Mailbox>> {
    let all: Vec<Mailbox> = text.split(',').map(str::trim).filter(|t| !t.is_empty()).map(|t| t.parse().ok()).collect::<Option<_>>()?;
    (!all.is_empty()).then_some(all)
}

/// Whether this address is one of those that were typed in.
pub fn names(c: &Config, address: &str) -> bool {
    c.get("to").and_then(|t| addresses(t)).is_some_and(|all| all.iter().any(|m| m.email.to_string() == address))
}

/// Looks at everything before it is stored, and gives back what may be shown of it in the list.
pub fn check(kind: &Kind, c: &Config) -> std::result::Result<String, Wrong> {
    let get = |key: &str| c.get(key).map_or("", String::as_str);
    if kind.fields.iter().any(|f| f.need && get(f.key).is_empty()) {
        return Err(("Hãy điền đủ các ô bắt buộc.", "Fill in all fields that are needed."));
    }
    if c.values().any(|t| t.len() > 2000 || t.contains(['\r', '\n'])) {
        return Err(("Một ô quá dài hoặc có xuống dòng.", "A field is too long or has a line break."));
    }
    if kind.fields.iter().any(|f| !f.choices.is_empty() && !f.choices.iter().any(|(one, _)| *one == get(f.key))) {
        return Err(("Hãy chọn một mục trong danh sách.", "Choose one of the list."));
    }
    match kind.id {
        "mail" => {
            if addresses(get("to")).is_none() || get("from").parse::<Mailbox>().is_err() {
                return Err(("Địa chỉ thư không đúng.", "A mail address is not right."));
            }
            if get("port").parse::<u16>().unwrap_or(0) == 0 {
                return Err(("Cổng là một số từ 1 đến 65535.", "The port is a number from 1 to 65535."));
            }
            if get("user").is_empty() != get("password").is_empty() {
                return Err(("Tài khoản và mật khẩu phải đi cùng nhau.", "Account and password belong together."));
            }
            if get("tls") == "none" && !get("password").is_empty() {
                return Err(("Mật khẩu không được đi qua kết nối không mã hóa.", "A password does not go over a connection without encryption."));
            }
            Ok(get("to").to_string())
        }
        "telegram" => {
            if !get("token").bytes().all(|b| b.is_ascii_alphanumeric() || b":_-".contains(&b)) {
                return Err(("Mã của bot không đúng.", "The token of the bot is not right."));
            }
            Ok(get("chat").to_string())
        }
        SNOW => {
            let (safe, host) = host(get("url")).ok_or(("Địa chỉ phải bắt đầu bằng https://.", "The address has to begin with https://."))?;
            let bare = get("url").split_once("://").is_some_and(|(_, rest)| !rest.trim_end_matches('/').contains(['/', '?', '#']));
            if !safe || !bare {
                return Err(("Địa chỉ chỉ gồm https:// và tên máy chủ.", "The address is https:// and the name of the server, nothing more."));
            }
            if get("sign") == "basic" && get("user").contains(':') {
                return Err(("Tên tài khoản không được có dấu hai chấm.", "The name of an account has no colon."));
            }
            Ok(host)
        }
        _ => {
            let (safe, host) = host(get("url")).ok_or(("Địa chỉ phải bắt đầu bằng https://.", "The address has to begin with https://."))?;
            if !safe && (kind.id == "teams" || !get("token").is_empty()) {
                return Err(("Địa chỉ này phải bắt đầu bằng https://.", "This address has to begin with https://."));
            }
            Ok(host)
        }
    }
}

/// Whether the address is encrypted, and its server. Only http and https, and no account in the address.
fn host(url: &str) -> Option<(bool, String)> {
    let uri: ureq::http::Uri = url.parse().ok()?;
    let safe = match uri.scheme_str()? {
        "https" => true,
        "http" => false,
        _ => return None,
    };
    let host = uri.authority()?;
    (!host.as_str().contains('@') && !host.host().is_empty()).then(|| (safe, host.host().to_string()))
}

#[derive(Default)]
pub struct Text {
    pub kind: String,
    pub subject: String,
    pub body: String,
    pub at: i64,
    /// The mark of the ticket that it is about.
    pub mark: Option<String>,
    /// 1 is the whole network, 2 a major fault, 3 any other.
    pub level: i64,
    /// The id of that ticket, when it is known.
    pub known: Option<String>,
    /// Whether that ticket may be made now when it is not found.
    pub make: bool,
}

const PATIENCE: Duration = Duration::from_secs(15);
/// A mail server may look at a message for long before it says that it took it. Whoever hangs up earlier sends it again.
const MAIL_PATIENCE: Duration = Duration::from_secs(60);

/// Sends one message. Gives back who did not get it, if somebody else did. Neither this nor the error ever carries a password, a token or an address that is itself a key.
pub fn send(kind: &str, c: &Config, proxy: &str, t: &Text) -> Result<Sent> {
    let sent = match kind {
        "mail" => mail(c, t),
        SNOW => snow::send(c, proxy, t),
        _ => post(kind, c, proxy, t).map(|()| Sent::default()),
    };
    sent.map(|s| Sent { note: s.note.map(|n| clean(kind, c, n)), ..s }).map_err(|e| {
        let why = clean(kind, c, format!("{e:#}"));
        e.downcast_ref::<snow::Stuck>().map_or_else(|| base::anyhow!("{why}"), |s| base::Error::new(snow::Stuck { why: why.clone(), unsure: s.unsure }))
    })
}

/// How the tickets with these ids are now.
pub fn tickets(c: &Config, proxy: &str, ids: &[String]) -> Result<Vec<snow::Ticket>> {
    snow::read(c, proxy, ids).map_err(|e| base::anyhow!("{}", clean(SNOW, c, format!("{e:#}"))))
}

fn clean(kind: &str, c: &Config, mut why: String) -> String {
    for f in KINDS.iter().filter(|k| k.id == kind).flat_map(|k| k.fields).filter(|f| f.secret) {
        if let Some(secret) = c.get(f.key).filter(|s| !s.is_empty()) {
            why = why.replace(secret.as_str(), "•••");
        }
    }
    why.chars().take(300).collect()
}

pub fn agent(proxy: &str) -> Result<ureq::Agent> {
    // Windows says which certificates are good. A redirect is an error: the message goes where it was meant to go, or nowhere.
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    let proxy =
        if proxy.trim().is_empty() { None } else { Some(ureq::Proxy::new(proxy.trim()).map_err(|_| base::anyhow!("the address of the proxy is not right"))?) };
    Ok(ureq::Agent::config_builder()
        .timeout_global(Some(PATIENCE))
        .max_redirects(0)
        .http_status_as_error(false)
        .user_agent("sr-ops-center")
        .tls_config(tls)
        .proxy(proxy)
        .build()
        .new_agent())
}

/// Why nothing came back. The text of the library may name the address, which may be a key, so only the sort of the error is kept.
pub fn gone(e: ureq::Error) -> base::Error {
    match e {
        ureq::Error::Timeout(_) => base::anyhow!("no answer within {} s", PATIENCE.as_secs()),
        ureq::Error::HostNotFound => base::anyhow!("the name of the server is not known"),
        ureq::Error::Io(e) => base::anyhow!("no connection: {e}"),
        ureq::Error::ConnectProxyFailed(_) => base::anyhow!("the proxy refuses the connection"),
        e => base::anyhow!("not sent: {e}"),
    }
}

fn post(kind: &str, c: &Config, proxy: &str, t: &Text) -> Result<()> {
    let get = |key: &str| c.get(key).map_or("", String::as_str);
    let whole = format!("{}\n\n{}", t.subject, t.body);
    let (url, body) = match kind {
        "teams" => (get("url").to_string(), card(t)),
        "telegram" => {
            let short: String = whole.chars().take(4000).collect();
            (
                format!("https://api.telegram.org/bot{}/sendMessage", get("token")),
                json!({"chat_id": get("chat"), "text": short, "disable_web_page_preview": true}),
            )
        }
        _ => (get("url").to_string(), json!({"kind": t.kind, "subject": t.subject, "text": t.body, "at": t.at})),
    };
    let agent = agent(proxy)?;
    let mut ask = agent.post(url).header("content-type", "application/json; charset=utf-8");
    if kind == "webhook" && !get("token").is_empty() {
        ask = ask.header("authorization", format!("Bearer {}", get("token")));
    }
    let answer = ask.send(body.to_string().as_bytes()).map_err(gone)?;
    let status = answer.status().as_u16();
    if !(200..300).contains(&status) {
        bail!("the other side answers {status}");
    }
    Ok(())
}

/// The form of a message that Workflows of Teams takes.
fn card(t: &Text) -> Value {
    let block = |text: &str, bold: bool| json!({"type": "TextBlock", "text": text, "wrap": true, "weight": if bold { "Bolder" } else { "Default" }, "size": if bold { "Medium" } else { "Default" }});
    let body: Vec<Value> = std::iter::once(block(&t.subject, true)).chain(t.body.lines().filter(|l| !l.trim().is_empty()).map(|l| block(l, false))).collect();
    json!({"type": "message", "attachments": [{
        "contentType": "application/vnd.microsoft.card.adaptive", "contentUrl": null,
        "content": {"$schema": "http://adaptivecards.io/schemas/adaptive-card.json", "type": "AdaptiveCard", "version": "1.4", "body": body}
    }]})
}

fn letter(c: &Config, t: &Text) -> Result<Message> {
    let get = |key: &str| c.get(key).map_or("", String::as_str);
    let mut m = Message::builder().from(get("from").parse()?).subject(&t.subject).header(ContentType::TEXT_PLAIN);
    for to in addresses(get("to")).unwrap_or_default() {
        m = m.to(to);
    }
    Ok(m.body(format!("{}\n\n{}\n", t.subject, t.body))?)
}

/// Every address is asked on its own: one that the server refuses, somebody who left, must not keep the mail from the others.
fn mail(c: &Config, t: &Text) -> Result<Sent> {
    let get = |key: &str| c.get(key).map_or("", String::as_str);
    let tls = match get("tls") {
        "tls" => Tls::Wrapper(TlsParameters::new(get("host").into())?),
        "none" => Tls::None,
        // Never without: a server that does not offer it gets no message.
        _ => Tls::Required(TlsParameters::new(get("host").into())?),
    };
    let mut way = SmtpTransport::builder_dangerous(get("host")).port(get("port").parse()?).tls(tls).timeout(Some(MAIL_PATIENCE));
    if !get("user").is_empty() {
        way = way.credentials(Credentials::new(get("user").into(), get("password").into()));
    }
    let (way, letter) = (way.build(), letter(c, t)?);
    // A wrong password is one refused sign-in and not one for every address: an account may be locked after a few.
    way.test_connection()?;
    let (all, bytes) = (letter.envelope(), letter.formatted());
    let (mut taken, mut refused, mut left, mut first) = (0, Vec::new(), Vec::new(), None);
    for (n, to) in all.to().iter().enumerate() {
        match way.send_raw(&Envelope::new(all.from().cloned(), vec![to.clone()])?, &bytes) {
            Ok(_) => taken += 1,
            Err(e) => {
                let (never, later) = (e.is_permanent(), e.is_transient());
                refused.push(to.to_string());
                first.get_or_insert(e);
                if !never && !later {
                    // Not the address but the server: the next one would only wait as long again.
                    left.extend(all.to()[n..].iter().map(ToString::to_string));
                    refused.extend(all.to()[n + 1..].iter().map(ToString::to_string));
                    break;
                }
                // Many servers refuse the first letter of a stranger and take it some minutes later.
                if later {
                    left.push(to.to_string());
                }
            }
        }
    }
    match first {
        None => Ok(Sent::default()),
        Some(e) if taken == 0 => Err(e.into()),
        Some(e) => Ok(Sent { note: Some(format!("not taken: {} ({e})", refused.join(", "))), left, ticket: None }),
    }
}

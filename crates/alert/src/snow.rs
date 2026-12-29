//! Tickets in ServiceNow, by its Table API. One fault is one ticket: it is found again by the mark that it was made with.

use crate::{
    Sent,
    send::{Config, Text, agent, gone},
};
use base::{Result, Value, anyhow, bail, json, serde_json};
use ureq::http::{Method, Request};

/// How a ticket is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ticket {
    /// By this it is found again once it is known.
    pub id: String,
    /// The mark that it carries. It is empty when ServiceNow did not keep or does not show it.
    pub mark: String,
    pub number: String,
    pub link: String,
    pub state: String,
    pub who: String,
    /// Nothing more can be written into it.
    pub closed: bool,
}

struct Found {
    resolved: bool,
    ticket: Ticket,
}

/// Something is wrong with this one ticket, while ServiceNow itself answers.
#[derive(Debug)]
pub struct Stuck {
    pub why: String,
    /// Nobody knows whether the ticket was made.
    pub unsure: bool,
}

impl std::fmt::Display for Stuck {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.why)
    }
}

impl std::error::Error for Stuck {}

fn stuck(why: impl std::fmt::Display, unsure: bool) -> base::Error {
    base::Error::new(Stuck { why: why.to_string(), unsure })
}

const NO_ACCOUNT: &str = "ServiceNow does not take the account or its password";
const TOO_MANY: &str = "ServiceNow answers 429: too many questions";

/// Whether the same question would only make it worse.
pub fn leave_it_alone(why: &str) -> bool {
    [NO_ACCOUNT, TOO_MANY].contains(&why)
}

pub const NO_MARK: &str = "ServiceNow does not keep or show the correlation_id of a ticket: the account needs the right to write and to read it";
pub const NOT_KNOWN: &str = "it is not known whether ServiceNow made this ticket: look there first, then press the button of the incident again";
const LOOKED_FOR: &str = "it is not known whether ServiceNow made this ticket: it is being looked for";

/// So many tickets are asked for at once.
const MANY: usize = 50;
const TABLE: &str = "/api/now/table/incident";
const RESOLVED: &str = "6";

struct Snow<'a> {
    agent: ureq::Agent,
    url: &'a str,
    sign: String,
}

enum Refused {
    /// The status and what was said about it.
    Status(u16, String),
    Other(base::Error),
}

impl From<Refused> for base::Error {
    fn from(r: Refused) -> Self {
        match r {
            Refused::Status(401, _) => anyhow!(NO_ACCOUNT),
            Refused::Status(429, _) => anyhow!(TOO_MANY),
            Refused::Status(status, why) if why.is_empty() => anyhow!("ServiceNow answers {status}"),
            Refused::Status(status, why) => anyhow!("ServiceNow answers {status}: {why}"),
            Refused::Other(e) => e,
        }
    }
}

fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let n = three.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - three.len()));
        for i in 0..4 {
            out.push(if i <= three.len() { SIGNS[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

fn get<'a>(c: &'a Config, key: &str) -> &'a str {
    c.get(key).map_or("", String::as_str)
}

impl<'a> Snow<'a> {
    fn new(c: &'a Config, proxy: &str) -> Result<Self> {
        let mut it = Snow { agent: agent(proxy)?, url: get(c, "url").trim_end_matches('/'), sign: String::new() };
        let (user, password) = (get(c, "user"), get(c, "password"));
        it.sign = if get(c, "sign") == "oauth" {
            let form = [("grant_type", "client_credentials"), ("client_id", user), ("client_secret", password)];
            let answer = it.agent.post(format!("{}/oauth_token.do", it.url)).send_form(form).map_err(gone)?;
            // What stands in the answer is not repeated: it is about the secret.
            match answer.status().as_u16() {
                200 => format!("Bearer {}", body(answer)?["access_token"].as_str().ok_or_else(|| anyhow!("ServiceNow gives no access for this client"))?),
                _ => bail!(NO_ACCOUNT),
            }
        } else {
            format!("Basic {}", base64(format!("{user}:{password}").as_bytes()))
        };
        Ok(it)
    }

    fn ask(&self, method: Method, path: &str, query: &[(&str, &str)], send: Option<Value>) -> std::result::Result<Value, Refused> {
        let ask = Request::builder().method(method).uri(self.address(path, query)).header("accept", "application/json").header("authorization", &self.sign);
        let answer = match send {
            Some(v) => ask.header("content-type", "application/json; charset=utf-8").body(v.to_string()).map(|ask| self.agent.run(ask)),
            None => ask.body(()).map(|ask| self.agent.run(ask)),
        };
        let answer = answer.map_err(|_| Refused::Other(anyhow!("the address of ServiceNow is not right")))?.map_err(|e| Refused::Other(gone(e)))?;
        let status = answer.status().as_u16();
        if (200..300).contains(&status) {
            return body(answer).map(|v| v["result"].clone()).map_err(Refused::Other);
        }
        let why = body(answer).unwrap_or_default();
        let part = |key: &str| why["error"][key].as_str().unwrap_or("").trim().to_string();
        let said = [part("message"), part("detail")].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(". ");
        Err(Refused::Status(status, said.chars().take(200).collect()))
    }

    fn address(&self, path: &str, query: &[(&str, &str)]) -> String {
        let mut to = format!("{}{path}", self.url);
        for (n, (key, value)) in query.iter().enumerate() {
            to.push(if n == 0 { '?' } else { '&' });
            to += key;
            to.push('=');
            for b in value.bytes() {
                if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { to.push(b as char) } else { to += &format!("%{b:02X}") }
            }
        }
        to
    }

    /// The tickets with these ids or marks. ServiceNow leaves out a condition that it does not understand and then answers with
    /// any ticket at all, so each one has to show what it was asked for by.
    fn find(&self, by: By, these: &[String]) -> Result<Vec<Found>> {
        let (which, most) = (format!("{}IN{}", if by == By::Id { "sys_id" } else { "correlation_id" }, these.join(",")), these.len().to_string());
        let query = [("sysparm_query", which.as_str()), ("sysparm_limit", &most), SHOW, FIELDS];
        let all = match self.ask(Method::GET, TABLE, &query, None) {
            Err(Refused::Status(404, why)) if why.contains("No Record found") => return Ok(Vec::new()),
            all => all?,
        };
        let all = all.as_array().ok_or_else(|| anyhow!("{STRANGE}"))?.iter().map(|v| self.found(v)).collect::<Result<Vec<_>>>()?;
        if all.iter().any(|f| !these.contains(if by == By::Id { &f.ticket.id } else { &f.ticket.mark })) {
            bail!("{}", if by == By::Id { STRANGE } else { NO_MARK });
        }
        Ok(all)
    }

    fn found(&self, v: &Value) -> Result<Found> {
        // With all, a field is {value, display_value}.
        let part = |key: &str, which: &str| v[key][which].as_str().or(v[key].as_str()).unwrap_or("").to_string();
        let (id, number, state) = (part("sys_id", "value"), part("number", "value"), part("state", "value"));
        if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) || number.is_empty() {
            bail!("{STRANGE}");
        }
        let short = |t: String| t.chars().take(80).collect::<String>();
        Ok(Found {
            resolved: state == RESOLVED,
            ticket: Ticket {
                mark: part("correlation_id", "value"),
                number: short(number),
                link: format!("{}/nav_to.do?uri=incident.do%3Fsys_id%3D{id}", self.url),
                state: short(part("state", "display_value")),
                who: short(part("assigned_to", "display_value")),
                closed: ["7", "8"].contains(&state.as_str()),
                id,
            },
        })
    }

    fn make(&self, c: &Config, t: &Text, mark: &str) -> Result<Sent> {
        let (impact, urgency) = weight(t.level);
        let mut new = json!({
            "short_description": t.subject.chars().take(160).collect::<String>(), "description": t.body,
            "impact": impact, "urgency": urgency, "correlation_id": mark, "correlation_display": "SR Ops Center",
        });
        for (field, key) in [("assignment_group", "group"), ("caller_id", "caller")] {
            if !get(c, key).is_empty() {
                new[field] = get(c, key).into();
            }
        }
        let made = match self.ask(Method::POST, TABLE, &[("sysparm_input_display_value", "true"), SHOW, FIELDS], Some(new)) {
            Ok(v) => self.found(&v).map_err(|e| stuck(e, true))?,
            Err(e @ Refused::Status(401 | 429, _)) => return Err(e.into()),
            // Everything else that is not a clear no may have made it all the same.
            Err(e) => {
                let unsure = !matches!(&e, Refused::Status(s, _) if (400..500).contains(s) && *s != 408);
                return Err(stuck(base::Error::from(e), unsure));
            }
        };
        let note = (made.ticket.mark != mark).then(|| NO_MARK.to_string());
        Ok(Sent { note, ..sent(made) })
    }

    /// A change that ServiceNow refuses is not tried for a day: it would hold up the tickets behind it.
    fn change(&self, f: Found, what: Value) -> Result<Sent> {
        match self.ask(Method::PATCH, &format!("{TABLE}/{}", f.ticket.id), &[SHOW, FIELDS], Some(what)) {
            Ok(v) => self.found(&v).map(sent).map_err(|e| stuck(e, false)),
            Err(e @ Refused::Status(400 | 403 | 404, _)) => Ok(Sent { note: Some(base::Error::from(e).to_string()), ..sent(f) }),
            Err(e @ Refused::Status(401 | 429, _)) => Err(e.into()),
            // ServiceNow answered just before, so it is about this ticket.
            Err(e) => Err(stuck(base::Error::from(e), false)),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum By {
    Id,
    Mark,
}

const SHOW: (&str, &str) = ("sysparm_display_value", "all");
const FIELDS: (&str, &str) = ("sysparm_fields", "sys_id,number,state,assigned_to,correlation_id");
const STRANGE: &str = "the other side does not answer as ServiceNow does";

fn body(mut answer: ureq::http::Response<ureq::Body>) -> Result<Value> {
    let text = answer.body_mut().with_config().limit(2 << 20).read_to_string().map_err(gone)?;
    serde_json::from_str(&text).map_err(|_| anyhow!("{STRANGE}"))
}

fn sent(f: Found) -> Sent {
    Sent { ticket: Some(f.ticket), ..Sent::default() }
}

/// Impact and urgency of a level.
fn weight(level: i64) -> (&'static str, &'static str) {
    match level {
        1 => ("1", "1"),
        2 => ("2", "1"),
        4 => ("3", "3"),
        _ => ("2", "2"),
    }
}

/// Does what one message says.
pub fn send(c: &Config, proxy: &str, t: &Text) -> Result<Sent> {
    let snow = Snow::new(c, proxy)?;
    let Some(mark) = &t.mark else {
        // A test makes no ticket.
        snow.ask(Method::GET, TABLE, &[("sysparm_limit", "1"), SHOW, FIELDS], None)?.as_array().ok_or_else(|| anyhow!("{STRANGE}"))?;
        return Ok(Sent::default());
    };
    let there = match &t.known {
        Some(id) => snow.find(By::Id, std::slice::from_ref(id)),
        None => snow.find(By::Mark, std::slice::from_ref(mark)),
    }?
    .pop();
    let words = if t.subject.is_empty() { t.body.clone() } else { format!("{}\n{}", t.subject, t.body) };
    let (f, kind) = match (there, t.kind.as_str()) {
        (None, "began" | "major" | "ticket") if t.known.is_none() => return if t.make { snow.make(c, t, mark) } else { Err(stuck(LOOKED_FOR, true)) },
        (None, "found") if !t.make => return Err(stuck(LOOKED_FOR, true)),
        (None, _) => return Ok(Sent { note: Some("the ticket is not there any more".into()), ..Sent::default() }),
        (Some(f), "began" | "ticket" | "found") => return Ok(sent(f)),
        (Some(f), "ended" | "aside" | "joined") if f.ticket.closed => return Ok(sent(f)),
        (Some(f), _) if f.ticket.closed => return Ok(Sent { note: Some("the ticket is closed: nothing was written into it".into()), ..sent(f) }),
        (Some(f), kind) => (f, kind),
    };
    let (impact, urgency) = weight(t.level);
    match kind {
        "major" => snow.change(f, json!({"impact": impact, "urgency": urgency, "work_notes": words})),
        "resolve" | "ended" | "joined" if kind == "resolve" || get(c, "after") == "resolve" => {
            if f.resolved {
                return Ok(sent(f));
            }
            snow.change(f, json!({"state": RESOLVED, "close_code": get(c, "code"), "close_notes": words}))
        }
        _ => snow.change(f, json!({"work_notes": words})),
    }
}

/// How the tickets with these ids are now.
pub fn read(c: &Config, proxy: &str, ids: &[String]) -> Result<Vec<Ticket>> {
    let snow = Snow::new(c, proxy)?;
    let mut all = Vec::new();
    for some in ids.chunks(MANY) {
        all.extend(snow.find(By::Id, some)?.into_iter().map(|f| f.ticket));
    }
    Ok(all)
}

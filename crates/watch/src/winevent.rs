//! One Windows event as XML, as the system renders it, made into a message for the rules. A pure function: nothing here
//! reads a log. Only the events named below become messages, everything else is nothing.
//!
//! The public pages of the events and of the SIDs. Their addresses were not opened while this was written (no network).
//! [4625] https://learn.microsoft.com/en-us/previous-versions/windows/it-pro/windows-10/security/threat-protection/auditing/event-4625
//! [4740] https://learn.microsoft.com/en-us/previous-versions/windows/it-pro/windows-10/security/threat-protection/auditing/event-4740
//! [4720] https://learn.microsoft.com/en-us/previous-versions/windows/it-pro/windows-10/security/threat-protection/auditing/event-4720
//! [4728] https://learn.microsoft.com/en-us/previous-versions/windows/it-pro/windows-10/security/threat-protection/auditing/event-4728
//! [4732] https://learn.microsoft.com/en-us/previous-versions/windows/it-pro/windows-10/security/threat-protection/auditing/event-4732
//! [4756] https://learn.microsoft.com/en-us/previous-versions/windows/it-pro/windows-10/security/threat-protection/auditing/event-4756
//! [1102] https://learn.microsoft.com/en-us/previous-versions/windows/it-pro/windows-10/security/threat-protection/auditing/event-1102
//! [7045] The Service Control Manager writes it in the System log when a service is installed; no page is named for it.
//! [sids] https://learn.microsoft.com/en-us/windows-server/identity/ad-ds/manage/understand-security-identifiers
//! "Vigil" is SR Vigil: Application log, the text of the event is JSON (seq, ts, actor, kind, target, details), ids from
//! 100, and the level Warning says that a person is needed.

use crate::parse::{self, Message};
use base::{Value, serde_json};
use chrono::DateTime;

/// What the rules need beside the words.
#[derive(Debug, PartialEq)]
pub struct Told {
    /// The event id, or "vigil:" and the kind.
    pub code: String,
    /// The address on the other side, or nothing.
    pub from: String,
    /// The account that was tried, in small letters, or nothing. Never in the words of a fault.
    pub account: String,
}

#[derive(Debug)]
pub struct Event {
    pub at: i64,
    pub computer: String,
    pub told: Told,
    pub message: Message,
}

/// The parts of the XML that are asked for.
#[derive(Default)]
struct Raw {
    provider: String,
    channel: String,
    computer: String,
    time: String,
    level: String,
    id: String,
    /// Named values of EventData and of UserData.
    named: Vec<(String, String)>,
    /// Values without a name, as old style events have them.
    plain: Vec<String>,
}

impl Raw {
    fn get(&self, name: &str) -> &str {
        self.named.iter().find(|n| n.0 == name).map_or("", |n| &n.1)
    }
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.bytes().take(12).position(|b| b == b';');
        let found = end.and_then(|end| {
            let name = &rest[1..end];
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => match name.strip_prefix("#x") {
                    Some(hex) => u32::from_str_radix(hex, 16).ok().and_then(char::from_u32),
                    None => name.strip_prefix('#').and_then(|n| n.parse().ok()).and_then(char::from_u32),
                },
            };
            c.map(|c| (c, end))
        });
        match found {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The value of an attribute in the inside of a tag.
fn attribute(tag: &str, name: &str) -> String {
    for quote in ['\'', '"'] {
        if let Some((_, rest)) = tag.split_once(&format!(" {name}={quote}")) {
            return unescape(rest.split(quote).next().unwrap_or(""));
        }
    }
    String::new()
}

/// Goes from tag to tag. What the system renders has no "<" inside a value.
fn raw(xml: &str) -> Raw {
    let mut out = Raw::default();
    let (mut data, mut user) = (false, false);
    for piece in xml.split('<').skip(1) {
        let Some((tag, text)) = piece.split_once('>') else { continue };
        let closing = tag.starts_with('/');
        let empty = tag.ends_with('/');
        let name = tag.trim_matches('/').split_whitespace().next().unwrap_or("");
        match name {
            "EventData" => data = !closing && !empty,
            "UserData" => user = !closing && !empty,
            _ if closing => {}
            "Provider" => out.provider = attribute(tag, "Name"),
            "TimeCreated" => out.time = attribute(tag, "SystemTime"),
            "EventID" => out.id = text.trim().to_string(),
            "Level" => out.level = text.trim().to_string(),
            "Channel" => out.channel = unescape(text.trim()),
            "Computer" => out.computer = unescape(text.trim()),
            "Data" if data => {
                let named = attribute(tag, "Name");
                let value = if empty { String::new() } else { unescape(text) };
                if named.is_empty() { out.plain.push(value) } else { out.named.push((named, value)) }
            }
            _ if user && !empty && !text.trim().is_empty() => out.named.push((name.to_string(), unescape(text))),
            _ => {}
        }
    }
    out
}

/// One line, without quotes and control characters, and not long: these words come from outside.
fn clean(text: &str) -> String {
    let text: String = text.chars().take(256).map(|c| if c.is_control() { ' ' } else { c }).filter(|&c| c != '"').collect();
    let text = text.trim();
    if text == "-" { String::new() } else { text.to_string() }
}

/// Groups with high rights, by SID [sids]: the built-in ones, and of a domain Domain Admins, Schema Admins and
/// Enterprise Admins.
pub fn high_group(sid: &str) -> bool {
    let built_in = ["S-1-5-32-544", "S-1-5-32-548", "S-1-5-32-549", "S-1-5-32-550", "S-1-5-32-551"].contains(&sid);
    built_in || sid.starts_with("S-1-5-21-") && ["-512", "-518", "-519"].iter().any(|end| sid.ends_with(end))
}

/// The address of another machine, or nothing.
fn other_address(text: &str) -> String {
    let text = text.trim();
    let text = text.strip_prefix("::ffff:").unwrap_or(text);
    text.parse::<std::net::IpAddr>().ok().filter(|ip| !ip.is_loopback() && !ip.is_unspecified()).map_or_else(String::new, |ip| ip.to_string())
}

/// What SR Vigil says needs a person.
fn vigil(r: &Raw) -> Option<(String, String, u8)> {
    // Level 3 is Warning.
    if r.channel != "Application" || r.level != "3" || r.id.parse::<u32>().ok()? < 100 {
        return None;
    }
    let said: Value = serde_json::from_str(r.plain.first()?).ok()?;
    let kind = said["kind"].as_str()?;
    if !["kill", "respawn_kill", "panic", "health"].contains(&kind) {
        return None;
    }
    let part = |name: &str| match &said[name] {
        Value::String(s) => clean(s),
        Value::Null => String::new(),
        other => clean(&other.to_string().replace('"', "")),
    };
    let text = format!("winevent vigil {kind}: {} {} {}", part("actor"), part("target"), part("details"));
    Some((format!("vigil:{kind}"), text, 4))
}

/// An event that is one of those asked for, or nothing. `now` stands for a time that is missing, unreadable or ahead.
pub fn tell(xml: &str, now: i64) -> Option<Event> {
    let r = raw(xml);
    let computer = clean(&r.computer);
    if computer.is_empty() {
        return None;
    }
    let value = |name: &str| clean(r.get(name));
    let security = r.channel == "Security" && r.provider == "Microsoft-Windows-Security-Auditing";
    let (mut from, mut account) = (String::new(), String::new());
    let (code, text, severity, app) = match (r.provider.as_str(), r.id.as_str()) {
        ("Vigil", _) => {
            let (code, text, severity) = vigil(&r)?;
            (code, text, severity, "Vigil")
        }
        ("Microsoft-Windows-Eventlog", "1102") if r.channel == "Security" => {
            ("1102".into(), format!("winevent security 1102: the log was cleared by \"{}\"", value("SubjectUserName")), 2, "Security")
        }
        ("Service Control Manager", "7045") if r.channel == "System" => {
            let text =
                format!("winevent system 7045: new service \"{}\" file \"{}\" account \"{}\"", value("ServiceName"), value("ImagePath"), value("AccountName"));
            ("7045".into(), text, 5, "System")
        }
        (_, "4625") if security => {
            from = other_address(r.get("IpAddress"));
            account = value("TargetUserName").to_lowercase();
            let side = if from.is_empty() { String::new() } else { format!(" from {from}") };
            ("4625".into(), format!("winevent security 4625: sign-in failed{side}, account \"{}\"", value("TargetUserName")), 4, "Security")
        }
        // In this event TargetDomainName is the computer where the wrong passwords were typed [4740].
        (_, "4740") if security => {
            let text = format!("winevent security 4740: account \"{}\" locked, from computer \"{}\"", value("TargetUserName"), value("TargetDomainName"));
            ("4740".into(), text, 4, "Security")
        }
        (_, "4720") if security => {
            let text = format!("winevent security 4720: account \"{}\" created by \"{}\"", value("TargetUserName"), value("SubjectUserName"));
            ("4720".into(), text, 5, "Security")
        }
        (_, id @ ("4728" | "4732" | "4756")) if security && high_group(r.get("TargetSid")) => {
            let member = Some(value("MemberName")).filter(|m| !m.is_empty()).unwrap_or_else(|| value("MemberSid"));
            let text = format!(
                "winevent security {id}: \"{member}\" added to group \"{}\" ({}) by \"{}\"",
                value("TargetUserName"),
                value("TargetSid"),
                value("SubjectUserName")
            );
            (id.to_string(), text, 4, "Security")
        }
        _ => return None,
    };
    let at = DateTime::parse_from_rfc3339(&r.time).map_or(now, |t| t.timestamp_millis().min(now));
    let text = parse::kept(&text).to_string();
    Some(Event { at, computer, told: Told { code, from, account }, message: Message { severity: Some(severity), app: app.into(), text } })
}

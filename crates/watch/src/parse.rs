//! Syslog as devices send it: RFC 5424, RFC 3164 and what is only close to them, and the two ways of RFC 6587 to cut a TCP
//! stream into messages. The bytes come from the network: nothing here trusts them.

/// A longer message is cut.
pub const LONGEST: usize = 8 * 1024;
/// So much of its text is kept, in bytes as they are written down.
const KEPT: usize = 2048;

/// As much of a text as is kept.
pub(crate) fn kept(text: &str) -> &str {
    &text[..(0..=KEPT.min(text.len())).rev().find(|n| text.is_char_boundary(*n)).unwrap_or(0)]
}

#[derive(Debug, PartialEq)]
pub struct Message {
    /// 0 is the worst, 7 is the least; none if the sender did not say.
    pub severity: Option<u8>,
    pub app: String,
    /// All after the priority and the header: rules look here.
    pub text: String,
}

/// Never fails: what is not understood stays text. `None` for a message without content.
pub fn read(bytes: &[u8]) -> Option<Message> {
    let cut = &bytes[..bytes.len().min(LONGEST)];
    // Control characters become spaces, also those of the second block and the marks that turn the direction of the writing.
    let clean: String = String::from_utf8_lossy(cut)
        .chars()
        .map(|c| if c.is_control() || matches!(c, '\u{feff}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') { ' ' } else { c })
        .collect();
    let mut rest = clean.trim();
    let mut severity = None;
    if let Some((number, after)) = rest.strip_prefix('<').and_then(|r| r.split_once('>'))
        && (1..=3).contains(&number.len())
        && let Ok(n) = number.parse::<u8>()
        && n <= 191
    {
        severity = Some(n % 8);
        rest = after;
    }
    let (app, text) = newer(rest).unwrap_or_else(|| older(rest));
    let text = text.trim();
    let text = kept(text);
    (!text.is_empty()).then(|| Message { severity, app: app.chars().take(48).collect(), text: text.to_string() })
}

/// RFC 5424: "1 TIME HOST APP PROCID MSGID DATA TEXT".
fn newer(rest: &str) -> Option<(&str, String)> {
    let mut parts = rest.strip_prefix("1 ")?.splitn(6, ' ');
    let (_time, _host, app, _proc, _id, tail) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    let (data, text) = match tail.strip_prefix('-') {
        Some(text) => ("", text),
        None => tail.split_at(structured(tail)),
    };
    let app = if app == "-" { "" } else { app };
    // The data in brackets may hold what a rule looks for.
    Some((app, format!("{app} {} {data}", text.trim()).trim().to_string()))
}

/// How long the structured data "[..][..]" at the start is; inside quotes a bracket may be escaped.
fn structured(t: &str) -> usize {
    let (mut open, mut quoted, mut escaped) = (false, false, false);
    for (i, c) in t.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' if open => quoted = !quoted,
            '[' if !quoted => open = true,
            ']' if !quoted => open = false,
            _ if !open => return i,
            _ => {}
        }
    }
    t.len()
}

/// RFC 3164: "Mmm dd hh:mm:ss HOST TAG: TEXT". Many devices leave parts out, so only the time is cut away.
fn older(rest: &str) -> (&str, String) {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let b = rest.as_bytes();
    let timed = b.len() > 16 && MONTHS.iter().any(|m| rest.starts_with(m)) && b[3] == b' ' && b[9] == b':' && b[12] == b':' && b[15] == b' ';
    let text = if timed { rest.get(16..).unwrap_or(rest) } else { rest };
    // The tag is the first word that ends with a colon, at the start or after the name of the host.
    // Cisco writes a running number there: no name.
    let app = text.split(' ').take(2).find_map(|w| w.strip_suffix(':')).filter(|w| !w.bytes().all(|b| b.is_ascii_digit())).unwrap_or("");
    (app.split('[').next().unwrap_or(""), text.to_string())
}

/// Cuts a TCP stream into messages: "LENGTH message" or one a line. It holds at most one message.
#[derive(Default)]
pub struct Framer {
    held: Vec<u8>,
    /// Bytes of a too long counted message that are still to be thrown away.
    skip: usize,
    /// A too long line is thrown away up to its end.
    drop_line: bool,
    pub long: u64,
}

impl Framer {
    pub fn push(&mut self, mut bytes: &[u8], out: &mut Vec<Vec<u8>>) {
        while !bytes.is_empty() {
            if self.skip > 0 {
                let n = self.skip.min(bytes.len());
                (self.skip, bytes) = (self.skip - n, &bytes[n..]);
                continue;
            }
            let b = bytes[0];
            bytes = &bytes[1..];
            if self.drop_line {
                self.drop_line = b != b'\n';
                continue;
            }
            if b == b'\n' && !self.counted() {
                if !self.held.is_empty() {
                    out.push(std::mem::take(&mut self.held));
                }
                continue;
            }
            self.held.push(b);
            if self.counted() {
                self.counted_done(out);
            } else if self.held.len() > LONGEST {
                self.held.clear();
                self.drop_line = true;
                self.long += 1;
            }
        }
    }

    /// A last line without an end, when the sender closes. Half of a counted message is none.
    pub fn rest(&mut self) -> Option<Vec<u8>> {
        let line = !self.counted() && !self.held.iter().all(u8::is_ascii_digit);
        line.then_some(std::mem::take(&mut self.held))
    }

    /// The length that the held bytes begin with, and where the message begins.
    fn length(&self) -> Option<(usize, usize)> {
        let space = self.held.iter().take(8).position(|b| *b == b' ')?;
        let digits = &self.held[..space];
        if digits.is_empty() || digits[0] == b'0' || !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        Some((std::str::from_utf8(digits).ok()?.parse().ok()?, space + 1))
    }

    fn counted(&self) -> bool {
        self.length().is_some()
    }

    /// Hands out a counted message that is whole, or starts to throw away one that is too long.
    fn counted_done(&mut self, out: &mut Vec<Vec<u8>>) {
        let Some((length, start)) = self.length() else { return };
        if length > LONGEST {
            self.skip = length - (self.held.len() - start);
            self.held.clear();
            self.long += 1;
        } else if self.held.len() - start >= length {
            out.push(self.held.split_off(start));
            self.held.clear();
        }
    }
}

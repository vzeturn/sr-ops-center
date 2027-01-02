//! Words and numbers in both languages, and local time of the server.

use chrono::{DateTime, Datelike, Local, TimeZone};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Lang {
    #[default]
    Vi,
    En,
}

/// Text in the language of the screen, with the same values in both.
#[macro_export]
macro_rules! say {
    ($c:expr, $vi:literal, $en:literal) => {
        match $c.lang {
            $crate::Lang::Vi => format!($vi),
            $crate::Lang::En => format!($en),
        }
    };
}

/// For comparing and finding: small letters without Vietnamese marks, one space between words.
pub fn fold(s: &str) -> String {
    const MARKS: [(&str, char); 7] =
        [("àáảãạăằắẳẵặâầấẩẫậ", 'a'), ("èéẻẽẹêềếểễệ", 'e'), ("ìíỉĩị", 'i'), ("òóỏõọôồốổỗộơờớởỡợ", 'o'), ("ùúủũụưừứửữự", 'u'), ("ỳýỷỹỵ", 'y'), ("đ", 'd')];
    let plain: String = s
        .chars()
        .flat_map(char::to_lowercase)
        // A mark that stands on its own behind its letter, as macOS writes it.
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| if c.is_ascii() { c } else { MARKS.iter().find(|m| m.0.contains(c)).map_or(c, |m| m.1) })
        .collect();
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A text that fits: one that is too long keeps its beginning and gets a short mark of the whole, so that two long ones stay two.
pub fn within(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_string();
    }
    let mark: String = Sha256::digest(text.as_bytes()).iter().take(4).map(|b| format!("{b:02x}")).collect();
    let begin: String = text.chars().take(most.saturating_sub(mark.len() + 1)).collect();
    format!("{begin}-{mark}")
}

/// Whether a spreadsheet would calculate this text, or only the marks in front of it keep it from that.
fn calculates(s: &str) -> bool {
    s.trim_start_matches('\'').starts_with(['=', '+', '-', '@', '\t', '\r'])
}

/// A cell of a CSV file without the mark that `csv_line` puts in front.
pub fn csv_cell(s: &str) -> &str {
    s.strip_prefix('\'').filter(|rest| calculates(rest)).unwrap_or(s)
}

/// One line of a CSV file. A text that a spreadsheet would calculate is marked as text.
pub fn csv_line(cells: &[&str]) -> String {
    let cell = |s: &&str| {
        let s = if calculates(s) { format!("'{s}") } else { s.to_string() };
        if s.contains([',', ';', '"', '\n', '\r', '\t']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
    };
    cells.iter().map(cell).collect::<Vec<_>>().join(",") + "\r\n"
}

/// A space that keeps a number with its word.
const NB: char = '\u{a0}';

impl Lang {
    pub fn parse(s: &str) -> Lang {
        if s == "vi" { Lang::Vi } else { Lang::En }
    }
    pub fn code(self) -> &'static str {
        match self {
            Lang::Vi => "vi",
            Lang::En => "en",
        }
    }
    pub fn pick<'a>(self, both: (&'a str, &'a str)) -> &'a str {
        match self {
            Lang::Vi => both.0,
            Lang::En => both.1,
        }
    }
    /// 1234.5 as "1.234,5" or "1,234.5".
    pub fn num(self, n: f64, digits: usize) -> String {
        let raw = format!("{:.*}", digits, n.abs());
        let (whole, part) = raw.split_once('.').unwrap_or((&raw, ""));
        let (dot, comma) = if self == Lang::Vi { (',', '.') } else { ('.', ',') };
        let mut out = String::new();
        if n < 0.0 && raw.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
            out.push('-');
        }
        for (i, c) in whole.chars().enumerate() {
            if i > 0 && (whole.len() - i) % 3 == 0 {
                out.push(comma);
            }
            out.push(c);
        }
        if !part.is_empty() {
            out.push(dot);
            out.push_str(part);
        }
        out
    }
    /// Share of 1 as a percentage. Never rounds up to 100: a loss stays visible.
    pub fn percent(self, share: f64) -> String {
        if share >= 1.0 {
            return "100%".into();
        }
        let floor = (share * 10_000.0 + 1e-6).floor() / 100.0;
        format!("{}%", self.num(floor, 2))
    }
    /// A length of time in the largest fitting unit.
    pub fn span(self, ms: i64) -> String {
        let minutes = (ms as f64 / 60_000.0).round() as i64;
        let (n, vi, en) = match minutes {
            i64::MIN..=0 => (1, "phút", "min"),
            1..=119 => (minutes, "phút", "min"),
            120..=2879 => ((minutes as f64 / 60.0).round() as i64, "giờ", "hour"),
            _ => ((minutes as f64 / 1440.0).round() as i64, "ngày", "day"),
        };
        self.count(n, (vi, en))
    }
    /// "3 thiết bị" or "3 devices"; the English word is given in the singular.
    pub fn count(self, n: i64, word: (&str, &str)) -> String {
        let s = if self == Lang::En && n != 1 && word.1 != "min" { "s" } else { "" };
        format!("{}{NB}{}{s}", self.num(n as f64, 0), self.pick(word).replace(' ', "\u{a0}"))
    }
    /// "19:32", with the day in front when it was not today.
    pub fn clock(self, at: i64, now: i64) -> String {
        let (t, n) = (local(at), local(now));
        if t.date_naive() == n.date_naive() { t.format("%H:%M").to_string() } else { t.format("%H:%M %d/%m").to_string().replace(' ', "\u{a0}") }
    }
    pub fn weekday(self, at: i64) -> &'static str {
        let day = local(at).weekday().num_days_from_monday() as usize;
        self.pick_from(&["T2", "T3", "T4", "T5", "T6", "T7", "CN"], &["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"])[day]
    }
    fn pick_from<'a>(self, vi: &'a [&'static str; 7], en: &'a [&'static str; 7]) -> &'a [&'static str; 7] {
        if self == Lang::Vi { vi } else { en }
    }
}

pub fn local(ms: i64) -> DateTime<Local> {
    Local.timestamp_millis_opt(ms).single().unwrap_or_else(Local::now)
}

/// A day and time as a form sends it, "2026-12-28T22:00", by the clock of the server.
pub fn parse_local(text: &str) -> Option<i64> {
    let at = ["%Y-%m-%dT%H:%M", "%Y-%m-%dT%H:%M:%S"].iter().find_map(|form| chrono::NaiveDateTime::parse_from_str(text, form).ok())?;
    Local.from_local_datetime(&at).earliest().map(|t| t.timestamp_millis())
}

/// Start of the local day, `back` days before the day of `ms`.
pub fn day_start(ms: i64, back: i64) -> i64 {
    let day = local(ms).date_naive() - chrono::Days::new(back as u64);
    let midnight = day.and_hms_opt(0, 0, 0).expect("midnight");
    // Where the clock is put forward at midnight the day begins an hour later.
    Local.from_local_datetime(&midnight).earliest().map_or_else(|| (Local.from_utc_datetime(&midnight)).timestamp_millis(), |d| d.timestamp_millis())
}

/// The local day as "2026-12-28", the form in which days are stored and compared.
pub fn day(ms: i64) -> String {
    local(ms).format("%Y-%m-%d").to_string()
}

/// Days from today to a stored day; negative when it is over.
pub fn days_until(now: i64, day: &str) -> Option<i64> {
    let day: chrono::NaiveDate = day.parse().ok()?;
    Some((day - local(now).date_naive()).num_days())
}

/// The last day of the month that lies `back` months before the month of `now`; today for the month itself.
pub fn month_end(now: i64, back: u32) -> String {
    let today = local(now).date_naive();
    if back == 0 {
        return today.to_string();
    }
    let first = today.with_day(1).expect("first") - chrono::Months::new(back - 1);
    (first - chrono::Days::new(1)).to_string()
}

/// Start of the month that lies `back` months before the month of `now`.
pub fn month_start(now: i64, back: u32) -> i64 {
    let first = local(now).date_naive().with_day(1).expect("first") - chrono::Months::new(back);
    day_start(now, (local(now).date_naive() - first).num_days())
}

/// Minutes the local clock is ahead of UTC.
pub fn offset_minutes(ms: i64) -> i32 {
    use chrono::Offset;
    local(ms).offset().fix().local_minus_utc() / 60
}

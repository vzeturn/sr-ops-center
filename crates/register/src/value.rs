//! What a column may hold, and the one form it is stored in.

use crate::{
    devices::Devices,
    kinds::{Field, Kind, Type},
};
use base::{
    Result, refuse,
    rusqlite::{Connection, OptionalExtension, params},
    text::{self, fold},
};

const LINE: usize = 300;
const LONG: usize = 2000;

/// `wrote` is not empty.
pub(crate) fn stored(db: &Connection, devices: &Devices, kind: &Kind, field: &Field, wrote: &str) -> Result<String> {
    let t = wrote.trim();
    let (vi, en) = (field.vi, field.en);
    let line = || t.split_whitespace().collect::<Vec<_>>().join(" ");
    let most = if matches!(field.kind, Type::Long) { LONG } else { LINE };
    if t.chars().count() > most {
        return Err(refuse(format!("{vi}: dài quá {most} chữ."), format!("{en}: longer than {most} characters.")));
    }
    Ok(match &field.kind {
        Type::Text => line(),
        Type::Long => t.to_string(),
        Type::Number { least, most, whole } => number(t, *whole).filter(|n| (*least..=*most).contains(n)).map(|n| n.to_string()).ok_or_else(|| {
            let (vi_what, en_what) = if *whole {
                ("số nguyên", "a whole number")
            } else {
                ("số (không dùng dấu ngăn hàng nghìn)", "a number (without thousands separators)")
            };
            refuse(format!("{vi}: phải là {vi_what} từ {least} đến {most}."), format!("{en}: must be {en_what} from {least} to {most}."))
        })?,
        Type::Date if day(t) => t.to_string(),
        Type::Date => {
            return Err(refuse(
                format!("{vi}: phải là ngày có thật, viết dạng năm-tháng-ngày, ví dụ 2027-01-31."),
                format!("{en}: must be a real day written as year-month-day, for example 2027-01-31."),
            ));
        }
        Type::YesNo => match fold(t).as_str() {
            "co" | "yes" => "có".to_string(),
            "khong" | "no" => "không".to_string(),
            _ => return Err(refuse(format!("{vi}: hãy ghi có hoặc không."), format!("{en}: write yes or no."))),
        },
        Type::Choice(all) => {
            let want = fold(t);
            let found = all.iter().find(|(v, e)| fold(v) == want || fold(e) == want);
            found.map(|(v, _)| v.to_string()).ok_or_else(|| {
                let names = |pick: fn(&(&'static str, &'static str)) -> &'static str| all.iter().map(pick).collect::<Vec<_>>().join("; ");
                refuse(
                    format!("{vi}: không có \"{t}\". Chọn một trong: {}.", names(|c| c.0)),
                    format!("{en}: there is no \"{t}\". One of: {}.", names(|c| c.1)),
                )
            })?
        }
        // The code as the row itself writes it, if it is there already.
        Type::Ref(to) => {
            let written = line();
            db.prepare_cached("SELECT code FROM register_row WHERE kind=?1 AND key=?2 AND removed IS NULL")?
                .query_row(params![to, written.to_lowercase()], |r| r.get(0))
                .optional()?
                .unwrap_or(written)
        }
        Type::Device => {
            let written = line();
            // The row of a device cannot name its device by its own code.
            let found = if kind.id == "device" && field.key == "name" { devices.direct(&written) } else { devices.resolve(&written) };
            found.map_or(written, |id| format!("#{id}"))
        }
    })
}

/// A dot or a comma before one or two last digits; anything else that could be a separator of thousands is refused.
fn number(t: &str, whole: bool) -> Option<f64> {
    let t = t.replace(',', ".");
    let (head, tail) = t.split_once('.').unwrap_or((&t, ""));
    let digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    let front = head.strip_prefix('-').unwrap_or(head);
    let decimals = if t.contains('.') { !whole && (1..=2).contains(&tail.len()) } else { true };
    (!front.is_empty() && digits(front) && digits(tail) && decimals).then(|| t.parse().ok()).flatten()
}

pub(crate) fn day(t: &str) -> bool {
    t.len() == 10 && t.starts_with(|c: char| c.is_ascii_digit()) && text::days_until(0, t).is_some()
}

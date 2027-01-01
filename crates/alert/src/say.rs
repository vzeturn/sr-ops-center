//! What a message says.

use super::*;

pub(super) struct Said {
    pub(super) what: [String; 2],
    pub(super) first: [String; 2],
}

impl Said {
    pub(super) fn read(text: &str) -> Option<Said> {
        let all: base::Value = base::serde_json::from_str(text).ok()?;
        let both = |key: &str| Some([all[key][0].as_str()?.to_owned(), all[key][1].as_str()?.to_owned()]);
        Some(Said { what: both("what")?, first: both("first").unwrap_or_default() })
    }

    /// Subject and text of a message about it.
    fn words(&self, lang: Lang, f: &Fault, kind: &str, place: &str) -> (String, String) {
        let (vi, i, began) = (lang == Lang::Vi, usize::from(lang != Lang::Vi), clock(f.began));
        match (kind, f.ended) {
            ("ended", Some(ended)) => {
                let (until, took) = (clock(ended), lang.span(ended - f.began));
                if vi {
                    (format!("Dịch vụ đã chạy lại: {place}"), format!("Không được từ {began} đến {until}, tổng cộng {took}."))
                } else {
                    (format!("The service works again: {place}"), format!("It failed from {began} until {until}, {took} in total."))
                }
            }
            ("aside", _) if vi => (format!("Ngừng theo dõi: {place}"), format!("Kiểm tra này đã được đổi, tắt hoặc xóa. Không được từ {began}.")),
            ("aside", _) => (format!("No longer watched: {place}"), format!("The check was changed, switched off or removed. It failed since {began}.")),
            _ => {
                let since = if vi { format!("Bắt đầu lúc {began}.") } else { format!("It began at {began}.") };
                (self.what[i].clone(), format!("{since} {}", self.first[i]))
            }
        }
    }
}

/// So many devices are named at most.
pub(super) const NAMED: usize = 10;

pub(super) fn words(db: &Connection, now: i64, w: &Way, f: &Fault, kind: &str) -> Result<(String, String)> {
    let vi = w.lang == Lang::Vi;
    let place = match (f.everything, vi) {
        (true, true) => "toàn bộ mạng",
        (true, false) => "the whole network",
        _ => &f.place,
    };
    let devices = w.lang.count(f.assets.len() as i64, ("thiết bị", "device"));
    let began = clock(f.began);
    let (subject, mut body) = match &f.said {
        Some(said) => said.words(w.lang, f, kind, place),
        None => match (kind, f.ended) {
            ("ended", Some(ended)) => {
                let (until, took) = (clock(ended), w.lang.span(ended - f.began));
                if vi {
                    (format!("Đã có lại kết nối: {place}"), format!("Mất kết nối từ {began} đến {until}, tổng cộng {took}."))
                } else {
                    (format!("Connection is back: {place}"), format!("It was lost from {began} until {until}, {took} in total."))
                }
            }
            ("aside", _) => {
                let (n, back) = (w.lang.count(f.aside, ("thiết bị", "device")), w.lang.count(f.back, ("thiết bị", "device")));
                match (vi, f.back == 0) {
                    (true, true) => (
                        format!("Ngừng theo dõi: {place}"),
                        format!("{n} chưa trả lời lại (đã tạm dừng, gỡ, đổi địa chỉ hoặc đang bảo trì). Mất kết nối từ {began}."),
                    ),
                    (true, false) => (
                        format!("Đã có lại một phần kết nối: {place}"),
                        format!("{back} đã trả lời lại, {n} chưa (đã tạm dừng, gỡ, đổi địa chỉ hoặc đang bảo trì). Mất kết nối từ {began}."),
                    ),
                    (false, true) => (
                        format!("No longer watched: {place}"),
                        format!("{n} did not answer again (paused, taken out, given another address or in maintenance). The loss began at {began}."),
                    ),
                    (false, false) => (
                        format!("Connection is partly back: {place}"),
                        format!(
                            "Answering again: {back}. Not yet: {n} (paused, taken out, given another address or in maintenance). The loss began at {began}."
                        ),
                    ),
                }
            }
            ("major" | "again", _) if vi && f.major => (format!("Sự cố lớn: {place}"), format!("{devices} không trả lời. Bắt đầu lúc {began}.")),
            ("major" | "again", _) if f.major => (format!("Major fault: {place}"), format!("No answer from {devices}. It began at {began}.")),
            _ if vi => (format!("Mất kết nối: {place}"), format!("{devices} không trả lời. Bắt đầu lúc {began}.")),
            _ => (format!("Connection lost: {place}"), format!("No answer from {devices}. It began at {began}.")),
        },
    };
    if w.names && !matches!(kind, "ended" | "aside") && !f.assets.is_empty() {
        let mut ask = db.prepare_cached("SELECT name FROM base_asset WHERE id=?1")?;
        let named = f
            .assets
            .iter()
            .take(NAMED)
            .filter_map(|id| ask.query_row([id], |r| r.get::<_, String>(0)).optional().transpose())
            .collect::<Result<Vec<_>, _>>()?;
        body += &format!("\n{}", named.join(", "));
        if let more @ 1.. = f.assets.len().saturating_sub(NAMED) {
            body += &if vi { format!(" và {more} thiết bị khác") } else { format!(" and {more} more") };
        }
    }
    if kind == "again" {
        let lasts = w.lang.span(now - f.began);
        body = if vi { format!("Chưa ai nhận xử lý sau {lasts}. {body}") } else { format!("Nobody has taken it for {lasts}. {body}") };
    }
    if let Some(site) = db::setting(db, SITE)?.filter(|s| !s.is_empty()) {
        body += &format!("\n{site}");
    }
    Ok((if kind == "again" { format!("{} {subject}", if vi { "Vẫn còn:" } else { "Still open:" }) } else { subject }, body))
}

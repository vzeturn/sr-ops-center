//! How the devices are named and which one stands behind which.

use crate::{Result, asset, db, desk::*, html, html::Html, refuse, say, text::fold, user::Role};
use rusqlite::{Connection, params};
use std::collections::{HashMap, HashSet};

/// How names are built: `*` stands for letters and digits, `#` for one digit.
pub const PATTERN: &str = "base.name_pattern";
/// Kinds that are critical from the beginning, with commas.
pub const CRITICAL: &str = "base.critical_kinds";
/// More rows than this in one form would be slow in a browser.
const LARGEST: usize = 300;

/// Whether a name is built like the pattern. Capital letters do not matter.
pub fn follows(pattern: &str, name: &str) -> bool {
    let name: Vec<char> = name.to_lowercase().chars().collect();
    // Places in the name that the pattern can have reached so far.
    let mut at: Vec<bool> = std::iter::once(true).chain(name.iter().map(|_| false)).collect();
    for p in pattern.to_lowercase().chars() {
        let mut next = vec![false; name.len() + 1];
        for (i, c) in name.iter().enumerate() {
            next[i + 1] = match p {
                '*' => c.is_alphanumeric() && (at[i] || next[i]),
                '#' => c.is_ascii_digit() && at[i],
                p => *c == p && at[i],
            };
        }
        at = next;
    }
    at[name.len()]
}

pub fn valid_pattern(text: &str) -> bool {
    text.chars().count() <= 60 && !text.chars().any(char::is_control)
}

/// The kinds that are critical when nobody says otherwise, as [`fold`] writes them.
pub fn critical_kinds(db: &Connection) -> Result<HashSet<String>> {
    Ok(db::setting(db, CRITICAL)?.unwrap_or_default().split([',', ';']).map(fold).filter(|k| !k.is_empty()).collect())
}

struct Row {
    id: i64,
    name: String,
    kind: String,
    zone: String,
    behind: Option<i64>,
}

fn rows_of(db: &Connection, site: i64) -> Result<Vec<Row>> {
    Ok(db
        .prepare_cached(
            "SELECT a.id,a.name,a.kind,z.name,a.behind FROM base_asset a JOIN base_zone z ON z.id=a.zone WHERE z.site=?1 AND a.removed IS NULL ORDER BY z.pos,z.name,a.name",
        )?
        .query_map([site], |r| Ok(Row { id: r.get(0)?, name: r.get(1)?, kind: r.get(2)?, zone: r.get(3)?, behind: r.get(4)? }))?
        .collect::<rusqlite::Result<_>>()?)
}

fn names(db: &Connection) -> Result<Vec<(i64, String)>> {
    Ok(db
        .prepare_cached("SELECT id,name FROM base_asset WHERE removed IS NULL ORDER BY name")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

/// One building in one table, to say what stands behind what without opening every device.
pub fn order(v: &Visit) -> Result<Answer> {
    let sites: Vec<(String, String)> = v
        .db
        .prepare_cached(
            "SELECT s.id,s.name FROM base_site s WHERE EXISTS(SELECT 1 FROM base_zone z JOIN base_asset a ON a.zone=z.id WHERE z.site=s.id AND a.removed IS NULL) ORDER BY s.pos,s.name",
        )?
        .query_map([], |r| Ok((r.get::<_, i64>(0)?.to_string(), r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let title = say!(v, "Thứ tự kết nối", "Order of the connections");
    let Some(site) = sites.iter().find(|s| s.0 == v.sent.get("site")).or(sites.first()) else {
        return Ok(Answer::Page(Page {
            title,
            body: html!("<section class=\"card\"><p class=\"sub\">{}</p></section>", say!(v, "Chưa có thiết bị nào.", "No device yet.")),
            ..Page::default()
        }));
    };
    let words = fold(v.sent.get("q"));
    let all = names(v.db)?;
    let by_id: HashMap<i64, &str> = all.iter().map(|(id, n)| (*id, n.as_str())).collect();
    let mut rows = rows_of(v.db, site.0.parse()?)?;
    rows.retain(|r| {
        let text = fold(&format!("{} {} {}", r.name, r.kind, r.zone));
        words.split(' ').all(|w| text.contains(w))
    });
    let (n, more) = (rows.len(), rows.len().saturating_sub(LARGEST));
    let label = say!(v, "Đứng sau", "Stands behind");
    let lines = rows
        .iter()
        .take(LARGEST)
        .map(|r| {
            let front = r.behind.and_then(|b| by_id.get(&b)).copied().unwrap_or("");
            row(&[
                two(link(&format!("/base/device/{}", r.id), &r.name), &if r.kind == "device" { r.zone.clone() } else { format!("{} · {}", r.kind, r.zone) }),
                html!(
                    "{}{}<input name=\"to{}\" value=\"{}\" list=\"every\" autocomplete=\"off\" aria-label=\"{}: {}\">",
                    hidden("ids", r.id),
                    hidden(&format!("was{}", r.id), front),
                    r.id,
                    front,
                    r.name,
                    label
                ),
            ])
        })
        .collect();
    let list: Html = all.iter().map(|(_, n)| html!("<option value=\"{}\"></option>", n)).collect();
    let mut body = html!(
        "<section class=\"card\"><form method=\"get\" class=\"inline\"><div>{}</div><div>{}</div>{}</form></section>",
        choice("site", &say!(v, "Tòa nhà", "Building"), &site.0, sites.iter().map(|s| (s.0.clone(), s.1.as_str()))),
        field("q", &say!(v, "Lọc theo tên, loại hoặc khu vực", "Filter by name, kind or area"), v.sent.get("q"), ""),
        button(&say!(v, "Xem", "Show"), false)
    );
    let hint = if more > 0 {
        html!("<p class=\"hint\">{}</p>", say!(v, "Còn {more} thiết bị chưa hiện; hãy lọc bớt.", "{more} more are not shown; filter the list."))
    } else {
        Html::new()
    };
    let form = form(
        "base/order-save",
        html!(
            "{}{}<datalist id=\"every\">{}</datalist><div class=\"row\">{}{}</div>",
            hidden("site", &site.0),
            table(&[&say!(v, "Thiết bị", "Device"), &label], lines, &say!(v, "Không có thiết bị nào khớp.", "No device matches.")),
            list,
            link_button("/base/devices", &say!(v, "Bỏ qua", "Cancel")),
            button(&say!(v, "Lưu", "Save"), true)
        ),
    );
    body.push(html!("<section class=\"card\">{}{}</section>", form, hint));
    Ok(Answer::Page(Page {
        title,
        sub: plain(&say!(
            v,
            "{n} thiết bị. Ghi tên thiết bị đứng ngay phía trước; để trống nếu không có hoặc không biết.",
            "{n} devices. Enter the name of the one directly in front; leave it empty if there is none or you do not know."
        )),
        body,
        ..Page::default()
    }))
}

pub fn order_save(v: &Visit) -> Result<Done> {
    let all = names(v.db)?;
    let by_id: HashMap<i64, &str> = all.iter().map(|(id, n)| (*id, n.as_str())).collect();
    let mut by_name: HashMap<String, Vec<i64>> = HashMap::new();
    for (id, n) in &all {
        by_name.entry(fold(n)).or_default().push(*id);
    }
    let mut changed: Vec<(i64, Option<i64>)> = Vec::new();
    for id in v.sent.all("ids").filter_map(|t| t.parse::<i64>().ok()) {
        let (was, to) = (v.sent.get(&format!("was{id}")), v.sent.get(&format!("to{id}")));
        if fold(was) == fold(to) {
            continue;
        }
        let Some(name) = by_id.get(&id) else { continue };
        let now: Option<i64> = v.db.query_row("SELECT behind FROM base_asset WHERE id=?1", [id], |r| r.get(0))?;
        if fold(now.and_then(|b| by_id.get(&b)).copied().unwrap_or("")) != fold(was) {
            return Err(refuse(
                format!("Người khác vừa đổi thứ tự của \"{name}\". Hãy tải lại trang rồi sửa tiếp."),
                format!("Somebody else has just changed what \"{name}\" stands behind. Load the page again."),
            ));
        }
        let front = match (to, by_name.get(&fold(to)).map(Vec::as_slice)) {
            ("", _) => None,
            (_, Some([one])) => Some(*one),
            (_, Some(_)) => return Err(refuse(format!("Có nhiều thiết bị tên \"{to}\"."), format!("Several devices are named \"{to}\"."))),
            (_, None) => return Err(refuse(format!("Không có thiết bị nào tên \"{to}\"."), format!("No device is named \"{to}\"."))),
        };
        changed.push((id, front));
    }
    // Two that change places are no circle, so every old order goes first.
    for (id, _) in &changed {
        v.db.execute("UPDATE base_asset SET behind=NULL,version=version+1 WHERE id=?1", params![id])?;
    }
    for (id, front) in &changed {
        let to = front.and_then(|f| by_id.get(&f)).copied().unwrap_or("");
        if asset::set_behind(v.db, *id, *front).is_err() {
            let name = by_id[id];
            return Err(refuse(
                format!("\"{name}\" không thể đứng sau \"{to}\" vì sẽ thành vòng tròn."),
                format!("\"{name}\" cannot stand behind \"{to}\": that would be a circle."),
            ));
        }
        db::audit(v.db, v.now, &v.who.name, "device.change", &format!("device:{id}"), &format!("behind: {to}"))?;
    }
    Ok(Done::Go(format!("/base/order?site={}", v.number("site")?)))
}

pub fn order_button(v: &Visit) -> Html {
    if v.may(Role::Operator) { link_button("/base/order", &say!(v, "Thứ tự kết nối", "Order of the connections")) } else { Html::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_compared_with_the_pattern() {
        for (pattern, name, want) in [
            ("*-*-##", "HN-SW-01", true),
            ("*-*-##", "hn-sw-1", false),
            ("*-*-##", "HN-SW-001", false),
            ("*-*-##", "HN-SW-01 ", false),
            ("SW-*", "sw-kho2", true),
            ("SW-*", "SW-", false),
            ("*#", "Máy12", true),
            ("*#", "12", true),
            ("*#", "1", false),
            ("", "", true),
            ("", "a", false),
        ] {
            assert_eq!(follows(pattern, name), want, "{pattern} {name}");
        }
        assert!(!follows(&"*".repeat(60), &format!("{}-", "a".repeat(120))), "a long one is no work either");
    }
}

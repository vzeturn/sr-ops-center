//! One row: what it says, the form to add or change it, and its history.

use crate::{
    devices::Devices,
    kinds::{self, Field, Kind, Type},
    share::row_path,
    store::{self, Row},
};
use base::{Lang, Result, db, desk::*, html, html::Html, refuse, say};

/// A stored value as a person reads it, in the language of the screen.
pub(crate) fn shown(lang: Lang, devices: &Devices, field: &Field, stored: &str) -> String {
    match field.kind {
        Type::Choice(all) => all.iter().find(|c| c.0 == stored).map_or(stored, |c| lang.pick(*c)).into(),
        Type::YesNo if stored == "có" => lang.pick(("có", "yes")).into(),
        Type::YesNo if stored == "không" => lang.pick(("không", "no")).into(),
        Type::Device => devices.show(lang, stored),
        _ => stored.into(),
    }
}

/// The name of a column on a screen. Where the code of a row is the code of a device, the column of the device is
/// called "Thiết bị" so that no name is there twice.
pub(crate) fn label(lang: Lang, kind: &Kind, field: &Field) -> &'static str {
    if field.key == "device" && kind.of_device() { lang.pick(("Thiết bị", "Device")) } else { lang.pick((field.vi, field.en)) }
}

pub(crate) fn asked(v: &Visit) -> Result<&'static Kind> {
    kinds::kind(v.sent.get("kind")).ok_or_else(|| refuse("Hãy chọn một loại trong Sổ hạ tầng.", "Choose a kind in the register."))
}

fn input(v: &Visit, devices: &Devices, kind: &Kind, field: &Field, stored: &str) -> Result<Html> {
    let name = format!("f_{}", field.key);
    let mut label = label(v.lang, kind, field).to_string();
    if field.need {
        label += " *";
    }
    let select = |mut all: Vec<(String, String)>, stored: &str| {
        all.insert(0, (String::new(), "—".into()));
        // What is there but not in the list stays unless a person picks something else.
        if !all.iter().any(|o| o.0 == stored) {
            all.push((stored.into(), stored.into()));
        }
        choice(&name, &label, stored, all.iter().map(|o| (o.0.clone(), o.1.as_str())))
    };
    Ok(match field.kind {
        Type::Long => area(&name, &label, stored),
        Type::Date => base::desk::field(&name, &label, stored, &say!(v, "năm-tháng-ngày, ví dụ 2027-01-31", "year-month-day, for example 2027-01-31")),
        Type::Text | Type::Number { .. } => {
            let hint = if field.key == "life" {
                say!(v, "Để trống thì không có nhắc thay pin.", "Left empty, nobody is told to change the battery.")
            } else {
                String::new()
            };
            base::desk::field(&name, &label, stored, &hint)
        }
        Type::YesNo => select([("có", "yes"), ("không", "no")].map(|c| (c.0.into(), v.lang.pick(c).into())).into(), stored),
        Type::Choice(all) => select(all.iter().map(|c| (c.0.into(), v.lang.pick(*c).into())).collect(), stored),
        Type::Ref(to) => {
            let to = kinds::kind(to).expect("a reference names a kind");
            let all = store::rows(v.db, Some(to))?
                .into_iter()
                .map(|r| {
                    let title = to.field(to.title).map_or(String::new(), |f| shown(v.lang, devices, f, r.get(f.key)));
                    let text = if title.is_empty() { r.code.clone() } else { format!("{} — {title}", r.code) };
                    (r.code, text)
                })
                .collect();
            select(all, stored)
        }
        Type::Device => {
            let all = devices.all.iter().filter(|d| d.live).map(|d| (format!("#{}", d.id), format!("{} ({})", d.name, d.address)));
            select(all.collect(), stored)
        }
    })
}

fn rows_form(v: &Visit, kind: &'static Kind, row: Option<&Row>) -> Result<Html> {
    let devices = Devices::load(v.db)?;
    let mut inputs = vec![hidden("kind", kind.id)];
    match row {
        Some(r) => {
            inputs.push(hidden("id", r.id));
            inputs.push(hidden("stamp", r.changed));
        }
        None => {
            let label = format!("{} *", say!(v, "Mã", "Code"));
            let label = if kind.of_device() { say!(v, "Mã thiết bị *", "Device code *") } else { label };
            inputs.push(base::desk::field(
                "code",
                &label,
                "",
                &say!(v, "Mỗi dòng một mã riêng, ví dụ HD-01.", "Each row has its own code, for example HD-01."),
            ));
        }
    }
    for f in kind.fields {
        inputs.push(input(v, &devices, kind, f, row.map_or("", |r| r.get(f.key)))?);
    }
    inputs.push(html!(
        "<p class=\"hint\">{}</p>",
        say!(v, "Không ghi mật khẩu ở đây. Ô có dấu * phải điền.", "Do not write passwords here. Boxes with * must be filled.")
    ));
    inputs.push(button(&say!(v, "Lưu", "Save"), true));
    Ok(form("register/save", inputs.into_iter().collect()))
}

pub(crate) fn new(v: &Visit) -> Result<Answer> {
    let kind = asked(v)?;
    let name = v.lang.pick((kind.vi, kind.en));
    Ok(Answer::Page(Page {
        title: say!(v, "Thêm vào {name}", "Add to {name}"),
        right: link_button(&format!("/register/list?kind={}", kind.id), &say!(v, "Về danh sách", "Back to the list")),
        body: card(name, rows_form(v, kind, None)?),
        ..Default::default()
    }))
}

/// What has been done to this row, newest first.
fn history(v: &Visit, id: i64) -> Result<Html> {
    let lines: Html = db::story(v.db, &format!("register:{id}"), 50)?
        .into_iter()
        .map(|(at, who, action, detail)| {
            html!(
                "<li><span class=\"sub\">{}</span> <b>{}</b> {}<br><span class=\"said\">{}</span></li>",
                moment(&v.c, at),
                who,
                action_name(v.lang, &action),
                detail
            )
        })
        .collect();
    Ok(card(&say!(v, "Lịch sử thay đổi", "History of changes"), html!("<ul class=\"log\">{}</ul>", lines)))
}

pub(crate) fn item(v: &Visit) -> Result<Answer> {
    let Some(mut row) = v.id.map(|id| store::one(v.db, id)).transpose()?.flatten() else { return Ok(Answer::Missing) };
    row.hide(v);
    let kind = row.kind;
    let name = v.lang.pick((kind.vi, kind.en));
    let main = if v.may(base::user::Role::Operator) {
        let remove = form("register/remove", [hidden("id", row.id), button(&say!(v, "Bỏ dòng này", "Remove this row"), false)].into_iter().collect());
        html!("{}{}", rows_form(v, kind, Some(&row))?, remove)
    } else {
        let devices = Devices::load(v.db)?;
        let heads = [say!(v, "Cột", "Column"), say!(v, "Ghi gì", "Value")];
        let lines = kind.fields.iter().map(|f| base::desk::row(&[plain(label(v.lang, kind, f)), plain(&shown(v.lang, &devices, f, row.get(f.key)))])).collect();
        table(&[&heads[0], &heads[1]], lines, "")
    };
    let mut right = vec![link_button(&format!("/register/list?kind={}", kind.id), &say!(v, "Về danh sách", "Back to the list"))];
    if kind.id == "backup" {
        right.push(link_button(&format!("/register/restore/{}", row.id), &say!(v, "Thử khôi phục", "Restore tests")));
    }
    let code = &row.code;
    Ok(Answer::Page(Page {
        title: format!("{name}: {code}"),
        right: right.into_iter().collect(),
        body: html!("{}{}", card(code, main), history(v, row.id)?),
        ..Default::default()
    }))
}

pub(crate) fn save(v: &Visit) -> Result<Done> {
    let kind = asked(v)?;
    let old = match v.sent.get("id") {
        "" => None,
        _ => Some(store::one(v.db, v.number("id")?)?.filter(|r| r.kind.id == kind.id).ok_or_else(store::gone)?),
    };
    let code = match &old {
        Some(r) if r.changed.to_string() != v.sent.get("stamp") => {
            return Err(refuse(
                "Người khác vừa đổi dòng này. Hãy mở lại trang rồi sửa.",
                "Someone else has just changed this row. Open the page again, then change it.",
            ));
        }
        Some(r) => r.code.clone(),
        None => {
            let code = store::clean_code(v.sent.get("code"))?;
            if store::rows(v.db, Some(kind))?.iter().any(|r| r.code.to_lowercase() == code.to_lowercase()) {
                return Err(refuse(format!("Mã {code} đã có rồi."), format!("The code {code} is there already.")));
            }
            code
        }
    };
    let names: Vec<String> = kind.fields.iter().map(|f| format!("f_{}", f.key)).collect();
    let sent: Vec<(&Field, &str)> = kind.fields.iter().zip(&names).map(|(f, n)| (f, v.sent.get(n))).collect();
    let (id, _) = store::save(v.db, &mut store::Many::load(v.db)?, v.now, &v.who.name, kind, &code, &sent, false)?;
    Ok(Done::Go(row_path(id)))
}

pub(crate) fn remove(v: &Visit) -> Result<Done> {
    let kind = store::remove(v.db, v.now, &v.who.name, v.number("id")?)?;
    Ok(Done::Go(format!("/register/list?kind={}", kind.id)))
}

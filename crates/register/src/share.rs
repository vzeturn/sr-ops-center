//! What the other pages show of the register: the overview, the page of a device and the search.

use crate::{devices::Devices, due, form::shown, kinds::Type, store};
use base::{
    DAY, Result,
    desk::*,
    say,
    text::{self, fold},
};

pub(crate) fn row_path(id: i64) -> String {
    format!("/register/row/{id}")
}

pub(crate) fn when(v: &Visit, left: i64) -> Mark {
    let n = left.abs();
    match left {
        ..0 => Mark(Look::Bad, say!(v, "quá hạn {n} ngày", "{n} days overdue")),
        0 => Mark(Look::Bad, say!(v, "hôm nay", "today")),
        _ => Mark(Look::Warn, say!(v, "còn {n} ngày", "in {n} days")),
    }
}

/// The nearest deadlines that were not set aside.
pub(crate) fn todo(v: &Visit) -> Result<Vec<Todo>> {
    let near = due::all(v.db, v.now)?.into_iter().filter(|d| d.left <= d.lead && !d.aside).take(8);
    Ok(near
        .map(|d| {
            let (name, _) = due::words(d.what);
            Todo {
                mark: when(v, d.left),
                what: format!("{} {}: {}", v.lang.pick((d.row.kind.vi, d.row.kind.en)), d.row.code, v.lang.pick(name)),
                sub: d.title,
                link: row_path(d.row.id),
                due: Some(text::day_start(v.now, 0) + (d.left + 1) * DAY),
                due_text: d.due,
                who: d.who,
            }
        })
        .collect())
}

/// Every row that hangs on the device.
pub(crate) fn about(v: &Visit, asset: i64) -> Result<Vec<Line>> {
    let devices = Devices::load(v.db)?;
    let rows = store::rows(v.db, None)?.into_iter().filter(|r| r.devices(&devices).contains(&asset));
    Ok(rows
        .map(|r| {
            let filled = r.kind.fields.iter().filter(|f| !r.get(f.key).is_empty() && !matches!(f.kind, Type::Device)).take(4);
            let sub: Vec<String> = filled.map(|f| format!("{}: {}", v.lang.pick((f.vi, f.en)), shown(v.lang, &devices, f, r.get(f.key)))).collect();
            Line { kind: v.lang.pick((r.kind.vi, r.kind.en)).into(), text: r.code.clone(), sub: sub.join(" · "), link: Some(row_path(r.id)), mark: None }
        })
        .collect())
}

/// `words` are already folded.
pub(crate) fn search(v: &Visit, words: &str) -> Result<Vec<Hit>> {
    let devices = Devices::load(v.db)?;
    let mut out = Vec::new();
    for r in store::rows(v.db, None)? {
        let values: Vec<String> = r.kind.fields.iter().filter(|f| !r.get(f.key).is_empty()).map(|f| shown(v.lang, &devices, f, r.get(f.key))).collect();
        let all = fold(&format!("{} {}", r.code, values.join(" ")));
        if words.split(' ').all(|w| all.contains(w)) {
            out.push(Hit {
                kind: v.lang.pick((r.kind.vi, r.kind.en)).into(),
                text: r.code.clone(),
                sub: values.into_iter().take(3).collect::<Vec<_>>().join(" · "),
                link: row_path(r.id),
            });
            if out.len() == 40 {
                break;
            }
        }
    }
    Ok(out)
}

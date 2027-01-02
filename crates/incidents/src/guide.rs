//! Instructions what to do: by device, by kind of device or by kind of trouble. An incident shows the one that fits best.

use crate::MODULE;
use base::{
    Result, db,
    desk::*,
    html,
    html::Html,
    refuse,
    rusqlite::{Connection, OptionalExtension, params},
    say,
    text::fold,
    user::Role,
};

pub(crate) const TABLES: &str = "
CREATE TABLE incidents_guide(
  id INTEGER PRIMARY KEY, title TEXT NOT NULL, text TEXT NOT NULL,
  asset INTEGER, kind TEXT NOT NULL DEFAULT '', trouble TEXT NOT NULL DEFAULT '') STRICT;
";

/// The kinds of trouble: how the reference of the fault begins, and what it is called.
const TROUBLES: &[(&str, (&str, &str))] = &[
    ("fault", ("Thiết bị không trả lời", "A device does not answer")),
    ("device", ("Thiết bị tự báo lỗi", "A device reports a fault of its own")),
    ("probe", ("Kiểm tra dịch vụ báo lỗi", "A check of a service fails")),
    ("watch", ("Canh mạng báo", "The network watch reports")),
    ("incident", ("Sự cố mở bằng tay", "An incident opened by hand")),
];

/// One instruction. What it is for: a device, or a kind of device, and with either or alone a kind of trouble.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Guide {
    pub title: String,
    pub text: String,
    pub asset: Option<i64>,
    pub kind: String,
    /// "fault", "device", "probe", "watch", "incident", or empty for any.
    pub trouble: String,
}

/// The one that fits best: a device counts more than a kind of trouble, that more than a kind of device.
/// What an instruction names must all be so; of two that fit alike the older one stays.
pub fn best<'a>(all: &'a [(i64, Guide)], devices: &[(i64, String)], trouble: &str) -> Option<&'a (i64, Guide)> {
    let score = |g: &Guide| {
        let device = g.asset.is_none_or(|a| devices.iter().any(|d| d.0 == a));
        let kind = g.kind.is_empty() || devices.iter().any(|d| fold(&d.1) == fold(&g.kind));
        let what = g.trouble.is_empty() || g.trouble == trouble;
        (device && kind && what).then(|| 4 * u8::from(g.asset.is_some()) + 2 * u8::from(!g.trouble.is_empty()) + u8::from(!g.kind.is_empty()))
    };
    all.iter().filter_map(|g| score(&g.1).map(|s| (s, g))).max_by_key(|(s, g)| (*s, -g.0)).map(|(_, g)| g)
}

fn all(db: &Connection) -> Result<Vec<(i64, Guide)>> {
    let all = db
        .prepare_cached("SELECT id,title,text,asset,kind,trouble FROM incidents_guide ORDER BY title,id")?
        .query_map([], |r| Ok((r.get(0)?, Guide { title: r.get(1)?, text: r.get(2)?, asset: r.get(3)?, kind: r.get(4)?, trouble: r.get(5)? })))?
        .collect::<base::rusqlite::Result<_>>()?;
    Ok(all)
}

/// Adds or changes an instruction, for the pages and for the importer. Without a number, the one that is already
/// there for the same device, kind and trouble is written over, so that taking in a list twice changes nothing.
pub fn save_guide(db: &Connection, now: i64, who: &str, id: Option<i64>, guide: &Guide) -> Result<i64> {
    let (title, text, kind) = (guide.title.trim(), guide.text.trim(), guide.kind.trim());
    if title.is_empty() || title.chars().count() > 120 || text.is_empty() || text.chars().count() > 4000 {
        return Err(refuse("Cần tên (đến 120 ký tự) và nội dung (đến 4000 ký tự).", "A name (to 120 characters) and a text (to 4000 characters) are needed."));
    }
    if guide.asset.is_some() && !kind.is_empty() {
        return Err(refuse("Chọn một thiết bị hoặc một loại, không chọn cả hai.", "Choose a device or a kind, not both."));
    }
    if !guide.trouble.is_empty() && !TROUBLES.iter().any(|t| t.0 == guide.trouble) {
        return Err(refuse("Loại sự cố này không có.", "There is no such kind of trouble."));
    }
    if guide.asset.is_none() && kind.is_empty() && guide.trouble.is_empty() {
        return Err(refuse(
            "Chọn thiết bị, loại thiết bị hoặc loại sự cố mà hướng dẫn này dành cho.",
            "Choose the device, the kind of device or the kind of trouble this is for.",
        ));
    }
    let same = all(db)?.into_iter().find(|g| g.1.asset == guide.asset && fold(&g.1.kind) == fold(kind) && g.1.trouble == guide.trouble).map(|g| g.0);
    let id = match (id, same) {
        (Some(id), Some(other)) if id != other => {
            return Err(refuse("Đã có hướng dẫn khác cho đúng trường hợp này.", "Another instruction is already there for just this."));
        }
        (id, same) => id.or(same),
    };
    let values = params![id, title, text, guide.asset, kind, guide.trouble];
    match id {
        Some(id) => {
            let n = db.execute("UPDATE incidents_guide SET title=?2,text=?3,asset=?4,kind=?5,trouble=?6 WHERE id=?1", values)?;
            if n == 0 {
                return Err(refuse("Không còn hướng dẫn này.", "This instruction does not exist any more."));
            }
            db::audit(db, now, who, "incident.guide", &format!("guide:{id}"), title)?;
            Ok(id)
        }
        None => {
            db.execute("INSERT INTO incidents_guide(id,title,text,asset,kind,trouble) VALUES(?1,?2,?3,?4,?5,?6)", values)?;
            let id = db.last_insert_rowid();
            db::audit(db, now, who, "incident.guide", &format!("guide:{id}"), title)?;
            Ok(id)
        }
    }
}

/// Made-up instructions for the demonstration.
pub fn pretend(db: &mut Connection, now: i64) -> Result<()> {
    for (trouble, title, text) in [
        (
            "fault",
            "Thiết bị không trả lời · A device does not answer",
            "1. Xem đèn nguồn và dây mạng.\n2. Rút điện 10 giây rồi cắm lại.\n3. Chưa được: gọi IT.\n\n1. Look at the power light and the network cable.\n2. Unplug for 10 seconds, plug in again.\n3. Still not: call IT.",
        ),
        ("probe", "Dịch vụ báo lỗi · A service fails", "Mở trang của dịch vụ, rồi báo người phụ trách.\nOpen the page of the service, then tell its owner."),
    ] {
        let guide = Guide { title: title.into(), text: text.into(), trouble: trouble.into(), ..Guide::default() };
        save_guide(db, now, "demo", None, &guide)?;
    }
    Ok(())
}

/// The card on the page of an incident; nothing when none fits.
pub(crate) fn fitting(v: &Visit, incident: i64, reference: &str) -> Result<Html> {
    let devices: Vec<(i64, String)> =
        v.db.prepare_cached("SELECT a.id,a.kind FROM incidents_device d JOIN base_asset a ON a.id=d.asset WHERE d.incident=?1")?
            .query_map([incident], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<base::rusqlite::Result<_>>()?;
    let all = all(v.db)?;
    let trouble = reference.split(':').next().unwrap_or_default();
    Ok(match best(&all, &devices, trouble) {
        Some((_, g)) => card(&say!(v, "Hướng dẫn xử lý", "What to do"), html!("<p><b>{}</b></p><p class=\"said\">{}</p>", g.title, g.text)),
        None => Html::new(),
    })
}

fn trouble_name(v: &Visit, key: &str) -> Option<&'static str> {
    TROUBLES.iter().find(|t| t.0 == key).map(|t| v.lang.pick(t.1))
}

fn devices(v: &Visit) -> Result<Vec<(i64, String)>> {
    let all = v
        .db
        .prepare_cached("SELECT a.id,a.name||' ('||z.name||')' FROM base_asset a JOIN base_zone z ON z.id=a.zone WHERE a.removed IS NULL ORDER BY a.name,a.id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<base::rusqlite::Result<_>>()?;
    Ok(all)
}

/// "Thiết bị UPS-1 · Thiết bị không trả lời": what an instruction is for.
fn target(v: &Visit, g: &Guide, names: &[(i64, String)]) -> String {
    let device = g.asset.map(|a| match names.iter().find(|n| n.0 == a) {
        Some(n) => n.1.clone(),
        None => say!(v, "Thiết bị đã bỏ", "A device that was removed"),
    });
    let kind = (!g.kind.is_empty()).then(|| {
        let kind = &g.kind;
        say!(v, "Loại {kind}", "Kind {kind}")
    });
    let trouble = trouble_name(v, &g.trouble).map(String::from);
    [device, kind, trouble].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

pub(crate) fn list(v: &Visit) -> Result<Answer> {
    let names = devices(v)?;
    let admin = v.may(Role::Admin);
    let rows = all(v.db)?
        .into_iter()
        .map(|(id, g)| {
            let name = if admin { link(&format!("/{}/guide/{id}", MODULE.id), &g.title) } else { plain(&g.title) };
            row(&[name, plain(&target(v, &g, &names)), html!("<span class=\"said\">{}</span>", g.text)])
        })
        .collect();
    let heads = [say!(v, "Tên", "Name"), say!(v, "Dành cho", "For"), say!(v, "Việc cần làm", "What to do")];
    let heads: Vec<&str> = heads.iter().map(String::as_str).collect();
    Ok(Answer::Page(Page {
        title: say!(v, "Hướng dẫn xử lý", "Instructions"),
        sub: plain(&say!(v, "Mỗi sự cố hiện hướng dẫn sát nhất.", "An incident shows the one that fits best.")),
        right: if admin { link_button("/incidents/guide", &say!(v, "Thêm hướng dẫn", "Add an instruction")) } else { Html::new() },
        body: card("", table(&heads, rows, &say!(v, "Chưa có hướng dẫn nào.", "There is no instruction yet."))),
        ..Page::default()
    }))
}

pub(crate) fn edit(v: &Visit) -> Result<Answer> {
    let old = match v.id {
        Some(id) => match all(v.db)?.into_iter().find(|g| g.0 == id) {
            Some(g) => Some(g),
            None => return Ok(Answer::Missing),
        },
        None => None,
    };
    let (id, g) = old.map_or((None, Guide::default()), |(id, g)| (Some(id), g));
    let any = say!(v, "(không chọn)", "(none)");
    let mut names = devices(v)?;
    if let Some(asset) = g.asset.filter(|a| !names.iter().any(|n| n.0 == *a)) {
        let name: Option<String> = v.db.query_row("SELECT name FROM base_asset WHERE id=?1", [asset], |r| r.get(0)).optional()?;
        let name = name.unwrap_or_else(|| "?".into());
        names.push((asset, say!(v, "{name} (đã bỏ khỏi danh sách)", "{name} (removed)")));
    }
    let mut kinds: Vec<String> =
        v.db.prepare_cached("SELECT DISTINCT kind FROM base_asset WHERE removed IS NULL AND kind<>'' ORDER BY kind")?
            .query_map([], |r| r.get(0))?
            .collect::<base::rusqlite::Result<_>>()?;
    if !g.kind.is_empty() && !kinds.contains(&g.kind) {
        kinds.push(g.kind.clone());
    }
    let number = |n: Option<i64>| n.map(|n| n.to_string()).unwrap_or_default();
    let body = html!(
        "{}{}{}{}{}{}{}",
        hidden("id", &number(id)),
        field("title", &say!(v, "Tên", "Name"), &g.title, ""),
        choice(
            "asset",
            &say!(v, "Cho một thiết bị", "For one device"),
            &number(g.asset),
            std::iter::once((String::new(), any.as_str())).chain(names.iter().map(|n| (n.0.to_string(), n.1.as_str()))),
        ),
        choice(
            "kind",
            &say!(v, "Hoặc cho một loại thiết bị", "Or for a kind of device"),
            &g.kind,
            std::iter::once((String::new(), any.as_str())).chain(kinds.iter().map(|k| (k.clone(), k.as_str()))),
        ),
        choice(
            "trouble",
            &say!(v, "Loại sự cố", "Kind of trouble"),
            &g.trouble,
            std::iter::once((String::new(), any.as_str())).chain(TROUBLES.iter().map(|t| (t.0.to_string(), v.lang.pick(t.1)))),
        ),
        area("text", &say!(v, "Việc cần làm", "What to do"), &g.text),
        button(&say!(v, "Lưu", "Save"), true)
    );
    let mut all_of_it = card("", form("incidents/guide-save", body));
    if let Some(id) = id {
        all_of_it.push(form("incidents/guide-remove", html!("{}{}", hidden("id", id), button(&say!(v, "Xóa hướng dẫn", "Remove"), false))));
    }
    Ok(Answer::Page(Page { title: say!(v, "Hướng dẫn xử lý", "Instruction"), body: all_of_it, ..Page::default() }))
}

pub(crate) fn save(v: &Visit) -> Result<Done> {
    let number = |name: &str| match v.sent.get(name) {
        "" => Ok(None),
        _ => v.number(name).map(Some),
    };
    let guide = Guide {
        title: v.sent.get("title").into(),
        text: v.sent.get("text").into(),
        asset: number("asset")?,
        kind: v.sent.get("kind").into(),
        trouble: v.sent.get("trouble").into(),
    };
    let id = number("id")?;
    // A new entry from a form does not write over another one for the same thing.
    let there = all(v.db)?.iter().any(|g| g.1.asset == guide.asset && fold(&g.1.kind) == fold(&guide.kind) && g.1.trouble == guide.trouble);
    if id.is_none() && there {
        return Err(refuse("Đã có hướng dẫn cho đúng trường hợp này.", "An instruction is already there for just this."));
    }
    save_guide(v.db, v.now, &v.who.name, id, &guide)?;
    Ok(Done::Go("/incidents/guides".into()))
}

pub(crate) fn remove(v: &Visit) -> Result<Done> {
    let id = v.number("id")?;
    let title: Option<String> = v.db.query_row("DELETE FROM incidents_guide WHERE id=?1 RETURNING title", [id], |r| r.get(0)).optional()?;
    if let Some(title) = title {
        db::audit(v.db, v.now, &v.who.name, "incident.guide.remove", &format!("guide:{id}"), &title)?;
    }
    Ok(Done::Go("/incidents/guides".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::db::for_test;

    fn guide(title: &str, asset: Option<i64>, kind: &str, trouble: &str) -> Guide {
        Guide { title: title.into(), text: "Rút điện, cắm lại.".into(), asset, kind: kind.into(), trouble: trouble.into() }
    }

    #[test]
    fn the_one_that_fits_best_is_shown() {
        let all: Vec<(i64, Guide)> = [
            guide("kind", None, "Máy in", ""),
            guide("trouble", None, "", "fault"),
            guide("both", None, "máy in", "fault"),
            guide("device", Some(7), "", ""),
            guide("other", Some(9), "", ""),
        ]
        .into_iter()
        .zip(1..)
        .map(|(g, id)| (id, g))
        .collect();
        let shown = |devices: &[(i64, &str)], trouble: &str| {
            let devices: Vec<(i64, String)> = devices.iter().map(|d| (d.0, d.1.to_string())).collect();
            best(&all, &devices, trouble).map(|g| g.1.title.as_str())
        };
        assert_eq!(shown(&[(7, "máy in")], "fault"), Some("device"));
        assert_eq!(shown(&[(8, "máy in")], "fault"), Some("both"));
        assert_eq!(shown(&[(8, "camera")], "fault"), Some("trouble"));
        assert_eq!(shown(&[(8, "máy in")], "probe"), Some("kind"));
        assert_eq!(shown(&[(8, "camera")], "probe"), None);
        assert_eq!(shown(&[], "incident"), None);
    }

    #[test]
    fn saved_twice_is_one_instruction_and_an_unclear_one_is_refused() {
        let db = for_test(&[MODULE]);
        let first = save_guide(&db, 1, "an", None, &guide("In", None, "máy in", "")).unwrap();
        let again = save_guide(&db, 2, "an", None, &guide("In lại", None, "Máy in", "")).unwrap();
        assert_eq!(first, again);
        assert_eq!(all(&db).unwrap().len(), 1);
        let other = save_guide(&db, 3, "an", None, &guide("Mất", None, "", "fault")).unwrap();
        assert!(save_guide(&db, 4, "an", Some(other), &guide("Mất", None, "máy in", "")).is_err());
        for bad in [guide("", None, "ups", ""), guide("x", None, "", ""), guide("x", Some(1), "ups", ""), guide("x", None, "", "nothing")] {
            assert!(save_guide(&db, 5, "an", None, &bad).is_err(), "{bad:?}");
        }
        assert!(save_guide(&db, 6, "an", Some(999), &guide("x", None, "ups", "")).is_err());
        assert_eq!(all(&db).unwrap().len(), 2);
    }
}

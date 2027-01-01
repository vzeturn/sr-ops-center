//! The two pages, the answers for their scripts, and the changes.

use crate::{devices, doc, live, store, types};
use base::{
    Result, Value, db,
    desk::{self, Act, Answer, Done, Page, Part, View, Visit},
    html, json, refuse,
    rusqlite::OptionalExtension,
    say,
    user::Role,
};

pub const DESK: Part = Part {
    group: ("Vận hành", "Operations"),
    views: &[
        View { path: "", menu: Some(("Sơ đồ", "Map")), need: Role::Reader, build: page },
        View { path: "edit", menu: Some(("Sửa sơ đồ", "Edit the map")), need: Role::Operator, build: edit },
        View { path: "data", menu: None, need: Role::Reader, build: data },
        View { path: "live", menu: None, need: Role::Reader, build: live_state },
        View { path: "draft", menu: None, need: Role::Operator, build: draft },
        View { path: "versions", menu: None, need: Role::Reader, build: versions },
        View { path: "version", menu: None, need: Role::Reader, build: version },
        View { path: "picture", menu: None, need: Role::Reader, build: picture },
        View { path: "map.js", menu: None, need: Role::Reader, build: script },
        View { path: "plan.css", menu: None, need: Role::Reader, build: style },
    ],
    acts: &[
        Act { path: "draft-save", need: Role::Operator, run: draft_save },
        Act { path: "draft-drop", need: Role::Operator, run: draft_drop },
        Act { path: "publish", need: Role::Operator, run: publish },
        Act { path: "device-save", need: Role::Operator, run: device_save },
        Act { path: "device-remove", need: Role::Operator, run: device_remove },
        Act { path: "picture-add", need: Role::Operator, run: picture_add },
    ],
    ..Part::EMPTY
};

fn shell(title: String, mode: &str) -> Answer {
    let body = html!(
        "<link rel=\"stylesheet\" href=\"/plan/plan.css\"><div id=\"map\" data-mode=\"{}\" data-data=\"/plan/data\" data-live=\"/plan/live\"></div><script src=\"/plan/map.js\" defer></script>",
        mode
    );
    Answer::Page(Page { title, body, ..Page::default() })
}

fn page(v: &Visit) -> Result<Answer> {
    Ok(shell(say!(v, "Sơ đồ", "Map"), "view"))
}

fn edit(v: &Visit) -> Result<Answer> {
    Ok(shell(say!(v, "Sửa sơ đồ", "Edit the map"), "edit"))
}

fn file(name: &str, kind: &'static str, bytes: Vec<u8>) -> Answer {
    Answer::File { name: name.into(), kind, bytes }
}

fn script(_: &Visit) -> Result<Answer> {
    Ok(file("map.js", "text/javascript; charset=utf-8", include_bytes!("../static/map.js").to_vec()))
}

fn style(_: &Visit) -> Result<Answer> {
    Ok(file("plan.css", "text/css; charset=utf-8", include_bytes!("../static/plan.css").to_vec()))
}

/// A kept document, without the places of devices that are not there any more.
fn kept(text: &str, all: &[devices::Device]) -> Result<Value> {
    let mut doc = doc::parse(text)?;
    let there = devices::specs(all);
    doc.places.retain(|id, p| there.contains_key(id) && p.rack.as_ref().is_none_or(|r| there.contains_key(r)));
    Ok(json!(doc))
}

/// The newest plan and its number; before the first one the plan made from the sites and areas, number 0.
pub(crate) fn current(db: &base::rusqlite::Connection) -> Result<(i64, doc::Doc)> {
    let version = store::newest(db)?;
    Ok(match store::version_text(db, version)? {
        Some(text) => (version, doc::parse(&text)?),
        None => (0, store::first(&base::asset::Park::load(db)?)),
    })
}

fn data(v: &Visit) -> Result<Answer> {
    let all = devices::all(v.db)?;
    let (version, mut doc) = current(v.db)?;
    let there = devices::specs(&all);
    doc.places.retain(|id, p| there.contains_key(id) && p.rack.as_ref().is_none_or(|r| there.contains_key(r)));
    Ok(Answer::Json(json!({
        "version": version,
        "doc": doc,
        "devices": all,
        "types": types::TYPES,
        "may": {"edit": v.may(Role::Operator), "admin": v.may(Role::Admin)},
        "demo": v.demo == base::demo::Demo::Shown,
    })))
}

fn live_state(v: &Visit) -> Result<Answer> {
    Ok(Answer::Json(live::answer(v)?))
}

fn draft(v: &Visit) -> Result<Answer> {
    let found = match store::draft(v.db, &v.who.name)? {
        Some((at, base, text)) => json!({"at": at, "base": base, "doc": kept(&text, &devices::all(v.db)?)?}),
        None => Value::Null,
    };
    Ok(Answer::Json(json!({"draft": found})))
}

fn versions(v: &Visit) -> Result<Answer> {
    let all = v
        .db
        .prepare("SELECT id,at,who,note FROM plan_version ORDER BY id DESC")?
        .query_map([], |r| Ok(json!({"id": r.get::<_, i64>(0)?, "at": r.get::<_, i64>(1)?, "who": r.get::<_, String>(2)?, "note": r.get::<_, String>(3)?})))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Answer::Json(json!({"versions": all})))
}

fn version(v: &Visit) -> Result<Answer> {
    let Some(id) = v.id else { return Ok(Answer::Missing) };
    let found = v.db.query_row("SELECT at,who,note,doc FROM plan_version WHERE id=?1", [id], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))
    });
    let Some((at, who, note, text)) = found.optional()? else { return Ok(Answer::Missing) };
    let doc = kept(&text, &devices::all(v.db)?)?;
    Ok(Answer::Json(json!({"id": id, "at": at, "who": who, "note": note, "doc": doc})))
}

fn picture(v: &Visit) -> Result<Answer> {
    let Some((kind, bytes)) = store::picture(v.db, v.id.unwrap_or(-1))? else { return Ok(Answer::Missing) };
    let (kind, end) = match kind.as_str() {
        "image/png" => ("image/png", "png"),
        "image/jpeg" => ("image/jpeg", "jpg"),
        _ => ("image/webp", "webp"),
    };
    Ok(file(&format!("picture-{}.{end}", v.id.unwrap_or(0)), kind, bytes))
}

/// The version the editor started from. Nothing sent is not 0: it is unknown.
fn base_of(v: &Visit) -> Result<i64> {
    v.sent.get("base").parse().map_err(|_| refuse("Thiếu số bản gốc (base).", "The number of the version it started from (base) is missing."))
}

/// The document that was sent, checked against the devices there are now.
fn sent_doc(v: &Visit) -> Result<doc::Doc> {
    doc::check(doc::parse(v.sent.raw("doc"))?, &devices::specs(&devices::all(v.db)?))
}

fn draft_save(v: &Visit) -> Result<Done> {
    let (base, doc) = (base_of(v)?, sent_doc(v)?);
    store::draft_save(v.db, v.now, &v.who.name, base, &doc)?;
    Ok(Done::Json(json!({"saved": true, "at": v.now, "dropped": doc.dropped})))
}

fn draft_drop(v: &Visit) -> Result<Done> {
    store::draft_drop(v.db, &v.who.name)?;
    Ok(Done::Json(json!({"dropped": true})))
}

fn publish(v: &Visit) -> Result<Done> {
    let (base, doc) = (base_of(v)?, sent_doc(v)?);
    let version = store::publish(v.db, v.now, &v.who.name, base, &doc, v.sent.get("note"))?;
    Ok(Done::Json(json!({"version": version, "dropped": doc.dropped})))
}

fn device_save(v: &Visit) -> Result<Done> {
    let id = devices::save(v.db, v.now, &v.who.name, v.sent)?;
    Ok(Done::Json(json!({"id": id})))
}

fn device_remove(v: &Visit) -> Result<Done> {
    let id = v.sent.get("id");
    devices::remove(v.db, v.now, &v.who.name, id)?;
    Ok(Done::Json(json!({"removed": id})))
}

fn picture_add(v: &Visit) -> Result<Done> {
    let Some(bytes) = desk::bytes(v.sent.get("file")) else { return Err(refuse("Không đọc được ảnh.", "The picture cannot be read.")) };
    let id = store::picture_add(v.db, v.now, &v.who.name, &bytes)?;
    db::audit(v.db, v.now, &v.who.name, "plan.picture", &format!("picture:{id}"), &format!("{} bytes", bytes.len()))?;
    Ok(Done::Json(json!({"src": format!("{}{id}", doc::PICTURE)})))
}

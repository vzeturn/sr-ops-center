//! The two pages, the answers for their scripts, and the changes.

use crate::{cables, devices, doc, live, store, types};
use base::{
    Result, Value, db,
    desk::{self, Act, Answer, Done, Fact, Page, Part, View, Visit},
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
        View { path: "about", menu: None, need: Role::Reader, build: about },
        View { path: "picture", menu: None, need: Role::Reader, build: picture },
        View { path: "boot.js", menu: None, need: Role::Reader, build: boot },
        View { path: "view.js", menu: None, need: Role::Reader, build: view_script },
        View { path: "edit.js", menu: None, need: Role::Operator, build: edit_script },
        View { path: "plan.css", menu: None, need: Role::Reader, build: style },
        View { path: "editor.css", menu: None, need: Role::Operator, build: editor_style },
    ],
    acts: &[
        Act { path: "draft-save", need: Role::Operator, run: draft_save },
        Act { path: "draft-drop", need: Role::Operator, run: draft_drop },
        Act { path: "publish", need: Role::Operator, run: publish },
        Act { path: "device-save", need: Role::Operator, run: device_save },
        Act { path: "device-remove", need: Role::Operator, run: device_remove },
        Act { path: "picture-add", need: Role::Operator, run: picture_add },
    ],
    facts: Some(facts),
    ..Part::EMPTY
};

fn facts(v: &Visit) -> Result<Vec<Fact>> {
    let named: i64 =
        v.db.query_row("SELECT COUNT(*) FROM base_screen WHERE withdrawn IS NULL AND (pages='' OR ','||pages||',' LIKE '%,map-names,%')", [], |r| r.get(0))?;
    Ok(vec![Fact {
        goes_out: false,
        what: say!(v, "Tên thiết bị trên màn hình TV", "Names of devices on TV screens"),
        text: say!(
            v,
            "Số màn hình TV hiện trang \"Sơ đồ\" có tên thiết bị: {named}. Trang \"Sơ đồ không có tên thiết bị\" có thể chọn thay thế.",
            "TV screens that show the page \"Map\" with the names of devices: {named}. \"Map without the names of devices\" can be chosen instead."
        ),
    }])
}

fn shell(title: String, mode: &str, style: &str) -> Page {
    let body =
        html!("<link rel=\"stylesheet\" href=\"/plan/{}\"><div id=\"plan\" data-mode=\"{}\"></div><script src=\"/plan/boot.js\" defer></script>", style, mode);
    Page { title, body, ..Page::default() }
}

fn page(v: &Visit) -> Result<Answer> {
    Ok(Answer::Page(shell(say!(v, "Sơ đồ", "Map"), "view", "plan.css")))
}

fn edit(v: &Visit) -> Result<Answer> {
    Ok(Answer::Page(Page { alone: Some("ed-page"), ..shell(say!(v, "Sửa sơ đồ", "Edit the map"), "edit", "editor.css") }))
}

fn file(name: &str, kind: &'static str, bytes: Vec<u8>) -> Answer {
    Answer::File { name: name.into(), kind, bytes }
}

const SCRIPT: &str = "text/javascript; charset=utf-8";
const STYLE: &str = "text/css; charset=utf-8";

fn boot(_: &Visit) -> Result<Answer> {
    Ok(file("boot.js", SCRIPT, include_bytes!("../static/boot.js").to_vec()))
}

fn view_script(_: &Visit) -> Result<Answer> {
    let all = concat!(
        include_str!("../static/plan.js"),
        include_str!("../static/model.js"),
        include_str!("../static/map.js"),
        include_str!("../static/ui.js"),
        include_str!("../static/view.js")
    );
    Ok(file("view.js", SCRIPT, all.into()))
}

fn edit_script(_: &Visit) -> Result<Answer> {
    let all = concat!(
        include_str!("../static/plan.js"),
        include_str!("../static/edit-html.js"),
        include_str!("../static/editor.js"),
        include_str!("../static/sync.js"),
        include_str!("../static/editor-draw.js"),
        include_str!("../static/editor-tools.js"),
        include_str!("../static/editor-panel.js"),
        include_str!("../static/editor-rack.js"),
        include_str!("../static/devices.js"),
        include_str!("../static/edit-start.js")
    );
    Ok(file("edit.js", SCRIPT, all.into()))
}

fn style(_: &Visit) -> Result<Answer> {
    Ok(file("plan.css", STYLE, include_bytes!("../static/plan.css").to_vec()))
}

fn editor_style(_: &Visit) -> Result<Answer> {
    Ok(file("editor.css", STYLE, include_bytes!("../static/editor.css").to_vec()))
}

/// A kept document, without the places of devices that are not there any more.
fn kept(text: &str, all: &[devices::Device]) -> Result<Value> {
    let mut doc = doc::parse(text)?;
    let there = devices::specs(all);
    doc.places.retain(|id, p| there.contains_key(id) && p.rack.as_ref().is_none_or(|r| there.contains_key(r)));
    Ok(json!(doc))
}

/// The newest plan and its number; before the first one the plan made from the sites and areas, number 0.
/// The published plan and its version; before the first one, what the list of devices says.
pub fn current(db: &base::rusqlite::Connection) -> Result<(i64, doc::Doc)> {
    let version = store::newest(db)?;
    Ok(match store::version_text(db, version)? {
        Some(text) => (version, doc::parse(&text)?),
        None => (0, store::first(&base::asset::Park::load(db)?)),
    })
}

/// The newest plan without the places of devices that are gone, and the devices.
pub(crate) fn shown(db: &base::rusqlite::Connection) -> Result<(i64, doc::Doc, Vec<devices::Device>)> {
    let all = devices::all(db)?;
    let (version, mut doc) = current(db)?;
    let there = devices::specs(&all);
    doc.places.retain(|id, p| there.contains_key(id) && p.rack.as_ref().is_none_or(|r| there.contains_key(r)));
    Ok((version, doc, all))
}

fn data(v: &Visit) -> Result<Answer> {
    let (version, doc, all) = shown(v.db)?;
    let told = if v.modules.iter().any(|m| m.id == "connect") { connect::cables(v.db)? } else { Vec::new() };
    let cables = cables::links(&all, &told);
    Ok(Answer::Json(json!({
        "hints": cables::hints(&all, &cables),
        "cables": cables,
        "version": version,
        "doc": doc,
        "devices": all,
        "types": types::TYPES,
        "may": {"edit": v.may(Role::Operator), "admin": v.may(Role::Admin)},
        "demo": v.demo == base::demo::Demo::Shown,
    })))
}

fn live_state(v: &Visit) -> Result<Answer> {
    Ok(Answer::Json(live::answer(v, &|id| v.modules.iter().any(|m| m.id == id))?))
}

fn draft(v: &Visit) -> Result<Answer> {
    let found = match store::draft(v.db, &v.who.name)? {
        Some((at, base, rev, text)) => json!({"at": at, "base": base, "rev": rev, "doc": kept(&text, &devices::all(v.db)?)?}),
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

/// What plain answers tell about a device, what else is read from it, and what an account would add.
fn about(v: &Visit) -> Result<Answer> {
    let Some(id) = v.id else { return Ok(Answer::Missing) };
    let key = format!("a{id}");
    let Some(device) = devices::all(v.db)?.into_iter().find(|d| d.id == key) else { return Ok(Answer::Missing) };
    let module = |id: &str| v.modules.iter().find(|m| m.id == id);
    let signals = match module("monitor") {
        Some(_) => {
            let s = monitor::signals(v, id)?;
            json!({
                "hours": s.hours.iter().map(|h| json!([h.sent, h.lost, h.ms])).collect::<Vec<_>>(),
                "usual": s.usual_ms, "day": s.day, "week": s.week, "last": s.last,
                "with": s.with.iter().map(|(id, times)| json!([format!("a{id}"), times])).collect::<Vec<_>>(),
            })
        }
        None => Value::Null,
    };
    let reads = match module("connect").and_then(|m| m.desk.as_ref()?.about) {
        Some(about) => about(v, id)?,
        None => Vec::new(),
    };
    let reads: Vec<Value> = reads.into_iter().map(|l| json!({"by": l.kind, "text": l.text, "sub": l.sub, "link": l.link})).collect();
    let bare = module("connect").is_some() && reads.is_empty();
    Ok(Answer::Json(json!({"signals": signals, "reads": reads, "bare": bare, "more": types::more(&device.r#type)})))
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
    let from = store::From { tab: v.sent.get("tab"), rev: v.sent.get("rev").parse().unwrap_or(0) };
    let rev = store::draft_save(v.db, v.now, &v.who.name, &from, base, &doc)?;
    // The page saves after every stroke: the log tells only that a draft was begun.
    if rev == 1 {
        db::audit(v.db, v.now, &v.who.name, "plan.draft", "plan:draft", &format!("from version {base}"))?;
    }
    Ok(Done::Json(json!({"saved": true, "rev": rev, "at": v.now, "dropped": doc.dropped})))
}

fn draft_drop(v: &Visit) -> Result<Done> {
    if store::draft_drop(v.db, &v.who.name)? {
        db::audit(v.db, v.now, &v.who.name, "plan.draft.drop", "plan:draft", "")?;
    }
    Ok(Done::Json(json!({"dropped": true})))
}

fn publish(v: &Visit) -> Result<Done> {
    let (base, doc) = (base_of(v)?, sent_doc(v)?);
    let version = store::publish(v.db, v.now, &v.who.name, base, &doc, v.sent.get("note"))?;
    Ok(Done::Json(json!({"version": version, "dropped": doc.dropped})))
}

fn device_save(v: &Visit) -> Result<Done> {
    let id = devices::save(v.db, v.now, &v.who.name, v.sent)?;
    Ok(Done::Json(json!({"id": id, "device": devices::one(v.db, &id)?})))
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

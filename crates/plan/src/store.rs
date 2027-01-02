//! What is kept of plans: published versions, a draft per person, floor pictures.

use crate::doc::{Building, Doc, Floor, PICTURE, Room};
use base::{
    DAY, Result,
    asset::Park,
    db, json, refuse,
    rusqlite::{Connection, OptionalExtension, params},
};
use std::collections::{BTreeMap, HashSet};

/// Published versions that are kept.
pub const KEPT: i64 = 50;
pub const PICTURE_BYTES: usize = 4 << 20;
pub const PICTURES: i64 = 60;

/// The newest version, 0 before the first.
pub fn newest(db: &Connection) -> Result<i64> {
    Ok(db.query_row("SELECT COALESCE(MAX(id),0) FROM plan_version", [], |r| r.get(0))?)
}

pub fn version_text(db: &Connection, id: i64) -> Result<Option<String>> {
    Ok(db.query_row("SELECT doc FROM plan_version WHERE id=?1", [id], |r| r.get(0)).optional()?)
}

/// Every picture the document names has to be one of this module.
pub fn known_pictures(db: &Connection, doc: &Doc) -> Result<()> {
    let mut there = db.prepare_cached("SELECT 1 FROM plan_picture WHERE id=?1")?;
    for f in doc.buildings.iter().flat_map(|b| &b.floors) {
        let Some(p) = &f.picture else { continue };
        let id: i64 = p.src.strip_prefix(PICTURE).and_then(|n| n.parse().ok()).unwrap_or(0);
        if !there.exists([id])? {
            return Err(refuse(
                format!("Ảnh của tầng \"{}\" không còn nữa. Hãy tải lên lại.", f.name),
                format!("The picture of floor \"{}\" is not there any more. Upload it again.", f.name),
            ));
        }
    }
    Ok(())
}

/// A new version from `doc`, which was checked. Run inside one transaction.
pub fn publish(db: &Connection, now: i64, who: &str, base: i64, doc: &Doc, note: &str) -> Result<i64> {
    let newest = newest(db)?;
    if base != newest {
        return Err(refuse(format!("Trong lúc đó đã có người đăng bản {newest}."), format!("Somebody published version {newest} meanwhile.")));
    }
    if note.chars().count() > 200 || note.chars().any(char::is_control) {
        return Err(refuse("Ghi chú dài quá 200 ký tự hoặc có ký tự lạ.", "The note is longer than 200 characters or has strange ones."));
    }
    known_pictures(db, doc)?;
    db.execute("INSERT INTO plan_version(at,who,note,doc) VALUES(?1,?2,?3,?4)", params![now, who, note, json!(doc).to_string()])?;
    let id = db.last_insert_rowid();
    db.execute("DELETE FROM plan_version WHERE id NOT IN (SELECT id FROM plan_version ORDER BY id DESC LIMIT ?1)", [KEPT])?;
    db.execute("DELETE FROM plan_draft WHERE who=?1", [who])?;
    let floors: usize = doc.buildings.iter().map(|b| b.floors.len()).sum();
    let detail = format!("version {id}; buildings {}, floors {floors}, places {}, dropped {}", doc.buildings.len(), doc.places.len(), doc.dropped);
    db::audit(db, now, who, "plan.publish", &format!("plan:{id}"), &detail)?;
    Ok(id)
}

/// Where a save comes from: the page's own mark and the number of the draft it read last.
pub struct From<'a> {
    pub tab: &'a str,
    pub rev: i64,
}

/// A page may save over its own draft, or over the one it has read; not over newer work of another tab.
pub fn draft_save(db: &Connection, now: i64, who: &str, from: &From, base: i64, doc: &Doc) -> Result<i64> {
    known_pictures(db, doc)?;
    let there: Option<(i64, String)> = db.query_row("SELECT rev,tab FROM plan_draft WHERE who=?1", [who], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let rev = match there {
        Some((rev, tab)) if rev != from.rev && tab != from.tab => {
            return Err(refuse(
                "Bản nháp này vừa được sửa ở một tab khác. Hãy tải lại trang để vẽ tiếp từ bản mới hơn.",
                "This draft was changed in another tab. Nothing of this page is saved over it.",
            ));
        }
        Some((rev, _)) => rev + 1,
        None => 1,
    };
    db.execute(
        "INSERT INTO plan_draft(who,at,base,rev,tab,doc) VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(who) DO UPDATE SET at=excluded.at,base=excluded.base,rev=excluded.rev,tab=excluded.tab,doc=excluded.doc",
        params![who, now, base, rev, from.tab, json!(doc).to_string()],
    )?;
    Ok(rev)
}

pub fn draft(db: &Connection, who: &str) -> Result<Option<(i64, i64, i64, String)>> {
    Ok(db.query_row("SELECT at,base,rev,doc FROM plan_draft WHERE who=?1", [who], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).optional()?)
}

/// Whether there was one.
pub fn draft_drop(db: &Connection, who: &str) -> Result<bool> {
    Ok(db.execute("DELETE FROM plan_draft WHERE who=?1", [who])? > 0)
}

/// The content type by the first bytes. SVG can carry scripts and is none of them.
pub fn picture_kind(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.len() > 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

pub fn picture_add(db: &Connection, now: i64, who: &str, bytes: &[u8]) -> Result<i64> {
    if bytes.len() > PICTURE_BYTES {
        return Err(refuse("Ảnh lớn hơn 4 MB.", "The picture is larger than 4 MB."));
    }
    let Some(kind) = picture_kind(bytes) else {
        return Err(refuse("Chỉ nhận ảnh PNG, JPEG hoặc WebP.", "Only PNG, JPEG and WebP pictures are taken."));
    };
    tidy(db, now)?;
    let have: i64 = db.query_row("SELECT COUNT(*) FROM plan_picture", [], |r| r.get(0))?;
    if have >= PICTURES {
        return Err(refuse("Đã có 60 ảnh đang dùng.", "There are 60 pictures in use already."));
    }
    db.execute("INSERT INTO plan_picture(at,who,kind,bytes) VALUES(?1,?2,?3,?4)", params![now, who, kind, bytes])?;
    Ok(db.last_insert_rowid())
}

pub fn picture(db: &Connection, id: i64) -> Result<Option<(String, Vec<u8>)>> {
    Ok(db.query_row("SELECT kind,bytes FROM plan_picture WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
}

/// Takes out pictures that no version and no draft names. A new one has a day to get into a plan.
pub fn tidy(db: &Connection, now: i64) -> Result<()> {
    let mut used = HashSet::new();
    let mut all = db.prepare("SELECT doc FROM plan_version UNION ALL SELECT doc FROM plan_draft")?;
    let mut rows = all.query([])?;
    while let Some(row) = rows.next()? {
        let text: String = row.get(0)?;
        for part in text.split(PICTURE).skip(1) {
            used.insert(part.chars().take_while(char::is_ascii_digit).collect::<String>());
        }
    }
    let old = db.prepare("SELECT id FROM plan_picture WHERE at<=?1")?.query_map([now - DAY], |r| r.get(0))?.collect::<Result<Vec<i64>, _>>()?;
    for id in old {
        if !used.contains(&id.to_string()) {
            db.execute("DELETE FROM plan_picture WHERE id=?1", [id])?;
        }
    }
    Ok(())
}

fn short(name: &str, otherwise: &str) -> String {
    let clean: String = name.chars().filter(|c| !c.is_control()).take(80).collect();
    let clean = clean.trim();
    if clean.is_empty() { otherwise.into() } else { clean.into() }
}

/// The plan before anybody drew one: a building for each site, a room for each area, nothing placed. It is not kept.
pub fn first(park: &Park) -> Doc {
    let buildings = park
        .sites
        .iter()
        .take(40)
        .enumerate()
        .map(|(i, site)| {
            let zones: Vec<_> = park.zones.iter().filter(|z| z.site == site.id).take(400).collect();
            let cols = (zones.len() as f64).sqrt().ceil().max(1.0) as usize;
            let rows = zones.len().div_ceil(cols).max(1);
            let (w, d) = (60.0 / cols as f64, 40.0 / rows as f64);
            let rooms = zones
                .iter()
                .enumerate()
                .map(|(n, z)| {
                    let (x, y) = ((n % cols) as f64 * w, (n / cols) as f64 * d);
                    Room { id: format!("r{}", z.id), name: short(&z.name, "Room"), kind: "other".into(), x, y, w, d, pts: None }
                })
                .collect();
            let floor = Floor { id: format!("f{}", site.id), name: "Floor 1".into(), short: "F1".into(), level: 1, picture: None, rooms, things: Vec::new() };
            let name = short(&site.name, "Building");
            Building {
                id: format!("b{}", site.id),
                short: name.clone(),
                name,
                x: i as f64 * 75.0,
                y: 0.0,
                w: 60.0,
                d: 40.0,
                outline: None,
                floors: vec![floor],
            }
        })
        .collect();
    Doc { v: 1, name: "Plan".into(), buildings, places: BTreeMap::new(), dropped: 0 }
}

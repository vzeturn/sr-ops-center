//! Troubles that devices themselves tell of: out of toner, on battery, a disk that is full, no Internet. What is bad
//! becomes a fault like any other, one for each device and not one for each word, so that it reaches the incidents, the
//! alerts and the map. What only needs a look stays on the pages and is yellow on the map.

use crate::{
    EVERY, OLD,
    make::{By, State, kind},
};
use base::{
    MINUTE, Result, Value,
    asset::{Park, Way, way},
    db, json,
    rusqlite::{Connection, OptionalExtension, params},
    serde_json,
};
use std::collections::{BTreeMap, HashMap, HashSet};

pub(crate) const TABLE: &str = "
CREATE TABLE connect_worry(
  id INTEGER PRIMARY KEY AUTOINCREMENT, link INTEGER NOT NULL, key TEXT NOT NULL, began INTEGER NOT NULL, fault TEXT, UNIQUE(link,key)) STRICT;
";

/// What people were told about an open fault, as `{kind: `TOLD`}`, and what is new, with the time it was first seen.
/// What was told and went away has the time it was first missed, below zero.
/// NULL: the fault was opened before this was kept.
pub(crate) const KINDS: &str = "ALTER TABLE connect_worry ADD COLUMN kinds TEXT;";
const TOLD: i64 = 0;

/// The devices of one controller that are gone, all in one.
const GONE: &str = "gone:";
/// These do not wait for a second reading.
const AT_ONCE: [&str; 8] = ["smoke", "gas", "carbon_monoxide", "water", "on_battery", "wan_down", "bypass", "overload"];
/// Many people notice these, or something is in danger.
const MAJOR: [&str; 8] = ["smoke", "gas", "carbon_monoxide", "water", "on_battery", "wan_down", DISKS, MANY];
/// What was told and was gone that long, two readings one after the other, is new when it comes back. Less is flapping.
const AWAY: i64 = 2 * EVERY - MINUTE;
/// More than one disk of a device has failed: the next one may take the data with it.
const DISKS: &str = "disks";
/// So many devices of one controller are gone: a whole floor or building notices it.
const MANY: &str = "many";
const SO_MANY: usize = 5;
/// What a controller misses. A sensor that says nothing for a while is no trouble.
const MISSED: [&str; 10] = ["gateway", "controller", "switch", "ap", "router", "camera", "printer", "ups", "storage", "server"];

/// One note of a device, in both languages.
pub(crate) fn words(n: &Value) -> (String, String) {
    macro_rules! both {
        ($vi:literal, $en:literal) => {
            (format!($vi), format!($en))
        };
    }
    let (name, left) = (n["name"].as_str().unwrap_or(""), n["n"].as_i64());
    let n_or = left.unwrap_or(0);
    match n["what"].as_str().unwrap_or("") {
        "wan_down" => both!("{name}: mất Internet", "{name}: no Internet"),
        "port_error" => both!("Cổng {name} có lỗi", "Port {name} has errors"),
        "alerting" => both!("Hãng báo cần xem", "The maker says to look at it"),
        "said" => (name.to_string(), name.to_string()),
        "part" if n["bad"] == true => both!("{name} có lỗi", "{name} has a fault"),
        "part" => both!("{name} cần xem", "{name} needs a look"),
        "battery_old" => both!("Pin cần thay", "The battery needs to be replaced"),
        "battery_test" => both!("Tự kiểm tra pin không đạt", "The self-test of the battery failed"),
        "water" => both!("Có nước", "Water found"),
        "smoke" => both!("Có khói", "Smoke"),
        "gas" => both!("Có khí gas", "Gas"),
        "carbon_monoxide" => both!("Có khí CO", "Carbon monoxide"),
        "unsafe" => both!("Báo không an toàn", "Says it is not safe"),
        "problem" => both!("Thiết bị báo có vấn đề", "The device says it has a problem"),
        "tamper" => both!("Có người tháo hoặc mở thiết bị", "Somebody opened or moved the device"),
        "jam" => both!("Khóa bị kẹt", "The lock is jammed"),
        "supply_low" => both!("{name} còn {n_or} %", "{name} {n_or} % left"),
        "box_full" => both!("{name} sắp đầy", "{name} nearly full"),
        "volume_full" => both!("{name} đã dùng {n_or} %", "{name} {n_or} % used"),
        "on_battery" if left.is_some() => both!("Đang chạy bằng pin, còn {n_or} phút", "On battery, {n_or} min left"),
        "on_battery" => both!("Đang chạy bằng pin", "On battery"),
        "battery_low" => both!("Pin yếu", "Battery low"),
        "overload" => both!("Tải {n_or} %", "Load {n_or} %"),
        "bypass" => both!("Không được pin bảo vệ", "Not protected by the battery"),
        "no_paper" => both!("Hết giấy", "Out of paper"),
        "low_toner" => both!("Sắp hết mực", "Toner low"),
        "no_toner" => both!("Hết mực", "Out of toner"),
        "door_open" => both!("Nắp đang mở", "Cover open"),
        "jammed" => both!("Kẹt giấy", "Paper jam"),
        "offline" => both!("Máy in đang offline", "Printer offline"),
        "service" => both!("Cần kỹ thuật kiểm tra", "Needs service"),
        "no_tray" => both!("Thiếu khay giấy", "Paper tray missing"),
        "no_output_tray" => both!("Thiếu khay ra", "Output tray missing"),
        "no_supply" => both!("Thiếu hộp mực hoặc trống", "Toner or drum missing"),
        "output_full" => both!("Khay ra đầy", "Output tray full"),
        "maintenance" => both!("Quá hạn bảo trì", "Maintenance overdue"),
        other => (other.to_string(), other.to_string()),
    }
}

/// What to do first.
fn advice(what: &str) -> [&'static str; 2] {
    match what {
        "no_toner" | "low_toner" | "no_supply" | "supply_low" => {
            ["Thay hộp mực hoặc trống mới rồi in thử một trang.", "Fit the new toner or drum, then print a test page."]
        }
        "box_full" => ["Thay hộp mực thải.", "Replace the waste toner box."],
        "no_paper" | "no_tray" => ["Nạp giấy và đẩy khay vào hết.", "Fill in paper and push the tray in fully."],
        "output_full" | "no_output_tray" => ["Lấy giấy ở khay ra.", "Take the paper out of the output tray."],
        "door_open" => ["Đóng hết các nắp của máy.", "Close all covers of the printer."],
        "jammed" => ["Lấy giấy kẹt ra theo hình trên màn hình của máy, rồi đóng nắp.", "Take out the jammed paper as the display shows, then close the cover."],
        "offline" => ["Xem màn hình của máy và bấm Online.", "Look at the display of the printer and press Online."],
        "service" | "maintenance" => ["Ghi lại mã trên màn hình của máy và gọi kỹ thuật.", "Write down the code on the display and call the service."],
        "volume_full" => [
            "Xem thư mục nào vừa lớn lên, xóa hoặc dời tệp cũ, hoặc tăng dung lượng.",
            "See which folder grew, delete or move old files, or make the volume larger.",
        ],
        "on_battery" => [
            "Kiểm tra điện của phòng. Nếu chưa có điện lại, tắt các máy chủ trước khi hết pin.",
            "Check the power of the room. If it does not come back, shut down the servers before the battery is empty.",
        ],
        "battery_low" => [
            "Tắt có thứ tự các máy dùng UPS này, rồi kiểm tra điện và pin.",
            "Shut down what this UPS feeds in the right order, then check the power and the battery.",
        ],
        "battery_old" | "battery_test" => ["Đặt pin mới và thay trước lần mất điện tới.", "Order a battery and replace it before the next power cut."],
        "overload" => ["Chuyển bớt thiết bị sang nguồn khác.", "Move some devices to another supply."],
        "bypass" => [
            "Xem màn hình của UPS: lúc này mất điện là máy tắt ngay. Gọi kỹ thuật nếu nó không tự trở lại.",
            "Look at the display of the UPS: a power cut now switches everything off. Call the service if it does not go back by itself.",
        ],
        "wan_down" => {
            ["Xem modem của nhà mạng, khởi động lại một lần, rồi gọi nhà mạng.", "Look at the modem of the provider, restart it once, then call the provider."]
        }
        "smoke" | "gas" | "carbon_monoxide" => [
            "Cho người đến xem ngay. Nếu có cháy, đưa mọi người ra ngoài và gọi cứu hỏa.",
            "Send somebody there now. If there is a fire, get people out and call the fire brigade.",
        ],
        "water" => [
            "Cho người đến xem ngay, khóa nước và ngắt điện những gì đứng trong nước.",
            "Send somebody there now, close the water and cut the power of what stands in it.",
        ],
        "tamper" => ["Đến xem ai đã mở hoặc dời thiết bị.", "Go and see who opened or moved the device."],
        "jam" => ["Đến xem cửa có đóng khít không và vặn khóa bằng tay.", "See whether the door closes well and turn the lock by hand."],
        "part" => [
            "Mở trang của thiết bị để biết bộ phận nào hỏng, thay trước khi bộ phận thứ hai hỏng.",
            "Open the page of the device to see which part failed, and replace it before a second one fails.",
        ],
        "gone" => [
            "Xem điện và dây của các thiết bị này, rồi switch ở phía trước.",
            "Check the power and the cable of these devices, then the switch in front of them.",
        ],
        _ => ["Mở trang của thiết bị để xem nó báo gì.", "Open the page of the device and see what it says."],
    }
}

struct Bad {
    key: String,
    place: String,
    what: [String; 2],
    first: [&'static str; 2],
    assets: Vec<i64>,
    count: usize,
    urgent: bool,
    major: bool,
    /// What a device says is wrong with it, or the devices of a controller that are gone.
    kinds: Vec<Kind>,
}

/// One trouble of a device. Numbers that change, such as the minutes left, do not make it another one.
struct Kind {
    key: String,
    what: String,
    disk: bool,
    /// None: it only weighs, and other kinds say it.
    words: Option<(String, String)>,
}

impl Kind {
    fn urgent(&self) -> bool {
        AT_ONCE.contains(&self.what.as_str())
    }
    fn major(&self) -> bool {
        MAJOR.contains(&self.what.as_str())
    }
    /// Is told again when it was gone and comes back: the next power loss, the next failure of a disk, a device that is lost again.
    fn again(&self) -> bool {
        self.major() || self.disk || self.what == "gone"
    }
}

fn kinds(notes: &[&Value]) -> Vec<Kind> {
    let text = |n: &Value, key: &str| n[key].as_str().unwrap_or("").to_string();
    let mut all: Vec<Kind> = notes
        .iter()
        .map(|n| Kind { key: format!("{}:{}", text(n, "what"), text(n, "name")), what: text(n, "what"), disk: n["part"] == "disk", words: Some(words(n)) })
        .collect();
    if notes.iter().filter(|n| n["part"] == "disk").count() > 1 {
        all.push(Kind { key: DISKS.into(), what: DISKS.into(), disk: true, words: None });
    }
    all
}

/// What is said about a device and what to do first: what is new stands in front, and of that what is major.
fn tell(place: &str, all: &[Kind], new: impl Fn(&Kind) -> bool) -> ([String; 2], [&'static str; 2]) {
    let mut all: Vec<(&Kind, &(String, String))> = all.iter().filter_map(|k| Some((k, k.words.as_ref()?))).collect();
    all.sort_by_key(|(k, _)| (!new(k), !k.major()));
    if all.first().is_some_and(|(k, _)| k.what == "gone") {
        let (n, mut names) = (all.len(), all.iter().take(3).map(|(_, w)| w.0.as_str()).collect::<Vec<_>>().join(", "));
        if n > 3 {
            names.push_str(", …");
        }
        let what = match n {
            1 => [format!("{names} mất kết nối với {place}"), format!("{names} is offline at {place}")],
            _ => [format!("{n} thiết bị mất kết nối với {place}: {names}"), format!("{n} devices are offline at {place}: {names}")],
        };
        return (what, advice("gone"));
    }
    let said = |of: fn(&(String, String)) -> &str| format!("{place}: {}", all.iter().map(|(_, w)| of(w)).collect::<Vec<_>>().join(", "));
    ([said(|w| &w.0), said(|w| &w.1)], advice(all.first().map_or("", |(k, _)| &k.what)))
}

fn host(address: &str) -> Option<&str> {
    Some(match way(address)? {
        Way::Ping(h) | Way::Port { host: h, .. } | Way::Web { host: h, .. } => h,
    })
}

/// By the address: the devices of the list, and whether one is left alone now.
fn listed(park: &Park, now: i64) -> HashMap<&str, (Vec<i64>, bool)> {
    let mut all: HashMap<&str, (Vec<i64>, bool)> = HashMap::new();
    for a in &park.assets {
        if let Some(h) = host(&a.address) {
            let one = all.entry(h).or_default();
            one.0.push(a.id);
            one.1 |= a.in_maintenance(now);
        }
    }
    all
}

fn bad_notes(detail: &Value) -> Vec<&Value> {
    detail["notes"].as_array().map(|all| all.iter().filter(|n| n["bad"] == true).collect()).unwrap_or_default()
}

/// Opens and ends the faults of one connection after it was read.
pub(crate) fn follow(db: &Connection, now: i64, link: i64) -> Result<()> {
    let (name, by): (String, String) = db.query_row("SELECT name,kind FROM connect_link WHERE id=?1", [link], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let snmp = kind(&by).is_some_and(|k| k.by == By::Snmp);
    let park = Park::load(db)?;
    let listed = listed(&park, now);
    let (mut bad, mut gone, mut unsure) = (Vec::new(), Vec::new(), HashSet::new());
    let mut query = db.prepare_cached("SELECT key,name,kind,address,state,detail,detailed FROM connect_thing WHERE link=?1 ORDER BY name")?;
    let mut rows = query.query([link])?;
    while let Some(r) = rows.next()? {
        let (key, thing, sort, address, state): (String, String, String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?);
        let detail: Value = r.get::<_, Option<String>>(5)?.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let fresh = r.get::<_, Option<i64>>(6)?.is_some_and(|at| now - at <= OLD);
        let (assets, rests) = listed.get(address.as_str()).cloned().unwrap_or_default();
        match State::of(&state) {
            _ if rests => {
                unsure.insert(key);
            }
            State::On if fresh => {
                let kinds = kinds(&bad_notes(&detail));
                if kinds.is_empty() {
                    continue;
                }
                let (what, first) = tell(&thing, &kinds, |_| true);
                bad.push(Bad {
                    what,
                    first,
                    count: assets.len(),
                    assets,
                    urgent: kinds.iter().any(Kind::urgent),
                    major: kinds.iter().any(Kind::major),
                    place: thing,
                    key,
                    kinds,
                });
            }
            // A device of the list is asked by the pings, and they tell it.
            State::Off if assets.is_empty() && MISSED.contains(&sort.as_str()) && (!snmp || detail["hangs"] == true) => {
                gone.push(Kind { key: format!("{GONE}{key}"), what: "gone".into(), disk: false, words: Some((thing.clone(), thing)) });
                unsure.insert(key);
            }
            // What it said last stays true until it says something else.
            _ => {
                unsure.insert(key);
            }
        }
    }
    if !gone.is_empty() {
        let (count, major) = (gone.len(), gone.len() >= SO_MANY);
        if major {
            gone.push(Kind { key: MANY.into(), what: MANY.into(), disk: false, words: None });
        }
        let (what, first) = tell(&name, &gone, |_| true);
        bad.push(Bad { key: GONE.into(), place: name, what, first, assets: vec![], count, urgent: false, major, kinds: gone });
    }
    let now_bad: HashSet<&str> = bad.iter().map(|b| b.key.as_str()).collect();
    for (id, key, fault) in known(db, link)? {
        if !now_bad.contains(key.as_str()) && !unsure.contains(&key) {
            end(db, now, id, fault, true)?;
        }
    }
    for b in &bad {
        db.execute("INSERT OR IGNORE INTO connect_worry(link,key,began) VALUES(?1,?2,?3)", params![link, b.key, now])?;
        let (id, began, fault, had): (i64, i64, Option<String>, Option<String>) =
            db.query_row("SELECT id,began,fault,kinds FROM connect_worry WHERE link=?1 AND key=?2", params![link, b.key], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?;
        if let Some(fault) = fault {
            more(db, now, id, &fault, had.as_deref(), b)?;
            continue;
        }
        // A cover that is open for a moment calls nobody.
        if !(b.urgent || now - began >= EVERY - MINUTE) {
            continue;
        }
        let reference = format!("device:{id}:{now}");
        let data = json!({
            "began": began, "place": b.place, "major": b.major, "everything": false, "devices": b.count, "assets": b.assets, "what": b.what, "first": b.first,
        });
        db::event(db, now, "fault.began", &reference, &data)?;
        let told: BTreeMap<&str, i64> = b.kinds.iter().map(|k| (k.key.as_str(), TOLD)).collect();
        db.execute("UPDATE connect_worry SET fault=?2,kinds=?3 WHERE id=?1", params![id, reference, serde_json::to_string(&told)?])?;
    }
    Ok(())
}

/// A device whose fault is open says something new: people are told again, once for each kind. What is
/// major, or a disk, is told once more when it was away for a while and comes back.
fn more(db: &Connection, now: i64, id: i64, fault: &str, had: Option<&str>, b: &Bad) -> Result<()> {
    let mut all: BTreeMap<String, i64> = match had.and_then(|text| serde_json::from_str::<BTreeMap<_, _>>(text).ok()).filter(|all| !all.is_empty()) {
        Some(all) => all,
        // What was told is not known, only whether it was major. If not, what is major now is new.
        None => {
            let major = "SELECT 1 FROM base_event WHERE ref=?1 AND kind IN ('fault.began','fault.major') AND json_extract(data,'$.major')";
            let major = db.query_row(major, [fault], |_| Ok(())).optional()?.is_some();
            b.kinds.iter().filter(|k| major || !k.major()).map(|k| (k.key.clone(), TOLD)).collect()
        }
    };
    all.retain(|key, seen| {
        match b.kinds.iter().find(|k| k.key == *key) {
            // What went away before anybody was told starts anew.
            None if *seen > TOLD => return false,
            None if *seen == TOLD => *seen = -now,
            Some(k) if *seen < TOLD => {
                if k.again() && now + *seen >= AWAY {
                    return false;
                }
                *seen = TOLD;
            }
            _ => {}
        }
        true
    });
    for k in &b.kinds {
        all.entry(k.key.clone()).or_insert(now);
    }
    // As at the beginning: only what is urgent does not wait for the next reading.
    let due = b.kinds.iter().any(|k| all[&k.key] != TOLD && (k.urgent() || now - all[&k.key] >= EVERY - MINUTE));
    if due {
        let (what, first) = tell(&b.place, &b.kinds, |k| all[&k.key] != TOLD);
        // One event, so that it is one message.
        let kind = if b.major { "fault.major" } else { "fault.more" };
        db::event(db, now, kind, fault, &json!({"place": b.place, "major": b.major, "everything": false, "assets": b.assets, "what": what, "first": first}))?;
        // The message names all that is wrong now.
        for k in &b.kinds {
            all.insert(k.key.clone(), TOLD);
        }
    }
    let all = serde_json::to_string(&all)?;
    if had != Some(all.as_str()) {
        db.execute("UPDATE connect_worry SET kinds=?2 WHERE id=?1", params![id, all])?;
    }
    Ok(())
}

fn known(db: &Connection, link: i64) -> Result<Vec<(i64, String, Option<String>)>> {
    Ok(db
        .prepare_cached("SELECT id,key,fault FROM connect_worry WHERE link=?1")?
        .query_map([link], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<std::result::Result<_, _>>()?)
}

fn end(db: &Connection, now: i64, id: i64, fault: Option<String>, back: bool) -> Result<()> {
    if let Some(fault) = fault {
        db::event(db, now, "fault.ended", &fault, &json!({"ended": now, "back": i64::from(back), "aside": i64::from(!back)}))?;
    }
    db.execute("DELETE FROM connect_worry WHERE id=?1", [id])?;
    Ok(())
}

/// The connection is switched off or removed: nobody looks any more, so nothing stays open for ever.
pub(crate) fn forget(db: &Connection, now: i64, link: i64) -> Result<()> {
    for (id, _, fault) in known(db, link)? {
        end(db, now, id, fault, false)?;
    }
    Ok(())
}

/// The devices of the list that say by themselves that they need a look.
pub fn needs_a_look(db: &Connection, now: i64) -> Result<Vec<i64>> {
    let park = Park::load(db)?;
    let listed = listed(&park, now);
    let mut query = db.prepare_cached(
        "SELECT t.address,t.detail FROM connect_thing t JOIN connect_link l ON l.id=t.link
         WHERE l.active AND t.state='on' AND t.detailed>=?1 AND t.address<>'' AND t.detail LIKE '%\"notes\":[{%'",
    )?;
    let mut rows = query.query([now - OLD])?;
    let mut all = Vec::new();
    while let Some(r) = rows.next()? {
        if let Some((assets, false)) = listed.get(r.get::<_, String>(0)?.as_str()) {
            all.extend(assets);
        }
    }
    Ok(all)
}

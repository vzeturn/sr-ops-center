//! What everybody sees of the devices: the two lists, one device, and where else they are found.

use crate::{
    OLD,
    make::{By, State, kind},
};
use base::{
    Result, Value, asset,
    desk::{Answer, Hit, Line, Look, Mark, Page, Visit, card, link, link_button, moment, plain, row, table, two},
    html::Html,
    rusqlite::{self, OptionalExtension},
    say, serde_json, text,
    user::Role,
};

/// So many devices stand one by one on the overview.
pub(super) const LISTED: usize = 10;

pub(super) fn by(id: &str) -> By {
    kind(id).map_or(By::Https, |k| k.by)
}

pub(super) fn each<P: rusqlite::Params>(v: &Visit, which: &str, with: P) -> Result<Vec<Thing>> {
    Ok(v.db
        .prepare_cached(&format!("{THING} WHERE {which} ORDER BY t.state<>'off',l.name,t.place,t.kind,t.name"))?
        .query_map(with, one_thing)?
        .collect::<Result<_, _>>()?)
}

pub(super) struct Thing {
    pub(super) id: i64,
    link: String,
    pub(super) name: String,
    kind: String,
    model: String,
    address: String,
    version: String,
    place: String,
    state: State,
    since: i64,
    cpu: Option<f64>,
    memory: Option<f64>,
    uptime: Option<i64>,
    newer: bool,
    detail: Value,
    detailed: Option<i64>,
    ran: Option<i64>,
    by: By,
}

const THING: &str =
    "SELECT t.id,l.name,t.name,t.kind,t.model,t.address,t.version,t.place,t.state,t.since,t.cpu,t.memory,t.uptime,t.newer,t.detail,t.detailed,l.ran,l.kind
  FROM connect_thing t JOIN connect_link l ON l.id=t.link";

fn one_thing(r: &rusqlite::Row) -> rusqlite::Result<Thing> {
    Ok(Thing {
        id: r.get(0)?,
        link: r.get(1)?,
        name: r.get(2)?,
        kind: r.get(3)?,
        model: r.get(4)?,
        address: r.get(5)?,
        version: r.get(6)?,
        place: r.get(7)?,
        state: State::of(&r.get::<_, String>(8)?),
        since: r.get(9)?,
        cpu: r.get(10)?,
        memory: r.get(11)?,
        uptime: r.get(12)?,
        newer: r.get(13)?,
        detail: r.get::<_, Option<String>>(14)?.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default(),
        detailed: r.get(15)?,
        ran: r.get(16)?,
        by: by(&r.get::<_, String>(17)?),
    })
}

impl Thing {
    fn mark(&self, v: &Visit) -> Mark {
        if self.ran.is_none_or(|at| v.now - at > OLD) {
            return Mark(Look::Quiet, say!(v, "Tin cũ", "Old news"));
        }
        match self.state {
            State::On => Mark(Look::Good, say!(v, "Đang chạy", "Online")),
            State::Off if self.by == By::Snmp && self.detail["hangs"] != true => Mark(Look::Bad, say!(v, "Không trả lời", "No answer")),
            State::Off => Mark(Look::Bad, say!(v, "Mất kết nối", "Offline")),
            State::Busy => Mark(Look::Info, say!(v, "Đang khởi động hoặc cập nhật", "Starting or updating")),
            State::Refused => Mark(Look::Bad, say!(v, "Từ chối tài khoản", "Refuses the account")),
            State::Unknown if self.by == By::Snmp && self.detail.is_null() => Mark(Look::Quiet, say!(v, "Chưa trả lời lần nào", "Never answered")),
            State::Unknown => Mark(Look::Quiet, say!(v, "Không rõ", "Not known")),
        }
    }
    /// Only news that is fresh asks for somebody.
    pub(super) fn need(&self, v: &Visit) -> Option<Mark> {
        let notes = self.detail["notes"].as_array().filter(|n| !n.is_empty())?;
        if self.state != State::On || self.ran.is_none_or(|at| v.now - at > OLD) {
            return None;
        }
        let bad = notes.iter().any(|n| n["bad"] == true);
        Some(if bad { Mark(Look::Bad, say!(v, "Có lỗi", "Fault")) } else { Mark(Look::Warn, say!(v, "Cần xử lý", "Needs attention")) })
    }
    /// What somebody has to do something about, in words.
    pub(super) fn notes(&self, v: &Visit) -> String {
        let all = self.detail["notes"].as_array().map(Vec::as_slice).unwrap_or_default();
        let all = all
            .iter()
            .map(|n| {
                let (name, left) = (n["name"].as_str().unwrap_or(""), n["n"].as_i64());
                let n_or = left.unwrap_or(0);
                match n["what"].as_str().unwrap_or("") {
                    "wan_down" => say!(v, "{name}: mất Internet", "{name}: no Internet"),
                    "port_error" => say!(v, "Cổng {name} có lỗi", "Port {name} has errors"),
                    "alerting" => say!(v, "Hãng báo cần xem", "The maker says to look at it"),
                    "said" => name.to_string(),
                    "part" if n["bad"] == true => say!(v, "{name} có lỗi", "{name} has a fault"),
                    "part" => say!(v, "{name} cần xem", "{name} needs a look"),
                    "battery_old" => say!(v, "Pin cần thay", "The battery needs to be replaced"),
                    "battery_test" => say!(v, "Tự kiểm tra pin không đạt", "The self-test of the battery failed"),
                    "water" => say!(v, "Có nước", "Water found"),
                    "smoke" => say!(v, "Có khói", "Smoke"),
                    "gas" => say!(v, "Có khí gas", "Gas"),
                    "carbon_monoxide" => say!(v, "Có khí CO", "Carbon monoxide"),
                    "unsafe" => say!(v, "Báo không an toàn", "Says it is not safe"),
                    "problem" => say!(v, "Thiết bị báo có vấn đề", "The device says it has a problem"),
                    "tamper" => say!(v, "Có người tháo hoặc mở thiết bị", "Somebody opened or moved the device"),
                    "jam" => say!(v, "Khóa bị kẹt", "The lock is jammed"),
                    "supply_low" => say!(v, "{name} còn {n_or} %", "{name} {n_or} % left"),
                    "box_full" => say!(v, "{name} sắp đầy", "{name} nearly full"),
                    "volume_full" => say!(v, "{name} đã dùng {n_or} %", "{name} {n_or} % used"),
                    "on_battery" if left.is_some() => say!(v, "Đang chạy bằng pin, còn {n_or} phút", "On battery, {n_or} min left"),
                    "on_battery" => say!(v, "Đang chạy bằng pin", "On battery"),
                    "battery_low" => say!(v, "Pin yếu", "Battery low"),
                    "overload" => say!(v, "Tải {n_or} %", "Load {n_or} %"),
                    "bypass" => say!(v, "Không được pin bảo vệ", "Not protected by the battery"),
                    "no_paper" => say!(v, "Hết giấy", "Out of paper"),
                    "low_toner" => say!(v, "Sắp hết mực", "Toner low"),
                    "no_toner" => say!(v, "Hết mực", "Out of toner"),
                    "door_open" => say!(v, "Nắp đang mở", "Cover open"),
                    "jammed" => say!(v, "Kẹt giấy", "Paper jam"),
                    "offline" => say!(v, "Máy in đang offline", "Printer offline"),
                    "service" => say!(v, "Cần kỹ thuật kiểm tra", "Needs service"),
                    "no_tray" => say!(v, "Thiếu khay giấy", "Paper tray missing"),
                    "no_output_tray" => say!(v, "Thiếu khay ra", "Output tray missing"),
                    "no_supply" => say!(v, "Thiếu hộp mực hoặc trống", "Toner or drum missing"),
                    "output_full" => say!(v, "Khay ra đầy", "Output tray full"),
                    "maintenance" => say!(v, "Quá hạn bảo trì", "Maintenance overdue"),
                    other => other.to_string(),
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        // It answers, but the details did not come again since then.
        match self.detailed.filter(|at| !all.is_empty() && self.ran.is_some_and(|ran| ran - at > OLD)) {
            Some(at) => {
                let at = moment(v, at);
                say!(v, "{all} (đọc lúc {at})", "{all} (read at {at})")
            }
            None => all,
        }
    }
    /// What a sensor measures, in words.
    fn measured(&self, v: &Visit) -> String {
        let of = &self.detail["sensor"];
        let number = |key: &str, digits: usize| of[key].as_f64().map(|n| format!("{n:.digits$}"));
        let all = [
            number("celsius", 1).map(|n| format!("{n} °C")),
            number("humidity", 0).map(|n| say!(v, "độ ẩm {n} %", "humidity {n} %")),
            of["door"].as_bool().map(|open| if open { say!(v, "cửa mở", "door open") } else { say!(v, "cửa đóng", "door closed") }),
            of["water"].as_bool().map(|wet| if wet { say!(v, "có nước", "water") } else { say!(v, "không có nước", "no water") }),
            of["locked"].as_bool().map(|shut| if shut { say!(v, "đã khóa", "locked") } else { say!(v, "chưa khóa", "not locked") }),
            of["alarm"].as_bool().filter(|on| !on).map(|_| say!(v, "không báo động", "no alarm")),
            number("co2", 0).map(|n| format!("CO2 {n} ppm")),
            number("pm25", 0).map(|n| format!("PM2.5 {n} µg/m³")),
            number("tvoc", 0).map(|n| format!("TVOC {n} µg/m³")),
            number("noise", 0).map(|n| say!(v, "tiếng ồn {n} dB", "noise {n} dB")),
            number("battery", 0).map(|n| say!(v, "pin {n} %", "battery {n} %")),
        ];
        all.into_iter().flatten().collect::<Vec<_>>().join(", ")
    }
    /// The one number that says how it is: the lowest supply, the battery, the fullest volume.
    fn level(&self, v: &Visit) -> String {
        let least = |of: &str| self.detail[of].as_array()?.iter().filter_map(|s| s["percent"].as_i64()).min();
        if let Some(n) = least("supplies") {
            return say!(v, "mực và vật tư thấp nhất {n} %", "lowest supply {n} %");
        }
        let measured = self.measured(v);
        if !measured.is_empty() {
            return measured;
        }
        if let Some(n) = self.detail["ups"]["charge"].as_i64() {
            return say!(v, "pin {n} %", "battery {n} %");
        }
        let used = |s: &Value| Some((100.0 * s["used"].as_f64()? / s["size"].as_f64()?).round() as i64);
        let most = self.detail["volumes"].as_array().and_then(|all| all.iter().filter_map(used).max());
        most.map(|n| say!(v, "ổ đầy nhất {n} %", "fullest volume {n} %")).unwrap_or_default()
    }
    fn what(&self, v: &Visit) -> &'static str {
        v.lang.pick(match self.kind.as_str() {
            "ap" => ("Access point", "Access point"),
            "switch" => ("Switch", "Switch"),
            "gateway" => ("Gateway", "Gateway"),
            "controller" => ("Bộ điều khiển Wi-Fi", "Wi-Fi controller"),
            "camera" => ("Camera", "Camera"),
            "sensor" => ("Cảm biến", "Sensor"),
            "lock" => ("Khóa cửa", "Door lock"),
            "printer" => ("Máy in", "Printer"),
            "ups" => ("UPS", "UPS"),
            "storage" => ("Lưu trữ", "Storage"),
            "device" => ("Thiết bị", "Device"),
            _ => ("Router", "Router"),
        })
    }
    fn load(&self, v: &Visit) -> String {
        let part = |name: String, n: Option<f64>| n.map(|n| format!("{name} {n:.0} %"));
        [part("CPU".into(), self.cpu), part(say!(v, "bộ nhớ", "memory"), self.memory)].into_iter().flatten().collect::<Vec<_>>().join(", ")
    }
    /// Ports with a link, and all of them.
    fn ports(&self) -> Option<(usize, usize)> {
        let all = self.detail["ports"].as_array().filter(|p| !p.is_empty())?;
        Some((all.iter().filter(|p| p["up"] == true).count(), all.len()))
    }
}

pub(super) fn things(v: &Visit) -> Result<Answer> {
    let mut all = each(v, "l.active AND t.kind IN ('gateway','controller','switch','ap','router')", [])?;
    all.sort_by_key(|t| (t.state != State::Off, t.need(v).is_none()));
    let rows = all.iter().map(|t| {
        let ports = t.ports().map(|(up, of)| say!(v, "{up} trên {of} cổng có tín hiệu", "{up} of {of} ports up")).unwrap_or_default();
        let since = moment(v, t.since);
        let state = match t.need(v) {
            Some(mark) => two(mark.html(), &t.notes(v)),
            None => two(t.mark(v).html(), &say!(v, "từ {since}", "since {since}")),
        };
        row(&[
            two(link(&format!("/connect/thing/{}", t.id), &t.name), &[t.what(v), &t.model].join(" ")),
            two(plain(&t.link), &t.place),
            state,
            two(plain(&t.load(v)), &ports),
            two(plain(&t.version), &if t.newer { say!(v, "Có firmware mới", "Newer firmware") } else { String::new() }),
        ])
    });
    let heads = [
        say!(v, "Thiết bị", "Device"),
        say!(v, "Kết nối", "Connection"),
        say!(v, "Trạng thái", "State"),
        say!(v, "Tải", "Load"),
        say!(v, "Phiên bản", "Version"),
    ];
    let clients: Option<i64> = v.db.query_row("SELECT sum(clients) FROM connect_link WHERE active AND ran>=?1", [v.now - OLD], |r| r.get(0))?;
    Ok(Answer::Page(Page {
        title: say!(v, "Mạng và Wi-Fi", "Network and Wi-Fi"),
        sub: clients.map_or_else(Html::new, |n| plain(&say!(v, "{n} máy đang kết nối", "{n} clients connected"))),
        right: to_links(v),
        body: card(
            &say!(v, "Theo hệ thống của nhà sản xuất", "As the system of the maker says"),
            table(&heads.each_ref().map(String::as_str), rows.collect(), &nothing(v)),
        ),
        ..Page::default()
    }))
}

fn to_links(v: &Visit) -> Html {
    if v.may(Role::Admin) { link_button("/connect/links", &say!(v, "Kết nối", "Connections")) } else { Html::new() }
}

fn nothing(v: &Visit) -> String {
    if v.may(Role::Admin) {
        say!(
            v,
            "Chưa có gì. Thêm một tài khoản chỉ đọc ở trang Kết nối thiết bị.",
            "Nothing yet. Add an account that only reads on the page Device connections."
        )
    } else {
        say!(v, "Chưa có gì. Quản trị viên thêm kết nối.", "Nothing yet. An administrator adds connections.")
    }
}

/// Printers, UPS, storage and what only answers by SNMP; what needs somebody stands first.
pub(super) fn gear(v: &Visit) -> Result<Answer> {
    let mut all = each(v, "l.active AND t.kind NOT IN ('gateway','controller','switch','ap','router')", [])?;
    all.sort_by_key(|t| match (t.state, t.need(v)) {
        (State::Off | State::Refused, _) => 0,
        (_, Some(Mark(Look::Bad, _))) => 1,
        (_, Some(_)) => 2,
        _ => 3,
    });
    let count = all.iter().filter(|t| t.need(v).is_some()).count();
    let rows = all.iter().map(|t| {
        let since = moment(v, t.since);
        let notes = t.notes(v);
        row(&[
            two(link(&format!("/connect/thing/{}", t.id), &t.name), &[t.what(v), &t.model].join(" ")),
            t.need(v).map_or_else(Html::new, |m| two(m.html(), &notes)),
            two(t.mark(v).html(), &say!(v, "từ {since}", "since {since}")),
            two(plain(&t.level(v)), &t.load(v)),
            two(plain(&t.link), &t.place),
        ])
    });
    let heads = [
        say!(v, "Thiết bị", "Device"),
        say!(v, "Cần xử lý", "Needs attention"),
        say!(v, "Trạng thái", "State"),
        say!(v, "Mức", "Levels"),
        say!(v, "Kết nối", "Connection"),
    ];
    Ok(Answer::Page(Page {
        title: say!(v, "Máy in, UPS và thiết bị khác", "Printers, UPS and other devices"),
        sub: if count > 0 { plain(&say!(v, "{count} thiết bị cần xử lý", "{count} devices need attention")) } else { Html::new() },
        right: to_links(v),
        body: card(&say!(v, "Theo thiết bị trả lời", "As the devices answer"), table(&heads.each_ref().map(String::as_str), rows.collect(), &nothing(v))),
        ..Page::default()
    }))
}

/// A size as people write it.
fn size(bytes: i64) -> String {
    let (mut n, mut unit) = (bytes as f64, 0);
    while n >= 1000.0 && unit < 4 {
        n /= 1024.0;
        unit += 1;
    }
    format!("{n:.*} {}", usize::from(n < 10.0 && unit > 0), ["B", "KB", "MB", "GB", "TB"][unit])
}

/// Supplies, paper, battery and volumes, whatever of it is there.
fn gear_cards(v: &Visit, t: &Thing) -> Html {
    let mut out = Html::new();
    let list = |of: &str| t.detail[of].as_array().cloned().unwrap_or_default();
    let left = |s: &Value| match s["percent"].as_i64() {
        Some(n) => format!("{n} %"),
        None if s["some"] == true => say!(v, "còn", "some left"),
        None => say!(v, "máy không cho biết", "the device does not say"),
    };
    let heads = [say!(v, "Mục", "Item"), say!(v, "Còn lại", "Left")];
    for (of, title) in [("supplies", say!(v, "Mực và vật tư", "Supplies")), ("trays", say!(v, "Khay giấy", "Paper trays"))] {
        let rows: Vec<Html> = list(of).iter().map(|s| row(&[plain(s["name"].as_str().unwrap_or("")), plain(&left(s))])).collect();
        if !rows.is_empty() {
            out.push(card(&title, table(&heads.each_ref().map(String::as_str), rows, "")));
        }
    }
    let volumes: Vec<Html> = list("volumes")
        .iter()
        .filter_map(|s| {
            let (all, used) = (s["size"].as_i64()?, s["used"].as_i64()?);
            let n = (100.0 * used as f64 / all as f64).round();
            Some(row(&[plain(s["name"].as_str().unwrap_or("")), plain(&format!("{n} %")), plain(&format!("{} / {}", size(used), size(all)))]))
        })
        .collect();
    if !volumes.is_empty() {
        let heads = [say!(v, "Ổ", "Volume"), say!(v, "Đã dùng", "Used"), say!(v, "Dung lượng", "Size")];
        out.push(card(&say!(v, "Dung lượng", "Space"), table(&heads.each_ref().map(String::as_str), volumes, "")));
    }
    let parts: Vec<Html> = list("parts")
        .iter()
        .map(|p| {
            let word = |of: &str| p[of].as_str().unwrap_or("").to_string();
            let kind = match p["what"].as_str().unwrap_or("") {
                "disk" => say!(v, "Ổ đĩa", "Disk"),
                "raid" => say!(v, "Nhóm đĩa", "Volume"),
                "fan" => say!(v, "Quạt", "Fan"),
                "power" => say!(v, "Nguồn", "Power supply"),
                "warm" => say!(v, "Nhiệt độ", "Temperature"),
                "member" => say!(v, "Thành viên cụm", "Cluster member"),
                "vpn" => say!(v, "Đường VPN", "VPN tunnel"),
                "sensor" => say!(v, "Cảm biến", "Sensor"),
                _ => say!(v, "Hệ thống", "System"),
            };
            let mark = match p["how"].as_str().unwrap_or("") {
                "good" => Mark(Look::Good, say!(v, "Tốt", "Good")),
                "look" => Mark(Look::Warn, say!(v, "Cần xem", "Needs a look")),
                "fault" => Mark(Look::Bad, say!(v, "Lỗi", "Fault")),
                "rest" => Mark(Look::Quiet, say!(v, "Không nối", "Not connected")),
                _ => Mark(Look::Quiet, say!(v, "Không rõ", "Not known")),
            };
            row(&[two(plain(&word("name")), &kind), mark.html(), plain(&word("more"))])
        })
        .collect();
    if !parts.is_empty() {
        let heads = [say!(v, "Bộ phận", "Part"), say!(v, "Trạng thái", "State"), say!(v, "Chi tiết", "Details")];
        out.push(card(&say!(v, "Bộ phận", "Parts"), table(&heads.each_ref().map(String::as_str), parts, "")));
    }
    let said: Vec<Html> = list("alerts").iter().filter_map(|a| Some(row(&[plain(a.as_str()?)]))).collect();
    if !said.is_empty() {
        let head = say!(v, "Như máy hiển thị", "As the device shows it");
        out.push(card(&say!(v, "Thông báo của máy", "Messages of the device"), table(&[&head], said, "")));
    }
    out
}

fn long(v: &Visit, seconds: i64) -> String {
    let (days, hours, minutes) = (seconds / 86_400, seconds / 3600 % 24, seconds / 60 % 60);
    if days > 0 { say!(v, "{days} ngày {hours} giờ", "{days} d {hours} h") } else { say!(v, "{hours} giờ {minutes} phút", "{hours} h {minutes} min") }
}

pub(super) fn thing(v: &Visit) -> Result<Answer> {
    let Some(id) = v.id else { return Ok(Answer::Missing) };
    let Some(t) = v.db.query_row(&format!("{THING} WHERE t.id=?1"), [id], one_thing).optional()? else { return Ok(Answer::Missing) };
    let number = |at: &str, unit: &str| t.detail.pointer(at).and_then(Value::as_i64).map(|n| format!("{n}{unit}")).unwrap_or_default();
    let mut facts = vec![
        (say!(v, "Loại", "Kind"), t.what(v).to_string()),
        (say!(v, "Model", "Model"), t.model.clone()),
        (say!(v, "Địa chỉ", "Address"), t.address.clone()),
        (say!(v, "Phiên bản", "Version"), t.version.clone()),
        (say!(v, "Nơi", "Site"), t.place.clone()),
        (say!(v, "Tải", "Load"), t.load(v)),
        (say!(v, "Hãng", "Maker"), t.detail["maker"].as_str().unwrap_or("").to_string()),
        (say!(v, "Số serial", "Serial number"), t.detail["serial"].as_str().unwrap_or("").to_string()),
        (say!(v, "Đo được", "Measured"), t.measured(v)),
        (say!(v, "Số trang đã in", "Pages printed"), number("/pages", "")),
        (say!(v, "Pin", "Battery"), number("/ups/charge", " %")),
        (say!(v, "Thời gian còn lại", "Time left"), number("/ups/minutes", &say!(v, " phút", " min"))),
        (say!(v, "Tải của UPS", "Load of the UPS"), number("/ups/load", " %")),
        (say!(v, "Nhiệt độ pin", "Battery temperature"), number("/ups/warm", " °C")),
        (say!(v, "Nhiệt độ cao nhất", "Highest temperature"), number("/warm", " °C")),
        (say!(v, "Người dùng Wi-Fi", "Wi-Fi clients"), number("/clients", "")),
        (say!(v, "Chạy liên tục", "Running for"), t.uptime.map(|s| long(v, s)).unwrap_or_default()),
        (say!(v, "Trạng thái từ", "State since"), moment(v, t.since)),
        (say!(v, "Chi tiết đọc lúc", "Details read at"), t.detailed.map(|at| moment(v, at)).unwrap_or_default()),
    ];
    facts.retain(|f| !f.1.is_empty());
    let facts = facts.iter().map(|(name, value)| row(&[plain(name), plain(value)])).collect();
    let none = Vec::new();
    let ports = t.detail["ports"].as_array().unwrap_or(&none).iter().map(|p| {
        let mark = match p["up"].as_bool() {
            Some(true) => Mark(Look::Good, say!(v, "Có tín hiệu", "Link up")),
            Some(false) => Mark(Look::Quiet, say!(v, "Không có tín hiệu", "No link")),
            None => Mark(Look::Quiet, say!(v, "Không rõ", "Not known")),
        };
        let speed = p["speed"].as_i64().filter(|_| p["up"] == true).map(|n| format!("{n} Mbps")).unwrap_or_default();
        let more = match p["poe"].as_str() {
            Some("up") => say!(v, "đang cấp PoE", "gives PoE"),
            Some("limited") => say!(v, "PoE bị giới hạn", "PoE limited"),
            _ => p["type"].as_str().unwrap_or("").to_string(),
        };
        let about: Vec<&str> = [speed.as_str(), &more].into_iter().filter(|s| !s.is_empty()).collect();
        row(&[plain(p["name"].as_str().unwrap_or("")), mark.html(), plain(&about.join(", "))])
    });
    let ports: Vec<Html> = ports.collect();
    let radios = t.detail["radios"].as_array().unwrap_or(&none).iter().filter_map(|r| {
        let retries = r["retries"].as_f64().map(|n| format!("{n:.0} %")).unwrap_or_default();
        Some(row(&[plain(&format!("{} GHz", r["band"].as_f64()?)), plain(&retries)]))
    });
    let radios: Vec<Html> = radios.collect();
    let mut body = Html::new();
    if let Some(mark) = t.need(v) {
        body.push(card(&say!(v, "Cần xử lý", "Needs attention"), two(mark.html(), &t.notes(v))));
    }
    body.push(gear_cards(v, &t));
    body.push(card(&say!(v, "Thiết bị", "Device"), table(&[&say!(v, "Mục", "Item"), &say!(v, "Giá trị", "Value")], facts, "")));
    if !radios.is_empty() {
        body.push(card(&say!(v, "Sóng Wi-Fi", "Radios"), table(&[&say!(v, "Băng tần", "Band"), &say!(v, "Phải gửi lại", "Sent again")], radios, "")));
    }
    if !ports.is_empty() {
        body.push(card(
            &say!(v, "Cổng", "Ports"),
            table(&[&say!(v, "Cổng", "Port"), &say!(v, "Trạng thái", "State"), &say!(v, "Chi tiết", "Details")], ports, ""),
        ));
    }
    let from = &t.link;
    Ok(Answer::Page(Page { title: t.name.clone(), sub: plain(&say!(v, "Theo {from}", "As {from} says")), mark: t.mark(v).html(), body, ..Page::default() }))
}

/// What the maker says about a device of the list, found by its address.
pub(super) fn about(v: &Visit, asset: i64) -> Result<Vec<Line>> {
    let address: Option<String> = v.db.query_row("SELECT address FROM base_asset WHERE id=?1", [asset], |r| r.get(0)).optional()?;
    let host = match address.as_deref().and_then(asset::way) {
        Some(asset::Way::Ping(h) | asset::Way::Port { host: h, .. } | asset::Way::Web { host: h, .. }) => h.to_string(),
        None => return Ok(Vec::new()),
    };
    let all: Vec<Thing> = v.db.prepare_cached(&format!("{THING} WHERE l.active AND t.address=?1"))?.query_map([host], one_thing)?.collect::<Result<_, _>>()?;
    Ok(all
        .iter()
        .map(|t| Line {
            kind: t.link.clone(),
            text: format!("{} {}", t.what(v), t.model),
            sub: [t.load(v), t.version.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "),
            link: Some(format!("/connect/thing/{}", t.id)),
            mark: Some(t.mark(v)),
        })
        .collect())
}

pub(super) fn search(v: &Visit, wanted: &str) -> Result<Vec<Hit>> {
    let all: Vec<Thing> = v.db.prepare_cached(&format!("{THING} WHERE l.active ORDER BY t.name"))?.query_map([], one_thing)?.collect::<Result<_, _>>()?;
    let hit = |t: &&Thing| [&t.name, &t.model, &t.address].iter().any(|s| text::fold(s).contains(wanted));
    Ok(all
        .iter()
        .filter(hit)
        .take(20)
        .map(|t| Hit { kind: t.what(v).into(), text: t.name.clone(), sub: format!("{} {}", t.model, t.address), link: format!("/connect/thing/{}", t.id) })
        .collect())
}

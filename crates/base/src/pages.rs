//! The working pages of the base: overview, devices, screens, who may come in, log, settings and setup.

use crate::{
    DAY, HOUR, Lang, MINUTE, Result, arrange, asset, auditor, brand, copy, db,
    desk::*,
    html,
    html::Html,
    job, net,
    park::{self, Outcome},
    refuse, say, screen,
    text::{self, fold},
    traffic,
    user::{self, Role},
    wall, work,
};
use rusqlite::{OptionalExtension, params};
use std::collections::{BTreeSet, HashMap};

pub const DESK: Part = Part {
    group: ("Hệ thống", "System"),
    views: &[
        View { path: "devices", menu: Some(("Tài sản", "Assets")), need: Role::Reader, build: devices },
        View { path: "device", menu: None, need: Role::Reader, build: device },
        View { path: "device-edit", menu: None, need: Role::Operator, build: device_edit },
        View { path: "device-list", menu: None, need: Role::Reader, build: device_list },
        View { path: "work", menu: Some(("Bảo trì", "Maintenance")), need: Role::Reader, build: work::page },
        View { path: "work-edit", menu: None, need: Role::Operator, build: work::edit },
        View { path: "calendar", menu: None, need: Role::Reader, build: work::calendar },
        View { path: "order", menu: None, need: Role::Operator, build: arrange::order },
        View { path: "import", menu: None, need: Role::Operator, build: import },
        View { path: "search", menu: None, need: Role::Reader, build: search },
        View { path: "screens", menu: Some(("Màn hình TV", "TV screens")), need: Role::Admin, build: screens },
        View { path: "access", menu: Some(("Ai được vào", "Who may come in")), need: Role::Admin, build: access },
        View { path: "log", menu: Some(("Nhật ký thao tác", "Audit log")), need: Role::Reader, build: log },
        View { path: "auditor", menu: Some(("Cho kiểm toán", "For auditors")), need: Role::Reader, build: auditor::page },
        View { path: "traffic", menu: Some(("Cho bộ phận an ninh", "For the security team")), need: Role::Admin, build: traffic::page },
        View { path: "traffic-file", menu: None, need: Role::Admin, build: traffic::file },
        View { path: "logo", menu: None, need: Role::Reader, build: brand::logo },
        View { path: "settings", menu: Some(("Thiết lập", "Settings")), need: Role::Admin, build: settings },
        View { path: "setup", menu: None, need: Role::Admin, build: setup },
    ],
    acts: &[
        Act { path: "device-save", need: Role::Operator, run: device_save },
        Act { path: "device-out", need: Role::Operator, run: device_out },
        Act { path: "device-back", need: Role::Operator, run: device_back },
        Act { path: "device-rest", need: Role::Operator, run: device_rest },
        Act { path: "device-pause", need: Role::Operator, run: work::pause },
        Act { path: "work-save", need: Role::Operator, run: work::save },
        Act { path: "work-end", need: Role::Operator, run: work::end },
        Act { path: "work-approve", need: Role::Operator, run: work::approve },
        Act { path: "work-refuse", need: Role::Operator, run: work::reject },
        Act { path: "order-save", need: Role::Operator, run: arrange::order_save },
        Act { path: "import-look", need: Role::Operator, run: import_look },
        Act { path: "import-run", need: Role::Operator, run: import_run },
        Act { path: "screen-add", need: Role::Admin, run: screen_add },
        Act { path: "screen-close", need: Role::Admin, run: screen_close },
        Act { path: "role-give", need: Role::Admin, run: role_give },
        Act { path: "role-take", need: Role::Admin, run: role_take },
        Act { path: "key-new", need: Role::Admin, run: key_new },
        Act { path: "key-prove", need: Role::Admin, run: key_prove },
        Act { path: "setup-done", need: Role::Admin, run: setup_done },
        Act { path: "setting-save", need: Role::Admin, run: setting_save },
        Act { path: "logo-save", need: Role::Admin, run: brand::logo_save },
        Act { path: "module-switch", need: Role::Admin, run: module_switch },
        Act { path: "demo-switch", need: Role::Admin, run: crate::demo::switch },
    ],
    search: Some(find_devices),
    settings: &[
        Setting {
            key: "net.internal",
            name: ("Dải mạng nội bộ thêm", "Further internal networks"),
            help: (
                "Các dải 10.x, 172.16–31.x và 192.168.x đã được nhận sẵn. Thêm dải khác, cách nhau bằng dấu phẩy, ví dụ 100.64.0.0/10.",
                "10.x, 172.16–31.x and 192.168.x are known already. Add others with commas between them, for example 100.64.0.0/10.",
            ),
            usual: "",
            valid: |t| t.split(',').filter(|p| !p.trim().is_empty()).count() == net::ranges(t).len(),
        },
        Setting {
            key: net::RANGES,
            name: ("Cho phép hỏi cả dải địa chỉ", "Allow asking whole ranges of addresses"),
            help: (
                "Cảnh báo: hỏi cả dải giống hệt dò mạng, hệ thống an ninh có thể báo động hoặc chặn máy chủ này. Chỉ bật khi bộ phận an ninh đã đồng ý. Nên để tắt và dùng danh sách địa chỉ ở trang Tìm thiết bị.",
                "Warning: asking a whole range looks just like an attack; security systems may raise an alarm or block this server. Switch it on only after the security team agreed. Better leave it off and use the list of addresses on Find devices.",
            ),
            usual: "off",
            valid: |v| matches!(v, "on" | "off"),
        },
        Setting {
            key: work::SECOND_PERSON,
            name: ("Bảo trì phải có người thứ hai duyệt", "A second person approves maintenance"),
            help: (
                "Khi bật, kế hoạch bảo trì chỉ chặn báo động sau khi một người khác đã duyệt. Đổi giờ hoặc thiết bị thì phải duyệt lại. Nút Tạm dừng của một thiết bị không cần duyệt; ai tạm dừng được ghi vào nhật ký.",
                "When on, a planned maintenance holds back alarms only after another person approved it. A new time or other devices ask again. Pausing a single device needs no approval; the audit log says who did it.",
            ),
            usual: "off",
            valid: |t| matches!(t, "on" | "off"),
        },
        Setting {
            key: copy::HOUR.0,
            name: ("Sao lưu sau mấy giờ", "Copy after which hour"),
            help: ("Từ 0 đến 23, theo giờ của máy chủ.", "From 0 to 23, by the clock of the server."),
            usual: "23",
            valid: copy::valid_hour,
        },
        Setting {
            key: copy::SECOND,
            name: ("Thư mục thứ hai cho bản sao", "Second folder for the copies"),
            help: (
                "Nên ở máy khác, vì hỏng máy chủ này là mất cả bản sao trên nó. Ví dụ \\\\maychu\\saoluu; tài khoản máy của máy chủ này cần quyền ghi vào đó. Mỗi máy chủ một thư mục riêng.",
                "Best on another machine: if this server is lost, so are the copies on it. For example \\\\server\\copies; the computer account of this server needs the right to write there. A folder of its own for every server.",
            ),
            usual: "",
            valid: copy::valid_second,
        },
        Setting {
            key: brand::NAME,
            name: ("Tên tổ chức", "Name of the organisation"),
            help: ("Hiện cạnh tên phần mềm ở mọi trang, dài nhất 60 ký tự.", "It stands next to the name of the software on every page, at most 60 letters."),
            usual: "",
            valid: |t| t.chars().count() <= 60 && !t.chars().any(char::is_control),
        },
        Setting {
            key: arrange::PATTERN,
            name: ("Mẫu đặt tên thiết bị", "Pattern for device names"),
            help: (
                "* là chữ hoặc số, # là đúng một chữ số. Ví dụ *-SW-## khớp với KHO-SW-01. Trang Tài sản cho biết thiết bị nào chưa theo mẫu. Để trống nếu không dùng.",
                "* stands for letters and digits, # for exactly one digit. For example *-SW-## fits STORE-SW-01. The page Assets tells which devices do not follow it. Leave it empty if there is none.",
            ),
            usual: "",
            valid: arrange::valid_pattern,
        },
        Setting {
            key: arrange::CRITICAL,
            name: ("Loại thiết bị quan trọng", "Critical kinds of device"),
            help: (
                "Cách nhau bằng dấu phẩy, ví dụ: máy chủ, tường lửa. Thiết bị mới thuộc loại này được đánh dấu quan trọng ngay khi thêm; thiết bị đang có không đổi.",
                "With commas between them, for example: server, firewall. A new device of such a kind is marked critical when it is added; those that are there do not change.",
            ),
            usual: "",
            valid: |t| t.chars().count() <= 200 && !t.chars().any(char::is_control),
        },
    ],
    ..Part::EMPTY
};

pub fn overview(v: &Visit) -> Result<Answer> {
    if v.may(Role::Admin) && !user::setup_done(v.db)? {
        return Ok(Answer::Go("/base/setup".into()));
    }
    let (mut todos, mut failed) = v.gather(|p| p.todo.map(|f| f(v)));
    todos.extend(own_todos(v)?);
    todos.sort_by_key(|t| (t.mark.0, t.due.unwrap_or(i64::MAX)));
    let (figures, more) = v.gather(|p| p.figures.map(|f| f(v)));
    failed.extend(more);
    failed.dedup();
    let n = todos.len();
    let title = match n {
        0 => say!(v, "Hôm nay không có việc nào đang chờ", "Nothing is waiting today"),
        _ => say!(v, "Cần xử lý hôm nay: {n} việc", "To do today: {n}"),
    };
    let rows = todos.into_iter().map(|t| row(&[t.mark.html(), two(link(&t.link, &t.what), &t.sub), plain(&t.due_text), plain(&t.who)])).collect();
    let heads = [say!(v, "Mức", "Level"), say!(v, "Việc", "What"), say!(v, "Hạn", "Due"), say!(v, "Người phụ trách", "Who")];
    let mut body = Html::new();
    for name in failed {
        body.push(html!(
            "<p class=\"banner refused\">{}</p>",
            say!(v, "Phần {name} đang lỗi, số liệu của phần này có thể thiếu.", "{name} does not work; its figures may be missing.")
        ));
    }
    if let Some(on) = v.on_duty() {
        body.push(html!("<p>{}: <strong>{}</strong></p>", say!(v, "Đang trực", "On duty now"), on));
    }
    if n > 0 {
        body.push(html!("<section class=\"card\">{}</section>", table(&heads.each_ref().map(String::as_str), rows, "")));
    }
    let now: Html = figures
        .iter()
        .map(|f| {
            let sub = f.link.as_ref().map_or(html!("<span class=\"sub\">{}</span>", f.sub), |l| link(l, &f.sub));
            html!("<div><strong>{}</strong>{}<br>{}</div>", f.value, f.name, sub)
        })
        .collect();
    if !now.is_empty() {
        body.push(card(&say!(v, "Hiện trạng", "Now"), html!("<div class=\"now\">{}</div>", now)));
    }
    if count(v, "SELECT COUNT(*) FROM base_asset WHERE removed IS NULL")? == 0 {
        body.push(card(
            &say!(v, "Chưa có thiết bị nào", "No device yet"),
            html!(
                "<p>{}</p>{}",
                say!(
                    v,
                    "Thêm từng thiết bị hoặc nhập một danh sách có sẵn. Phần mềm bắt đầu đo sau vài giây.",
                    "Add devices one by one or take in a list. Measuring starts after a few seconds."
                ),
                if v.may(Role::Operator) { add_buttons(v) } else { Html::new() }
            ),
        ));
    }
    let (day, at) = (v.lang.weekday(v.now), text::local(v.now).format("%d/%m/%Y").to_string());
    let clock = text::local(v.now).format("%H:%M").to_string();
    Ok(Answer::Page(Page { title, sub: plain(&say!(v, "{day} {at} · số liệu lúc {clock}", "{day} {at} · as of {clock}")), body, ..Page::default() }))
}

fn own_todos(v: &Visit) -> Result<Vec<Todo>> {
    let mut out = Vec::new();
    let alive = job::last_beat(v.db)?.is_some_and(|at| (v.now - at).abs() < 3 * job::BEAT + 30_000);
    if !alive && user::setup_done(v.db)? {
        out.push(Todo {
            mark: Mark(Look::Bad, say!(v, "Khẩn", "Urgent")),
            what: say!(v, "Dịch vụ đo không chạy", "The measuring service is not running"),
            sub: say!(
                v,
                "Mở Services trên máy chủ và khởi động SR Ops Center. Từ lúc này không có số liệu mới.",
                "Open Services on the server and start SR Ops Center. There is no new data until then."
            ),
            link: "/base/settings".into(),
            due: Some(0),
            due_text: String::new(),
            who: String::new(),
        });
    }
    if alive && v.may(Role::Admin) {
        let (good, text) = copy::state(v)?;
        if !good {
            out.push(Todo {
                mark: Mark(Look::Warn, say!(v, "Cần xem", "Look at it")),
                what: say!(v, "Dữ liệu chưa được sao lưu", "The data is not being copied"),
                sub: text,
                link: "/base/settings".into(),
                due: None,
                due_text: String::new(),
                who: String::new(),
            });
        }
    }
    if let Some(at) = v.db.query_row(
        "SELECT MAX(at) FROM base_audit WHERE action='key.used' AND who IN ('Emergency key','Khóa khẩn cấp') AND at>?1",
        [v.now - 7 * DAY],
        |r| r.get::<_, Option<i64>>(0),
    )? && v.may(Role::Admin)
        && user::setup_done(v.db)?
    {
        let when = moment(v, at);
        out.push(Todo {
            mark: Mark(Look::Info, say!(v, "Cần biết", "Note")),
            what: say!(v, "Khóa khẩn cấp đã được dùng lúc {when}", "The emergency key was used at {when}"),
            sub: say!(v, "Nếu không phải bạn hay đồng nghiệp, hãy tạo khóa mới.", "If it was not you or a colleague, make a new key."),
            link: "/base/log?q=kh%C3%B3a".into(),
            due: None,
            due_text: String::new(),
            who: String::new(),
        });
    }
    out.extend(work::todo(v)?);
    Ok(out)
}

fn count(v: &Visit, sql: &str) -> Result<i64> {
    Ok(v.db.query_row(sql, [], |r| r.get(0))?)
}

// ---- devices

struct Device {
    id: i64,
    name: String,
    address: String,
    zone: String,
    site: String,
    kind: String,
    owner: String,
    note: String,
    critical: bool,
    behind: Option<i64>,
    rest: Option<(i64, Option<i64>)>,
    removed: Option<i64>,
    version: i64,
    paused: Option<i64>,
    every: Option<i64>,
    misses: Option<i64>,
}

fn load(v: &Visit, which: &str, values: impl rusqlite::Params) -> Result<Vec<Device>> {
    let all =
        v.db.prepare_cached(&format!(
            "SELECT a.id,a.name,a.address,z.name,s.name,a.kind,a.owner,a.note,a.critical,a.behind,a.maint_from,a.maint_until,a.removed,a.version,a.paused,a.every,a.misses
             FROM base_asset a JOIN base_zone z ON z.id=a.zone JOIN base_site s ON s.id=z.site WHERE {which} ORDER BY s.pos,s.name,z.pos,z.name,a.name"
        ))?
        .query_map(values, |r| {
            Ok(Device {
                id: r.get(0)?,
                name: r.get(1)?,
                address: r.get(2)?,
                zone: r.get(3)?,
                site: r.get(4)?,
                kind: r.get(5)?,
                owner: r.get(6)?,
                note: r.get(7)?,
                critical: r.get(8)?,
                behind: r.get(9)?,
                rest: r.get::<_, Option<i64>>(10)?.map(|f| Ok::<_, rusqlite::Error>((f, r.get(11)?))).transpose()?,
                removed: r.get(12)?,
                version: r.get(13)?,
                paused: r.get(14)?,
                every: r.get(15)?,
                misses: r.get(16)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(all)
}

fn one(v: &Visit, id: i64) -> Result<Option<Device>> {
    Ok(load(v, "a.id=?1", [id])?.pop())
}

/// A device that the form says is there.
fn wanted(v: &Visit) -> Result<Device> {
    one(v, v.number("id")?)?.ok_or_else(|| refuse("Không còn thiết bị này.", "This device does not exist any more."))
}

fn kind_name(v: &Visit, kind: &str) -> String {
    if kind == "device" { say!(v, "Thiết bị", "Device") } else { kind.into() }
}

fn marks(v: &Visit) -> HashMap<i64, Mark> {
    v.gather(|p| p.marks.map(|f| f(v).map(|m| m.into_iter().collect()))).0.into_iter().collect()
}

fn add_buttons(v: &Visit) -> Html {
    html!(
        "{}{}",
        link_button("/base/import", &say!(v, "Nhập danh sách", "Take in a list")),
        html!("<a class=\"btn main\" href=\"/base/device-edit\">{}</a>", say!(v, "Thêm thiết bị", "Add a device"))
    )
}

fn matches(d: &Device, words: &str) -> bool {
    let all = fold(&format!("{} {} {} {} {} {} {}", d.name, d.address, d.zone, d.site, d.kind, d.owner, d.note));
    words.split(' ').all(|w| all.contains(w))
}

fn devices(v: &Visit) -> Result<Answer> {
    let (q, gone) = (v.sent.get("q"), v.sent.get("out") == "1");
    let words = fold(q);
    let all = load(v, if gone { "a.removed IS NOT NULL" } else { "a.removed IS NULL" }, [])?;
    let total = all.len();
    let marks = if gone { HashMap::new() } else { marks(v) };
    let pattern = db::setting(v.db, arrange::PATTERN)?.unwrap_or_default();
    let odd = |d: &Device| !pattern.is_empty() && !arrange::follows(&pattern, &d.name);
    let (site, zone, kind, only_odd) = (v.sent.get("site"), v.sent.get("zone"), v.sent.get("kind"), v.sent.get("odd") == "1");
    let in_site = |d: &Device| site.is_empty() || d.site == site;
    let zones: BTreeSet<&str> = all.iter().filter(|d| in_site(d)).map(|d| d.zone.as_str()).collect();
    // The area of the building that was chosen before is not looked for in the new one.
    let zone = if zones.contains(zone) { zone } else { "" };
    let fits = |d: &Device| in_site(d) && (zone.is_empty() || d.zone == zone) && (kind.is_empty() || d.kind == kind) && (!only_odd || odd(d));
    let mut shown: Vec<&Device> = all.iter().filter(|d| fits(d) && matches(d, &words)).collect();
    // What is wrong stands first; the rest stays as people arranged it.
    shown.sort_by_key(|d| marks.get(&d.id).map_or(Look::Quiet, |m| if m.0 < Look::Good { m.0 } else { Look::Quiet }));
    let n = shown.len();
    let rows = shown
        .iter()
        .map(|d| {
            let state = marks.get(&d.id).map(Mark::html).unwrap_or_default();
            let place = format!("{}, {}", d.zone, d.site);
            row(&[two(link(&format!("/base/device/{}", d.id), &d.name), &d.address), state, plain(&place), plain(&kind_name(v, &d.kind)), plain(&d.owner)])
        })
        .collect();
    let heads = [
        say!(v, "Thiết bị", "Device"),
        say!(v, "Tình trạng", "State"),
        say!(v, "Vị trí", "Place"),
        say!(v, "Loại", "Kind"),
        say!(v, "Người quản lý", "Managed by"),
    ];
    let nothing = match (total, gone) {
        (0, true) => say!(v, "Chưa gỡ thiết bị nào.", "No device was taken out."),
        (0, false) => say!(v, "Chưa có thiết bị nào. Thêm từng thiết bị hoặc nhập một danh sách.", "No device yet. Add one or take in a list."),
        _ if q.is_empty() => say!(v, "Không có thiết bị nào khớp với bộ lọc.", "No device fits the filter."),
        _ => say!(v, "Không tìm thấy thiết bị nào khớp với \"{q}\".", "No device matches \"{q}\"."),
    };
    let every = say!(v, "Tất cả", "All");
    let pick = |name: &str, label: String, now: &str, values: Vec<(&str, String)>| {
        let all = std::iter::once((String::new(), every.as_str())).chain(values.iter().map(|(k, t)| (k.to_string(), t.as_str())));
        html!("<div>{}</div>", choice(name, &label, now, all))
    };
    let mut sites: Vec<&str> = all.iter().map(|d| d.site.as_str()).collect();
    sites.dedup();
    let kinds: BTreeSet<&str> = all.iter().map(|d| d.kind.as_str()).collect();
    let find = html!(
        "<form class=\"inline\" action=\"/base/devices\"><div>{}</div>{}{}{}{}{}{}</form>",
        field("q", &say!(v, "Tên, địa chỉ hoặc vị trí", "Name, address or place"), q, ""),
        pick("site", say!(v, "Tòa nhà", "Building"), site, sites.into_iter().map(|s| (s, s.to_string())).collect()),
        pick("zone", say!(v, "Khu vực", "Area"), zone, zones.iter().map(|z| (*z, z.to_string())).collect()),
        pick("kind", say!(v, "Loại", "Kind"), kind, kinds.into_iter().map(|k| (k, kind_name(v, k))).collect()),
        if gone { hidden("out", "1") } else { Html::new() },
        if only_odd { hidden("odd", "1") } else { Html::new() },
        button(&say!(v, "Lọc", "Filter"), false)
    );
    let other = if gone {
        link("/base/devices", &say!(v, "Thiết bị đang dùng", "Devices in use"))
    } else {
        link("/base/devices?out=1", &say!(v, "Thiết bị đã gỡ", "Devices taken out"))
    };
    let sub = if n == total { say!(v, "{total} thiết bị", "{total} devices") } else { say!(v, "{n} trong {total} thiết bị", "{n} of {total} devices") };
    let strange = if gone { 0 } else { all.iter().filter(|d| odd(d)).count() };
    let naming = if strange == 0 {
        Html::new()
    } else if only_odd {
        html!(" · {}", link("/base/devices", &say!(v, "Xem tất cả", "Show all")))
    } else {
        html!(" · {}", link("/base/devices?odd=1", &say!(v, "{strange} chưa theo mẫu tên {pattern}", "{strange} do not follow the name pattern {pattern}")))
    };
    let mut right = html!("{}{}", link_button("/base/device-list", &say!(v, "Xuất danh sách", "Export the list")), arrange::order_button(v));
    if v.may(Role::Operator) {
        right.push(add_buttons(v));
    }
    Ok(Answer::Page(Page {
        title: if gone { say!(v, "Thiết bị đã gỡ", "Devices taken out") } else { say!(v, "Tài sản", "Assets") },
        sub: html!("{} · {}{}", sub, other, naming),
        right,
        body: html!(
            "<section class=\"card\">{}</section><section class=\"card\">{}</section>",
            find,
            table(&heads.each_ref().map(String::as_str), rows, &nothing)
        ),
        ..Page::default()
    }))
}

fn device_list(v: &Visit) -> Result<Answer> {
    let day = text::day(v.now);
    Ok(Answer::File {
        name: format!("{}-{day}.csv", say!(v, "thiet-bi", "devices")),
        kind: "text/csv; charset=utf-8",
        bytes: park::write(v.db, v.lang)?.into_bytes(),
    })
}

/// Maintenance that is on or will come.
fn rest_text(v: &Visit, d: &Device) -> Option<String> {
    let (from, until) = d.rest?;
    if until.is_some_and(|u| u <= v.now) {
        return None;
    }
    let (from, until) = (moment(v, from), until.map(|u| moment(v, u)));
    Some(match until {
        Some(u) => say!(v, "Bảo trì từ {from} đến {u}", "Maintenance from {from} until {u}"),
        None => say!(v, "Bảo trì từ {from}, chưa có giờ kết thúc", "Maintenance since {from}, no end entered"),
    })
}

fn device(v: &Visit) -> Result<Answer> {
    let Some(d) = v.id.map(|id| one(v, id)).transpose()?.flatten() else { return Ok(Answer::Missing) };
    let behind = load(v, "a.behind=?1 AND a.removed IS NULL", [d.id])?;
    let front = d.behind.map(|b| one(v, b)).transpose()?.flatten();
    let (lines, failed) = v.gather(|p| p.about.map(|f| f(v, d.id)));
    let story: Html = lines
        .iter()
        .map(|l| {
            let what = l.link.as_ref().map_or(plain(&l.text), |to| link(to, &l.text));
            html!("<li><span class=\"k\">{}</span><span>{}</span>{}</li>", l.kind, two(what, &l.sub), l.mark.as_ref().map(Mark::html))
        })
        .collect();
    let mut left = if story.is_empty() {
        html!("<p class=\"sub\">{}</p>", say!(v, "Chưa có gì được ghi về thiết bị này.", "Nothing is known about this device yet."))
    } else {
        html!("<ul class=\"chain\">{}</ul>", story)
    };
    for name in failed {
        left.push(html!("<p class=\"banner refused\">{}</p>", say!(v, "Phần {name} đang lỗi.", "{name} does not work.")));
    }
    let yes = if d.critical {
        say!(v, "Quan trọng: mất kết nối là sự cố lớn", "Critical: its loss is a large fault")
    } else {
        say!(v, "Bình thường", "Ordinary")
    };
    let list = |all: &[Device]| -> Html { all.iter().take(12).map(|x| html!("{}<br>", link(&format!("/base/device/{}", x.id), &x.name))).collect() };
    let mut info =
        html!("<dt>{}</dt><dd>{}</dd><dt>{}</dt><dd>{}, {}</dd>", say!(v, "Địa chỉ", "Address"), d.address, say!(v, "Vị trí", "Place"), d.zone, d.site);
    info.push(html!(
        "<dt>{}</dt><dd>{}</dd><dt>{}</dt><dd>{}</dd>",
        say!(v, "Loại", "Kind"),
        kind_name(v, &d.kind),
        say!(v, "Mức quan trọng", "Importance"),
        yes
    ));
    if !d.owner.is_empty() {
        info.push(html!("<dt>{}</dt><dd>{}</dd>", say!(v, "Người quản lý", "Managed by"), d.owner));
    }
    if let Some(f) = &front {
        info.push(html!("<dt>{}</dt><dd>{}</dd>", say!(v, "Đứng sau", "Behind"), list(std::slice::from_ref(f))));
    }
    if !behind.is_empty() {
        let more = behind.len().saturating_sub(12);
        let rest = if more > 0 { plain(&say!(v, "và {more} thiết bị khác", "and {more} more")) } else { Html::new() };
        info.push(html!("<dt>{}</dt><dd>{}{}</dd>", say!(v, "Phía sau", "Devices behind"), list(&behind), rest));
    }
    if let Some(at) = d.paused {
        let at = moment(v, at);
        info.push(html!(
            "<dt>{}</dt><dd>{}</dd>",
            say!(v, "Tạm dừng", "Paused"),
            say!(v, "từ {at}, không hỏi và không báo", "since {at}, it is not asked and raises no fault")
        ));
    }
    if let Some(n) = d.every {
        info.push(html!("<dt>{}</dt><dd>{}</dd>", say!(v, "Nhịp hỏi riêng", "Interval of its own"), say!(v, "{n} giây", "{n} seconds")));
    }
    if let Some(n) = d.misses {
        info.push(html!(
            "<dt>{}</dt><dd>{}</dd>",
            say!(v, "Tính là mất sau", "Counts as lost after"),
            say!(v, "{n} lần không trả lời", "{n} questions without an answer")
        ));
    }
    for (work, text) in work::ahead(v, d.id)? {
        info.push(html!("<dt>{}</dt><dd>{}</dd>", say!(v, "Sắp bảo trì", "Maintenance to come"), link(&format!("/base/work/{work}"), &text)));
    }
    if let Some(t) = rest_text(v, &d) {
        info.push(html!("<dt>{}</dt><dd>{}</dd>", say!(v, "Bảo trì", "Maintenance"), t));
    }
    if !d.note.is_empty() {
        info.push(html!("<dt>{}</dt><dd>{}</dd>", say!(v, "Ghi chú", "Note"), d.note));
    }
    let mut side = card(&say!(v, "Thông tin", "Details"), html!("<dl>{}</dl>", info));
    if v.may(Role::Operator) && d.removed.is_none() {
        let plan = link(&format!("/base/work-edit?device={}", d.id), &say!(v, "Lập kế hoạch cho một lúc khác", "Plan it for another time"));
        let form = rest_form(v, &d, work::second_person(v.db)?);
        side.push(card(&say!(v, "Báo bảo trì", "Announce maintenance"), html!("{}<p>{}</p>", form, plan)));
    }
    let history: Html =
        v.db.prepare("SELECT at,who,action,detail FROM base_audit WHERE ref=?1 ORDER BY id DESC LIMIT 20")?
            .query_map([format!("device:{}", d.id)], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .map(|(at, who, action, detail)| {
                html!("<li><time>{}</time><b>{}</b> {} <span class=\"sub\">{}</span></li>", moment(v, at), who, action_name(v.lang, &action), detail)
            })
            .collect();
    let mut main = card(&say!(v, "Liên quan đến thiết bị này", "About this device"), left);
    if !history.is_empty() {
        main.push(card(&say!(v, "Thay đổi", "Changes"), html!("<ul class=\"log\">{}</ul>", history)));
    }
    let mut right = Html::new();
    if v.may(Role::Operator) {
        let id = hidden("id", d.id);
        if d.removed.is_some() {
            right = form("base/device-back", html!("{}{}", id, button(&say!(v, "Dùng lại", "Use again"), true)));
        } else {
            let ask = match behind.len() {
                0 => say!(v, "Gỡ thiết bị này? Lịch sử vẫn được giữ và có thể dùng lại.", "Take this device out? Its history stays and it can be used again."),
                n => say!(
                    v,
                    "Gỡ thiết bị này? {n} thiết bị phía sau sẽ đứng riêng. Lịch sử vẫn được giữ.",
                    "Take this device out? {n} devices behind it will stand alone. Its history stays."
                ),
            };
            let pause = form(
                "base/device-pause",
                html!(
                    "{}{}{}",
                    hidden("id", d.id),
                    hidden("on", if d.paused.is_some() { "0" } else { "1" }),
                    button(&if d.paused.is_some() { say!(v, "Hỏi lại", "Ask again") } else { say!(v, "Tạm dừng", "Pause") }, d.paused.is_some())
                ),
            );
            right = html!(
                "{}<form method=\"post\" action=\"/base/device-out\" data-ask=\"{}\">{}{}</form>{}",
                pause,
                ask,
                id,
                button(&say!(v, "Gỡ", "Take out"), false),
                link_button(&format!("/base/device-edit/{}", d.id), &say!(v, "Sửa", "Change"))
            );
        }
    }
    let mark = match d.removed {
        Some(_) => Mark(Look::Quiet, say!(v, "Đã gỡ", "Taken out")).html(),
        None => marks(v).get(&d.id).map(Mark::html).unwrap_or_default(),
    };
    Ok(Answer::Page(Page {
        sub: plain(&format!("{} · {}, {}", d.address, d.zone, d.site)),
        title: d.name,
        mark,
        right,
        body: html!("<div class=\"grid g3\"><div>{}</div><div>{}</div></div>", main, side),
        ..Page::default()
    }))
}

/// With a second person asked for, only the end of a maintenance is left here: a new one is planned and approved.
fn rest_form(v: &Visit, d: &Device, second: bool) -> Html {
    let on = rest_text(v, d).is_some();
    let choices = [
        (HOUR, say!(v, "1 giờ", "1 hour")),
        (4 * HOUR, say!(v, "4 giờ", "4 hours")),
        (8 * HOUR, say!(v, "8 giờ", "8 hours")),
        (DAY, say!(v, "1 ngày", "1 day")),
        (7 * DAY, say!(v, "7 ngày", "7 days")),
    ];
    let pick =
        choice("lasts", &say!(v, "Từ bây giờ, trong", "From now, for"), &(4 * HOUR).to_string(), choices.iter().map(|(ms, t)| (ms.to_string(), t.as_str())));
    let end = if on {
        html!("<button class=\"btn\" name=\"end\" value=\"1\">{}</button>", say!(v, "Kết thúc bảo trì", "End maintenance"))
    } else {
        Html::new()
    };
    if second {
        let hint = say!(v, "Bảo trì phải được người khác duyệt.", "Maintenance needs approval by another person.");
        return form("base/device-rest", html!("{}<p class=\"hint\">{}</p>{}", hidden("id", d.id), hint, end));
    }
    form(
        "base/device-rest",
        html!(
            "{}<p class=\"hint\">{}</p>{}<div class=\"row\">{}{}</div>",
            hidden("id", d.id),
            say!(v, "Trong thời gian này thiết bị không báo sự cố.", "During this time the device raises no fault."),
            pick,
            end,
            button(&say!(v, "Báo bảo trì", "Announce"), false)
        ),
    )
}

fn device_edit(v: &Visit) -> Result<Answer> {
    let d = match v.id {
        Some(id) => match one(v, id)? {
            Some(d) if d.removed.is_none() => Some(d),
            _ => return Ok(Answer::Missing),
        },
        None => None,
    };
    let of = |f: fn(&Device) -> &str| d.as_ref().map_or("", f).to_string();
    let all = load(v, "a.removed IS NULL", [])?;
    let words = |id: &str, set: BTreeSet<&str>| -> Html {
        html!("<datalist id=\"{}\">{}</datalist>", id, set.into_iter().map(|w| html!("<option value=\"{}\"></option>", w)).collect::<Html>())
    };
    let listed = |name: &str, label: String, value: String, set: BTreeSet<&str>, hint: String| {
        html!(
            "<label for=\"{}\">{}</label><input id=\"{}\" name=\"{}\" value=\"{}\" list=\"{}-all\" autocomplete=\"off\"><p class=\"hint\">{}</p>{}",
            name,
            label,
            name,
            name,
            value,
            name,
            hint,
            words(&format!("{name}-all"), set)
        )
    };
    let front = d.as_ref().and_then(|d| d.behind).and_then(|b| all.iter().find(|x| x.id == b)).map_or("", |x| &x.name).to_string();
    let critical = d.as_ref().is_some_and(|d| d.critical);
    let number = |n: Option<i64>| n.map(|n| n.to_string()).unwrap_or_default();
    let fields = html!(
        "{}{}{}{}<div class=\"grid g2\"><div>{}</div><div>{}</div></div>{}{}<label class=\"tick\"><input type=\"checkbox\" name=\"critical\" value=\"1\"{}>{}</label>{}{}<div class=\"grid g2\"><div>{}</div><div>{}</div></div><div class=\"row\">{}{}</div>",
        d.as_ref().map(|d| html!("{}{}", hidden("id", d.id), hidden("version", d.version))),
        field("name", &say!(v, "Tên", "Name"), &of(|d| &d.name), &say!(v, "Tên mà mọi người trong phòng IT đang gọi.", "The name everybody in IT uses.")),
        field(
            "address",
            &say!(v, "Địa chỉ", "Address"),
            &of(|d| &d.address),
            &say!(
                v,
                "IP hoặc tên máy để ping. Cổng: tcp://máy:cổng. Trang web: https://máy/trang.",
                "IP or host name for ping. Port: tcp://host:port. Web page: https://host/page."
            )
        ),
        Html::new(),
        listed("site", say!(v, "Tòa nhà", "Building"), of(|d| &d.site), all.iter().map(|x| x.site.as_str()).collect(), String::new()),
        listed("zone", say!(v, "Khu vực", "Area"), of(|d| &d.zone), all.iter().map(|x| x.zone.as_str()).collect(), String::new()),
        listed(
            "kind",
            say!(v, "Loại", "Kind"),
            of(|d| if d.kind == "device" { "" } else { &d.kind }),
            all.iter().map(|x| x.kind.as_str()).filter(|k| *k != "device").collect(),
            say!(v, "Ví dụ: máy in, máy chủ, điểm kết nối.", "For example: printer, server, switch.")
        ),
        listed(
            "behind",
            say!(v, "Đứng sau thiết bị", "Stands behind"),
            front,
            all.iter().map(|x| x.name.as_str()).collect(),
            say!(
                v,
                "Khi thiết bị phía trước mất kết nối, cả nhóm được tính là một sự cố. Không biết thì để trống.",
                "When the device in front is lost, the whole group counts as one fault. Leave it empty if you do not know."
            )
        ),
        if critical { html!(" checked") } else { Html::new() },
        say!(v, "Quan trọng: mất kết nối là sự cố lớn", "Critical: its loss is a large fault"),
        field("owner", &say!(v, "Người quản lý", "Managed by"), &of(|d| &d.owner), ""),
        field("note", &say!(v, "Ghi chú", "Note"), &of(|d| &d.note), ""),
        field(
            "every",
            &say!(v, "Nhịp hỏi riêng, giây", "Interval of its own, in seconds"),
            &number(d.as_ref().and_then(|d| d.every)),
            &say!(v, "5 đến 3600. Để trống thì theo nhịp chung.", "5 to 3600. Empty: the general one.")
        ),
        field(
            "misses",
            &say!(v, "Tính là mất sau số lần", "Counts as lost after"),
            &number(d.as_ref().and_then(|d| d.misses)),
            &say!(v, "1 đến 20 lần không trả lời. Để trống thì theo mức chung.", "1 to 20 questions without an answer. Empty: the general value.")
        ),
        link_button(&d.as_ref().map_or("/base/devices".into(), |d| format!("/base/device/{}", d.id)), &say!(v, "Bỏ qua", "Cancel")),
        button(&say!(v, "Lưu", "Save"), true)
    );
    Ok(Answer::Page(Page {
        title: d.map_or_else(
            || say!(v, "Thêm thiết bị", "Add a device"),
            |d| {
                let n = d.name;
                say!(v, "Sửa {n}", "Change {n}")
            },
        ),
        body: html!("<section class=\"card\">{}</section>", form("base/device-save", fields)),
        ..Page::default()
    }))
}

fn device_save(v: &Visit) -> Result<Done> {
    let s = v.sent;
    let (name, address) = (s.get("name"), s.get("address"));
    asset::check(name, address)?;
    let number = |field: &str, range: std::ops::RangeInclusive<i64>, vi: &str, en: &str| match s.get(field) {
        "" => Ok(None),
        t => t.parse::<i64>().ok().filter(|n| range.contains(n)).map(Some).ok_or_else(|| refuse(vi, en)),
    };
    let every = number("every", asset::EVERY, "Nhịp hỏi riêng phải từ 5 đến 3600 giây.", "The interval must be 5 to 3600 seconds.")?;
    let misses = number("misses", asset::MISSES, "Số lần không trả lời phải từ 1 đến 20.", "The number of questions without an answer must be 1 to 20.")?;
    let or = |given: &str, usual: &str| if given.is_empty() { usual.to_string() } else { given.to_string() };
    let zone = asset::zone(v.db, asset::site(v.db, &or(s.get("site"), park::NOWHERE.0))?, &or(s.get("zone"), park::NOWHERE.1))?;
    let old = if s.get("id").is_empty() { None } else { Some(wanted(v)?) };
    let same: Option<i64> =
        v.db.prepare("SELECT id,name FROM base_asset WHERE removed IS NULL")?
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .find(|(id, n)| fold(n) == fold(name) && Some(*id) != old.as_ref().map(|d| d.id))
            .map(|x| x.0);
    if same.is_some() {
        return Err(refuse(format!("Đã có thiết bị tên \"{name}\"."), format!("There is a device named \"{name}\" already.")));
    }
    let id = match &old {
        Some(d) if d.version != v.number("version")? || d.removed.is_some() => {
            return Err(refuse(
                "Người khác vừa sửa thiết bị này. Hãy tải lại trang để xem bản mới rồi sửa tiếp.",
                "Somebody else has just changed this device. Load the page again and look at the new values.",
            ));
        }
        Some(d) => d.id,
        None => asset::add(v.db, v.now, zone, name, address)?,
    };
    let kind = or(s.get("kind"), "device");
    let critical = s.get("critical") == "1" || old.is_none() && arrange::critical_kinds(v.db)?.contains(&fold(&kind));
    v.db.execute(
        "UPDATE base_asset SET zone=?2,name=?3,address=?4,kind=?5,owner=?6,note=?7,critical=?8,every=?9,misses=?10,version=version+1 WHERE id=?1",
        params![id, zone, name, address, kind, s.get("owner"), s.get("note"), critical, every, misses],
    )?;
    let front = match s.get("behind") {
        "" => None,
        b => {
            let all = load(v, "a.removed IS NULL", [])?;
            let mut named = all.iter().filter(|d| fold(&d.name) == fold(b));
            match (named.next(), named.next()) {
                (Some(d), None) => Some(d.id),
                (None, _) => return Err(refuse(format!("Không có thiết bị nào tên \"{b}\"."), format!("No device is named \"{b}\"."))),
                _ => return Err(refuse(format!("Có nhiều thiết bị tên \"{b}\"."), format!("Several devices are named \"{b}\"."))),
            }
        }
    };
    if asset::set_behind(v.db, id, front).is_err() {
        return Err(refuse(
            "Thiết bị không thể đứng sau chính nó, trực tiếp hay qua thiết bị khác.",
            "A device cannot stand behind itself, directly or through another one.",
        ));
    }
    let new = one(v, id)?.expect("just written");
    let detail = match &old {
        None => format!("{name}, {address}"),
        Some(d) => {
            let pairs = [
                ("name", &d.name, &new.name),
                ("address", &d.address, &new.address),
                ("zone", &d.zone, &new.zone),
                ("site", &d.site, &new.site),
                ("kind", &d.kind, &new.kind),
                ("owner", &d.owner, &new.owner),
                ("note", &d.note, &new.note),
            ];
            let mut all: Vec<String> = pairs.iter().filter(|(_, a, b)| a != b).map(|(n, a, b)| format!("{n}: {a} → {b}")).collect();
            if d.critical != new.critical {
                all.push(format!("critical: {}", new.critical));
            }
            for (what, a, b) in [("every", d.every, new.every), ("misses", d.misses, new.misses)] {
                if a != b {
                    let text = |n: Option<i64>| n.map_or("–".into(), |n| n.to_string());
                    all.push(format!("{what}: {} → {}", text(a), text(b)));
                }
            }
            if d.behind != new.behind {
                all.push(format!("behind: {}", s.get("behind")));
            }
            all.join("; ")
        }
    };
    if old.is_none() || !detail.is_empty() {
        db::audit(v.db, v.now, &v.who.name, if old.is_some() { "device.change" } else { "device.add" }, &format!("device:{id}"), &detail)?;
    }
    Ok(Done::Go(format!("/base/device/{id}")))
}

fn device_out(v: &Visit) -> Result<Done> {
    let d = wanted(v)?;
    let alone = v.db.execute("UPDATE base_asset SET behind=NULL,version=version+1 WHERE behind=?1", [d.id])?;
    if v.db.execute("UPDATE base_asset SET removed=?2,version=version+1 WHERE id=?1 AND removed IS NULL", params![d.id, v.now])? == 1 {
        db::audit(
            v.db,
            v.now,
            &v.who.name,
            "device.out",
            &format!("device:{}", d.id),
            &if alone > 0 { format!("{}; behind: {alone}", d.name) } else { d.name },
        )?;
    }
    Ok(Done::Go("/base/devices".into()))
}

fn device_back(v: &Visit) -> Result<Done> {
    let d = wanted(v)?;
    if load(v, "a.removed IS NULL", [])?.iter().any(|x| fold(&x.name) == fold(&d.name)) {
        return Err(refuse("Đã có thiết bị khác dùng tên này. Hãy đổi tên thiết bị đó trước.", "Another device has this name now. Change that name first."));
    }
    // What stood in front may be gone too.
    let there = d.behind.map(|b| one(v, b)).transpose()?.flatten().is_some_and(|f| f.removed.is_none());
    v.db.execute("UPDATE base_asset SET removed=NULL,behind=CASE WHEN ?2 THEN behind END,version=version+1 WHERE id=?1", params![d.id, there])?;
    db::audit(v.db, v.now, &v.who.name, "device.back", &format!("device:{}", d.id), &d.name)?;
    Ok(Done::Go(format!("/base/device/{}", d.id)))
}

fn device_rest(v: &Visit) -> Result<Done> {
    let d = wanted(v)?;
    let reference = format!("device:{}", d.id);
    if v.sent.get("end") != "1" && work::second_person(v.db)? {
        return Err(refuse(
            "Cần người thứ hai duyệt: hãy lập kế hoạch bảo trì thay vì báo ngay.",
            "A second person has to approve: plan a maintenance instead of announcing it.",
        ));
    }
    if v.sent.get("end") == "1" {
        work::rest_end(v.db, d.id, v.now)?;
        db::audit(v.db, v.now, &v.who.name, "device.rest-end", &reference, &d.name)?;
    } else {
        let lasts = v.number("lasts")?.clamp(10 * MINUTE, 30 * DAY);
        work::rest(v.db, d.id, v.now, v.now + lasts)?;
        db::audit(v.db, v.now, &v.who.name, "device.rest", &reference, &format!("{}: {}", d.name, Lang::En.span(lasts)))?;
    }
    Ok(Done::Go(format!("/base/device/{}", d.id)))
}

fn find_devices(v: &Visit, words: &str) -> Result<Vec<Hit>> {
    Ok(load(v, "a.removed IS NULL", [])?
        .into_iter()
        .filter(|d| matches(d, words))
        .take(50)
        .map(|d| Hit {
            kind: say!(v, "Thiết bị", "Device"),
            text: d.name,
            sub: format!("{} · {}, {}", d.address, d.zone, d.site),
            link: format!("/base/device/{}", d.id),
        })
        .collect())
}

fn search(v: &Visit) -> Result<Answer> {
    let q = v.sent.get("q");
    let words = fold(q);
    let mut hits = Vec::new();
    if !words.is_empty() {
        hits = find_devices(v, &words)?;
        hits.extend(v.gather(|p| p.search.map(|f| f(v, &words))).0);
    }
    let n = hits.len();
    let rows = hits.into_iter().map(|h| row(&[plain(&h.kind), two(link(&h.link, &h.text), &h.sub)])).collect();
    let nothing = if words.is_empty() {
        say!(v, "Gõ tên, địa chỉ hoặc mã vào ô tìm ở trên.", "Type a name, an address or a code above.")
    } else {
        say!(v, "Không tìm thấy gì khớp với \"{q}\".", "Nothing matches \"{q}\".")
    };
    let heads = [say!(v, "Loại", "Kind"), say!(v, "Kết quả", "Result")];
    Ok(Answer::Page(Page {
        title: say!(v, "Kết quả tìm", "Search"),
        sub: if words.is_empty() { Html::new() } else { plain(&say!(v, "{n} kết quả cho \"{q}\"", "{n} results for \"{q}\"")) },
        body: html!("<section class=\"card\">{}</section>", table(&heads.each_ref().map(String::as_str), rows, &nothing)),
        ..Page::default()
    }))
}

// ---- import

fn import(v: &Visit) -> Result<Answer> {
    Ok(Answer::Page(import_page(v, "")))
}

fn import_page(v: &Visit, text: &str) -> Page {
    let help = say!(
        v,
        "Lưu bảng Excel thành CSV rồi chọn tệp, hoặc dán nội dung vào ô bên dưới. Bắt buộc có cột Tên và Địa chỉ; có thể thêm Tòa nhà, Khu vực, Loại, Người quản lý, Ghi chú, Phía sau, Quan trọng. Cũng nhận bản sao JSON của Uptime Kuma.",
        "Save the Excel sheet as CSV and choose the file, or paste its content below. The columns Name and Address are needed; Building, Area, Kind, Managed by, Note, Behind and Critical may follow. A JSON copy of Uptime Kuma is read too."
    );
    let body = html!(
        "<p>{}</p><label for=\"file\">{}</label><input id=\"file\" type=\"file\" accept=\".csv,.txt,.json\" data-into=\"text\"><label for=\"text\">{}</label><textarea id=\"text\" name=\"text\" spellcheck=\"false\">{}</textarea><p class=\"hint\">{}</p><div class=\"row\">{}{}</div>",
        help,
        say!(v, "Tệp", "File"),
        say!(v, "Nội dung", "Content"),
        text,
        say!(v, "Bước này chỉ xem trước, chưa thay đổi gì.", "This step only looks; nothing is changed yet."),
        link_button("/base/devices", &say!(v, "Quay lại", "Back")),
        button(&say!(v, "Xem trước", "Look first"), true)
    );
    Page {
        title: say!(v, "Nhập danh sách thiết bị", "Take in a list of devices"),
        body: html!("<section class=\"card\">{}</section>", form("base/import-look", body)),
        ..Page::default()
    }
}

fn outcome(v: &Visit, o: &Outcome) -> Html {
    let figure = |n: usize, name: String| html!("<div><strong>{}</strong>{}</div>", n, name);
    let notes = |title: String, all: &[park::Note]| -> Html {
        if all.is_empty() {
            return Html::new();
        }
        let rows = all.iter().take(500).map(|n| row(&[plain(&n.line.to_string()), plain(&n.name), plain(v.lang.pick((&n.why.0, &n.why.1)))])).collect();
        let heads = [say!(v, "Dòng", "Line"), say!(v, "Tên", "Name"), say!(v, "Lý do", "Reason")];
        card(&title, table(&heads.each_ref().map(String::as_str), rows, ""))
    };
    let names = |title: String, all: &[String]| -> Html {
        if all.is_empty() {
            return Html::new();
        }
        let more = all.len().saturating_sub(30);
        let rest = if more > 0 { say!(v, " và {more} thiết bị khác", " and {more} more") } else { String::new() };
        card(&title, html!("<p>{}{}</p>", all.iter().take(30).cloned().collect::<Vec<_>>().join(", "), rest))
    };
    html!(
        "<section class=\"card\"><div class=\"now\">{}{}{}{}</div></section>{}{}{}{}{}",
        figure(o.added.len(), say!(v, "thiết bị mới", "new")),
        figure(o.changed.len(), say!(v, "thay đổi", "changed")),
        figure(o.same, say!(v, "giữ nguyên", "the same")),
        figure(o.left.len(), say!(v, "không nhập được", "not taken in")),
        notes(say!(v, "Không nhập được", "Not taken in"), &o.left),
        notes(say!(v, "Nhập được, nhưng chưa nối được với thiết bị phía trước", "Taken in, but not linked to the device in front"), &o.partly),
        notes(say!(v, "Nhập được, nhưng hỏi đơn giản hơn trước", "Taken in, but asked in a simpler way than before"), &o.simpler),
        names(say!(v, "Thiết bị mới", "New devices"), &o.added),
        names(say!(v, "Thay đổi", "Changed"), &o.changed)
    )
}

fn import_look(v: &Visit) -> Result<Done> {
    let text = v.sent.get("text");
    let o = park::look(v.db, v.now, &v.who.name, park::read(text)?)?;
    let n = o.added.len() + o.changed.len();
    let go = if n == 0 {
        Html::new()
    } else {
        let label = match o.left.len() {
            0 => say!(v, "Nhập {n} thiết bị", "Take in {n} devices"),
            k => say!(v, "Nhập {n} thiết bị, bỏ qua {k} dòng", "Take in {n} devices, leave out {k} lines"),
        };
        form("base/import-run", html!("<textarea name=\"text\" hidden>{}</textarea>{}", text, button(&label, true)))
    };
    let sub = if n == 0 {
        say!(v, "Danh sách này không thay đổi gì.", "This list changes nothing.")
    } else {
        say!(v, "Chưa thay đổi gì. Hãy xem kỹ rồi bấm nhập.", "Nothing is changed yet. Look at it, then take it in.")
    };
    Ok(Done::Show(Page {
        title: say!(v, "Xem trước danh sách", "What the list would do"),
        sub: plain(&sub),
        right: html!("{}{}", link_button("/base/import", &say!(v, "Chọn danh sách khác", "Another list")), go),
        body: outcome(v, &o),
        ..Page::default()
    }))
}

fn import_run(v: &Visit) -> Result<Done> {
    let before = count(v, "SELECT COUNT(*) FROM base_asset WHERE removed IS NULL")?;
    let o = park::take(v.db, v.now, &v.who.name, park::read(v.sent.get("text"))?)?;
    let after = count(v, "SELECT COUNT(*) FROM base_asset WHERE removed IS NULL")?;
    Ok(Done::Show(Page {
        title: say!(v, "Đã nhập danh sách", "The list was taken in"),
        sub: plain(&say!(v, "Trước khi nhập có {before} thiết bị, bây giờ có {after}.", "{before} devices before, {after} now.")),
        right: link_button("/base/devices", &say!(v, "Xem thiết bị", "See the devices")),
        body: outcome(v, &o),
        ..Page::default()
    }))
}

// ---- screens

/// Every page a screen can show: identifier, name, and whether it is on by default.
fn wall_pages(v: &Visit) -> Vec<(&'static str, String, bool)> {
    let mut all: Vec<_> =
        v.modules.iter().filter_map(|m| m.wall.as_ref()).flat_map(|w| w.pages).map(|p| (p.id, v.lang.pick(p.name).to_string(), p.usual)).collect();
    all.push(("today", v.lang.pick(wall::TODAY).to_string(), true));
    all
}

fn screens(v: &Visit) -> Result<Answer> {
    type Row = (i64, String, Option<i64>, Option<i64>, String, i64);
    let all: Vec<Row> =
        v.db.prepare("SELECT id,name,seen,withdrawn,created_by,created FROM base_screen ORDER BY withdrawn IS NOT NULL,name")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?
            .collect::<rusqlite::Result<_>>()?;
    let rows = all
        .iter()
        .map(|(id, name, seen, closed, by, made)| {
            let state = match (closed, seen) {
                (Some(_), _) => Mark(Look::Quiet, say!(v, "Đã thu hồi", "Withdrawn")),
                (None, Some(s)) if v.now - s < 3 * MINUTE => Mark(Look::Good, say!(v, "Đang chiếu", "Showing")),
                (None, Some(s)) => {
                    let at = moment(v, *s);
                    Mark(Look::Warn, say!(v, "Thấy lần cuối {at}", "Last seen {at}"))
                }
                (None, None) => Mark(Look::Info, say!(v, "Chưa mở lần nào", "Never opened")),
            };
            let ask = say!(
                v,
                "Thu hồi địa chỉ này? Màn hình đang mở sẽ đóng ngay và địa chỉ không dùng lại được.",
                "Withdraw this address? An open screen closes at once and the address cannot be used again."
            );
            let close = if closed.is_some() {
                Html::new()
            } else {
                html!(
                    "<form method=\"post\" action=\"/base/screen-close\" data-ask=\"{}\">{}<button class=\"btn small\">{}</button></form>",
                    ask,
                    hidden("id", *id),
                    say!(v, "Thu hồi", "Withdraw")
                )
            };
            row(&[plain(name), state.html(), plain(&format!("{by}, {}", moment(v, *made))), close])
        })
        .collect();
    let ticks: Html = wall_pages(v)
        .into_iter()
        .map(|(id, name, usual)| {
            html!(
                "<label class=\"tick\"><input type=\"checkbox\" name=\"page\" value=\"{}\"{}>{}</label>",
                id,
                if usual { html!(" checked") } else { Html::new() },
                name
            )
        })
        .collect();
    let add = form(
        "base/screen-add",
        html!(
            "{}<div class=\"grid g2\"><div>{}</div><div>{}</div></div><fieldset><legend>{}</legend>{}</fieldset><div class=\"row\">{}</div>",
            field(
                "name",
                &say!(v, "Tên màn hình", "Name of the screen"),
                "",
                &say!(v, "Ví dụ: TV phòng IT tầng 2.", "For example: TV in the IT room, 2nd floor.")
            ),
            choice("lang", &say!(v, "Ngôn ngữ", "Language"), v.lang.code(), [("en".into(), "English"), ("vi".into(), "Tiếng Việt")]),
            field("seconds", &say!(v, "Mỗi trang hiện bao nhiêu giây", "Seconds for each page"), "20", ""),
            say!(v, "Các trang", "Pages"),
            ticks,
            button(&say!(v, "Tạo địa chỉ", "Make the address"), true)
        ),
    );
    let heads = [say!(v, "Màn hình", "Screen"), say!(v, "Tình trạng", "State"), say!(v, "Người tạo", "Made by"), String::new()];
    Ok(Answer::Page(Page {
        title: say!(v, "Màn hình TV", "TV screens"),
        sub: plain(&say!(
            v,
            "Mỗi màn hình có một địa chỉ riêng, chỉ xem được và chỉ mở được trong mạng nội bộ.",
            "Every screen has an address of its own. It only reads and opens only in the internal network."
        )),
        body: html!(
            "<section class=\"card\">{}</section>{}",
            table(&heads.each_ref().map(String::as_str), rows, &say!(v, "Chưa có màn hình nào.", "No screen yet.")),
            card(&say!(v, "Thêm màn hình", "Add a screen"), add)
        ),
        ..Page::default()
    }))
}

fn screen_add(v: &Visit) -> Result<Done> {
    let known: Vec<&str> = wall_pages(v).into_iter().map(|p| p.0).collect();
    let pages: Vec<String> = v.sent.all("page").filter(|p| known.contains(p)).map(String::from).collect();
    let name = v.sent.get("name");
    if name.is_empty() || name.chars().count() > 80 {
        return Err(refuse("Hãy đặt tên màn hình, tối đa 80 ký tự.", "Give the screen a name of at most 80 characters."));
    }
    if pages.is_empty() {
        return Err(refuse("Hãy chọn ít nhất một trang.", "Choose at least one page."));
    }
    let seconds: i64 = v.sent.get("seconds").parse().unwrap_or(0);
    if !(5..=300).contains(&seconds) {
        return Err(refuse("Mỗi trang hiện từ 5 đến 300 giây.", "A page stays between 5 and 300 seconds."));
    }
    let (_, address) =
        screen::create(v.db, v.now, &v.who.name, &screen::Wish { name, lang: Lang::parse(v.sent.get("lang")), pages: &pages, pin: None, seconds })?;
    let full = format!("{}/tv/{address}", v.site);
    Ok(Done::Show(Page {
        title: say!(v, "Địa chỉ của màn hình \"{name}\"", "Address of the screen \"{name}\""),
        body: html!(
            "<section class=\"card\"><p class=\"key\">{}</p><p>{}</p><p>{}</p><div class=\"row\">{}</div></section>",
            full,
            say!(
                v,
                "Mở địa chỉ này trên TV. Địa chỉ chỉ hiện một lần; nếu mất, hãy thu hồi và tạo địa chỉ mới.",
                "Open this address on the TV. It is shown only once; if it is lost, withdraw it and make a new one."
            ),
            say!(
                v,
                "Ai có địa chỉ này trong mạng nội bộ đều xem được màn hình, nhưng không vào được trang làm việc.",
                "Whoever has this address in the internal network sees the screen, but never a working page."
            ),
            link_button("/base/screens", &say!(v, "Tôi đã ghi lại", "I have written it down"))
        ),
        ..Page::default()
    }))
}

fn screen_close(v: &Visit) -> Result<Done> {
    let id = v.number("id")?;
    if v.db.query_row("SELECT 1 FROM base_screen WHERE id=?1 AND withdrawn IS NULL", [id], |_| Ok(())).optional()?.is_some() {
        screen::withdraw(v.db, v.now, &v.who.name, id)?;
    }
    Ok(Done::Go("/base/screens".into()))
}

// ---- who may come in

fn roles_card(v: &Visit) -> Result<Html> {
    let rows = user::grants(v.db)?
        .iter()
        .map(|g| {
            let take = html!(
                "<form method=\"post\" action=\"/base/role-take\" data-ask=\"{}\">{}<button class=\"btn small\">{}</button></form>",
                say!(v, "Thu hồi quyền này? Có hiệu lực ngay ở lần bấm tiếp theo.", "Take this role back? It holds from the next click."),
                hidden("id", g.id),
                say!(v, "Thu hồi", "Take back")
            );
            let kind = if g.group { say!(v, "Nhóm Windows", "Windows group") } else { say!(v, "Tài khoản Windows", "Windows account") };
            row(&[two(plain(&g.name), &kind), plain(v.lang.pick(g.role.name())), take])
        })
        .collect();
    let roles = Role::ALL.map(|r| {
        let what = match r {
            Role::Admin => say!(v, "Quản trị: thêm quyền, màn hình, thiết lập", "Administrator: roles, screens, settings"),
            Role::Operator => say!(v, "Vận hành: xử lý sự cố, sửa tài sản", "Operator: incidents and assets"),
            Role::Reader => say!(v, "Chỉ xem: lãnh đạo và kiểm toán", "Reader: managers and auditors"),
        };
        ((r as i64).to_string(), what)
    });
    let add = form(
        "base/role-give",
        html!(
            "{}{}<div class=\"row\">{}</div>",
            field(
                "name",
                &say!(v, "Tài khoản hoặc nhóm Windows", "Windows account or group"),
                "",
                &say!(
                    v,
                    "Gõ như trên Windows, ví dụ CONGTY\\nhom-it hoặc MAYCHU\\an. Nhóm có sẵn là đủ, không cần xin tạo nhóm mới.",
                    "As Windows writes it, for example COMPANY\\it-team or SERVER\\an. An existing group is enough."
                )
            ),
            choice("role", &say!(v, "Được làm gì", "What they may do"), "1", roles.iter().map(|(n, t)| (n.clone(), t.as_str()))),
            button(&say!(v, "Cho vào", "Let them in"), true)
        ),
    );
    let heads = [say!(v, "Ai", "Who"), say!(v, "Quyền", "Role"), String::new()];
    Ok(html!("{}{}", table(&heads.each_ref().map(String::as_str), rows, &say!(v, "Chưa có ai.", "Nobody yet.")), add))
}

fn key_card(v: &Visit) -> Result<Html> {
    let made: Option<(i64, Option<i64>)> =
        v.db.query_row("SELECT made,proven FROM base_key WHERE kind='emergency'", [], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let state = match made {
        None => say!(v, "Chưa có khóa.", "There is no key."),
        Some((at, proven)) => {
            let at = moment(v, at);
            if proven.is_some() {
                say!(v, "Khóa tạo lúc {at}, đã được gõ lại để kiểm tra.", "Key made at {at}; it was typed back.")
            } else {
                say!(v, "Khóa tạo lúc {at}, chưa được gõ lại.", "Key made at {at}; it was not typed back yet.")
            }
        }
    };
    let mut out = html!(
        "<p>{}</p><p class=\"sub\">{}</p>",
        say!(
            v,
            "Dùng khi máy chủ miền ngừng và không ai đăng nhập được bằng Windows. Ghi khóa ra giấy, cất vào phong bì.",
            "For the day the domain is down and nobody can sign in with Windows. Write it on paper and keep it in an envelope."
        ),
        state
    );
    if let Some(at) = user::emergency_waiting(v.db)? {
        let at = moment(v, at);
        let text =
            say!(v, "Khóa mới tạo lúc {at} chưa được gõ lại. Khóa cũ vẫn dùng được.", "A new key from {at} was not typed back yet. The old one still works.");
        out.push(html!("<p>{}</p>{}", Mark(Look::Warn, text).html(), prove_form(v)));
    }
    let make = button(&if made.is_some() { say!(v, "Tạo khóa mới", "Make a new key") } else { say!(v, "Tạo khóa", "Make the key") }, false);
    out.push(form("base/key-new", make));
    Ok(out)
}

fn prove_form(v: &Visit) -> Html {
    form(
        "base/key-prove",
        html!(
            "{}<div class=\"row\">{}</div>",
            field(
                "key",
                &say!(v, "Gõ lại khóa từ tờ giấy", "Type the key back from the paper"),
                "",
                &say!(v, "Chữ hoa hay thường, có gạch nối hay không đều được.", "Capitals and dashes do not matter.")
            ),
            button(&say!(v, "Khóa đã được ghi đúng", "The key is written down"), true)
        ),
    )
}

fn access(v: &Visit) -> Result<Answer> {
    Ok(Answer::Page(Page {
        title: say!(v, "Ai được vào", "Who may come in"),
        sub: plain(&say!(
            v,
            "Mọi người dùng tài khoản Windows đang có. Một người thuộc nhiều nhóm thì quyền cao nhất được tính.",
            "Everybody uses their Windows account. For somebody in several groups the highest role counts."
        )),
        body: html!("{}{}", card(&say!(v, "Quyền", "Roles"), roles_card(v)?), card(&say!(v, "Khóa khẩn cấp", "Emergency key"), key_card(v)?)),
        ..Page::default()
    }))
}

/// Back to where the person was: the setup or the page for roles.
fn back(v: &Visit) -> Result<Done> {
    Ok(Done::Go(if user::setup_done(v.db)? { "/base/access" } else { "/base/setup" }.into()))
}

/// What to do next when Windows does not know the name. Who typed the domain already is not told to type it.
fn not_found(name: &str) -> (String, String) {
    if name.contains('\\') || name.contains('@') {
        return (
            format!("Windows không tìm thấy \"{name}\". Hãy xem lại tên miền và tên tài khoản hoặc nhóm."),
            format!("Windows does not find \"{name}\". Check the domain and the name of the account or group."),
        );
    }
    (
        format!("Windows không tìm thấy \"{name}\". Hãy gõ cả phần trước dấu \\, ví dụ CONGTY\\{name}."),
        format!("Windows does not find \"{name}\". Type the part before the \\ too, for example COMPANY\\{name}."),
    )
}

fn role_give(v: &Visit) -> Result<Done> {
    let name = v.sent.get("name");
    let role = Role::of(v.number("role")?).ok_or_else(|| refuse("Hãy chọn quyền.", "Choose a role."))?;
    if name.is_empty() {
        return Err(refuse("Hãy gõ tên tài khoản hoặc nhóm.", "Type the name of an account or a group."));
    }
    let found = v.found.as_ref().map_err(|e| crate::anyhow!("{e:#}"))?;
    let Some(account) = found else {
        let (vi, en) = not_found(name);
        return Err(refuse(vi, en));
    };
    user::grant(v.db, v.now, v.who, v.me, account, role)?;
    back(v)
}

fn role_take(v: &Visit) -> Result<Done> {
    user::revoke(v.db, v.now, v.who, v.me, v.number("id")?)?;
    back(v)
}

fn key_new(v: &Visit) -> Result<Done> {
    let key = user::renew_emergency(v.db, v.now, &v.who.name)?;
    let old = if user::emergency_waiting(v.db)?.is_some() {
        say!(v, " Khóa cũ còn dùng được cho đến khi bạn gõ lại khóa mới ở dưới.", " The old key works until you type the new one back below.")
    } else {
        String::new()
    };
    Ok(Done::Show(Page {
        title: say!(v, "Khóa khẩn cấp mới", "The new emergency key"),
        body: html!(
            "<section class=\"card\"><p class=\"key\">{}</p><p>{}{}</p>{}</section>",
            key,
            say!(
                v,
                "Khóa chỉ hiện một lần, phần mềm không giữ lại. Ghi ra giấy, đừng chụp ảnh hay gửi thư.",
                "It is shown once and not kept. Write it on paper; do not photograph or mail it."
            ),
            old,
            prove_form(v)
        ),
        ..Page::default()
    }))
}

fn key_prove(v: &Visit) -> Result<Done> {
    user::prove_emergency(v.db, v.now, v.sent.get("key"))?;
    db::audit(v.db, v.now, &v.who.name, "emergency.proven", "", "")?;
    back(v)
}

// ---- setup

fn setup(v: &Visit) -> Result<Answer> {
    if user::setup_done(v.db)? {
        return Ok(Answer::Go("/".into()));
    }
    let admin = user::grants(v.db)?.iter().any(|g| g.role == Role::Admin);
    let key = user::emergency_ready(v.db)?;
    let devices = count(v, "SELECT COUNT(*) FROM base_asset WHERE removed IS NULL")?;
    let steps = [
        (admin, say!(v, "Đăng nhập và quyền", "Who may come in")),
        (key, say!(v, "Khóa khẩn cấp", "Emergency key")),
        (devices > 0, say!(v, "Thiết bị đầu tiên", "First devices")),
        (false, say!(v, "Hoàn tất", "Finish")),
    ];
    let at = steps.iter().position(|s| !s.0).unwrap_or(3);
    let list: Html = steps
        .iter()
        .enumerate()
        .map(|(i, (done, name))| {
            let class = if *done {
                "done"
            } else if i == at {
                "cur"
            } else {
                "next"
            };
            html!("<li class=\"{}\"{}>{}</li>", class, if i == at { html!(" aria-current=\"step\"") } else { Html::new() }, name)
        })
        .collect();
    let left = html!(
        "<ol class=\"steps\">{}</ol><p class=\"hint\">{}</p>",
        list,
        say!(
            v,
            "Có thể đóng trang và làm tiếp sau. Chưa có gì bị khóa trước bước Hoàn tất.",
            "You can close this page and go on later. Nothing is locked before the last step."
        )
    );
    let first = html!(
        "{}{}",
        say!(
            v,
            "Thêm vài thiết bị để xem phần mềm chạy, hoặc nhập cả danh sách. Bước này có thể để sau.",
            "Add a few devices to see it work, or take in a whole list. This can wait."
        ),
        html!("<div class=\"row\">{}</div>", add_buttons(v))
    );
    let finish = html!(
        "<p>{}</p>{}",
        say!(
            v,
            "Từ lúc này chỉ những người ở danh sách trên vào được, mã cài đặt hết hiệu lực.",
            "From now on only the people of the list come in, and the setup code ends."
        ),
        form("base/setup-done", button(&say!(v, "Hoàn tất cài đặt", "Finish the setup"), admin && key))
    );
    let right = html!("{}{}{}{}", card(&steps[0].1, roles_card(v)?), card(&steps[1].1, key_card(v)?), card(&steps[2].1, first), card(&steps[3].1, finish));
    Ok(Answer::Page(Page {
        title: say!(v, "Cài đặt lần đầu", "First setup"),
        body: html!("<div class=\"setup\"><div>{}</div><div>{}</div></div>", card(&say!(v, "Các bước", "Steps"), left), right),
        ..Page::default()
    }))
}

fn setup_done(v: &Visit) -> Result<Done> {
    user::finish_setup(v.db, v.now, v.who)?;
    Ok(Done::Go("/".into()))
}

// ---- log and settings

pub fn action_name(lang: Lang, action: &str) -> String {
    let both = match action {
        "device.add" => ("thêm thiết bị", "added the device"),
        "device.change" => ("sửa thiết bị", "changed the device"),
        "device.out" => ("gỡ thiết bị", "took the device out"),
        "plan.publish" => ("công bố sơ đồ", "published the map"),
        "plan.draft" => ("bắt đầu sửa nháp sơ đồ", "began a draft of the map"),
        "plan.draft.drop" => ("bỏ nháp sơ đồ", "dropped the draft of the map"),
        "plan.picture" => ("thêm ảnh sơ đồ", "added a floor picture"),
        "device.back" => ("dùng lại thiết bị", "used the device again"),
        "device.rest" => ("báo bảo trì", "announced maintenance"),
        "device.rest-end" => ("kết thúc bảo trì", "ended maintenance"),
        "device.pause" => ("tạm dừng thiết bị", "paused the device"),
        "device.resume" => ("cho hỏi lại thiết bị", "had the device asked again"),
        "work.plan" => ("lập kế hoạch bảo trì", "planned maintenance"),
        "work.end" => ("kết thúc hoặc hủy bảo trì", "ended or called off maintenance"),
        "work.approve" => ("duyệt bảo trì", "approved maintenance"),
        "work.refuse" => ("từ chối bảo trì", "refused maintenance"),
        "duty.person" => ("lưu người trực", "saved a person on duty"),
        "duty.person.remove" => ("xóa người trực", "removed a person on duty"),
        "duty.rota" => ("lưu vòng trực", "saved a rotation"),
        "duty.rota.remove" => ("xóa vòng trực", "removed a rotation"),
        "duty.swap" => ("lưu đổi trực", "saved an exception on duty"),
        "duty.swap.remove" => ("bỏ đổi trực", "removed an exception on duty"),
        "duty.way" => ("gán kênh cảnh báo cho người", "gave a way of alerting to a person"),
        "device.import" => ("nhập danh sách thiết bị", "took in a list of devices"),
        "alert.add" => ("thêm cách báo", "added a way to alert"),
        "alert.change" => ("sửa cách báo", "changed a way to alert"),
        "alert.on" => ("bật cách báo", "switched a way to alert on"),
        "alert.off" => ("tắt cách báo", "switched a way to alert off"),
        "alert.test" => ("gửi tin thử", "sent a test"),
        "alert.remove" => ("xóa cách báo", "removed a way to alert"),
        "connect.add" => ("thêm kết nối thiết bị", "added a device connection"),
        "connect.change" => ("sửa kết nối thiết bị", "changed a device connection"),
        "connect.trust" => ("xác nhận chứng chỉ của thiết bị", "confirmed the certificate of a device"),
        "connect.on" => ("bật kết nối thiết bị", "switched a device connection on"),
        "connect.off" => ("tắt kết nối thiết bị", "switched a device connection off"),
        "connect.test" => ("thử kết nối thiết bị", "tested a device connection"),
        "probe.add" => ("thêm kiểm tra dịch vụ", "added a check of a service"),
        "probe.save" => ("sửa kiểm tra dịch vụ", "changed a check of a service"),
        "probe.remove" => ("xóa kiểm tra dịch vụ", "removed a check of a service"),
        "probe.test" => ("thử ngay một dịch vụ", "tested a service now"),
        "connect.remove" => ("xóa kết nối thiết bị", "removed a device connection"),
        "logo.save" => ("đổi biểu trưng", "changed the logo"),
        "logo.out" => ("bỏ biểu trưng", "removed the logo"),
        "screen.create" => ("tạo màn hình", "made a screen"),
        "screen.withdraw" => ("thu hồi màn hình", "withdrew a screen"),
        "role.give" => ("cho quyền", "gave a role"),
        "role.take" => ("thu hồi quyền", "took a role back"),
        "setup.key" => ("tạo mã cài đặt", "made a setup code"),
        "setup.done" => ("hoàn tất cài đặt", "finished the setup"),
        "emergency.key" => ("tạo khóa khẩn cấp", "made an emergency key"),
        "emergency.proven" => ("gõ lại khóa khẩn cấp", "typed the emergency key back"),
        "key.used" => ("đăng nhập bằng khóa", "came in with a key"),
        "key.refused" => ("khóa sai bị từ chối", "a wrong key was refused"),
        "setting.save" => ("đổi thiết lập", "changed a setting"),
        "module.on" => ("bật phần", "switched a part on"),
        "demo.on" => ("bật dữ liệu demo", "switched demo data on"),
        "demo.off" => ("tắt dữ liệu demo", "switched demo data off"),
        "module.off" => ("tắt phần", "switched a part off"),
        "incident.guide" => ("ghi hướng dẫn xử lý", "wrote an instruction"),
        "incident.guide.remove" => ("xóa hướng dẫn xử lý", "removed an instruction"),
        "incident.take" => ("nhận xử lý sự cố", "took the incident"),
        "incident.tell" => ("báo tuyến trên", "escalated it"),
        "incident.open" => ("mở sự cố", "opened the incident"),
        "incident.close" => ("kết thúc sự cố", "closed the incident"),
        "incident.note" => ("ghi chú sự cố", "wrote a note on the incident"),
        "incident.level" => ("đổi mức sự cố", "changed the level of the incident"),
        "incident.give" => ("giao sự cố cho", "gave the incident to"),
        "incident.over" => ("nhận thay sự cố", "took the incident over"),
        "incident.solution" => ("ghi cách khắc phục", "wrote down the solution"),
        "risk.add" => ("thêm rủi ro", "added the risk"),
        "risk.change" => ("sửa rủi ro", "changed the risk"),
        "risk.action-add" => ("thêm việc cần làm", "added an action"),
        "risk.action-change" => ("sửa việc cần làm", "changed an action"),
        "risk.control-add" => ("thêm biện pháp", "added a control"),
        "risk.control-change" => ("sửa biện pháp", "changed a control"),
        "risk.control-unknown" => ("không thấy biện pháp của lần thử khôi phục", "found no control for a restore test"),
        "risk.control-proof" => ("ghi bằng chứng khôi phục cho biện pháp", "added restore proof to a control"),
        "register.add" => ("thêm vào sổ hạ tầng", "added to the register"),
        "register.change" => ("sửa sổ hạ tầng", "changed the register"),
        "register.remove" => ("bỏ khỏi sổ hạ tầng", "removed from the register"),
        "register.back" => ("đưa lại vào sổ hạ tầng", "brought back to the register"),
        "register.proof" => ("ghi một lần thử khôi phục", "wrote down a restore test"),
        "register.aside" => ("bỏ nhắc một hạn", "set a reminder aside"),
        "risk.propose" => ("đề xuất đổi mức", "proposed another level"),
        "risk.accept" => ("đồng ý đổi mức", "accepted another level"),
        "risk.refuse" => ("không đồng ý đổi mức", "refused another level"),
        "risk.import" => ("nhập sổ rủi ro", "took in a risk register"),
        "setup.import" => ("nhập hạ tầng từ Excel", "set up from Excel"),
        "setup.back" => ("yêu cầu quay lại trước lần nhập", "asked to go back to before the import"),
        "setup.back.done" => ("đã quay lại trước lần nhập", "went back to before the import"),
        "setup.back.void" => ("bỏ yêu cầu quay lại vì quá 10 phút", "gave up a wish to go back after 10 minutes"),
        "setup.back.failed" => ("không quay lại được", "could not go back"),
        "data.back" => ("đưa dữ liệu về bản sao", "put a copy in the place of the data"),
        other => return other.into(),
    };
    lang.pick(both).into()
}

const LOG_PAGE: usize = 200;

fn log(v: &Visit) -> Result<Answer> {
    let (q, before) = (v.sent.get("q"), v.sent.get("before").parse().unwrap_or(i64::MAX));
    let words = fold(q);
    let mut rows = Vec::new();
    let mut last = 0;
    let mut all = v.db.prepare("SELECT id,at,who,action,ref,detail FROM base_audit WHERE id<?1 ORDER BY id DESC")?;
    let mut found = all.query([before])?;
    while let Some(r) = found.next()? {
        let (id, at, who, action, reference, detail): (i64, i64, String, String, String, String) =
            (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?);
        let name = action_name(v.lang, &action);
        if !words.is_empty() && !fold(&format!("{who} {name} {reference} {detail}")).contains(&words) {
            continue;
        }
        if rows.len() == LOG_PAGE {
            break;
        }
        last = id;
        rows.push(row(&[
            html!("<span class=\"n\">{}</span>", text::local(at).format("%d/%m/%Y %H:%M:%S").to_string()),
            plain(&who),
            plain(&name),
            two(plain(&detail), &reference),
        ]));
    }
    let full = rows.len() == LOG_PAGE;
    let heads = [say!(v, "Lúc", "When"), say!(v, "Ai", "Who"), say!(v, "Làm gì", "What"), say!(v, "Chi tiết", "Detail")];
    let find = html!(
        "<form class=\"inline\" action=\"/base/log\"><div>{}</div>{}</form>",
        field("q", &say!(v, "Lọc", "Filter"), q, ""),
        button(&say!(v, "Lọc", "Filter"), false)
    );
    let more = if full {
        let query: String = form_urlencoded::Serializer::new(String::new()).append_pair("q", q).append_pair("before", &last.to_string()).finish();
        html!("<div class=\"row\">{}</div>", link_button(&format!("/base/log?{query}"), &say!(v, "Cũ hơn", "Older")))
    } else {
        Html::new()
    };
    Ok(Answer::Page(Page {
        title: say!(v, "Nhật ký thao tác", "Audit log"),
        sub: plain(&say!(
            v,
            "Mọi thay đổi đều được ghi. Không ai sửa hay xóa được trong phần mềm.",
            "Every change is written down. Nobody can change or delete it in the product."
        )),
        body: html!(
            "<section class=\"card\">{}</section><section class=\"card\">{}{}</section>",
            find,
            table(&heads.each_ref().map(String::as_str), rows, &say!(v, "Không có dòng nào.", "Nothing here.")),
            more
        ),
        ..Page::default()
    }))
}

fn settings(v: &Visit) -> Result<Answer> {
    let one = |s: &Setting| -> Result<Html> {
        let value = setting(v, s)?;
        let (name, help) = (v.lang.pick(s.name), v.lang.pick(s.help));
        let typed = if matches!(s.usual, "on" | "off") {
            let (on, off) = (say!(v, "Bật", "On"), say!(v, "Tắt", "Off"));
            let class = if s.key == net::RANGES { "banner" } else { "hint" };
            html!("{}<p class=\"{}\">{}</p>", choice("value", name, &value, [("on".to_string(), on.as_str()), ("off".to_string(), off.as_str())]), class, help)
        } else {
            field("value", name, &value, help)
        };
        Ok(form(
            "base/setting-save",
            html!("{}<div class=\"inline\"><div>{}</div>{}</div>", hidden("key", s.key), typed, button(&say!(v, "Lưu", "Save"), false)),
        ))
    };
    let mut body = crate::demo::switch_card(v);
    for (m, p) in v.parts().filter(|(_, p)| !p.settings.is_empty()) {
        body.push(card(v.lang.pick(m.name), p.settings.iter().map(one).collect::<Result<Html>>()?));
    }
    body.push(card(&say!(v, "Mạng", "Network"), DESK.settings[..2].iter().map(one).collect::<Result<Html>>()?));
    let (good, text) = copy::state(v)?;
    let look = if good { Look::Info } else { Look::Warn };
    body.push(card(
        &say!(v, "Sao lưu dữ liệu", "Copies of the data"),
        html!("<p>{}</p>{}", Mark(look, text).html(), DESK.settings[2..4].iter().map(one).collect::<Result<Html>>()?),
    ));
    body.push(card(&say!(v, "Tổ chức", "Organisation"), html!("{}{}", DESK.settings[4..5].iter().map(one).collect::<Result<Html>>()?, brand::form_of(v)?)));
    body.push(card(&say!(v, "Thiết bị", "Devices"), DESK.settings[5..].iter().map(one).collect::<Result<Html>>()?));
    let rows = v
        .every
        .iter()
        .map(|m| {
            let on = v.modules.iter().any(|x| x.id == m.id);
            let (state, act) = if on {
                (Mark(Look::Good, say!(v, "Đang bật", "On")), say!(v, "Tắt", "Switch off"))
            } else {
                (Mark(Look::Quiet, say!(v, "Đang tắt", "Off")), say!(v, "Bật", "Switch on"))
            };
            let change = form(
                "base/module-switch",
                html!("{}{}<button class=\"btn small\">{}</button>", hidden("module", m.id), hidden("to", if on { "off" } else { "on" }), act),
            );
            row(&[plain(v.lang.pick(m.name)), state.html(), change])
        })
        .collect();
    let heads = [say!(v, "Phần", "Part"), say!(v, "Tình trạng", "State"), String::new()];
    body.push(card(
        &say!(v, "Các phần", "Parts"),
        html!(
            "<p class=\"sub\">{}</p>{}",
            say!(
                v,
                "Tắt một phần thì trang và việc chạy ngầm của phần đó dừng, dữ liệu vẫn được giữ.",
                "A part that is off has no page and no work in the background; its data stays."
            ),
            table(&heads.each_ref().map(String::as_str), rows, "")
        ),
    ));
    let version = env!("CARGO_PKG_VERSION");
    let zone = text::local(v.now).format("%H:%M, UTC%:z").to_string();
    Ok(Answer::Page(Page {
        title: say!(v, "Thiết lập", "Settings"),
        sub: plain(&say!(v, "Phiên bản {version} · giờ của máy chủ: {zone}", "Version {version} · time of the server: {zone}")),
        body,
        ..Page::default()
    }))
}

fn setting_save(v: &Visit) -> Result<Done> {
    set_setting(v, v.sent.get("key"), v.sent.get("value"))?;
    Ok(Done::Go("/base/settings".into()))
}

/// Whether the product or a module that is on has a setting of this name.
pub fn has_setting(v: &Visit, key: &str) -> bool {
    v.parts().flat_map(|(_, p)| p.settings).chain(DESK.settings).any(|s| s.key == key)
}

/// Changes one setting of the product or of a module that is on, with its check and the audit line.
/// False: it had this value already.
pub fn set_setting(v: &Visit, key: &str, value: &str) -> Result<bool> {
    let Some(s) = v.parts().flat_map(|(_, p)| p.settings).chain(DESK.settings).find(|s| s.key == key) else {
        return Err(refuse("Không có thiết lập này.", "There is no such setting."));
    };
    if !(s.valid)(value) {
        let (vi, en) = s.help;
        return Err(refuse(format!("Giá trị này không dùng được. {vi}"), format!("This value cannot be used. {en}")));
    }
    let old = setting(v, s)?;
    if old == value {
        return Ok(false);
    }
    db::set(v.db, key, value)?;
    db::audit(v.db, v.now, &v.who.name, "setting.save", key, &format!("{old} → {value}"))?;
    Ok(true)
}

fn module_switch(v: &Visit) -> Result<Done> {
    let (id, to) = (v.sent.get("module"), v.sent.get("to"));
    if !v.every.iter().any(|m| m.id == id) || !matches!(to, "on" | "off") {
        return Err(refuse("Không có phần này.", "There is no such part."));
    }
    db::set(v.db, &format!("module.{id}"), to)?;
    db::audit(v.db, v.now, &v.who.name, &format!("module.{to}"), id, "")?;
    Ok(Done::Go("/base/settings".into()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn who_typed_the_domain_is_not_told_to_type_it() {
        assert!(super::not_found("nhom-it").0.contains("CONGTY\\nhom-it"));
        for name in ["DEMO\\it", "it@demo.local"] {
            let (vi, en) = super::not_found(name);
            assert!(!vi.contains("CONGTY") && !en.contains("COMPANY"), "{vi} {en}");
        }
    }
}

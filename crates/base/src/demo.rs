//! The demo: made-up data in a file of their own. While it is switched on, pages and TV screens show that file instead of
//! the real one. The real monitoring goes on, and its alerts are sent as always. Nothing of the demo is ever sent or asked.

use crate::{
    Result, db,
    desk::{Done, Visit, button, card, form, hidden, refuse},
    html,
    html::Html,
    say,
};
use rusqlite::Connection;

/// The setting with which an administrator switches it on.
pub const ON: &str = "demo.on";
/// The name of the file. The service writes it down when the file is ready.
pub const FILE: &str = "demo.file";

/// What the base shows and changes here is always real: it decides who comes in and how the software runs.
const REAL: &[&str] = &[
    "screens",
    "screen-add",
    "screen-close",
    "access",
    "role-give",
    "role-take",
    "key-new",
    "key-prove",
    "log",
    "auditor",
    "settings",
    "setting-save",
    "setup",
    "setup-done",
    "logo",
    "logo-save",
    "module-switch",
    "demo-switch",
];

/// What a page has to do with the demo.
#[derive(Clone, Copy, PartialEq)]
pub enum Demo {
    Off,
    /// The page shows made-up data.
    Shown,
    /// The demo is on, and this page shows real data all the same.
    Behind,
}

/// Where alerts go is real too.
pub(crate) fn real(module: &str, path: &str) -> bool {
    module == "alert" || module == "base" && REAL.contains(&path)
}

/// What the base does by itself and a demo needs too.
pub const JOB: &crate::job::Job = &crate::work::JOB;

pub fn on(db: &Connection) -> Result<bool> {
    Ok(db::setting(db, ON)?.as_deref() == Some("1"))
}

/// The file of the demo, if it is on and ready.
pub(crate) fn open(real: &Connection) -> Result<Option<Connection>> {
    if !on(real)? {
        return Ok(None);
    }
    let Some(name) = db::setting(real, FILE)?.filter(|n| !n.is_empty()) else { return Ok(None) };
    let Some(path) = real.path().map(|p| std::path::Path::new(p).with_file_name(name)) else { return Ok(None) };
    if path.is_file() { db::open(&path).map(Some) } else { Ok(None) }
}

const MARK: &str = "of-demo";

/// Every form of a page with made-up data says so. The numbers of devices are the same there as in the real data.
pub(crate) fn mark(v: &Visit, page: Html) -> Html {
    const FORM: &str = "<form method=\"post\"";
    if v.demo != Demo::Shown {
        return page;
    }
    let mut parts = page.text().split(FORM);
    let mut out = parts.next().unwrap_or("").to_string();
    for part in parts {
        let (tag, rest) = part.split_once('>').unwrap_or((part, ""));
        out += &format!("{FORM}{tag}><input type=\"hidden\" name=\"{MARK}\" value=\"1\">{rest}");
    }
    Html::trusted(out)
}

/// Whether this form was filled in on a page of the other kind: made-up for real data, or real for made-up.
pub(crate) fn crossed(v: &Visit) -> bool {
    (v.sent.get(MARK) == "1") != (v.demo == Demo::Shown)
}

/// Above every page while the demo is on.
pub(crate) fn banner(v: &Visit) -> Html {
    let text = match v.demo {
        Demo::Off => return Html::new(),
        Demo::Shown => say!(
            v,
            "Dữ liệu giả, tự thay đổi liên tục. Không gửi cảnh báo nào cho dữ liệu này.",
            "Made-up data that changes all the time. No alert is sent for it."
        ),
        Demo::Behind => say!(v, "Dữ liệu demo đang bật. Riêng trang này hiện dữ liệu thật.", "Demo data is switched on. This page shows real data."),
    };
    html!("<p class=\"banner demo\"><b>DEMO</b> {}</p>", text)
}

pub(crate) fn switch_card(v: &Visit) -> Html {
    let on = v.demo != Demo::Off;
    let text = if on {
        say!(
            v,
            "Đang bật. Mọi trang và màn hình TV hiện dữ liệu giả. Giám sát thật vẫn chạy và vẫn gửi cảnh báo.",
            "On. Every page and TV screen shows made-up data. The real monitoring goes on and still sends its alerts."
        )
    } else {
        say!(
            v,
            "Cho xem phần mềm với thiết bị và sự cố giả, tự thay đổi liên tục. Dữ liệu giả nằm trong tệp riêng và bị xóa khi tắt.",
            "Shows the software with made-up devices and faults that change all the time. They are kept in a file of their own, which is deleted when this is switched off."
        )
    };
    let name = if on { say!(v, "Tắt dữ liệu demo", "Switch demo data off") } else { say!(v, "Bật dữ liệu demo", "Switch demo data on") };
    let act = form("base/demo-switch", html!("{}{}", hidden("to", if on { "0" } else { "1" }), button(&name, true)));
    card(&say!(v, "Dữ liệu demo", "Demo data"), html!("<p>{}</p>{}", text, act))
}

pub(crate) fn switch(v: &Visit) -> Result<Done> {
    let to = v.sent.get("to");
    if !matches!(to, "0" | "1") {
        return Err(refuse("Chỉ bật hoặc tắt.", "Only on or off."));
    }
    db::set(v.db, ON, to)?;
    db::audit(v.db, v.now, &v.who.name, if to == "1" { "demo.on" } else { "demo.off" }, "", "")?;
    Ok(Done::Go(if to == "1" { "/" } else { "/base/settings" }.into()))
}

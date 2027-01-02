//! The page "Find devices": the range to look at, the looks that were done, and what one of them found.

use crate::{ask, find};
use base::{Result, demo::Demo, desk::*, html, html::Html, net, park, rusqlite::OptionalExtension, say, user::Role};
use std::{
    collections::{HashMap, HashSet},
    net::Ipv4Addr,
};

struct Look {
    id: i64,
    by: String,
    range: String,
    asked: i64,
    began: Option<i64>,
    ended: Option<i64>,
    total: i64,
    done: i64,
    fault: String,
    /// What was asked, if it was a list of addresses.
    list: Vec<ask::Target>,
}

impl Look {
    fn name(&self, v: &Visit) -> String {
        match (self.list.len(), &self.range) {
            (0 | 1, one) => one.clone(),
            (n, first) => say!(v, "{n} địa chỉ từ {first}", "{n} addresses from {first}"),
        }
    }
}

fn looks(v: &Visit) -> Result<Vec<Look>> {
    Ok(v.db
        .prepare_cached("SELECT id,began_by,range,asked_at,began,ended,total,done,fault,targets FROM monitor_find ORDER BY id DESC")?
        .query_map([], |r| {
            Ok(Look {
                id: r.get(0)?,
                by: r.get(1)?,
                range: r.get(2)?,
                asked: r.get(3)?,
                began: r.get(4)?,
                ended: r.get(5)?,
                total: r.get(6)?,
                done: r.get(7)?,
                fault: r.get(8)?,
                list: ask::list(&r.get::<_, String>(9)?).unwrap_or_default(),
            })
        })?
        .collect::<base::rusqlite::Result<_>>()?)
}

/// Where a look stands, in words.
fn state(v: &Visit, l: &Look) -> String {
    let (done, total) = (l.done, l.total);
    let how_far = say!(v, "{done} trên {total}", "{done} of {total}");
    match (l.ended, l.fault.as_str()) {
        (None, _) if l.began.is_none() => say!(v, "Đang chờ dịch vụ nền", "Waiting for the service in the background"),
        (None, _) => say!(v, "Đang tìm: {how_far}", "Looking: {how_far}"),
        (_, "stopped") => say!(v, "Đã dừng ở {how_far}", "Stopped at {how_far}"),
        (_, "cut") => say!(v, "Bị ngắt ở {how_far} vì dịch vụ nền dừng", "Cut off at {how_far} because the service stopped"),
        (_, "late") => say!(v, "Không chạy: dịch vụ nền không nhận kịp", "Not run: the service in the background did not take it up in time"),
        (_, "noping") => {
            say!(v, "Xong, nhưng máy chủ không gửi được ping: chỉ thử các cổng", "Done, but this server could not ping: only the ports were tried")
        }
        (_, "off") => say!(v, "Dừng ở {how_far}: việc hỏi cả dải đang tắt", "Ended at {how_far}: asking whole ranges is switched off"),
        (_, "range") => say!(v, "Không chạy: dải địa chỉ không hợp lệ", "Not run: the range is not valid"),
        _ => say!(v, "Xong: {how_far}", "Done: {how_far}"),
    }
}

fn looks_like(v: &Visit, kind: &str) -> String {
    match kind {
        "printer" => say!(v, "máy in", "a printer"),
        "router" => say!(v, "bộ định tuyến MikroTik", "a MikroTik router"),
        "camera" => say!(v, "camera", "a camera"),
        "phone" => say!(v, "điện thoại", "a phone"),
        "windows" => say!(v, "máy Windows", "a Windows computer"),
        "proxmox" => say!(v, "máy chủ Proxmox", "a Proxmox server"),
        "database" => say!(v, "máy chủ dữ liệu", "a database server"),
        "ssh" => say!(v, "máy Linux hoặc thiết bị mạng", "Linux or a network device"),
        _ => say!(v, "chưa rõ", "unknown"),
    }
}

/// What one look found: first what is new, with a box to tick, then what the list has already.
fn result(v: &Visit, l: &Look) -> Result<Html> {
    let listed: HashMap<String, ask::Listed> = ask::listed(v.db)?.into_iter().map(|a| (park::host(&a.address), a)).collect();
    type Row = (String, String, Option<f64>, String, String);
    let mut all: Vec<Row> =
        v.db.prepare_cached("SELECT ip,name,ms,ports,kind FROM monitor_found WHERE find=?1")?
            .query_map([l.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
            .collect::<base::rusqlite::Result<_>>()?;
    all.sort_by_key(|r| r.0.parse::<Ipv4Addr>().ok());
    // A box is offered only when the look is over: the page is loaded again while it runs, and ticks would be lost.
    let tick = l.ended.is_some() && v.may(Role::Operator);
    let (mut new, mut here, mut more) = (Vec::new(), Vec::new(), false);
    let answered: HashSet<String> = all.iter().map(|r| r.0.clone()).collect();
    let box_of = |ip: &str| html!("<label><input type=\"checkbox\" name=\"ip\" value=\"{}\"> {}</label>", ip, ip);
    for (ip, name, ms, ports, kind) in all {
        // Ports that were written down and did not answer are worth knowing.
        let open: HashSet<&str> = ports.split(", ").collect();
        let shut: Vec<String> =
            l.list.iter().filter(|t| t.ip.to_string() == ip).flat_map(|t| &t.ports).map(u16::to_string).filter(|p| !open.contains(p.as_str())).collect();
        let shut = shut.join(", ");
        let seen = match (ports.is_empty(), shut.is_empty()) {
            (_, true) => ports.clone(),
            (true, _) => say!(v, "không mở: {shut}", "not open: {shut}"),
            _ => say!(v, "{ports}; không mở: {shut}", "{ports}; not open: {shut}"),
        };
        let ms = ms.map_or_else(String::new, |ms| format!("{} ms", v.lang.num(ms, 0)));
        match listed.get(&park::host(&ip)).or_else(|| listed.get(&park::host(&name))) {
            Some(a) => {
                let g = if l.list.is_empty() { ask::Gain::default() } else { ask::gain(a, &ip, &name, &kind, &ports) };
                let gets: Vec<&str> = [g.name.as_deref(), g.kind, g.note.as_deref()].into_iter().flatten().collect();
                let first = if tick && !g.is_none() && park::host(&a.address) == ip { box_of(&ip) } else { plain(&ip) };
                more |= !g.is_none();
                here.push(row(&[first, link(&format!("/base/device/{}", a.id), &a.name), plain(&ms), plain(&seen), plain(&gets.join(", "))]));
            }
            None => {
                let first = if tick { box_of(&ip) } else { plain(&ip) };
                new.push(row(&[first, plain(&name), plain(&ms), plain(&seen), plain(&looks_like(v, &kind))]));
            }
        }
    }
    let (address, name, time, open) =
        (say!(v, "Địa chỉ", "Address"), say!(v, "Tên", "Name"), say!(v, "Phản hồi", "Answer time"), say!(v, "Cổng mở", "Open ports"));
    let like = say!(v, "Có vẻ là", "Looks like");
    let any = tick && (!new.is_empty() || more);
    let fresh = table(
        &[&address, &name, &time, &open, &like],
        new,
        &if l.ended.is_none() {
            say!(v, "Chưa thấy gì.", "Nothing found yet.")
        } else {
            say!(v, "Không có thiết bị mới nào.", "There is no new device.")
        },
    );
    let (range, now) = (l.name(v), state(v, l));
    let mut body = card(&say!(v, "Thiết bị mới trong {range}", "New devices in {range}"), html!("<p>{}</p>{}", now, fresh));
    if !here.is_empty() {
        let gets = say!(v, "Sẽ bổ sung", "Will be added");
        body.push(card(&say!(v, "Đã có trong danh sách", "Already in the list"), table(&[&address, &name, &time, &open, &gets], here, "")));
    }
    let gone: Vec<String> =
        l.list.iter().take(l.done as usize).filter(|t| !answered.contains(&t.ip.to_string())).map(|t| format!("{} {}", t.ip, t.name)).collect();
    if !gone.is_empty() {
        let n = gone.len();
        let all = gone.iter().map(|g| html!("<li>{}</li>", g.trim())).collect::<Html>();
        body.push(card(&say!(v, "Không trả lời: {n}", "No answer: {n}"), html!("<ul>{}</ul>", all)));
    }
    if !l.list.is_empty() && v.may(Role::Admin) && v.modules.iter().any(|m| m.id == "connect") {
        let text = say!(
            v,
            "Ping và cổng không cho biết hãng, model. Muốn có, hãy thêm một kết nối chỉ đọc (SNMP hoặc API) cho đúng các địa chỉ này.",
            "An echo and a port do not tell the maker and the model. For these, add a connection that only reads (SNMP or API) for just these addresses."
        );
        body.push(card(
            &say!(v, "Hãng và model", "Maker and model"),
            html!("<p>{}</p>{}", text, link_button("/connect/links", &say!(v, "Kết nối thiết bị", "Device connections"))),
        ));
    }
    if any {
        let whole = html!("<p><label><input type=\"checkbox\" data-all=\"ip\"> {}</label></p>", say!(v, "Chọn tất cả", "Tick all"));
        body = form(
            "monitor/find-take",
            html!(
                "{}{}{}<div class=\"row\">{}</div>",
                hidden("id", l.id),
                whole,
                body,
                button(&say!(v, "Nhập các thiết bị đã chọn", "Take in the ticked devices"), true)
            ),
        );
    }
    Ok(body)
}

pub fn find(v: &Visit) -> Result<Answer> {
    let all = looks(v)?;
    let shown = match v.id {
        Some(id) => match all.iter().find(|l| l.id == id) {
            Some(l) => Some(l),
            None => return Ok(Answer::Missing),
        },
        None => all.first(),
    };
    let mut body = Html::new();
    if v.may(Role::Admin) {
        body.push(list_form(v, ""));
        if net::ranges_on(v.db)? {
            let warn = say!(
                v,
                "Hỏi cả dải thường bị hệ thống an ninh xem là dò mạng. Hãy báo trước cho bộ phận an ninh, hoặc gửi danh sách địa chỉ ở trên.",
                "Security systems usually take a look at a whole range for an attack. Tell the security team first, or use the list of addresses above."
            );
            let hint = say!(v, "Dạng a.b.c.5, a.b.c.10-50 hoặc a.b.c.0/24", "As a.b.c.5, a.b.c.10-50 or a.b.c.0/24");
            let fields = html!(
                "<p class=\"banner\">{}</p>{}<div class=\"row\">{}</div>",
                warn,
                field("range", &say!(v, "Dải địa chỉ", "Range of addresses"), "", &hint),
                button(&say!(v, "Hỏi cả dải", "Ask the whole range"), false)
            );
            body.push(card(&say!(v, "Cả một dải", "A whole range"), form("monitor/find-start", fields)));
        }
    }
    let mut right = Html::new();
    if let Some(l) = shown {
        if l.ended.is_none() {
            right.push(link_button(&format!("/monitor/find/{}", l.id), &say!(v, "Xem tiến độ mới", "Look again")));
            right.push(form("monitor/find-stop", html!("{}{}", hidden("id", l.id), button(&say!(v, "Dừng", "Stop"), false))));
        }
        body.push(result(v, l)?);
    }
    let rows = all
        .iter()
        .map(|l| row(&[link(&format!("/monitor/find/{}", l.id), &l.name(v)), plain(&moment(v, l.asked)), plain(&l.by), plain(&state(v, l))]))
        .collect();
    let heads = [say!(v, "Địa chỉ", "Addresses"), say!(v, "Lúc", "When"), say!(v, "Người bắt đầu", "Started by"), say!(v, "Tình trạng", "State")];
    body.push(card(
        &say!(v, "Các lần tìm", "Looks"),
        table(&heads.each_ref().map(String::as_str), rows, &say!(v, "Chưa tìm lần nào.", "Nothing was looked at yet.")),
    ));
    Ok(Answer::Page(Page {
        title: say!(v, "Tìm thiết bị", "Find devices"),
        sub: plain(&say!(
            v,
            "Hỏi đúng các địa chỉ bạn ghi ra, rồi nhận thiết bị trả lời vào danh sách.",
            "Asks just the addresses you write down and takes what answers into the list."
        )),
        right,
        body,
        ..Page::default()
    }))
}

fn list_form(v: &Visit, text: &str) -> Html {
    let hint = say!(
        v,
        "Mỗi dòng một địa chỉ, rồi cổng cần hỏi, rồi tên nếu có. Ví dụ: 192.168.1.5 22,443 Switch tầng 1. Có thể dán từ Excel.",
        "One address on each line, then the ports to ask, then a name if there is one. For example: 192.168.1.5 22,443 Switch floor 1. It can be pasted from Excel."
    );
    let fields = html!(
        "{}<p class=\"hint\">{}</p><div class=\"row\">{}</div>",
        area("list", &say!(v, "Danh sách địa chỉ", "List of addresses"), text),
        hint,
        button(&say!(v, "Xem trước", "Look first"), true)
    );
    html!("<section class=\"card\">{}</section>", form("monitor/find-list", fields))
}

/// Shows what would be sent where. Nothing is sent and nothing is written down yet.
pub fn list(v: &Visit) -> Result<Done> {
    let all = ask::list(v.sent.raw("list"))?;
    let (n, minutes) = (all.len(), (all.len() as u64 * (ask::PAUSE.as_secs() + 1)).div_ceil(60));
    let from = net::own(all.iter().map(|t| t.ip)).join(", ");
    let listed: HashMap<String, String> = ask::listed(v.db)?.into_iter().map(|a| (park::host(&a.address), a.name)).collect();
    let rows = all
        .iter()
        .map(|t| {
            let ip = t.ip.to_string();
            let ports: Vec<String> = t.ports.iter().map(u16::to_string).collect();
            let sent = if ports.is_empty() { "ping".to_string() } else { format!("ping, TCP {}", ports.join(", ")) };
            row(&[plain(&ip), plain(&t.name), plain(&sent), plain(listed.get(&ip).map_or("", String::as_str))])
        })
        .collect();
    let heads = [say!(v, "Địa chỉ", "Address"), say!(v, "Tên", "Name"), say!(v, "Sẽ gửi", "Will be sent"), say!(v, "Trong danh sách", "In the list")];
    let what = say!(
        v,
        "Máy chủ này ({from}) hỏi từng địa chỉ một, cách nhau 1 giây: một ping (thử lại một lần nếu im lặng) và một kết nối TCP tới đúng các cổng ghi ở đây. Không gửi dữ liệu vào cổng, không đăng nhập, không hỏi cổng hay địa chỉ nào khác. Tên được hỏi từ DNS của máy chủ nếu bạn không ghi. Mất khoảng {minutes} phút nếu thiết bị trả lời.",
        "This server ({from}) asks one address after the other, 1 second apart: one ping (once more if there is silence) and one TCP connection to just the ports written here. It sends nothing to a port, does not sign in and asks no other port or address. The name comes from the DNS of the server if you wrote none. It takes about {minutes} min if the devices answer."
    );
    let go = form(
        "monitor/find-go",
        html!("{}{}", hidden("list", ask::text(&all).as_str()), button(&say!(v, "Hỏi {n} địa chỉ này", "Ask these {n} addresses"), true)),
    );
    Ok(Done::Show(Page {
        title: say!(v, "Sẽ gửi gì, tới đâu", "What is sent where"),
        sub: plain(&say!(v, "Chưa gửi gì.", "Nothing was sent yet.")),
        right: link_button("/monitor/find", &say!(v, "Quay lại", "Back")),
        body: html!(
            "<section class=\"card\"><p>{}</p>{}</section>{}",
            what,
            go,
            card(&say!(v, "{n} địa chỉ", "{n} addresses"), table(&heads.each_ref().map(String::as_str), rows, ""))
        ),
        ..Page::default()
    }))
}

/// The demo never reaches out.
fn real(v: &Visit) -> Result<()> {
    if v.demo == Demo::Shown {
        return Err(refuse("Đang là dữ liệu demo. Hãy tắt demo để tìm thiết bị thật.", "This is demo data. Switch it off to look for real devices."));
    }
    Ok(())
}

pub fn go(v: &Visit) -> Result<Done> {
    real(v)?;
    let id = find::ask_list(v.db, v.now, &v.who.name, v.sent.raw("list"))?;
    Ok(Done::Go(format!("/monitor/find/{id}")))
}

pub fn start(v: &Visit) -> Result<Done> {
    real(v)?;
    let id = find::ask(v.db, v.now, &v.who.name, v.sent.get("range"))?;
    Ok(Done::Go(format!("/monitor/find/{id}")))
}

pub fn stop(v: &Visit) -> Result<Done> {
    let id = v.number("id")?;
    find::end(v.db, v.now, &v.who.name, id)?;
    Ok(Done::Go(format!("/monitor/find/{id}")))
}

pub fn take(v: &Visit) -> Result<Done> {
    let id = v.number("id")?;
    let ips: Vec<&str> = v.sent.all("ip").collect();
    if ips.is_empty() {
        return Err(refuse("Chưa chọn thiết bị nào.", "No device is ticked."));
    }
    let list: Option<bool> = v.db.query_row("SELECT targets<>'' FROM monitor_find WHERE id=?1", [id], |r| r.get(0)).optional()?;
    let Some(list) = list else {
        return Err(refuse("Trang này đã cũ. Hãy tải lại trang.", "This page is out of date. Load it again."));
    };
    let mut o = find::take_in(v.db, v.now, &v.who.name, id, &ips)?;
    let mut filled = Vec::new();
    if list {
        let more = ask::fill(v.db, v.now, &v.who.name, id, &ips)?;
        filled = more.changed.into_iter().filter(|n| !o.added.contains(n)).collect();
        o.left.extend(more.left);
    }
    let (added, same, left) = (o.added.len(), o.same, o.left.len());
    let rows = o.left.iter().map(|n| row(&[plain(&n.name), plain(v.lang.pick((&n.why.0, &n.why.1)))])).collect();
    let heads = [say!(v, "Tên", "Name"), say!(v, "Lý do", "Reason")];
    let mut body = card(&say!(v, "Thiết bị mới", "New devices"), html!("<p>{}</p>", o.added.join(", ")));
    if !filled.is_empty() {
        body.push(card(&say!(v, "Đã bổ sung", "Filled in"), html!("<p>{}</p>", filled.join(", "))));
    }
    if left > 0 {
        body.push(card(&say!(v, "Không nhập được", "Not taken in"), table(&heads.each_ref().map(String::as_str), rows, "")));
    }
    Ok(Done::Show(Page {
        title: say!(v, "Đã nhập thiết bị", "The devices were taken in"),
        sub: plain(&say!(v, "{added} thiết bị mới, {same} đã có, {left} không nhập được.", "{added} new, {same} there already, {left} not taken in.")),
        right: html!(
            "{}{}",
            link_button(&format!("/monitor/find/{id}"), &say!(v, "Quay lại", "Back")),
            link_button("/base/devices", &say!(v, "Xem thiết bị", "See the devices"))
        ),
        body,
        ..Page::default()
    }))
}

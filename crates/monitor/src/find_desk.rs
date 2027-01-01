//! The page "Find devices": the range to look at, the looks that were done, and what one of them found.

use crate::find;
use base::{Result, demo::Demo, desk::*, html, html::Html, park, rusqlite::OptionalExtension, say, user::Role};
use std::{collections::HashMap, net::Ipv4Addr};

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
}

fn looks(v: &Visit) -> Result<Vec<Look>> {
    Ok(v.db
        .prepare_cached("SELECT id,began_by,range,asked_at,began,ended,total,done,fault FROM monitor_find ORDER BY id DESC")?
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
    let mut listed: HashMap<String, (i64, String)> = HashMap::new();
    for row in
        v.db.prepare_cached("SELECT id,name,address FROM base_asset WHERE removed IS NULL")?
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
    {
        let (id, name, address) = row?;
        listed.insert(park::host(&address), (id, name));
    }
    type Row = (String, String, Option<f64>, String, String);
    let mut all: Vec<Row> =
        v.db.prepare_cached("SELECT ip,name,ms,ports,kind FROM monitor_found WHERE find=?1")?
            .query_map([l.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
            .collect::<base::rusqlite::Result<_>>()?;
    all.sort_by_key(|r| r.0.parse::<Ipv4Addr>().ok());
    // A box is offered only when the look is over: the page is loaded again while it runs, and ticks would be lost.
    let tick = l.ended.is_some() && v.may(Role::Operator);
    let (mut new, mut here) = (Vec::new(), Vec::new());
    for (ip, name, ms, ports, kind) in all {
        let ms = ms.map_or_else(String::new, |ms| format!("{} ms", v.lang.num(ms, 0)));
        match listed.get(&park::host(&ip)).or_else(|| listed.get(&park::host(&name))) {
            Some((id, known)) => here.push(row(&[plain(&ip), link(&format!("/base/device/{id}"), known), plain(&ms), plain(&ports)])),
            None => {
                let first = if tick { html!("<label><input type=\"checkbox\" name=\"ip\" value=\"{}\"> {}</label>", ip, ip) } else { plain(&ip) };
                new.push(row(&[first, plain(&name), plain(&ms), plain(&ports), plain(&looks_like(v, &kind))]));
            }
        }
    }
    let (address, name, time, open) =
        (say!(v, "Địa chỉ", "Address"), say!(v, "Tên", "Name"), say!(v, "Phản hồi", "Answer time"), say!(v, "Cổng mở", "Open ports"));
    let like = say!(v, "Có vẻ là", "Looks like");
    let any = !new.is_empty();
    let fresh = table(
        &[&address, &name, &time, &open, &like],
        new,
        &if l.ended.is_none() {
            say!(v, "Chưa thấy gì.", "Nothing found yet.")
        } else {
            say!(v, "Không có thiết bị mới nào.", "There is no new device.")
        },
    );
    let fresh = if tick && any {
        form("monitor/find-take", html!("{}{}{}", hidden("id", l.id), fresh, button(&say!(v, "Nhập các thiết bị đã chọn", "Take in the ticked devices"), true)))
    } else {
        fresh
    };
    let (range, now) = (&l.range, state(v, l));
    let mut body = card(&say!(v, "Thiết bị mới trong {range}", "New devices in {range}"), html!("<p>{}</p>{}", now, fresh));
    if !here.is_empty() {
        body.push(card(&say!(v, "Đã có trong danh sách", "Already in the list"), table(&[&address, &name, &time, &open], here, "")));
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
        let warn = say!(
            v,
            "Việc dò mạng có thể làm hệ thống phát hiện xâm nhập báo động. Hãy báo trước cho người theo dõi hệ thống đó.",
            "Looking at a network can set off an intrusion detection system. Tell the people who watch it first."
        );
        let hint = say!(v, "Dạng a.b.c.5, a.b.c.10-50 hoặc a.b.c.0/24", "As a.b.c.5, a.b.c.10-50 or a.b.c.0/24");
        let fields = html!(
            "<p class=\"banner\">{}</p>{}<div class=\"row\">{}</div>",
            warn,
            field("range", &say!(v, "Dải địa chỉ", "Range of addresses"), "", &hint),
            button(&say!(v, "Bắt đầu tìm", "Start looking"), true)
        );
        body.push(html!("<section class=\"card\">{}</section>", form("monitor/find-start", fields)));
    }
    let mut right = Html::new();
    if let Some(l) = shown {
        if l.ended.is_none() {
            right.push(link_button(&format!("/monitor/find/{}", l.id), &say!(v, "Xem tiến độ mới", "Look again")));
            right.push(form("monitor/find-stop", html!("{}{}", hidden("id", l.id), button(&say!(v, "Dừng", "Stop"), false))));
        }
        body.push(result(v, l)?);
    }
    let rows =
        all.iter().map(|l| row(&[link(&format!("/monitor/find/{}", l.id), &l.range), plain(&moment(v, l.asked)), plain(&l.by), plain(&state(v, l))])).collect();
    let heads = [say!(v, "Dải", "Range"), say!(v, "Lúc", "When"), say!(v, "Người bắt đầu", "Started by"), say!(v, "Tình trạng", "State")];
    body.push(card(
        &say!(v, "Các lần tìm", "Looks"),
        table(&heads.each_ref().map(String::as_str), rows, &say!(v, "Chưa tìm lần nào.", "Nothing was looked at yet.")),
    ));
    Ok(Answer::Page(Page {
        title: say!(v, "Tìm thiết bị", "Find devices"),
        sub: plain(&say!(v, "Thiết bị trả lời trong một dải địa chỉ mà danh sách chưa có.", "Devices that answer in a range and are not in the list yet.")),
        right,
        body,
        ..Page::default()
    }))
}

pub fn start(v: &Visit) -> Result<Done> {
    // The demo never reaches out.
    if v.demo == Demo::Shown {
        return Err(refuse("Đang là dữ liệu demo. Hãy tắt demo để tìm thiết bị thật.", "This is demo data. Switch it off to look for real devices."));
    }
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
    if v.db.query_row("SELECT id FROM monitor_find WHERE id=?1", [id], |r| r.get::<_, i64>(0)).optional()?.is_none() {
        return Err(refuse("Trang này đã cũ. Hãy tải lại trang.", "This page is out of date. Load it again."));
    }
    let o = find::take_in(v.db, v.now, &v.who.name, id, &ips)?;
    let (added, same, left) = (o.added.len(), o.same, o.left.len());
    let rows = o.left.iter().map(|n| row(&[plain(&n.name), plain(v.lang.pick((&n.why.0, &n.why.1)))])).collect();
    let heads = [say!(v, "Tên", "Name"), say!(v, "Lý do", "Reason")];
    let mut body = card(&say!(v, "Thiết bị mới", "New devices"), html!("<p>{}</p>", o.added.join(", ")));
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

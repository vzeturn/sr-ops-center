//! The messages and the rules.

use crate::{eventlog, receive, rules::RULES, rules::rule};
use base::{
    DAY, HOUR, Result, db,
    desk::{
        Act, Answer, Done, Fact, Look, Mark, Page, Part, Setting, Talk, View, Visit, button, card, choice, field, form, hidden, link, moment, plain, query,
        refuse, row, table, two,
    },
    html,
    html::Html,
    rusqlite::{OptionalExtension, params},
    say,
    user::Role,
};

const PAGE: usize = 100;

const SETTINGS: &[Setting] = &[
    Setting {
        key: receive::ON,
        name: ("Nhận syslog", "Receive syslog"),
        help: ("Nhận tin nhắn của thiết bị có trong danh sách. Thường là tắt.", "Receives the messages of listed devices. Usually off."),
        usual: "off",
        valid: |v| matches!(v, "on" | "off"),
    },
    Setting {
        key: receive::PORT,
        name: ("Cổng syslog", "Syslog port"),
        help: ("Cả UDP và TCP. Thường là 514.", "UDP and TCP. Usually 514."),
        usual: receive::USUAL_PORT,
        valid: |v| v.parse::<u16>().is_ok_and(|p| p > 0),
    },
    Setting {
        key: eventlog::ON,
        name: ("Đọc nhật ký sự kiện Windows", "Read the Windows Event Log"),
        help: (
            "Chỉ đọc, trên máy chạy phần mềm này, gồm cả sự kiện các máy khác chuyển tiếp về. Mỗi lần bật lại đọc từ một giờ trước; lâu hơn thì không đọc. Thường là tắt.",
            "Reading only, on the machine that runs this software, with the events other machines forward to it. Switched on again, it starts one hour back; what is older is not read. Usually off.",
        ),
        usual: "off",
        valid: |v| matches!(v, "on" | "off"),
    },
    Setting {
        key: eventlog::CHANNELS,
        name: ("Kênh nhật ký sự kiện", "Event log channels"),
        help: (
            "Cách nhau bằng dấu phẩy. Thường là ForwardedEvents, Security, Application. Thêm System để thấy dịch vụ mới cài trên chính máy này.",
            "Separated by commas. Usually ForwardedEvents, Security, Application. Add System to see new services of this machine itself.",
        ),
        usual: eventlog::USUAL_CHANNELS,
        valid: |v| eventlog::channels(v).is_some(),
    },
];

pub const DESK: Part = Part {
    group: ("Vận hành", "Operations"),
    views: &[
        // What devices say may name people.
        View { path: "", menu: Some(("Tin nhắn thiết bị", "Device messages")), need: Role::Operator, build: messages },
        View { path: "rules", menu: Some(("Luật phát hiện", "Detection rules")), need: Role::Admin, build: rules },
    ],
    acts: &[Act { path: "rule", need: Role::Admin, run: save_rule }],
    facts: Some(facts),
    talks: Some(talks),
    settings: SETTINGS,
    ..Part::EMPTY
};

fn severity(v: &Visit, s: Option<i64>) -> Html {
    match s {
        Some(0..=3) => Mark(Look::Bad, say!(v, "Lỗi", "Error")).html(),
        Some(4) => Mark(Look::Warn, say!(v, "Cảnh báo", "Warning")).html(),
        Some(_) => Mark(Look::Quiet, say!(v, "Thông tin", "Information")).html(),
        None => plain(""),
    }
}

fn messages(v: &Visit) -> Result<Answer> {
    let (device, worst, text, days) = (v.sent.get("device"), v.sent.get("severity"), v.sent.get("text"), v.sent.get("days"));
    let asset: Option<i64> = device.parse().ok();
    let level: Option<i64> = worst.parse().ok();
    let before: Option<i64> = v.sent.get("before").parse().ok();
    let since = days.parse::<i64>().ok().map(|d| v.now - d.clamp(0, 31) * DAY - if d == 0 { HOUR } else { 0 });
    let like = (!text.is_empty()).then(|| format!("%{}%", text.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")));
    // Only what was asked for stands in the question, so that an index can serve it.
    let mut wanted = String::from("1");
    let mut values: Vec<(&str, &dyn base::rusqlite::ToSql)> = Vec::new();
    for (given, part, name, value) in [
        (asset.is_some(), "m.asset=:asset", ":asset", &asset as &dyn base::rusqlite::ToSql),
        (level.is_some(), "m.severity<=:level", ":level", &level),
        (since.is_some(), "m.at>=:since", ":since", &since),
        (like.is_some(), "m.text LIKE :like ESCAPE '\\'", ":like", &like),
        (before.is_some(), "m.id<:before", ":before", &before),
    ] {
        if given {
            wanted = format!("{wanted} AND {part}");
            values.push((name, value));
        }
    }
    let sql = format!(
        "SELECT m.id,m.at,COALESCE(a.name,m.ip),m.ip,m.severity,m.app,m.text FROM watch_msg m LEFT JOIN base_asset a ON a.id=m.asset WHERE {wanted} ORDER BY m.id DESC LIMIT {}",
        PAGE + 1
    );
    type Line = (i64, i64, String, String, Option<i64>, String, String);
    let mut all: Vec<Line> =
        v.db.prepare(&sql)?
            .query_map(values.as_slice(), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))?
            .collect::<std::result::Result<_, _>>()?;
    let more = all.len() > PAGE;
    all.truncate(PAGE);
    let last = all.last().map(|l| l.0.to_string()).unwrap_or_default();
    let rows = all
        .into_iter()
        .map(|(_, at, name, ip, sev, app, said)| row(&[plain(&moment(v, at)), two(plain(&name), &ip), severity(v, sev), two(plain(&said), &app)]))
        .collect();

    let devices: Vec<(String, String)> =
        v.db.prepare("SELECT a.id,a.name FROM base_asset a WHERE a.removed IS NULL AND EXISTS(SELECT 1 FROM watch_msg m WHERE m.asset=a.id) ORDER BY a.name")?
            .query_map([], |r| Ok((r.get::<_, i64>(0)?.to_string(), r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?;
    let every = say!(v, "Tất cả", "All");
    let levels = [say!(v, "Lỗi", "Errors"), say!(v, "Cảnh báo trở lên", "Warnings and worse")];
    let times = [say!(v, "1 giờ qua", "Last hour"), say!(v, "24 giờ qua", "Last 24 hours"), say!(v, "7 ngày qua", "Last 7 days")];
    let filter = html!(
        "<form method=\"get\" action=\"/watch\" class=\"inline\"><div>{}</div><div>{}</div><div>{}</div><div>{}</div>{}</form>",
        choice(
            "device",
            &say!(v, "Thiết bị", "Device"),
            device,
            [(String::new(), every.as_str())].into_iter().chain(devices.iter().map(|d| (d.0.clone(), d.1.as_str())))
        ),
        choice(
            "severity",
            &say!(v, "Mức", "Severity"),
            worst,
            [(String::new(), every.as_str()), ("3".into(), levels[0].as_str()), ("4".into(), levels[1].as_str())]
        ),
        choice(
            "days",
            &say!(v, "Thời gian", "Time"),
            days,
            [(String::new(), every.as_str()), ("0".into(), times[0].as_str()), ("1".into(), times[1].as_str()), ("7".into(), times[2].as_str())]
        ),
        field("text", &say!(v, "Có chữ", "Text"), text, ""),
        button(&say!(v, "Lọc", "Filter"), true)
    );
    let heads = [say!(v, "Lúc", "Time"), say!(v, "Thiết bị", "Device"), say!(v, "Mức", "Severity"), say!(v, "Tin nhắn", "Message")];
    let nothing = say!(v, "Chưa có tin nhắn nào.", "No messages yet.");
    let mut listed = table(&heads.each_ref().map(String::as_str), rows, &nothing);
    if more {
        let next = query(&[("device", device), ("severity", worst), ("days", days), ("text", text), ("before", &last)]);
        listed = html!("{}<p>{}</p>", listed, link(&format!("/watch?{next}"), &say!(v, "Cũ hơn", "Older")));
    }
    let mut body = card(&say!(v, "Lọc", "Filter"), filter);
    body.push(card(&say!(v, "Tin nhắn", "Messages"), listed));
    body.push(event_log(v)?);
    body.push(turned_away(v)?);
    let on = receive::wanted(v.db)?;
    let sub = match on {
        Some(port) => say!(v, "Đang nhận ở cổng {port}, giữ 30 ngày.", "Listening on port {port}, kept for 30 days."),
        None => say!(v, "Đang tắt. Người quản trị bật trong Thiết lập.", "Switched off. An administrator switches it on under Settings."),
    };
    Ok(Answer::Page(Page { title: say!(v, "Tin nhắn thiết bị", "Device messages"), sub: plain(&sub), body, ..Page::default() }))
}

/// Whether the event log is read, and what stands in the way.
fn event_log(v: &Visit) -> Result<Html> {
    let title = say!(v, "Nhật ký sự kiện Windows", "Windows Event Log");
    if db::setting(v.db, eventlog::ON)?.as_deref() != Some("on") {
        let off = say!(v, "Đang tắt. Người quản trị bật trong Thiết lập.", "Switched off. An administrator switches it on under Settings.");
        return Ok(card(&title, html!("<p>{}</p>", off)));
    }
    let channels: Vec<(String, String, i64)> =
        v.db.prepare("SELECT name,problem,checked FROM watch_channel ORDER BY rowid")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<std::result::Result<_, _>>()?;
    let mut body = Html::new();
    if !cfg!(windows) {
        let other =
            say!(v, "Máy chủ này không chạy Windows nên không đọc được nhật ký sự kiện.", "This server does not run Windows, so it cannot read an event log.");
        body.push(html!("<p>{}</p>", other));
    }
    let denied = channels.iter().any(|c| c.1 == "denied");
    let rows = channels
        .into_iter()
        .map(|(name, problem, checked)| {
            let state = match problem.as_str() {
                "" => Mark(Look::Good, say!(v, "Đang đọc", "Reading")).html(),
                "denied" => Mark(Look::Bad, say!(v, "Không được phép đọc", "May not be read")).html(),
                "missing" => Mark(Look::Warn, say!(v, "Không có kênh này", "No such channel")).html(),
                code => Mark(Look::Bad, say!(v, "Lỗi {code}", "Error {code}")).html(),
            };
            row(&[plain(&name), state, plain(&moment(v, checked))])
        })
        .collect();
    let heads = [say!(v, "Kênh", "Channel"), say!(v, "Tình trạng", "State"), say!(v, "Lần xem cuối", "Last look")];
    body.push(table(&heads.each_ref().map(String::as_str), rows, &say!(v, "Chưa đọc lần nào.", "Not read yet.")));
    if denied {
        let how = say!(
            v,
            "Để tài khoản dịch vụ được đọc, người quản trị chạy dòng PowerShell này rồi khởi động lại dịch vụ. Phần mềm không tự đổi quyền.",
            "To let the service account read, an administrator runs this PowerShell line and restarts the service. The software changes no rights itself."
        );
        body.push(html!("<p>{}</p><pre>{}</pre>", how, eventlog::GRANT));
    }
    Ok(card(&title, body))
}

/// What was not kept, if anything.
fn turned_away(v: &Visit) -> Result<Html> {
    let rows: Vec<Html> =
        v.db.prepare("SELECT ip,n,last FROM watch_sender ORDER BY last DESC LIMIT 20")?
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))?
            .map(|r| r.map(|(ip, n, last)| row(&[plain(&ip), plain(&n.to_string()), plain(&moment(v, last))])))
            .collect::<std::result::Result<_, _>>()?;
    let n = |key: &str| -> Result<i64> { Ok(v.db.query_row("SELECT n FROM watch_count WHERE key=?1", [key], |r| r.get(0)).optional()?.unwrap_or(0)) };
    let (limit, queue, long) = (n("limit")?, n("queue")?, n("long")?);
    if rows.is_empty() && limit + queue + long == 0 {
        return Ok(Html::new());
    }
    let dropped = say!(
        v,
        "Bỏ vì gửi quá nhanh: {limit}. Bỏ vì hàng đợi đầy: {queue}. Quá dài: {long}.",
        "Dropped as too fast: {limit}. Dropped as the queue was full: {queue}. Too long: {long}."
    );
    let heads = [
        say!(v, "Địa chỉ hoặc tên máy không có trong danh sách", "Address or computer name not in the list"),
        say!(v, "Số lần", "Times"),
        say!(v, "Lần cuối", "Last"),
    ];
    Ok(card(&say!(v, "Không giữ lại", "Not kept"), html!("<p>{}</p>{}", dropped, table(&heads.each_ref().map(String::as_str), rows, ""))))
}

fn rules(v: &Visit) -> Result<Answer> {
    let mut rows = Vec::new();
    for r in RULES {
        let (on, threshold) = r.set(v.db)?;
        let attack = r.attack.map(|(id, name)| format!("{id} {name}")).unwrap_or_default();
        let minutes = r.window / 60_000;
        let each = [say!(v, "Bật", "On"), say!(v, "Tắt", "Off")];
        let id = format!("threshold-{}", r.id);
        let change = form(
            "watch/rule",
            html!(
                "{}{}<label for=\"{}\">{}</label><input id=\"{}\" name=\"threshold\" type=\"number\" min=\"1\" max=\"10000\" value=\"{}\">{}",
                hidden("id", r.id),
                choice("on", &say!(v, "Trạng thái", "State"), if on { "1" } else { "0" }, [("1".into(), each[0].as_str()), ("0".into(), each[1].as_str())]),
                id,
                say!(v, "Số lần trong {minutes} phút", "Times within {minutes} minutes"),
                id,
                threshold,
                button(&say!(v, "Lưu", "Save"), false)
            ),
        );
        rows.push(row(&[two(plain(v.lang.pick((r.name[0], r.name[1]))), &attack), plain(v.lang.pick((r.first[0], r.first[1]))), change]));
    }
    let heads = [say!(v, "Luật", "Rule"), say!(v, "Việc làm đầu tiên", "What to do first"), say!(v, "Thiết lập", "Setting")];
    Ok(Answer::Page(Page {
        title: say!(v, "Luật phát hiện", "Detection rules"),
        sub: plain(&say!(v, "Mỗi luật mở một sự cố cho mỗi thiết bị.", "Each rule opens one incident for each device.")),
        body: card(&say!(v, "Luật", "Rules"), table(&heads.each_ref().map(String::as_str), rows, "")),
        ..Page::default()
    }))
}

fn save_rule(v: &Visit) -> Result<Done> {
    let r = rule(v.sent.get("id"));
    let threshold = v.sent.get("threshold").parse::<i64>().ok().filter(|n| (1..=10_000).contains(n));
    let (Some(r), Some(threshold)) = (r, threshold) else {
        return Err(refuse("Ngưỡng phải là số từ 1 đến 10000.", "The threshold must be a number from 1 to 10000."));
    };
    let on = v.sent.get("on") == "1";
    v.db.execute(
        "INSERT INTO watch_rule(id,active,threshold) VALUES(?1,?2,?3) ON CONFLICT(id) DO UPDATE SET active=excluded.active,threshold=excluded.threshold",
        params![r.id, on, threshold],
    )?;
    let detail = format!("{}, {threshold}", if on { "on" } else { "off" });
    db::audit(v.db, v.now, &v.who.name, "watch.rule", r.id, &detail)?;
    Ok(Done::Go("/watch/rules".into()))
}

fn talks(v: &Visit) -> Result<Vec<Talk>> {
    let mut out = Vec::new();
    if db::setting(v.db, receive::ON)?.as_deref() == Some("on") {
        let port = db::setting(v.db, receive::PORT)?.unwrap_or_else(|| receive::USUAL_PORT.into());
        out.push(Talk {
            comes: true,
            to: say!(v, "Thiết bị trong danh sách", "Devices in the list"),
            how: format!("Syslog, UDP/TCP {port}"),
            every: say!(v, "Khi thiết bị gửi", "When a device sends"),
            why: say!(v, "Tin nhắn thiết bị", "Device messages"),
        });
    }
    Ok(out)
}

fn facts(v: &Visit) -> Result<Vec<Fact>> {
    let heard: i64 = v.db.query_row("SELECT count(*) FROM watch_msg", [], |r| r.get(0))?;
    Ok(vec![Fact {
        goes_out: false,
        what: say!(v, "Tin nhắn thiết bị", "Device messages"),
        text: say!(v, "{heard} tin nhắn đang giữ, tối đa 30 ngày, chỉ trên máy chủ này.", "{heard} messages kept, at most 30 days, on this server only."),
    }])
}

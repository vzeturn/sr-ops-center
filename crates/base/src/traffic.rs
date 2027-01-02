//! For the security team: which connections this server makes and takes, so that they can be allowed instead of taken for an attack.

use crate::{Result, asset, copy, db, desk::*, html, net, say, text};
use std::net::Ipv4Addr;

/// More lines than this are in the file only.
const SHOWN: usize = 300;

fn all(v: &Visit) -> Result<(Vec<Talk>, Vec<&'static str>)> {
    let mut out = vec![Talk {
        comes: true,
        to: say!(v, "Máy của người dùng và màn hình TV", "Computers of the users and TV screens"),
        how: say!(v, "HTTP/HTTPS, cổng của trang trên IIS", "HTTP/HTTPS, the port of the site in IIS"),
        every: say!(v, "Khi có người mở trang", "When somebody opens a page"),
        why: say!(v, "Xem và thao tác trên phần mềm", "To see and use the software"),
    }];
    let (told, failed) = v.gather(|p| p.talks.map(|f| f(v)));
    out.extend(told);
    let second = db::setting(v.db, copy::SECOND)?.unwrap_or_default();
    if !second.is_empty() {
        out.push(Talk {
            comes: false,
            to: second,
            how: "SMB, TCP 445".into(),
            every: say!(v, "Mỗi ngày một lần", "Once a day"),
            why: say!(v, "Bản sao dữ liệu", "Copy of the data"),
        });
    }
    Ok((out, failed))
}

/// The addresses this server has towards the others.
fn own(all: &[Talk]) -> String {
    let host = |t: &Talk| -> Option<Ipv4Addr> {
        match asset::way(&t.to)? {
            asset::Way::Ping(h) | asset::Way::Port { host: h, .. } | asset::Way::Web { host: h, .. } => h.parse().ok(),
        }
    };
    // Without a device yet, the way to a usual private address tells it.
    let mut from = net::own(all.iter().filter(|t| !t.comes).filter_map(host).filter(Ipv4Addr::is_private));
    if from.is_empty() {
        from = net::own([Ipv4Addr::new(10, 0, 0, 1)].into_iter());
    }
    from.join(", ")
}

pub fn page(v: &Visit) -> Result<Answer> {
    let (all, failed) = all(v)?;
    let (own, name) = (own(&all), std::env::var("COMPUTERNAME").unwrap_or_default());
    let server = format!("{name} {own}");
    let way = |t: &Talk| if t.comes { say!(v, "Vào", "In") } else { say!(v, "Ra", "Out") };
    let rows = all.iter().take(SHOWN).map(|t| row(&[plain(&way(t)), plain(&t.to), plain(&t.how), plain(&t.every), plain(&t.why)])).collect();
    let heads = [
        say!(v, "Chiều", "Way"),
        say!(v, "Đầu kia", "Other side"),
        say!(v, "Giao thức, cổng", "Protocol, port"),
        say!(v, "Bao lâu một lần", "How often"),
        say!(v, "Để làm gì", "What for"),
    ];
    let rules = [
        say!(
            v,
            "Chỉ hỏi những địa chỉ và cổng có trong bảng dưới. Không dò cổng.",
            "Only the addresses and ports in the table below are asked. Ports are not searched."
        ),
        if net::ranges_on(v.db)? {
            say!(v, "Việc hỏi cả dải địa chỉ đang BẬT trong Thiết lập.", "Asking whole ranges of addresses is switched ON in the settings.")
        } else {
            say!(v, "Việc hỏi cả dải địa chỉ đang tắt.", "Asking whole ranges of addresses is switched off.")
        },
        say!(
            v,
            "Chỉ đọc. Không thử tài khoản mặc định. Một tài khoản bị từ chối thì dừng, chờ người sửa.",
            "It only reads. No default account is tried. After one refused sign-in it stops and waits for a person."
        ),
        say!(
            v,
            "Nếu hệ thống an ninh báo động, hãy cho phép nguồn là máy chủ này với đúng các dòng dưới đây.",
            "If a security system raises an alarm, allow this server as the source for just the lines below."
        ),
    ];
    let rules: html::Html = rules.iter().map(|r| html!("<li>{}</li>", r)).collect();
    let mut body = card(&say!(v, "Máy chủ SR Ops Center", "Server of SR Ops Center"), html!("<p><b>{}</b></p><ul>{}</ul>", server.trim(), rules));
    if !failed.is_empty() {
        let which = failed.join(", ");
        body.push(html!("<p class=\"banner\">{}</p>", say!(v, "Thiếu phần của: {which}", "Missing here: {which}")));
    }
    let n = all.len();
    let title = if n > SHOWN {
        say!(v, "{SHOWN} trên {n} kết nối, đủ trong file", "{SHOWN} of {n} connections, all are in the file")
    } else {
        say!(v, "Các kết nối", "Connections")
    };
    body.push(card(&title, table(&heads.each_ref().map(String::as_str), rows, "")));
    Ok(Answer::Page(Page {
        title: say!(v, "Cho bộ phận an ninh", "For the security team"),
        sub: plain(&say!(v, "Máy chủ này nói chuyện với ai, bằng gì, bao lâu một lần.", "Whom this server talks to, how, and how often.")),
        right: link_button("/base/traffic-file", &say!(v, "Tải file CSV", "Load the CSV file")),
        body,
        ..Page::default()
    }))
}

pub fn file(v: &Visit) -> Result<Answer> {
    let (all, failed) = all(v)?;
    let own = own(&all);
    let heads =
        v.lang.pick(("Chiều|Máy chủ này|Đầu kia|Giao thức, cổng|Bao lâu một lần|Để làm gì", "Way|This server|Other side|Protocol, port|How often|What for"));
    let mut out = String::from("\u{feff}");
    out += &text::csv_line(&heads.split('|').collect::<Vec<_>>());
    for t in &all {
        out += &text::csv_line(&[v.lang.pick(if t.comes { ("vào", "in") } else { ("ra", "out") }), &own, &t.to, &t.how, &t.every, &t.why]);
    }
    if !failed.is_empty() {
        let which = failed.join(", ");
        out += &text::csv_line(&[&say!(v, "Thiếu phần của: {which}", "Missing here: {which}")]);
    }
    Ok(Answer::File { name: "sr-ops-ket-noi.csv".into(), kind: "text/csv; charset=utf-8", bytes: out.into_bytes() })
}

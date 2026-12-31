//! MikroTik RouterOS 7 by its REST interface, with an account of a group that may only read.

use super::{By, Config, Field, Kind, Seen, State, Thing, Tried, percent, text};
use crate::reach::{Line, STRANGE, Trouble, other};
use base::{Value, desk, json};

pub const KIND: Kind = Kind {
    id: "mikrotik",
    name: "MikroTik RouterOS 7",
    by: By::Https,
    fields: &[
        Field { key: "user", name: ("Tài khoản", "Account"), secret: false, choice: &[] },
        Field { key: "password", name: ("Mật khẩu", "Password"), secret: true, choice: &[] },
    ],
    account: (
        "Trên router: bật dịch vụ www-ssl, tạo nhóm chỉ đọc bằng lệnh /user/group/add name=rest-read policy=read,api,rest-api rồi tạo một người dùng thuộc nhóm đó.",
        "On the router: switch on the service www-ssl, make a group that only reads with /user/group/add name=rest-read policy=read,api,rest-api and make a user of that group.",
    ),
    sees: (
        "Tên router, model, phiên bản RouterOS, CPU, bộ nhớ, thời gian chạy và từng cổng đang có tín hiệu hay không.",
        "Name of the router, model, version of RouterOS, processor, memory, running time and whether each interface has a link.",
    ),
    tried: Tried::Sample,
};

pub fn sign(c: &Config) -> (&'static str, String) {
    ("authorization", format!("Basic {}", desk::base64(format!("{}:{}", c.get("user"), c.get("password")).as_bytes())))
}

fn bad(status: u16, said: &Value) -> Trouble {
    match status {
        401 => Trouble::Denied("the account or its password is refused"),
        403 => Trouble::Denied("the REST interface is switched off for this account or address"),
        500 if said["detail"].as_str().is_some_and(|t| t.starts_with("not allowed")) => Trouble::Denied("the account may not read this"),
        n => other(format!("it answers {n}")),
    }
}

/// Every value comes as a text.
fn number(v: &Value) -> Option<f64> {
    v.as_str()?.parse().ok()
}

/// "1w2d7h44m20s" in seconds.
fn uptime(t: &str) -> Option<i64> {
    let (mut all, mut n) = (0i64, None);
    for c in t.chars() {
        if let Some(d) = c.to_digit(10) {
            n = Some(n.unwrap_or(0i64).checked_mul(10)?.checked_add(d.into())?);
            continue;
        }
        let long = match c {
            'w' => 604_800,
            'd' => 86_400,
            'h' => 3600,
            'm' => 60,
            's' => 1,
            _ => return None,
        };
        all = all.checked_add(n.take()?.checked_mul(long)?)?;
    }
    (n.is_none() && !t.is_empty()).then_some(all)
}

pub async fn read(line: &mut Line) -> Result<Seen, Trouble> {
    let has = line.json("/rest/system/resource", bad).await?;
    let version = text(&has["version"]);
    if version.is_empty() {
        return Err(other(STRANGE));
    }
    let name = text(&line.json("/rest/system/identity", bad).await?["name"]);
    let faces = line.json("/rest/interface?.proplist=name,type,running,disabled", bad).await?;
    let faces = faces.as_array().ok_or_else(|| other(STRANGE))?;
    let used = |f: &&Value| f["disabled"] != "true" && f["type"] != "loopback";
    let ports: Vec<Value> = faces
        .iter()
        .filter(used)
        .take(256)
        .map(|f| json!({"name": text(&f["name"]), "up": f["running"].as_str().map(|r| r == "true"), "type": text(&f["type"])}))
        .collect();
    let memory =
        number(&has["total-memory"]).filter(|all| *all > 0.0).zip(number(&has["free-memory"])).and_then(|(all, free)| percent(100.0 * (all - free) / all));
    let thing = Thing {
        key: "router".into(),
        name,
        kind: "router",
        model: text(&has["board-name"]),
        address: line.ip.map_or_else(String::new, |ip| ip.to_string()),
        version: version.clone(),
        state: State::On,
        cpu: number(&has["cpu-load"]).and_then(percent),
        memory,
        uptime: has["uptime"].as_str().and_then(uptime),
        detail: Some(json!({"ports": ports, "radios": []})),
        ..Thing::default()
    };
    Ok(Seen { version, clients: None, things: vec![thing], ..Seen::default() })
}

#[test]
fn running_time_is_read_as_the_router_writes_it() {
    assert_eq!(uptime("1d7h44m20s"), Some(114_260));
    assert_eq!(uptime("2w1s"), Some(1_209_601));
    for no in ["", "5", "s", "3x", "99999999999999999999w"] {
        assert_eq!(uptime(no), None, "{no}");
    }
}

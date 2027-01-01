//! The few messages that matter. A pattern is a list of pieces that must all stand in the message, in small letters. The
//! pieces follow what the makers write in public; where no page shows the exact words, the comment says so.

use base::{MINUTE, Result, rusqlite::Connection, rusqlite::OptionalExtension};
use std::net::IpAddr;

#[derive(Clone, Copy, PartialEq)]
pub enum How {
    /// Fires when so many matches from one address came within the window.
    Count,
    /// Fires on a match that follows so many failed sign-ins from the same address.
    After,
    /// Fires when so many matches came within the window.
    Each,
}

pub struct Rule {
    pub id: &'static str,
    /// Vietnamese and English.
    pub name: [&'static str; 2],
    pub first: [&'static str; 2],
    /// Id and name in MITRE ATT&CK, checked on attack.mitre.org.
    pub attack: Option<(&'static str, &'static str)>,
    pub how: How,
    pub threshold: i64,
    pub window: i64,
    /// A fault ends when nothing matched for this long.
    pub quiet: i64,
    pub major: bool,
    pub patterns: &'static [&'static [&'static str]],
}

pub const FAILED: &str = "signin_failed";

// Sources of the patterns:
// [cisco-login] https://www.cisco.com/c/en/us/support/docs/ios-nx-os-software/ios-xe-26/226645-resolve-intermittent-ssh-access-failure.html
// [cisco-config] https://www.cisco.com/c/en/us/td/docs/routers/ios/config/17-x/syst-mgmt/b-system-management/m_cm-config-logger-0.pdf
//                https://community.cisco.com/t5/routing-and-sd-wan/log/td-p/996501
// [cisco-dhcp] https://www.cisco.com/c/en/us/support/docs/ip/dynamic-host-configuration-protocol-dhcp-dhcpv6/217055-operate-and-troubleshoot-dhcp-snooping.html
// [cisco-port] https://community.cisco.com/t5/switching/port-security-2-psecure-violation-security-violation-occurred/td-p/4275361
// [mikrotik] https://manual.mikrotik.com/docs/diagnostics-monitoring-and-troubleshooting/log/
// [forti] https://docs.fortinet.com/document/fortigate/7.6.2/fortios-log-message-reference/44547/44547-logid-event-config-objattr
//         https://docs.fortinet.com/document/fortigate/7.6.2/fortios-log-message-reference/32002/32002-log-id-admin-login-fail
// [unifi] https://help.ui.com/hc/en-us/articles/33349041044119-UniFi-System-Logs-SIEM-Integration
// [sshd] https://github.com/openssh/openssh-portable/blob/master/auth.c (auth_log)
pub const RULES: &[Rule] = &[
    Rule {
        id: FAILED,
        name: ["Nhiều lần đăng nhập sai từ một địa chỉ", "Many failed sign-ins from one address"],
        first: [
            "Xem địa chỉ đó là của ai. Nếu không ai nhận, chặn nó và đổi mật khẩu của tài khoản bị thử.",
            "Find out whose the address is. If nobody knows it, block it and change the password of the tried account.",
        ],
        attack: Some(("T1110", "Brute Force")),
        how: How::Count,
        threshold: 10,
        window: 5 * MINUTE,
        quiet: 15 * MINUTE,
        major: false,
        patterns: &[
            &["%sec_login-4-login_failed"], // [cisco-login]
            &["login failure for user"],    // [mikrotik]
            &["logid=\"0100032002\""],      // [forti]
            &["failed password for"],       // [sshd]
        ],
    },
    Rule {
        id: "signin_after_failures",
        name: ["Đăng nhập được sau nhiều lần sai", "Sign-in after many failures"],
        first: [
            "Hỏi người có tài khoản xem có phải họ không. Nếu không, đổi mật khẩu ngay và ngắt phiên đó.",
            "Ask the owner of the account whether it was them. If not, change the password now and end that session.",
        ],
        attack: Some(("T1078", "Valid Accounts")),
        how: How::After,
        threshold: 5,
        window: 10 * MINUTE,
        quiet: 60 * MINUTE,
        major: true,
        patterns: &[
            &["%sec_login-5-login_success"], // [cisco-login]
            &["logged in from"],              // [mikrotik]
            &["logid=\"0100032001\""],         // [forti]
            &["accepted password for"],        // [sshd]
            &["accepted publickey for"],       // [sshd]
            &["admin accessed unifi network"], // [unifi]
        ],
    },
    Rule {
        id: "config_changed",
        name: ["Cấu hình bị thay đổi", "Configuration changed"],
        first: [
            "Hỏi xem ai vừa sửa và vì sao. Nếu không ai nhận, so với bản cấu hình đã lưu.",
            "Ask who changed it and why. If nobody did, compare with the saved configuration.",
        ],
        attack: Some(("T1059.008", "Network Device CLI")),
        how: How::Each,
        threshold: 1,
        window: 5 * MINUTE,
        quiet: 15 * MINUTE,
        major: false,
        patterns: &[
            &["%sys-5-config_i"], // [cisco-config]
            // RouterOS ends a change with "by NAME"; the exact words differ by what was changed.
            &[" rule added by "],   // [mikrotik]
            &[" rule changed by "], // [mikrotik]
            &[" rule removed by "],
            &[" item added by "],
            &["logid=\"0100044546\""], // [forti]
            &["logid=\"0100044547\""], // [forti]
        ],
    },
    Rule {
        id: "account_new",
        name: ["Có tài khoản quản trị mới", "A new administrator account"],
        first: [
            "Xác nhận ai đã tạo tài khoản. Nếu không ai nhận, xóa nó và đổi mật khẩu quản trị.",
            "Confirm who made the account. If nobody did, remove it and change the administrator passwords.",
        ],
        attack: Some(("T1136", "Create Account")),
        how: How::Each,
        threshold: 1,
        window: 5 * MINUTE,
        quiet: 60 * MINUTE,
        major: true,
        patterns: &[
            &["%parser-5-cfglog_loggedcmd", "logged command:username "], // [cisco-config]
            // No page of the maker shows these words.
            &["user ", " added by ", "system,info,account"],
            &["new user added by "],
            &["cfgpath=\"system.admin\"", "action=\"add\""], // [forti]
            // What useradd of Linux writes; no page was read for it.
            &["useradd", "new user: name="],
        ],
    },
    Rule {
        id: "logging_off",
        name: ["Ghi nhật ký bị tắt", "Logging switched off"],
        first: [
            "Bật lại việc gửi nhật ký và tìm xem ai đã tắt.",
            "Switch the sending of logs on again and find out who switched it off.",
        ],
        attack: Some(("T1685", "Disable or Modify Tools")),
        how: How::Each,
        threshold: 1,
        window: 5 * MINUTE,
        quiet: 60 * MINUTE,
        major: true,
        patterns: &[
            &["%parser-5-cfglog_loggedcmd", "logged command:no logging"], // [cisco-config]
            &["log rule removed by "],                                   // [mikrotik], words not shown there
            &["cfgpath=\"log.", "status[enable->disable]"],              // [forti]
        ],
    },
    Rule {
        id: "port_guard",
        name: ["Cổng bị chặn hoặc có DHCP lạ", "Port security or a rogue DHCP server"],
        first: [
            "Đến cổng được nêu, xem máy gì đang cắm vào và rút máy lạ.",
            "Go to the named port, see what is plugged in and unplug what is not yours.",
        ],
        attack: Some(("T1557", "Adversary-in-the-Middle")),
        how: How::Each,
        threshold: 1,
        window: 5 * MINUTE,
        quiet: 30 * MINUTE,
        major: false,
        patterns: &[
            &["%port_security-2-psecure_violation"], // [cisco-port]
            &["%dhcp_snooping-5-dhcp_snooping_untrusted_port"], // [cisco-dhcp]
            &["discovered unknown dhcp server"],     // RouterOS DHCP alert, words not shown on [mikrotik]
        ],
    },
    Rule {
        id: "power",
        name: ["Nguồn điện của thiết bị có lỗi", "Power supply trouble"],
        first: ["Kiểm tra dây nguồn và bộ nguồn của thiết bị.", "Check the power cords and the power supplies of the device."],
        attack: None,
        how: How::Each,
        threshold: 1,
        window: 5 * MINUTE,
        quiet: 30 * MINUTE,
        major: false,
        // Words of environment messages in general; not checked against one page each.
        patterns: &[&["power supply", "fail"], &["%platform_env", "pwr", "fail"], &["psu", "fail"]],
    },
    Rule {
        id: "fan",
        name: ["Quạt của thiết bị có lỗi", "Fan trouble"],
        first: ["Xem quạt và khe gió, chuẩn bị quạt thay.", "Look at the fans and the air openings, have a spare fan ready."],
        attack: None,
        how: How::Each,
        threshold: 1,
        window: 5 * MINUTE,
        quiet: 30 * MINUTE,
        major: false,
        // " fan", not "fan": a person called Stefan whose sign-in failed is no fan.
        patterns: &[&[" fan", "fail"], &["%envmon", "fan"]],
    },
    Rule {
        id: "temperature",
        name: ["Thiết bị quá nóng", "Too hot"],
        first: ["Kiểm tra điều hòa và khe gió của tủ mạng.", "Check the cooling and the air openings of the rack."],
        attack: None,
        how: How::Each,
        threshold: 1,
        window: 5 * MINUTE,
        quiet: 30 * MINUTE,
        major: false,
        patterns: &[&["temperature", "high"], &["temperature", "critical"], &["temperature", "exceed"], &["overheat"]],
    },
];

pub fn rule(id: &str) -> Option<&'static Rule> {
    RULES.iter().find(|r| r.id == id)
}

impl Rule {
    /// `text` in small letters.
    pub fn matches(&self, text: &str) -> bool {
        self.patterns.iter().any(|all| all.iter().all(|p| text.contains(p)))
    }

    /// Whether it is on, and its threshold.
    pub fn set(&self, db: &Connection) -> Result<(bool, i64)> {
        let own = db
            .prepare_cached("SELECT active,threshold FROM watch_rule WHERE id=?1")?
            .query_row([self.id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        Ok(own.unwrap_or((true, self.threshold)))
    }
}

/// The address that a message names as the other side, or nothing.
pub fn from_of(text: &str) -> String {
    for mark in ["[source: ", "rhost=", "srcip=", " src=", " from "] {
        for (i, _) in text.match_indices(mark) {
            let rest = &text[i + mark.len()..];
            let rest = rest.trim_start_matches(['"', '(']);
            let word: String = rest.chars().take_while(|c| c.is_ascii_hexdigit() || matches!(c, '.' | ':')).collect();
            if let Ok(ip) = word.trim_end_matches(['.', ':']).parse::<IpAddr>() {
                return ip.to_string();
            }
        }
    }
    String::new()
}

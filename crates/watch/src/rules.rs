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
    /// Windows events and events of SR Vigil, by the code of `winevent::Told`. These are never found by words, and a
    /// syslog message never counts as one of them.
    pub events: &'static [&'static str],
}

pub const FAILED: &str = "signin_failed";
/// Failed sign-ins of one account, from wherever.
pub const FAILED_ACCOUNT: &str = "signin_failed_account";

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
        events: &["4625"],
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
        events: &[],
        patterns: &[
            &["%sec_login-5-login_success"],   // [cisco-login]
            &["logged in from"],               // [mikrotik]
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
        events: &[],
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
        events: &[],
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
        first: ["Bật lại việc gửi nhật ký và tìm xem ai đã tắt.", "Switch the sending of logs on again and find out who switched it off."],
        attack: Some(("T1685", "Disable or Modify Tools")),
        how: How::Each,
        threshold: 1,
        window: 5 * MINUTE,
        quiet: 60 * MINUTE,
        major: true,
        events: &[],
        patterns: &[
            &["%parser-5-cfglog_loggedcmd", "logged command:no logging"], // [cisco-config]
            &["log rule removed by "],                                    // [mikrotik], words not shown there
            &["cfgpath=\"log.", "status[enable->disable]"],               // [forti]
        ],
    },
    Rule {
        id: "port_guard",
        name: ["Cổng bị chặn hoặc có DHCP lạ", "Port security or a rogue DHCP server"],
        first: ["Đến cổng được nêu, xem máy gì đang cắm vào và rút máy lạ.", "Go to the named port, see what is plugged in and unplug what is not yours."],
        attack: Some(("T1557", "Adversary-in-the-Middle")),
        how: How::Each,
        threshold: 1,
        window: 5 * MINUTE,
        quiet: 30 * MINUTE,
        major: false,
        events: &[],
        patterns: &[
            &["%port_security-2-psecure_violation"],            // [cisco-port]
            &["%dhcp_snooping-5-dhcp_snooping_untrusted_port"], // [cisco-dhcp]
            &["discovered unknown dhcp server"],                // RouterOS DHCP alert, words not shown on [mikrotik]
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
        events: &[],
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
        events: &[],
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
        events: &[],
        patterns: &[&["temperature", "high"], &["temperature", "critical"], &["temperature", "exceed"], &["overheat"]],
    },
    Rule {
        id: FAILED_ACCOUNT,
        name: ["Nhiều lần đăng nhập sai vào một tài khoản", "Many failed sign-ins to one account"],
        first: [
            "Xem tin nhắn của thiết bị để biết tài khoản nào. Hỏi người dùng tài khoản đó; nếu không phải họ, đổi mật khẩu và tìm máy đang thử.",
            "Look at the messages of the device for the account. Ask whoever uses it; if it was not them, change the password and find the machine that tries.",
        ],
        attack: Some(("T1110", "Brute Force")),
        how: How::Count,
        threshold: 10,
        window: 5 * MINUTE,
        quiet: 15 * MINUTE,
        major: false,
        events: &["4625"],
        patterns: &[],
    },
    Rule {
        id: "account_locked",
        name: ["Tài khoản bị khóa", "An account was locked"],
        first: [
            "Xem khóa từ máy nào và hỏi người dùng tài khoản. Chỉ mở khóa khi đã biết nguyên nhân.",
            "See from which computer it was locked and ask whoever uses the account. Unlock it only when the cause is known.",
        ],
        attack: None,
        how: How::Each,
        threshold: 1,
        window: 5 * MINUTE,
        quiet: 60 * MINUTE,
        major: false,
        events: &["4740"],
        patterns: &[],
    },
    Rule {
        id: "account_created",
        name: ["Có tài khoản mới", "A new account"],
        first: ["Hỏi xem ai tạo và để làm gì. Nếu không ai nhận, tắt tài khoản đó.", "Ask who made it and what for. If nobody knows, disable the account."],
        attack: Some(("T1136", "Create Account")),
        how: How::Each,
        threshold: 1,
        window: 5 * MINUTE,
        quiet: 60 * MINUTE,
        major: false,
        events: &["4720"],
        patterns: &[],
    },
    Rule {
        id: "group_high",
        name: ["Thêm thành viên vào nhóm quyền cao", "A member was added to a group with high rights"],
        first: [
            "Hỏi người thêm. Nếu không có yêu cầu được duyệt, gỡ thành viên ra khỏi nhóm.",
            "Ask who added it. Without an approved request, take the member out of the group.",
        ],
        attack: None,
        how: How::Each,
        threshold: 1,
        window: 5 * MINUTE,
        quiet: 60 * MINUTE,
        major: true,
        events: &["4728", "4732", "4756"],
        patterns: &[],
    },
    Rule {
        id: "log_cleared",
        name: ["Nhật ký bảo mật bị xóa", "The security log was cleared"],
        first: [
            "Hỏi ai xóa và vì sao. Nếu không ai nhận, coi như máy đã bị xâm nhập.",
            "Ask who cleared it and why. If nobody knows, treat the machine as broken into.",
        ],
        attack: None,
        how: How::Each,
        threshold: 1,
        window: 5 * MINUTE,
        quiet: 60 * MINUTE,
        major: true,
        events: &["1102"],
        patterns: &[],
    },
    Rule {
        id: "service_new",
        name: ["Có dịch vụ mới được cài", "A new service was installed"],
        first: [
            "Xem tên và tệp của dịch vụ, hỏi người đã cài. Nếu không ai nhận, dừng dịch vụ và quét máy.",
            "Look at the name and the file of the service, ask who installed it. If nobody knows, stop it and scan the machine.",
        ],
        attack: None,
        how: How::Each,
        threshold: 1,
        window: 5 * MINUTE,
        quiet: 60 * MINUTE,
        major: false,
        events: &["7045"],
        patterns: &[],
    },
    Rule {
        id: "vigil_kill",
        name: ["SR Vigil đã dừng một chương trình", "SR Vigil stopped a program"],
        first: [
            "Mở SR Vigil trên máy đó, xem chương trình nào bị dừng và nó đến từ đâu.",
            "Open SR Vigil on that machine, see which program was stopped and where it came from.",
        ],
        attack: None,
        how: How::Each,
        threshold: 1,
        window: 5 * MINUTE,
        quiet: 60 * MINUTE,
        major: false,
        events: &["vigil:kill", "vigil:respawn_kill"],
        patterns: &[],
    },
    Rule {
        id: "vigil_panic",
        name: ["SR Vigil báo khẩn cấp", "SR Vigil raised the alarm"],
        first: ["Gọi người dùng máy đó ngay và mở SR Vigil để xem chuyện gì.", "Call whoever uses the machine now and open SR Vigil to see what happened."],
        attack: None,
        how: How::Each,
        threshold: 1,
        window: 5 * MINUTE,
        quiet: 60 * MINUTE,
        major: true,
        events: &["vigil:panic"],
        patterns: &[],
    },
    Rule {
        id: "vigil_health",
        name: ["SR Vigil không khỏe", "SR Vigil is not healthy"],
        first: ["Mở SR Vigil trên máy đó và xem nó thiếu gì để canh máy được.", "Open SR Vigil on that machine and see what it lacks to guard it."],
        attack: None,
        how: How::Each,
        threshold: 1,
        window: 5 * MINUTE,
        quiet: 60 * MINUTE,
        major: false,
        events: &["vigil:health"],
        patterns: &[],
    },
];

pub fn rule(id: &str) -> Option<&'static Rule> {
    RULES.iter().find(|r| r.id == id)
}

impl Rule {
    /// A syslog message; `text` in small letters.
    pub fn matches(&self, text: &str) -> bool {
        self.patterns.iter().any(|all| all.iter().all(|p| text.contains(p)))
    }

    /// Whether it is on, and its threshold.
    pub fn set(&self, db: &Connection) -> Result<(bool, i64)> {
        let own = db.prepare_cached("SELECT active,threshold FROM watch_rule WHERE id=?1")?.query_row([self.id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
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

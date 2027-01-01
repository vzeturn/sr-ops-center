//! Made-up messages and two new devices for the demonstration. Nothing here speaks on the network.

use crate::{parse, store};
use base::{MINUTE, Result, asset::Park, park, rusqlite::Connection};
use std::net::Ipv4Addr;

/// The demonstration's devices say a few things, and two strangers are seen.
pub fn pretend(db: &mut Connection, now: i64) -> Result<()> {
    const SAID: &[(i64, &str)] = &[
        (190, "<189>41: %SYS-5-CONFIG_I: Configured from console by admin on vty0 (192.0.2.50)"),
        (95, "<38>sshd[812]: Accepted publickey for backup from 192.0.2.20 port 50022 ssh2"),
        (44, "<187>42: %LINK-3-UPDOWN: Interface GigabitEthernet0/7, changed state to up"),
        (30, "<30>system,info link up on ether3"),
        (21, "<188>43: %PORT_SECURITY-2-PSECURE_VIOLATION: Security violation occurred, caused by MAC address 0000.5e00.5301 on port GigabitEthernet0/12."),
        (6, "<37>sshd[977]: Failed password for invalid user test from 198.51.100.23 port 41222 ssh2"),
        (4, "<37>sshd[977]: Failed password for root from 198.51.100.23 port 41230 ssh2"),
        (2, "<30>dnsmasq-dhcp[233]: DHCPACK(br0) 192.0.2.101 00:00:5e:00:53:02"),
    ];
    let devices: Vec<(i64, String)> = Park::load(db)?.assets.iter().map(|a| (a.id, park::host(&a.address))).filter(|a| !a.1.is_empty()).take(4).collect();
    if devices.is_empty() {
        return Ok(());
    }
    let heard: Vec<store::Heard> = SAID
        .iter()
        .enumerate()
        .filter_map(|(i, (ago, text))| {
            let (asset, ip) = &devices[i % devices.len()];
            Some(store::Heard { at: now - ago * MINUTE, ip: ip.clone(), asset: *asset, message: parse::read(text.as_bytes())? })
        })
        .collect();
    store::write(db, &heard)?;
    let found = |last: u8, name: &str, ports: Vec<u16>| monitor::Present {
        ip: Ipv4Addr::new(198, 51, 100, last),
        name: name.into(),
        kind: monitor::guess(&ports),
        ports,
    };
    crate::seen::keep(db, now - 20 * MINUTE, &[found(31, "android-4f2a", vec![]), found(32, "", vec![80, 554])], &[])
}

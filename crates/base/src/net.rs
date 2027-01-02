//! Who is asking: the real address of a caller, and whether it belongs to the internal network.

use crate::{Result, db};
use rusqlite::Connection;
use std::{
    collections::BTreeSet,
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
};

/// Whether whole ranges of addresses may be asked. Off until an administrator wants it: security systems take it for an attack.
pub const RANGES: &str = "net.ranges";

pub fn ranges_on(db: &Connection) -> Result<bool> {
    Ok(db::setting(db, RANGES)?.as_deref() == Some("on"))
}

/// The addresses from which this computer would reach these. Nothing is sent to find out.
pub fn own(to: impl Iterator<Item = Ipv4Addr>) -> Vec<String> {
    let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else { return Vec::new() };
    // One for each network is enough.
    let nets: BTreeSet<[u8; 3]> = to.map(|ip| [ip.octets()[0], ip.octets()[1], ip.octets()[2]]).collect();
    let from = |[a, b, c]: [u8; 3]| {
        socket.connect((Ipv4Addr::new(a, b, c, 1), 9)).ok()?;
        Some(socket.local_addr().ok()?.ip())
    };
    nets.into_iter().take(256).filter_map(from).filter(|ip| !ip.is_unspecified()).collect::<BTreeSet<_>>().iter().map(IpAddr::to_string).collect()
}

/// Networks as address and length.
pub type Ranges = Vec<(IpAddr, u8)>;

/// Private, link-local and loopback ranges, and what the administrator added as "10.1.0.0/16".
pub fn internal(ip: IpAddr, extra: &[(IpAddr, u8)]) -> bool {
    let ip = ip.to_canonical();
    let known = match ip {
        IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local(),
        IpAddr::V6(v) => v.is_loopback() || v.is_unique_local() || v.is_unicast_link_local(),
    };
    known || extra.iter().any(|&(net, bits)| within(ip, net, bits))
}

fn within(ip: IpAddr, net: IpAddr, bits: u8) -> bool {
    fn same(a: &[u8], b: &[u8], bits: u8) -> bool {
        let (whole, rest) = (bits as usize / 8, bits % 8);
        a.len() == b.len() && bits as usize <= a.len() * 8 && a[..whole] == b[..whole] && (rest == 0 || (a[whole] ^ b[whole]) >> (8 - rest) == 0)
    }
    match (ip, net) {
        (IpAddr::V4(a), IpAddr::V4(b)) => same(&a.octets(), &b.octets(), bits),
        (IpAddr::V6(a), IpAddr::V6(b)) => same(&a.octets(), &b.octets(), bits),
        _ => false,
    }
}

/// Reads "10.1.0.0/16, 2001:db8::/32"; an entry that is not a network is left out and named in the log.
pub fn ranges(text: &str) -> Ranges {
    let range = |part: &str| {
        let (ip, bits) = part.split_once('/')?;
        let ip: IpAddr = ip.parse().ok()?;
        let bits: u8 = bits.parse().ok()?;
        (bits > 0 && bits <= if ip.is_ipv4() { 32 } else { 128 }).then_some((ip, bits))
    };
    text.split([',', ' ', ';'])
        .filter(|part| !part.is_empty())
        .filter_map(|part| {
            let known = range(part);
            if known.is_none() {
                eprintln!("net.internal: {part:?} is not a network");
            }
            known
        })
        .collect()
}

/// The last entry of X-Forwarded-For is the one IIS wrote itself; everything before it was sent by the caller.
pub fn forwarded(header: &str) -> Option<IpAddr> {
    let last = header.rsplit(',').next()?.trim();
    last.parse::<IpAddr>()
        .ok()
        .or_else(|| last.parse::<SocketAddr>().ok().map(|a| a.ip()))
        .or_else(|| last.trim_matches(['[', ']']).split('%').next()?.parse().ok())
}

pub const NOWHERE: IpAddr = IpAddr::V4(Ipv4Addr::BROADCAST);

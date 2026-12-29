//! Who is asking: the real address of a caller, and whether it belongs to the internal network.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_internal_network() {
        let extra = ranges("203.0.113.0/25 nonsense 0.0.0.0/0, 2001:db8::/33");
        assert_eq!(extra.len(), 2);
        for (ip, yes) in [
            ("10.2.3.4", true),
            ("172.16.0.1", true),
            ("172.32.0.1", false),
            ("192.168.9.9", true),
            ("127.0.0.1", true),
            ("::1", true),
            ("fd00::1", true),
            ("fe80::1", true),
            ("8.8.8.8", false),
            ("::ffff:8.8.8.8", false),
            ("::ffff:10.0.0.1", true),
            ("203.0.113.127", true),
            ("203.0.113.128", false),
            ("2001:db8:7fff::1", true),
            ("2001:db8:8000::1", false),
            ("255.255.255.255", false),
        ] {
            assert_eq!(internal(ip.parse().unwrap(), &extra), yes, "{ip}");
        }
    }

    #[test]
    fn the_caller_cannot_choose_its_address() {
        assert_eq!(forwarded("10.0.0.1, 8.8.8.8"), "8.8.8.8".parse().ok());
        assert_eq!(forwarded("8.8.4.4:51000"), "8.8.4.4".parse().ok());
        assert_eq!(forwarded("[2001:db8::1]:443"), "2001:db8::1".parse().ok());
        assert_eq!(forwarded("unknown"), None);
        for zone in ["fe80::1%12", "[fe80::1%12]", "[fe80::1%12]:443"] {
            assert_eq!(forwarded(zone), "fe80::1".parse().ok(), "{zone}");
        }
    }
}

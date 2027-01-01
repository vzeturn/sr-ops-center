//! Asks a name server for A, AAAA, MX or TXT. The answer comes from the network: every length is checked and no
//! pointer is followed more than a few times.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};

use crate::reach::{Ask, Why, allowed, why};

pub const RECORDS: [&str; 4] = ["A", "AAAA", "MX", "TXT"];

/// A datagram may be lost; so many times it is asked.
const TRIES: usize = 3;
const EACH_TRY: Duration = Duration::from_secs(3);

fn number(record: &str) -> u16 {
    match record {
        "AAAA" => 28,
        "MX" => 15,
        "TXT" => 16,
        _ => 1,
    }
}

fn unreadable() -> Why {
    why("Không đọc được câu trả lời của máy chủ tên.", "The answer of the name server cannot be read.")
}

/// The address of a name server as typed: an address, with a port if it is not 53.
pub fn server(text: &str) -> Option<SocketAddr> {
    text.parse().ok().or_else(|| text.parse::<IpAddr>().ok().map(|ip| SocketAddr::new(ip, 53)))
}

pub async fn check(ask: &Ask) -> Result<(), Why> {
    let found = answers(ask).await?;
    if found.is_empty() {
        let record = &ask.record;
        return Err(why(format!("Tên này không có bản ghi {record}."), format!("The name has no {record} record.")));
    }
    let wanted = ask.expect.as_str();
    let is = |answer: &String| match ask.record.as_str() {
        "TXT" => answer == wanted,
        "MX" => answer.eq_ignore_ascii_case(wanted.trim_end_matches('.')),
        _ => wanted.parse::<IpAddr>().is_ok_and(|w| answer.parse() == Ok(w)),
    };
    if !wanted.is_empty() && !found.iter().any(is) {
        return Err(why("Giá trị cần có không nằm trong câu trả lời.", "The expected value is not among the answers."));
    }
    Ok(())
}

async fn answers(ask: &Ask) -> Result<Vec<String>, Why> {
    let kind = number(&ask.record);
    let to = if ask.server.is_empty() {
        // For addresses the system is asked as every program asks it, the file of hosts included.
        if matches!(ask.record.as_str(), "A" | "AAAA") {
            let found = tokio::net::lookup_host((ask.target.as_str(), 0)).await.map_err(|_| why("Không tìm thấy tên này.", "The name was not found."))?;
            return Ok(found.map(|a| a.ip()).filter(|ip| ip.is_ipv4() == (kind == 1)).map(|ip| ip.to_string()).collect());
        }
        // Set by the system and not typed by anybody; it may well be on this computer.
        let found = system().into_iter().next();
        SocketAddr::new(found.ok_or_else(|| why("Không biết máy chủ tên của máy này.", "The name server of this computer is not known."))?, 53)
    } else {
        let to = server(&ask.server).ok_or_else(|| why("Địa chỉ máy chủ tên không đúng.", "The address of the name server is wrong."))?;
        if !allowed(to.ip()) {
            return Err(why("Địa chỉ này không được phép kiểm tra.", "This address must not be checked."));
        }
        to
    };
    let mut id = [0; 2];
    getrandom::fill(&mut id).map_err(|_| unreadable())?;
    let id = u16::from_be_bytes(id);
    let query = query(id, &ask.target, kind).ok_or_else(|| why("Tên không đúng dạng.", "The name is not well formed."))?;
    match read(&datagram(to, &query).await?, id, kind)? {
        Some(found) => Ok(found),
        // Too long for one datagram: the same question over a connection.
        None => read(&stream(to, &query).await?, id, kind)?.ok_or_else(unreadable),
    }
}

async fn datagram(to: SocketAddr, query: &[u8]) -> Result<Vec<u8>, Why> {
    let silent = || why("Máy chủ tên không trả lời.", "The name server does not answer.");
    let socket = UdpSocket::bind(if to.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).await.map_err(|_| silent())?;
    // Only this server is heard.
    socket.connect(to).await.map_err(|_| silent())?;
    let mut room = vec![0; 4096];
    for _ in 0..TRIES {
        socket.send(query).await.map_err(|_| silent())?;
        match tokio::time::timeout(EACH_TRY, socket.recv(&mut room)).await {
            Ok(Ok(n)) => {
                room.truncate(n);
                return Ok(room);
            }
            Ok(Err(_)) => return Err(silent()),
            Err(_) => {}
        }
    }
    Err(silent())
}

async fn stream(to: SocketAddr, query: &[u8]) -> Result<Vec<u8>, Why> {
    let all = async {
        let mut tcp = TcpStream::connect(to).await?;
        tcp.write_all(&(query.len() as u16).to_be_bytes()).await?;
        tcp.write_all(query).await?;
        let mut answer = vec![0; usize::from(tcp.read_u16().await?)];
        tcp.read_exact(&mut answer).await?;
        Ok::<_, std::io::Error>(answer)
    };
    all.await.map_err(|_| unreadable())
}

/// The bytes of one question; `None` for a text that is no name.
pub fn query(id: u16, name: &str, kind: u16) -> Option<Vec<u8>> {
    let name = name.strip_suffix('.').unwrap_or(name);
    if name.len() > 253 || !name.is_ascii() {
        return None;
    }
    let mut out = Vec::with_capacity(name.len() + 18);
    // Recursion wanted; one question.
    for n in [id, 0x0100, 1, 0, 0, 0] {
        out.extend_from_slice(&n.to_be_bytes());
    }
    for label in name.split('.') {
        if label.is_empty() || label.len() > 63 || label.bytes().any(|c| c <= b' ') {
            return None;
        }
        out.push(label.len() as u8);
        out.extend_from_slice(label.as_bytes());
    }
    out.push(0);
    for n in [kind, 1] {
        out.extend_from_slice(&n.to_be_bytes());
    }
    Some(out)
}

fn two(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?]))
}

/// Where a name ends; a pointer is stepped over, not followed.
fn skip(b: &[u8], mut at: usize) -> Option<usize> {
    loop {
        let n = usize::from(*b.get(at)?);
        match n & 0xc0 {
            0xc0 => return Some(at + 2),
            0 if n == 0 => return Some(at + 1),
            0 => at += 1 + n,
            _ => return None,
        }
    }
}

fn name(b: &[u8], mut at: usize) -> Option<String> {
    let (mut out, mut jumps) = (String::new(), 0);
    loop {
        let n = usize::from(*b.get(at)?);
        match n & 0xc0 {
            0xc0 => {
                jumps += 1;
                if jumps > 16 {
                    return None;
                }
                at = (n & 0x3f) << 8 | usize::from(*b.get(at + 1)?);
            }
            0 if n == 0 => return Some(out),
            0 => {
                if !out.is_empty() {
                    out.push('.');
                }
                out.push_str(&String::from_utf8_lossy(b.get(at + 1..at + 1 + n)?));
                if out.len() > 255 {
                    return None;
                }
                at += 1 + n;
            }
            _ => return None,
        }
    }
}

/// The answers of the asked kind; `None` when the server says that it has cut its answer.
pub fn read(b: &[u8], id: u16, kind: u16) -> Result<Option<Vec<String>>, Why> {
    let flags = two(b, 2).ok_or_else(unreadable)?;
    if two(b, 0) != Some(id) || flags & 0x8000 == 0 {
        return Err(unreadable());
    }
    if flags & 0x0200 != 0 {
        return Ok(None);
    }
    match flags & 0x000f {
        0 => {}
        3 => return Err(why("Không có tên này.", "The name does not exist.")),
        code => return Err(why(format!("Máy chủ tên từ chối (mã {code})."), format!("The name server refuses (code {code})."))),
    }
    records(b, kind).map(Some).ok_or_else(unreadable)
}

fn records(b: &[u8], kind: u16) -> Option<Vec<String>> {
    let mut at = 12;
    for _ in 0..two(b, 4)? {
        at = skip(b, at)? + 4;
    }
    let mut out = Vec::new();
    for _ in 0..two(b, 6)? {
        at = skip(b, at)?;
        let (this, class, long) = (two(b, at)?, two(b, at + 2)?, usize::from(two(b, at + 8)?));
        let mut data = b.get(at + 10..at + 10 + long)?;
        if this == kind && class == 1 {
            out.push(match kind {
                1 => IpAddr::from(<[u8; 4]>::try_from(data).ok()?).to_string(),
                28 => IpAddr::from(<[u8; 16]>::try_from(data).ok()?).to_string(),
                15 => name(b, at + 12)?,
                _ => {
                    let mut text = Vec::new();
                    while let Some((&n, rest)) = data.split_first() {
                        let (part, rest) = rest.split_at_checked(usize::from(n))?;
                        text.extend_from_slice(part);
                        data = rest;
                    }
                    String::from_utf8_lossy(&text).into_owned()
                }
            });
        }
        at += 10 + long;
    }
    Some(out)
}

/// The name servers this computer is set to ask.
#[cfg(not(windows))]
fn system() -> Vec<IpAddr> {
    let file = std::fs::read_to_string("/etc/resolv.conf").unwrap_or_default();
    file.lines().filter_map(|l| l.strip_prefix("nameserver")?.split_whitespace().next()?.parse().ok()).collect()
}

#[cfg(windows)]
fn system() -> Vec<IpAddr> {
    use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
    use windows_sys::Win32::NetworkManagement::IpHelper::{FIXED_INFO_W2KSP1, GetNetworkParams};

    let mut long = 0u32;
    // SAFETY: without a buffer the call only tells how long one has to be.
    if unsafe { GetNetworkParams(std::ptr::null_mut(), &mut long) } != ERROR_BUFFER_OVERFLOW || long == 0 {
        return Vec::new();
    }
    // In whole structures, so that it is aligned as one.
    let size = std::mem::size_of::<FIXED_INFO_W2KSP1>();
    let mut room: Vec<FIXED_INFO_W2KSP1> = Vec::new();
    room.resize_with((long as usize).div_ceil(size), || {
        // SAFETY: numbers and pointers only; all zeroes is an empty one.
        unsafe { std::mem::zeroed() }
    });
    // SAFETY: the buffer has at least `long` bytes.
    if unsafe { GetNetworkParams(room.as_mut_ptr(), &mut long) } != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut entry: *const _ = &room[0].DnsServerList;
    // SAFETY: the list ends with a null pointer and lives in `room`, which is still here.
    while let Some(server) = unsafe { entry.as_ref() } {
        let text: Vec<u8> = server.IpAddress.String.iter().map(|c| *c as u8).take_while(|c| *c != 0).collect();
        out.extend(std::str::from_utf8(&text).ok().and_then(|t| t.parse::<IpAddr>().ok()));
        entry = server.Next;
    }
    out
}

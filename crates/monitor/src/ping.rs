//! One echo request and its answer, without administrator rights: Windows has a call for it, macOS and Linux a socket.

use std::{io, net::IpAddr, time::Duration};

pub const PATIENCE: Duration = Duration::from_secs(1);

pub use system::Pinger;

#[cfg(unix)]
mod system {
    use super::*;
    use socket2::{Domain, Protocol, SockAddr, Socket, Type};
    use std::{
        collections::HashMap,
        io::ErrorKind,
        mem::MaybeUninit,
        net::SocketAddr,
        sync::{
            Arc, Mutex, Weak,
            atomic::{AtomicU64, Ordering},
        },
        time::Instant,
    };
    use tokio::sync::oneshot;

    type Waiting = Mutex<HashMap<u64, (Instant, oneshot::Sender<f64>)>>;

    pub struct Pinger {
        v4: Option<Socket>,
        v6: Option<Socket>,
        waiting: Arc<Waiting>,
        next: AtomicU64,
        mark: u64,
    }

    impl Pinger {
        pub fn new() -> io::Result<Pinger> {
            let waiting = Arc::new(Waiting::default());
            let mark = std::process::id() as u64 ^ 0x5352_4f50_535f_4543;
            let open = |domain, protocol| -> io::Result<Socket> {
                let s = Socket::new(domain, Type::DGRAM, Some(protocol))?;
                let ear = s.try_clone()?;
                ear.set_read_timeout(Some(Duration::from_millis(500)))?;
                let waiting = Arc::downgrade(&waiting);
                std::thread::Builder::new().name("echo".into()).spawn(move || listen(&ear, &waiting, mark))?;
                Ok(s)
            };
            let v4 = open(Domain::IPV4, Protocol::ICMPV4);
            let v6 = open(Domain::IPV6, Protocol::ICMPV6).ok();
            match v4 {
                Err(e) if v6.is_none() => Err(e),
                v4 => Ok(Pinger { v4: v4.ok(), v6, waiting, next: AtomicU64::new(1), mark }),
            }
        }

        /// Milliseconds until the answer; nothing if there was none. An error is a fault of this computer, not of the device.
        pub async fn ask(&self, ip: IpAddr) -> io::Result<Option<f64>> {
            let (socket, kind) = if ip.is_ipv4() { (&self.v4, 8) } else { (&self.v6, 128) };
            let socket = socket.as_ref().ok_or(ErrorKind::Unsupported)?;
            let n = self.next.fetch_add(1, Ordering::Relaxed);
            let mut packet = [0u8; 40];
            packet[0] = kind;
            packet[4..6].copy_from_slice(&(std::process::id() as u16).to_be_bytes());
            packet[6..8].copy_from_slice(&(n as u16).to_be_bytes());
            packet[8..16].copy_from_slice(&self.mark.to_be_bytes());
            packet[16..24].copy_from_slice(&n.to_be_bytes());
            let sum = checksum(&packet);
            packet[2..4].copy_from_slice(&sum.to_be_bytes());
            let (tell, told) = oneshot::channel();
            let lock = || self.waiting.lock().unwrap_or_else(|e| e.into_inner());
            lock().insert(n, (Instant::now(), tell));
            let sent = socket.send_to(&packet, &SockAddr::from(SocketAddr::new(ip, 0)));
            let answer = match sent {
                Ok(_) => Ok(tokio::time::timeout(PATIENCE, told).await.ok().and_then(Result::ok)),
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::NetworkUnreachable | ErrorKind::HostUnreachable | ErrorKind::NetworkDown | ErrorKind::ConnectionRefused
                    ) || e.raw_os_error() == Some(64) =>
                {
                    Ok(None)
                }
                Err(e) => Err(e),
            };
            lock().remove(&n);
            answer
        }
    }

    fn listen(ear: &Socket, waiting: &Weak<Waiting>, mark: u64) {
        let mut buffer = [MaybeUninit::<u8>::uninit(); 1500];
        while waiting.strong_count() > 0 {
            let n = match ear.recv(&mut buffer) {
                Ok(n) => n,
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => continue,
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                }
            };
            let at = Instant::now();
            let bytes: Vec<u8> = buffer[..n].iter().map(|b| unsafe { b.assume_init() }).collect();
            if let Some(n) = answered(&bytes, mark)
                && let Some(w) = waiting.upgrade()
                && let Some((sent, tell)) = w.lock().unwrap_or_else(|e| e.into_inner()).remove(&n)
            {
                let _ = tell.send(at.duration_since(sent).as_secs_f64() * 1000.0);
            }
        }
    }

    /// Number of the request this packet answers. macOS puts the IP header in front, Linux does not.
    fn answered(packet: &[u8], mark: u64) -> Option<u64> {
        let skip = match packet.first()? >> 4 {
            4 if packet.len() > 20 => usize::from(packet[0] & 15) * 4,
            _ => 0,
        };
        let p = packet.get(skip..)?;
        let read = |from: usize| Some(u64::from_be_bytes(p.get(from..from + 8)?.try_into().ok()?));
        (matches!(p.first()?, 0 | 129) && read(8)? == mark).then(|| read(16)).flatten()
    }

    fn checksum(packet: &[u8]) -> u16 {
        let mut sum: u32 = packet.chunks(2).map(|c| u32::from(u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)]))).sum();
        while sum > 0xffff {
            sum = (sum & 0xffff) + (sum >> 16);
        }
        !(sum as u16)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn only_an_answer_to_our_own_request_counts() {
            let mut p = [0u8; 40];
            p[8..16].copy_from_slice(&7u64.to_be_bytes());
            p[16..24].copy_from_slice(&42u64.to_be_bytes());
            assert_eq!(answered(&p, 7), Some(42));
            assert_eq!(answered(&p, 8), None);
            let mut with_header = vec![0x45u8; 1];
            with_header.extend([0; 19]);
            with_header.extend(p);
            assert_eq!(answered(&with_header, 7), Some(42));
            p[0] = 8;
            assert_eq!(answered(&p, 7), None);
            for n in 0..40 {
                let _ = answered(&p[..n], 7);
            }
        }
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    use std::{sync::Arc, time::Instant};
    use tokio::sync::Semaphore;
    use windows_sys::Win32::{
        Foundation::{HANDLE, INVALID_HANDLE_VALUE},
        NetworkManagement::IpHelper::{
            ICMP_ECHO_REPLY, ICMPV6_ECHO_REPLY_LH, Icmp6CreateFile, Icmp6ParseReplies, Icmp6SendEcho2, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho,
        },
        Networking::WinSock::{AF_INET6, SOCKADDR_IN6},
    };

    pub struct Pinger {
        /// The calls wait for the answer; more than this many at once would only cost memory.
        room: Arc<Semaphore>,
    }

    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { IcmpCloseHandle(self.0) };
        }
    }

    const DATA: [u8; 32] = *b"sr-ops-center reachability check";

    impl Pinger {
        pub fn new() -> io::Result<Pinger> {
            Ok(Pinger { room: Arc::new(Semaphore::new(128)) })
        }

        /// Milliseconds until the answer; nothing if there was none. An error is a fault of this computer, not of the device.
        pub async fn ask(&self, ip: IpAddr) -> io::Result<Option<f64>> {
            let _seat = self.room.acquire().await;
            tokio::task::spawn_blocking(move || call(ip)).await.map_err(io::Error::other)?
        }
    }

    fn call(ip: IpAddr) -> io::Result<Option<f64>> {
        let handle = Handle(unsafe { if ip.is_ipv4() { IcmpCreateFile() } else { Icmp6CreateFile() } });
        if handle.0 == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // Aligned for the reply structures; room for the data, an ICMP error and the status block the call may add.
        let mut reply = [0u64; 64];
        let (size, wait) = (std::mem::size_of_val(&reply) as u32, PATIENCE.as_millis() as u32);
        let began = Instant::now();
        let good = match ip {
            IpAddr::V4(v4) => unsafe {
                let n = IcmpSendEcho(
                    handle.0,
                    u32::from_ne_bytes(v4.octets()),
                    DATA.as_ptr().cast(),
                    DATA.len() as u16,
                    std::ptr::null(),
                    reply.as_mut_ptr().cast(),
                    size,
                    wait,
                );
                n > 0 && (*reply.as_ptr().cast::<ICMP_ECHO_REPLY>()).Status == 0
            },
            IpAddr::V6(v6) => unsafe {
                let mut from: SOCKADDR_IN6 = std::mem::zeroed();
                from.sin6_family = AF_INET6;
                let mut to = from;
                to.sin6_addr.u.Byte = v6.octets();
                let n = Icmp6SendEcho2(
                    handle.0,
                    std::ptr::null_mut(),
                    None,
                    std::ptr::null(),
                    &from,
                    &to,
                    DATA.as_ptr().cast(),
                    DATA.len() as u16,
                    std::ptr::null(),
                    reply.as_mut_ptr().cast(),
                    size,
                    wait,
                );
                n > 0 && Icmp6ParseReplies(reply.as_mut_ptr().cast(), size) > 0 && (*reply.as_ptr().cast::<ICMPV6_ECHO_REPLY_LH>()).Status == 0
            },
        };
        // The system counts in whole milliseconds; in a local network that would always be 0.
        Ok(good.then(|| began.elapsed().as_secs_f64() * 1000.0))
    }
}

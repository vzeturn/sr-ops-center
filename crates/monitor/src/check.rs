//! One look at a device, in the way its address says: an echo, a connection to a port, or a web page.

use crate::ping::Pinger;
use base::{Result, asset::Way};
use native_tls::{Protocol, TlsConnector};
use std::{
    io::{self, ErrorKind},
    net::IpAddr,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};

/// A page may have to think before it answers, an echo not.
const PATIENCE: Duration = Duration::from_secs(5);
/// More of an answer is never read.
const LINE: u64 = 1000;

/// Milliseconds until the answer, or in one word why there was none.
pub type Heard = std::result::Result<f64, String>;

pub const SILENT: &str = "silent";
pub const NAME: &str = "name";
pub const REFUSED: &str = "refused";
pub const TLS: &str = "tls";
pub const ODD: &str = "odd";
pub const HTTP: &str = "http ";

pub struct Checker {
    pinger: Pinger,
    tls: tokio_native_tls::TlsConnector,
}

impl Checker {
    pub fn new() -> Result<Checker> {
        // The question is whether the page is there. Nothing secret is sent and nothing of the page is kept or shown,
        // so a certificate of the house, an expired one or an old device is no reason to say that it does not answer.
        let tls = TlsConnector::builder()
            .danger_accept_invalid_certs(true)
            .danger_accept_invalid_hostnames(true)
            .min_protocol_version(Some(Protocol::Tlsv10))
            .build()?;
        Ok(Checker { pinger: Pinger::new()?, tls: tls.into() })
    }

    /// An error is a fault of this computer, not of the device.
    pub async fn ask(&self, way: Way<'_>, ip: IpAddr) -> io::Result<Heard> {
        let port = match way {
            Way::Ping(_) => return Ok(self.pinger.ask(ip).await?.ok_or_else(|| SILENT.into())),
            Way::Port { port, .. } | Way::Web { port, .. } => port,
        };
        let began = Instant::now();
        let look = async {
            let s = match TcpStream::connect((ip, port)).await {
                Ok(s) => s,
                Err(e) => return why(e).map(Err),
            };
            let Way::Web { tls, host, path, .. } = way else { return Ok(Ok(())) };
            if !tls {
                return Ok(page(s, host, port, 80, path).await);
            }
            match self.tls.connect(host, s).await {
                Ok(s) => Ok(page(s, host, port, 443, path).await),
                Err(_) => Ok(Err(TLS.into())),
            }
        };
        let heard = timeout(PATIENCE, look).await.unwrap_or_else(|_| Ok(Err(SILENT.into())))?;
        Ok(heard.map(|()| began.elapsed().as_secs_f64() * 1000.0))
    }
}

fn why(e: io::Error) -> io::Result<String> {
    match e.kind() {
        ErrorKind::ConnectionRefused | ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted => Ok(REFUSED.into()),
        ErrorKind::TimedOut | ErrorKind::HostUnreachable | ErrorKind::NetworkUnreachable | ErrorKind::NetworkDown => Ok(SILENT.into()),
        // Every connection of this computer is in use, for example.
        _ => Err(e),
    }
}

/// Reads the first line of the answer. A page that sends elsewhere or wants a sign-in is there.
async fn page(mut s: impl AsyncRead + AsyncWrite + Unpin, host: &str, port: u16, usual: u16, path: &str) -> std::result::Result<(), String> {
    let mut to = if host.contains(':') { format!("[{host}]") } else { host.to_string() };
    if port != usual {
        to += &format!(":{port}");
    }
    let slash = if path.starts_with('/') { "" } else { "/" };
    let ask = format!("GET {slash}{path} HTTP/1.1\r\nHost: {to}\r\nUser-Agent: sr-ops-center\r\nAccept: */*\r\nConnection: close\r\n\r\n");
    // A server may answer and close before it has read everything, so only the answer decides.
    let _ = s.write_all(ask.as_bytes()).await;
    let _ = s.flush().await;
    let (mut line, mut s) = (Vec::new(), s.take(LINE));
    while !line.contains(&b'\n') && s.read_buf(&mut line).await.unwrap_or(0) > 0 {}
    match status(&line) {
        Some(100..=399 | 401 | 403) => Ok(()),
        Some(n) => Err(format!("{HTTP}{n}")),
        None => Err(ODD.into()),
    }
}

fn status(line: &[u8]) -> Option<u16> {
    let line = std::str::from_utf8(line.split(|b| *b == b'\n').next()?).ok()?;
    let code = line.strip_prefix("HTTP/")?.split_whitespace().nth(1)?;
    code.parse().ok().filter(|n| (100..=999).contains(n))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::asset::way;
    use tokio::net::TcpListener;

    /// A server that says this to everybody, and gives back what it was asked.
    async fn server(says: &'static str) -> (u16, tokio::task::JoinHandle<String>) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let told = tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let mut asked = vec![0; 2000];
            let n = s.read(&mut asked).await.unwrap_or(0);
            let _ = s.write_all(says.as_bytes()).await;
            String::from_utf8_lossy(&asked[..n]).into_owned()
        });
        (port, told)
    }

    async fn look(address: &str) -> Heard {
        Checker::new().unwrap().ask(way(address).unwrap(), [127, 0, 0, 1].into()).await.unwrap()
    }

    #[tokio::test]
    async fn a_page_is_there_unless_it_reports_an_error() {
        for (says, want) in [
            ("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n", None),
            ("HTTP/1.0 204\r\n\r\n", None),
            ("HTTP/1.1 302 Found\r\nLocation: /signin\r\n\r\n", None),
            ("HTTP/1.1 401 Unauthorized\r\n\r\n", None),
            ("HTTP/1.1 403 Forbidden\r\n\r\n", None),
            ("HTTP/1.1 404 Not Found\r\n\r\n", Some("http 404")),
            ("HTTP/1.1 503 Service Unavailable\r\n\r\n", Some("http 503")),
            ("SSH-2.0-x\r\n", Some(ODD)),
            ("", Some(ODD)),
        ] {
            let (port, told) = server(says).await;
            assert_eq!(look(&format!("http://intra.example:{port}/a?b=1")).await.err().as_deref(), want, "{says}");
            let asked = told.await.unwrap();
            assert!(asked.starts_with("GET /a?b=1 HTTP/1.1\r\n") && asked.contains(&format!("\r\nHost: intra.example:{port}\r\n")), "{asked}");
        }
    }

    #[tokio::test]
    async fn a_port_takes_a_connection_or_not() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        assert!(look(&format!("tcp://srv:{port}")).await.is_ok());
        drop(l);
        for address in [format!("tcp://srv:{port}"), format!("http://srv:{port}"), format!("https://srv:{port}")] {
            assert_eq!(look(&address).await, Err(REFUSED.into()), "{address}");
        }
    }

    #[tokio::test]
    async fn a_page_without_encryption_is_no_https_page() {
        let (port, _told) = server("HTTP/1.1 400 Bad Request\r\n\r\n").await;
        assert_eq!(look(&format!("https://srv:{port}/")).await, Err(TLS.into()));
    }

    #[tokio::test]
    async fn a_page_that_never_answers_is_given_up() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let began = Instant::now();
        assert_eq!(look(&format!("http://srv:{}/", l.local_addr().unwrap().port())).await, Err(SILENT.into()));
        assert!((PATIENCE..PATIENCE * 2).contains(&began.elapsed()));
    }

    #[test]
    fn a_page_that_talks_without_end_or_without_sense_gives_no_number() {
        for line in ["", "HTTP/", "HTTP/1.1", "HTTP/1.1 abc", "HTTP/1.1 99999", "http/1.1 200 OK", "\n"] {
            assert_eq!(status(line.as_bytes()), None, "{line}");
        }
        assert_eq!(status(&[0xff; 1000]), None);
    }
}

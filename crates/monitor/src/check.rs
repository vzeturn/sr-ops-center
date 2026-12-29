//! One look at a device, in the way its address says: an echo, a connection to a port, or a web page.

use crate::ping::Pinger;
use base::{Result, asset::Way};
use std::{
    io::{self, ErrorKind},
    net::IpAddr,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};
use tokio_rustls::{
    TlsConnector,
    rustls::{
        ClientConfig, DigitallySignedStruct, Error, SignatureScheme,
        client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        crypto::aws_lc_rs,
        pki_types::{CertificateDer, ServerName, UnixTime},
    },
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
    tls: TlsConnector,
}

/// Takes every certificate. The question is whether the page is there: nothing secret is sent and nothing of the page is kept
/// or shown, so a certificate of the house, an expired one or an old device is no reason to say that it does not answer.
/// Windows itself would also fetch the certificates above it, from an address that the asked device chooses, and wait for it.
#[derive(Debug)]
struct Any;

impl ServerCertVerifier for Any {
    fn verify_server_cert(
        &self,
        _: &CertificateDer,
        _: &[CertificateDer],
        _: &ServerName,
        _: &[u8],
        _: UnixTime,
    ) -> std::result::Result<ServerCertVerified, Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer, _: &DigitallySignedStruct) -> std::result::Result<HandshakeSignatureValid, Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(&self, _: &[u8], _: &CertificateDer, _: &DigitallySignedStruct) -> std::result::Result<HandshakeSignatureValid, Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        let mut all = aws_lc_rs::default_provider().signature_verification_algorithms.supported_schemes();
        all.extend([SignatureScheme::RSA_PKCS1_SHA1, SignatureScheme::ECDSA_SHA1_Legacy]);
        all
    }
}

impl Checker {
    pub fn new() -> Result<Checker> {
        let tls = ClientConfig::builder_with_provider(aws_lc_rs::default_provider().into())
            .with_safe_default_protocol_versions()?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Any))
            .with_no_client_auth();
        Ok(Checker { pinger: Pinger::new()?, tls: Arc::new(tls).into() })
    }

    /// Asks the addresses of one device, one after the other until one answers. An echo goes to the first only.
    /// An error is a fault of this computer, not of the device.
    pub async fn ask(&self, way: Way<'_>, all: &[IpAddr]) -> io::Result<Heard> {
        if let Way::Ping(_) = way {
            let Some(ip) = all.first() else { return Ok(Err(NAME.into())) };
            return Ok(self.pinger.ask(*ip).await?.ok_or_else(|| SILENT.into()));
        }
        // Where a cloud gives its machines their keys. No device is found there.
        let all: Vec<IpAddr> = all.iter().copied().filter(|ip| !near(*ip)).collect();
        let mut first = None;
        let end = Instant::now() + PATIENCE;
        for (n, ip) in all.iter().enumerate() {
            let began = Instant::now();
            // An address that is silent leaves time for the others.
            let share = end.saturating_duration_since(began) / (all.len() - n) as u32;
            match timeout(share, self.look(way, *ip)).await.unwrap_or_else(|_| Ok(Err(SILENT.into())))? {
                Ok(()) => return Ok(Ok(began.elapsed().as_secs_f64() * 1000.0)),
                Err(why) => first.get_or_insert(why),
            };
        }
        Ok(Err(first.unwrap_or_else(|| NAME.into())))
    }

    async fn look(&self, way: Way<'_>, ip: IpAddr) -> io::Result<std::result::Result<(), String>> {
        let (Way::Port { port, .. } | Way::Web { port, .. }) = way else { return Ok(Err(ODD.into())) };
        let s = match TcpStream::connect((ip, port)).await {
            Ok(s) => s,
            Err(e) => return why(e).map(Err),
        };
        let Way::Web { tls, host, path, .. } = way else { return Ok(Ok(())) };
        if !tls {
            return Ok(page(s, host, port, 80, path).await);
        }
        let name = ServerName::try_from(host.to_string()).unwrap_or_else(|_| ip.into());
        match self.tls.connect(name, s).await {
            Ok(s) => Ok(page(s, host, port, 443, path).await),
            Err(_) => Ok(Err(TLS.into())),
        }
    }
}

/// An address that is valid on one cable only.
fn near(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_unicast_link_local(),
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
    // The words behind the number may be in any alphabet.
    let line = String::from_utf8_lossy(line.split(|b| *b == b'\n').next()?);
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
        Checker::new().unwrap().ask(way(address).unwrap(), &[[127, 0, 0, 1].into()]).await.unwrap()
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
            assert_eq!(look(&format!("http://intra.example:{port}/a/b")).await.err().as_deref(), want, "{says}");
            let asked = told.await.unwrap();
            assert!(asked.starts_with("GET /a/b HTTP/1.1\r\n") && asked.contains(&format!("\r\nHost: intra.example:{port}\r\n")), "{asked}");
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

    #[tokio::test]
    async fn every_address_of_a_name_is_asked_until_one_answers() {
        let c = Checker::new().unwrap();
        let (port, _told) = server("HTTP/1.1 200 OK\r\n\r\n").await;
        let (web, tcp) = (format!("http://srv:{port}/"), format!("tcp://srv:{port}"));
        // Nobody listens on the first; on the second is the server.
        let all: [IpAddr; 2] = ["::1".parse().unwrap(), [127, 0, 0, 1].into()];
        assert!(c.ask(way(&web).unwrap(), &all).await.unwrap().is_ok());
        assert_eq!(c.ask(way(&tcp).unwrap(), &all[..1]).await.unwrap(), Err(REFUSED.into()));
        assert_eq!(c.ask(way(&tcp).unwrap(), &[]).await.unwrap(), Err(NAME.into()));
        let cloud: [IpAddr; 3] = [[169, 254, 169, 254].into(), "fe80::1".parse().unwrap(), "::ffff:169.254.169.254".parse().unwrap()];
        let began = Instant::now();
        assert_eq!(c.ask(way(&web).unwrap(), &cloud).await.unwrap(), Err(NAME.into()));
        assert!(began.elapsed() < Duration::from_millis(500), "nobody asks there");
    }

    #[test]
    fn a_page_that_talks_without_end_or_without_sense_gives_no_number() {
        for line in ["", "HTTP/", "HTTP/1.1", "HTTP/1.1 abc", "HTTP/1.1 99999", "http/1.1 200 OK", "\n"] {
            assert_eq!(status(line.as_bytes()), None, "{line}");
        }
        assert_eq!(status(&[0xff; 1000]), None);
        assert_eq!(status(b"HTTP/1.1 503 Service arr\xeat\xe9\r\n"), Some(503));
    }
}

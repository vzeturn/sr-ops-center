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
pub const NEAR: &str = "near";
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
        let port = match way {
            Way::Port { port, .. } | Way::Web { port, .. } => port,
            Way::Ping(_) => {
                let Some(ip) = all.first() else { return Ok(Err(NAME.into())) };
                return Ok(self.pinger.ask(*ip).await?.ok_or_else(|| SILENT.into()));
            }
        };
        // Where a cloud gives its machines their keys. No device is found there.
        let asked: Vec<IpAddr> = all.iter().copied().filter(|ip| !near(*ip)).collect();
        let mut first = if asked.is_empty() && !all.is_empty() { Some(NEAR.to_string()) } else { None };
        let mut own = None;
        let end = Instant::now() + PATIENCE;
        for (n, ip) in asked.iter().enumerate() {
            let began = Instant::now();
            // An address that is silent leaves time for the others; one that took the connection may use all that is left.
            let share = end.saturating_duration_since(began) / (asked.len() - n) as u32;
            let heard = match timeout(share, TcpStream::connect((*ip, port))).await {
                Ok(Ok(s)) => {
                    let left = end.saturating_duration_since(Instant::now());
                    timeout(left, self.talk(way, *ip, s)).await.unwrap_or_else(|_| Err(SILENT.into()))
                }
                Ok(Err(e)) => match why(e) {
                    Ok(word) => Err(word),
                    // This computer cannot use that address. The others still say how the device is.
                    Err(e) => {
                        own.get_or_insert(e);
                        continue;
                    }
                },
                Err(_) => Err(SILENT.into()),
            };
            match heard {
                Ok(()) => return Ok(Ok(began.elapsed().as_secs_f64() * 1000.0)),
                Err(word) => first.get_or_insert(word),
            };
        }
        match (first, own) {
            (Some(word), _) => Ok(Err(word)),
            (None, Some(e)) => Err(e),
            (None, None) => Ok(Err(NAME.into())),
        }
    }

    async fn talk(&self, way: Way<'_>, ip: IpAddr, s: TcpStream) -> std::result::Result<(), String> {
        let Way::Web { tls, host, port, path } = way else { return Ok(()) };
        if !tls {
            return page(s, host, port, 80, path).await;
        }
        let name = ServerName::try_from(host.to_string()).unwrap_or_else(|_| ip.into());
        match self.tls.connect(name, s).await {
            Ok(s) => page(s, host, port, 443, path).await,
            Err(_) => Err(TLS.into()),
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

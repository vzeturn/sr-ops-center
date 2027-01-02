//! One look at a web page, a port or a certificate. Nothing of what a server sends is kept.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use http_body_util::{BodyExt, Empty};
use hyper::{Request, body::Bytes, client::conn::http1::handshake};
use hyper_util::rt::TokioIo;
use rustls_platform_verifier::Verifier;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::task::JoinSet;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use tokio_rustls::rustls::client::verify_server_name;
use tokio_rustls::rustls::crypto::{WebPkiSupportedAlgorithms, aws_lc_rs::default_provider, verify_tls12_signature, verify_tls13_signature};
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use tokio_rustls::rustls::server::ParsedCertificate;
use tokio_rustls::rustls::{ClientConfig, DigitallySignedStruct, Error, SignatureScheme};
use url::{Position, Url};

use crate::dns;

/// Why something is not good, in both languages.
pub type Why = (String, String);

pub fn why(vi: impl Into<String>, en: impl Into<String>) -> Why {
    (vi.into(), en.into())
}

/// What one check asks for.
#[derive(Clone, Default)]
pub struct Ask {
    pub kind: String,
    pub target: String,
    pub port: u16,
    pub expect: String,
    /// The exact status a web page must answer with; 0 means 200 to 399.
    pub status: u16,
    pub server: String,
    pub record: String,
    /// The certificate is from the own authority or self-signed: only date and name count.
    pub own: bool,
}

pub struct Heard {
    pub ok: Result<(), Why>,
    pub ms: i64,
    /// When the certificate runs out, in milliseconds.
    pub cert_ends: Option<i64>,
}

pub const PATIENCE: Duration = Duration::from_secs(10);
const REDIRECTS: usize = 5;
const MOST_BODY: usize = 256 * 1024;
const DAY: i64 = 86_400_000;
/// A certificate that ends within this time is a fault, not only a warning.
pub const CRITICAL_DAYS: i64 = 7;
pub const WARN_DAYS: i64 = 30;

pub async fn look(ask: &Ask) -> Heard {
    let begun = Instant::now();
    let mut cert_ends = None;
    let all = async {
        match ask.kind.as_str() {
            "web" => web(ask, &mut cert_ends).await,
            "port" => connect(&ask.target, ask.port).await.map(drop),
            "dns" => dns::check(ask).await,
            "cert" => cert(ask, &mut cert_ends).await,
            _ => Err(why("Không rõ loại kiểm tra.", "Unknown kind of check.")),
        }
    };
    let ok = tokio::time::timeout(PATIENCE, all).await.unwrap_or_else(|_| Err(why("Không trả lời trong 10 giây.", "No answer within 10 seconds.")));
    Heard { ok, ms: begun.elapsed().as_millis() as i64, cert_ends }
}

/// Addresses that are never asked: link-local (where clouds hand out their secrets), this computer itself, and what is no single machine.
pub fn allowed(ip: IpAddr) -> bool {
    // The tests have their servers on this computer.
    let own = cfg!(test);
    match ip.to_canonical() {
        IpAddr::V4(a) => !(a.is_link_local() || a.is_broadcast() || a.is_unspecified() || a.is_multicast() || (a.is_loopback() && !own)),
        // The second one is where a rented computer in a data centre reads its own keys.
        IpAddr::V6(a) => {
            !(a.is_unicast_link_local()
                || a.segments() == [0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254]
                || a.is_unspecified()
                || a.is_multicast()
                || (a.is_loopback() && !own))
        }
    }
}

/// Whether an address that a person types may be asked at all. A name is judged when it is resolved.
pub fn may_ask(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']').trim_end_matches('.');
    let own = IpAddr::from([127, 0, 0, 1]);
    match host.parse() {
        Ok(ip) => allowed(ip),
        Err(_) => !host.eq_ignore_ascii_case("localhost") || allowed(own),
    }
}

/// Resolves the name first and judges the addresses it got, so that no name leads where an address may not.
pub async fn connect(host: &str, port: u16) -> Result<TcpStream, Why> {
    let found: Vec<SocketAddr> = tokio::net::lookup_host((host, port)).await.map_err(|_| why("Không tìm thấy tên này.", "The name was not found."))?.collect();
    let kept: Vec<SocketAddr> = found.iter().copied().filter(|a| allowed(a.ip())).collect();
    if kept.is_empty() {
        return Err(match found.is_empty() {
            true => why("Không tìm thấy tên này.", "The name was not found."),
            false => why("Địa chỉ này không được phép kiểm tra.", "This address must not be checked."),
        });
    }
    TcpStream::connect(&kept[..]).await.map_err(|e| {
        let kind = e.kind();
        why(format!("Không mở được cổng {port} ({kind})."), format!("Port {port} could not be opened ({kind})."))
    })
}

async fn web(ask: &Ask, cert_ends: &mut Option<i64>) -> Result<(), Why> {
    let unreadable = || why("Địa chỉ trang web không đọc được.", "The address of the page cannot be read.");
    let mut url = Url::parse(&ask.target).map_err(|_| unreadable())?;
    for turn in 0..=REDIRECTS {
        let secure_page = match url.scheme() {
            "http" => false,
            "https" => true,
            _ => return Err(unreadable()),
        };
        let host = url.host_str().ok_or_else(unreadable)?.trim_start_matches('[').trim_end_matches(']').to_owned();
        let tcp = connect(&host, url.port_or_known_default().ok_or_else(unreadable)?).await?;
        let next = if secure_page {
            let (stream, ends) = secure(tcp, &host, ask.own).await;
            // The certificate of the address that was typed, not of where it leads.
            *cert_ends = cert_ends.or(ends);
            get(stream?, &url, ask).await?
        } else {
            get(tcp, &url, ask).await?
        };
        let Some(next) = next else { return Ok(()) };
        if turn == REDIRECTS {
            break;
        }
        let next = url.join(&next).map_err(|_| unreadable())?;
        if secure_page && next.scheme() != "https" {
            return Err(why("Trang chuyển từ https sang http.", "The page sends on from https to http."));
        }
        url = next;
    }
    Err(why("Trang chuyển tiếp quá 5 lần.", "The page sends on more than 5 times."))
}

/// Asks for the page. `Some` is where it sends on to.
async fn get<S: AsyncRead + AsyncWrite + Unpin + Send + 'static>(stream: S, url: &Url, ask: &Ask) -> Result<Option<String>, Why> {
    let broken = || why("Máy chủ không trả lời đúng kiểu HTTP.", "The server does not answer as a web server does.");
    let (mut send, work) = handshake(TokioIo::new(stream)).await.map_err(|_| broken())?;
    // Ends with this function, also when the patience runs out.
    let mut carry = JoinSet::new();
    carry.spawn(work);
    let request = Request::builder()
        .uri(&url[Position::BeforePath..Position::AfterQuery])
        .header("host", &url[Position::BeforeHost..Position::AfterPort])
        .header("user-agent", "sr-ops-center")
        .header("connection", "close")
        .body(Empty::<Bytes>::new())
        .map_err(|_| broken())?;
    let answer = send.send_request(request).await.map_err(|_| broken())?;
    let code = answer.status().as_u16();
    if ask.status == 0 || code != ask.status {
        if matches!(code, 301 | 302 | 303 | 307 | 308)
            && let Some(to) = answer.headers().get("location").and_then(|v| v.to_str().ok())
        {
            return Ok(Some(to.to_owned()));
        }
        if ask.status != 0 {
            let want = ask.status;
            return Err(why(format!("Trả lời HTTP {code}, cần {want}."), format!("Answered HTTP {code}, expected {want}.")));
        }
        if !(200..400).contains(&code) {
            return Err(why(format!("Trả lời HTTP {code}."), format!("Answered HTTP {code}.")));
        }
    }
    let wanted = ask.expect.as_bytes();
    if wanted.is_empty() {
        return Ok(None);
    }
    let (mut body, mut read) = (answer.into_body(), Vec::new());
    while read.len() < MOST_BODY {
        let Some(frame) = body.frame().await else { break };
        let frame = frame.map_err(|_| broken())?;
        let Some(data) = frame.data_ref() else { continue };
        let from = read.len().saturating_sub(wanted.len());
        read.extend_from_slice(&data[..data.len().min(MOST_BODY - read.len())]);
        if read[from..].windows(wanted.len()).any(|w| w == wanted) {
            return Ok(None);
        }
    }
    Err(why("Trang không có đoạn chữ cần có.", "The page does not contain the expected text."))
}

/// Lets every chain through the handshake, which still proves that the server has the key. The chain is judged
/// right after, before anything is sent.
#[derive(Debug)]
struct Unjudged(WebPkiSupportedAlgorithms);

impl ServerCertVerifier for Unjudged {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer<'_>, s: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(m, c, s, &self.0)
    }

    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, s: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(m, c, s, &self.0)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.supported_schemes()
    }
}

/// Opens TLS and judges the certificate. The end date is told also when the certificate is not good.
async fn secure(tcp: TcpStream, host: &str, own: bool) -> (Result<TlsStream<TcpStream>, Why>, Option<i64>) {
    let failed = || why("Không bắt tay TLS được.", "No TLS connection could be made.");
    let open = async {
        let provider = Arc::new(default_provider());
        let judge = Arc::new(Unjudged(provider.signature_verification_algorithms));
        let config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|_| failed())?
            .dangerous()
            .with_custom_certificate_verifier(judge)
            .with_no_client_auth();
        let name = ServerName::try_from(host.to_owned()).map_err(|_| failed())?;
        let stream = TlsConnector::from(Arc::new(config)).connect(name.clone(), tcp).await.map_err(|_| failed())?;
        Ok::<_, Why>((stream, name))
    };
    let (stream, name) = match open.await {
        Ok(open) => open,
        Err(e) => return (Err(e), None),
    };
    let (ok, ends) = judge(stream.get_ref().1.peer_certificates().unwrap_or_default(), &name, own);
    (ok.map(|()| stream), ends)
}

fn judge(chain: &[CertificateDer<'_>], name: &ServerName<'_>, own: bool) -> (Result<(), Why>, Option<i64>) {
    let unreadable = || why("Không đọc được chứng chỉ.", "The certificate cannot be read.");
    let Some((leaf, rest)) = chain.split_first() else { return (Err(unreadable()), None) };
    let Some((starts, ends)) = dates(leaf) else { return (Err(unreadable()), None) };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let ok = (|| {
        if ends <= now {
            return Err(why("Chứng chỉ đã hết hạn.", "The certificate has run out."));
        }
        if starts > now {
            return Err(why("Chứng chỉ chưa có hiệu lực.", "The certificate is not valid yet."));
        }
        let parsed = ParsedCertificate::try_from(leaf).map_err(|_| unreadable())?;
        verify_server_name(&parsed, name).map_err(|_| why("Chứng chỉ không đúng tên máy.", "The certificate is for another name."))?;
        if !own {
            Verifier::new(Arc::new(default_provider()))
                .and_then(|v| v.verify_server_cert(leaf, rest, name, &[], UnixTime::now()))
                .map_err(|_| why("Chứng chỉ không được tin cậy.", "The certificate is not publicly trusted."))?;
        }
        Ok(())
    })();
    (ok, Some(ends))
}

async fn cert(ask: &Ask, cert_ends: &mut Option<i64>) -> Result<(), Why> {
    let tcp = connect(&ask.target, ask.port).await?;
    let (stream, ends) = secure(tcp, &ask.target, ask.own).await;
    *cert_ends = ends;
    stream?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let left = days(ends.unwrap_or(0), now);
    if left < CRITICAL_DAYS {
        return Err(why(format!("Chứng chỉ còn {left} ngày là hết hạn."), format!("The certificate runs out in {left} days.")));
    }
    Ok(())
}

/// Whole days left; less than none when it is over.
pub fn days(ends: i64, now: i64) -> i64 {
    (ends - now).div_euclid(DAY)
}

/// One element of DER: its tag, what is in it, and what follows it.
fn element(data: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = data.split_first()?;
    let (&first, mut rest) = rest.split_first()?;
    let mut long = usize::from(first);
    if first >= 0x80 {
        let n = usize::from(first & 0x7f);
        if n == 0 || n > 3 {
            return None;
        }
        let (digits, after) = rest.split_at_checked(n)?;
        long = digits.iter().fold(0, |sum, d| sum << 8 | usize::from(*d));
        rest = after;
    }
    let (inside, after) = rest.split_at_checked(long)?;
    Some((tag, inside, after))
}

/// From when to when a certificate is valid. rustls reads it but does not tell.
fn dates(der: &[u8]) -> Option<(i64, i64)> {
    let (_, certificate, _) = element(der)?;
    let (_, mut rest, _) = element(certificate)?;
    // The version, which the oldest certificates leave out.
    if rest.first() == Some(&0xa0) {
        rest = element(rest)?.2;
    }
    // Serial number, signature kind and issuer come first.
    for _ in 0..3 {
        rest = element(rest)?.2;
    }
    let (_, validity, _) = element(rest)?;
    let (tag, from, after) = element(validity)?;
    let from = time(tag, from)?;
    let (tag, to, _) = element(after)?;
    Some((from, time(tag, to)?))
}

fn time(tag: u8, text: &[u8]) -> Option<i64> {
    let text = std::str::from_utf8(text).ok()?.strip_suffix('Z')?;
    if !text.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (year, rest) = match (tag, text.len()) {
        (0x17, 12) => {
            let y: i64 = text[..2].parse().ok()?;
            (if y < 50 { 2000 + y } else { 1900 + y }, &text[2..])
        }
        (0x18, 14) => (text[..4].parse().ok()?, &text[4..]),
        _ => return None,
    };
    let two = |at: usize| rest[at..at + 2].parse::<i64>().ok();
    let (month, day, hour, minute, second) = (two(0)?, two(2)?, two(4)?, two(6)?, two(8)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    // Days since 1970, with the year taken to begin in March so that the leap day is its last.
    let y = if month <= 2 { year - 1 } else { year };
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let since = 365 * y + y / 4 - y / 100 + y / 400 + of_year - 719_468;
    Some((since * 86_400 + hour * 3600 + minute * 60 + second) * 1000)
}

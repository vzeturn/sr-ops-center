//! One conversation with one device: HTTPS only, reading only, and nothing secret before its certificate is the one that a person
//! confirmed. The cloud of a maker shows a certificate that this computer trusts anyway.

use aws_lc_rs::digest::{SHA256, digest};
use base::{Value, serde_json};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Method, Request,
    body::Bytes,
    client::conn::http1::{SendRequest, handshake},
    header::{ACCEPT, CONTENT_LENGTH, CONTENT_TYPE, HOST, HeaderName, HeaderValue, LINK, SET_COOKIE, USER_AGENT},
};
use hyper_util::rt::TokioIo;
use rustls_platform_verifier::Verifier;
use std::{
    future::Future,
    net::IpAddr,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{net::TcpStream, time::timeout};
use tokio_rustls::{
    TlsConnector,
    rustls::{
        CertificateError, ClientConfig, DigitallySignedStruct, Error, SignatureScheme,
        client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        crypto::{WebPkiSupportedAlgorithms, aws_lc_rs::default_provider, verify_tls12_signature, verify_tls13_signature},
        pki_types::{CertificateDer, ServerName, UnixTime},
    },
};

/// For one address to take the connection, and for one answer.
const CONNECT: Duration = Duration::from_secs(5);
const ANSWER: Duration = Duration::from_secs(10);
/// For the text of a refusal, which says no more than why.
const REFUSAL: Duration = Duration::from_secs(2);
const JSON: &str = "application/json";
const XML: &str = "text/xml; charset=utf-8";
const ACTION: &str = "urn:vim25/6.5";
/// An answer that is longer is not one of these programs.
const MOST: usize = 4 * 1024 * 1024;

#[derive(Debug, PartialEq)]
pub enum Trouble {
    /// The account is refused, or may not read. Asking again could lock it, so a person looks first.
    Denied(&'static str),
    /// Not the certificate that was confirmed, or none was confirmed yet. Nothing secret was sent.
    Certificate(String),
    /// Asked too often.
    Slower,
    /// It may be better the next time.
    Other(String),
}

pub fn other(why: impl Into<String>) -> Trouble {
    Trouble::Other(why.into())
}

pub const NO_ANSWER: &str = "no answer";
pub const NO_NAME: &str = "the name is not known";
pub const NO_RANGE: &str = "asking whole ranges is switched off";
pub const NEAR: &str = "this address belongs to the server itself or is none of a device";
pub const NO_TLS: &str = "no secure connection";
pub const STRANGE: &str = "the answer is not the one of this kind of device";

pub const UNTRUSTED: &str = "the certificate of the cloud is not valid here";

/// Knows one certificate by its fingerprint. The device proves in the handshake that it has the key to it.
#[derive(Debug)]
struct Pin {
    known: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
    ways: WebPkiSupportedAlgorithms,
}

/// SHA-256 as browsers show it: AB:CD:…
pub fn print(cert: &[u8]) -> String {
    digest(&SHA256, cert).as_ref().iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

impl ServerCertVerifier for Pin {
    fn verify_server_cert(&self, cert: &CertificateDer, _: &[CertificateDer], _: &ServerName, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, Error> {
        let print = print(cert);
        let same = self.known.as_ref() == Some(&print);
        *self.seen.lock().unwrap_or_else(|e| e.into_inner()) = Some(print);
        if same { Ok(ServerCertVerified::assertion()) } else { Err(Error::InvalidCertificate(CertificateError::ApplicationVerificationFailure)) }
    }
    fn verify_tls12_signature(&self, text: &[u8], cert: &CertificateDer, signed: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(text, cert, signed, &self.ways)
    }
    fn verify_tls13_signature(&self, text: &[u8], cert: &CertificateDer, signed: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(text, cert, signed, &self.ways)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.ways.supported_schemes()
    }
}

/// Where no device is: this server, the place where a cloud gives its machines their keys, and addresses of many.
pub fn no_device(ip: IpAddr) -> bool {
    let near = match ip {
        IpAddr::V4(ip) => ip.is_link_local() || ip.is_broadcast(),
        IpAddr::V6(ip) => ip.is_unicast_link_local(),
    };
    near || ip.is_loopback() || ip.is_unspecified() || ip.is_multicast()
}

pub struct Line {
    host: String,
    port: u16,
    pin: Option<String>,
    /// Any certificate that this computer trusts for the name, as a browser does.
    public: bool,
    /// The header with the account in it.
    sign: Option<(HeaderName, HeaderValue)>,
    /// Only a test talks to its own computer.
    own: bool,
    open: Option<SendRequest<Full<Bytes>>>,
    /// The address that answered.
    pub ip: Option<IpAddr>,
    /// Where the last answer says that it goes on.
    pub next: Option<String>,
    /// What the device gave at the sign-in to be known by.
    pub cookie: Option<String>,
}

/// The place of the next page, always at the same host: the account goes nowhere else.
fn next(link: &str) -> Option<String> {
    let (to, rest) = link.split_once('>')?;
    let is_next = rest.replace('"', "").split([';', ',']).any(|p| p.trim() == "rel=next");
    let (_, path) = to.strip_prefix("https://")?.split_once('/')?;
    is_next.then(|| format!("/{path}"))
}

impl Line {
    pub fn new(host: &str, port: u16, pin: Option<String>, own: bool) -> Line {
        Line { host: host.into(), port, pin, public: false, sign: None, own, open: None, ip: None, next: None, cookie: None }
    }

    /// To a service in the Internet, whose certificate changes by itself.
    pub fn public(host: &str, port: u16, own: bool) -> Line {
        Line { public: true, ..Line::new(host, port, None, own) }
    }

    /// From now on every question carries this header.
    pub fn sign(&mut self, name: &'static str, value: String) -> Result<(), Trouble> {
        // What stands in the error of the library may be the secret, so it is not repeated.
        let mut value = HeaderValue::from_str(&value).map_err(|_| other("the account or key has signs that cannot be sent"))?;
        value.set_sensitive(true);
        self.sign = Some((HeaderName::from_static(name), value));
        Ok(())
    }

    async fn connect(&mut self) -> Result<SendRequest<Full<Bytes>>, Trouble> {
        let found = timeout(CONNECT, tokio::net::lookup_host((self.host.as_str(), self.port))).await;
        let all: Vec<IpAddr> = found.map_err(|_| other(NO_NAME))?.map_err(|_| other(NO_NAME))?.map(|a| a.ip().to_canonical()).collect();
        let asked: Vec<IpAddr> = all.iter().copied().filter(|ip| self.own || !no_device(*ip)).take(4).collect();
        if asked.is_empty() {
            return Err(other(if all.is_empty() { NO_NAME } else { NEAR }));
        }
        let mut stream = None;
        for ip in asked {
            if let Ok(Ok(s)) = timeout(CONNECT, TcpStream::connect((ip, self.port))).await {
                stream = Some((ip, s));
                break;
            }
        }
        let (ip, stream) = stream.ok_or_else(|| other(NO_ANSWER))?;
        self.ip = Some(ip);
        let seen = Arc::new(Mutex::new(None));
        let provider = Arc::new(default_provider());
        let ways = provider.signature_verification_algorithms;
        let judge: Arc<dyn ServerCertVerifier> = if self.public {
            Arc::new(Verifier::new(provider.clone()).map_err(|_| other(NO_TLS))?)
        } else {
            Arc::new(Pin { known: self.pin.clone(), seen: seen.clone(), ways })
        };
        let tls = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|_| other(NO_TLS))?
            .dangerous()
            .with_custom_certificate_verifier(judge)
            .with_no_client_auth();
        let name = ServerName::try_from(self.host.clone()).unwrap_or(ServerName::IpAddress(ip.into()));
        let stream = match timeout(ANSWER, TlsConnector::from(Arc::new(tls)).connect(name, stream)).await {
            Ok(Ok(s)) => s,
            Ok(Err(e)) if self.public => {
                let judged = e.get_ref().and_then(|e| e.downcast_ref()).is_some_and(|e| matches!(e, Error::InvalidCertificate(_)));
                return Err(other(if judged { UNTRUSTED } else { NO_TLS }));
            }
            Ok(Err(_)) => {
                let seen = seen.lock().unwrap_or_else(|e| e.into_inner()).take();
                return Err(match seen {
                    Some(print) if self.pin.as_ref() != Some(&print) => Trouble::Certificate(print),
                    _ => other(NO_TLS),
                });
            }
            Err(_) => return Err(other(NO_ANSWER)),
        };
        let (send, work) = handshake(TokioIo::new(stream)).await.map_err(|_| other(NO_ANSWER))?;
        tokio::spawn(async move {
            let _ = work.await;
        });
        Ok(send)
    }

    async fn once(&mut self, path: &str, tell: Option<(String, &'static str)>) -> Result<(u16, Vec<u8>), Trouble> {
        let mut send = match self.open.take() {
            Some(s) => s,
            None => self.connect().await?,
        };
        let place = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        let place = if self.port == 443 { place } else { format!("{place}:{}", self.port) };
        let mut ask = Request::builder()
            .method(if tell.is_some() { Method::POST } else { Method::GET })
            .uri(path)
            .header(HOST, place)
            .header(USER_AGENT, "sr-ops-center")
            .header(ACCEPT, tell.as_ref().map_or(JSON, |t| t.1));
        if let Some((name, value)) = &self.sign {
            ask = ask.header(name, value);
        }
        let mut body = Full::default();
        if let Some((text, kind)) = tell {
            ask = ask.header(CONTENT_TYPE, kind);
            if kind == XML {
                ask = ask.header("soapaction", ACTION);
            }
            body = Full::from(text);
        }
        let ask = ask.body(body).map_err(|_| other(STRANGE))?;
        let whole = async {
            send.ready().await.map_err(|_| other(NO_ANSWER))?;
            let answer = send.send_request(ask).await.map_err(|_| other(NO_ANSWER))?;
            let status = answer.status().as_u16();
            let links = answer.headers().get_all(LINK).iter().filter_map(|h| h.to_str().ok());
            let more = links.flat_map(|h| h.split('<')).find_map(next);
            if let Some(word) = answer.headers().get(SET_COOKIE).and_then(|h| h.to_str().ok()?.split(';').next()) {
                self.cookie = Some(word.to_string());
            }
            let size = answer.headers().get(CONTENT_LENGTH).and_then(|n| n.to_str().ok()?.parse::<usize>().ok());
            let body = Limited::new(answer.into_body(), MOST).collect();
            // A refusal counts also if its text never comes whole: the account may not be sent again.
            if matches!(status, 401 | 403) {
                let body = timeout(REFUSAL, body).await.ok().and_then(Result::ok).map(|b| b.to_bytes().to_vec());
                return Ok((status, body.is_some(), body.unwrap_or_default(), more));
            }
            // What is over the limit by its own word is not waited for.
            if size.is_some_and(|n| n > MOST) {
                return Err(other(STRANGE));
            }
            Ok((status, true, body.await.map_err(|_| other(STRANGE))?.to_bytes().to_vec(), more))
        };
        let (status, good, body, more) = timeout(ANSWER, whole).await.map_err(|_| other(NO_ANSWER))??;
        (self.open, self.next) = (good.then_some(send), more);
        Ok((status, body))
    }

    /// Asks once more if the device had closed the connection in between. A page that sends elsewhere is not followed.
    pub async fn get(&mut self, path: &str) -> Result<(u16, Vec<u8>), Trouble> {
        let used = self.open.is_some();
        match self.once(path, None).await {
            Err(Trouble::Other(why)) if used && why == NO_ANSWER => self.once(path, None).await,
            heard => heard,
        }
    }

    /// The answer as data, if all is well. `bad` says what another status means.
    pub async fn json(&mut self, path: &str, bad: fn(u16, &Value) -> Trouble) -> Result<Value, Trouble> {
        data(self.get(path).await?, bad)
    }

    /// Only to sign in, where a maker wants the account that way. It is asked once and changes nothing.
    pub async fn sign_in(&mut self, path: &str, account: &Value, bad: fn(u16, &Value) -> Trouble) -> Result<Value, Trouble> {
        data(self.once(path, Some((account.to_string(), JSON))).await?, bad)
    }

    /// For a maker whose every question is a letter in XML. What may stand in it, its file decides.
    pub async fn letter(&mut self, path: &str, text: String) -> Result<(u16, Vec<u8>), Trouble> {
        self.once(path, Some((text, XML))).await
    }
}

fn data((status, body): (u16, Vec<u8>), bad: fn(u16, &Value) -> Trouble) -> Result<Value, Trouble> {
    let value = serde_json::from_slice(&body);
    match status {
        200 => value.map_err(|_| other(STRANGE)),
        _ => Err(bad(status, &value.unwrap_or_default())),
    }
}

/// Ends the work after `most`.
pub async fn within<T>(most: Duration, work: impl Future<Output = Result<T, Trouble>>) -> Result<T, Trouble> {
    timeout(most, work).await.unwrap_or_else(|_| Err(other(NO_ANSWER)))
}

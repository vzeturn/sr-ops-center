//! Questions by SNMP. Only the two kinds that read the next values are ever sent, never one that sets a value.

use crate::reach::{NEAR, NO_ANSWER, NO_NAME, STRANGE, Trouble, no_device, other};
use snmp2::{
    AsyncSession, Error, Oid, Value,
    v3::{Auth, AuthErrorKind, AuthProtocol, Cipher, Security},
};
use std::{net::SocketAddr, sync::Arc, time::Duration};
use tokio::time::timeout;

/// An answer that is not there after this time was lost on the way, so it is asked for again.
const WAIT: Duration = Duration::from_secs(2);
const TURNS: usize = 3;
/// Values in one answer, and in one column of a table.
const BULK: u32 = 20;
const LONGEST: usize = 512;
/// Of a text and of a name so much is kept, whatever a device sends.
const TEXT: usize = 1024;
const NAME: usize = 128;
/// "No such name": the older version says it at the end of everything.
const END: u32 = 2;

pub const REFUSED: &str = "the user or a password is refused";

/// How a device lets itself be read. It has no Debug on purpose.
pub enum Access {
    /// Versions 1 and 2c: a word that goes over the network as it is.
    Open { word: String, first: bool },
    /// Version 3, signed and encrypted.
    Closed { user: String, sign: (AuthProtocol, String), hide: (Cipher, String) },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Got {
    Number(i64),
    Text(Vec<u8>),
    /// The number of the maker and of the model.
    Id(Vec<u64>),
}

impl Got {
    pub fn number(&self) -> Option<i64> {
        if let Got::Number(n) = self { Some(*n) } else { None }
    }
    /// Without signs that no name has.
    pub fn text(&self) -> String {
        let Got::Text(bytes) = self else { return String::new() };
        String::from_utf8_lossy(bytes).chars().map(|c| if c.is_control() { ' ' } else { c }).take(160).collect::<String>().trim().to_string()
    }
}

/// The part of the name after the column, and the value.
pub type Column = Vec<(Vec<u64>, Got)>;

pub struct Talk {
    pub to: SocketAddr,
    access: Arc<Access>,
    open: Option<AsyncSession>,
    /// It answered at least one question.
    pub heard: bool,
    /// An error of the device ends the reading, because better news is at hand. Otherwise it only ends that part.
    strict: bool,
}

impl Talk {
    pub async fn new(host: &str, port: u16, access: Arc<Access>, own: bool, strict: bool) -> Result<Talk, Trouble> {
        let found = timeout(WAIT, tokio::net::lookup_host((host, port))).await;
        let mut all = found.map_err(|_| other(NO_NAME))?.map_err(|_| other(NO_NAME))?;
        let to = all.next().ok_or_else(|| other(NO_NAME))?;
        if !own && no_device(to.ip().to_canonical()) {
            return Err(other(NEAR));
        }
        Ok(Talk { to, access, open: None, heard: false, strict })
    }

    async fn start(&self) -> Result<AsyncSession, Error> {
        let made = match &*self.access {
            Access::Open { word, first: true } => AsyncSession::new_v1(self.to, word.as_bytes(), 1).await,
            Access::Open { word, first: false } => AsyncSession::new_v2c(self.to, word.as_bytes(), 1).await,
            Access::Closed { user, sign, hide } => {
                let hide = Auth::AuthPriv { cipher: hide.0, privacy_password: hide.1.as_bytes().to_vec() };
                AsyncSession::new_v3(self.to, 1, Security::new(user.as_bytes(), sign.1.as_bytes()).with_auth_protocol(sign.0).with_auth(hide)).await
            }
        };
        let mut made = made.map_err(|_| Error::Send)?;
        if matches!(*self.access, Access::Closed { .. }) {
            made.init().await?;
        }
        Ok(made)
    }

    /// The values that come after this name.
    async fn after(&mut self, name: &[u64], many: u32) -> Result<Vec<(Vec<u64>, Got)>, Trouble> {
        for _ in 0..TURNS {
            let was = self.open.take();
            let one = async {
                let mut s = match was {
                    Some(s) => s,
                    None => self.start().await?,
                };
                let rows = ask(&mut s, name, many, self.strict).await;
                Ok((s, rows))
            };
            match timeout(WAIT, one).await {
                // The session is dropped with its port, so an answer that comes late reaches nobody.
                Err(_) => {}
                Ok(Ok((s, rows))) => {
                    self.open = Some(s);
                    match rows {
                        Ok(rows) => {
                            self.heard = true;
                            return Ok(rows);
                        }
                        // The clock of the device went on; the next question has it right.
                        Err(Error::AuthUpdated) => {}
                        Err(e) => return Err(trouble(&e)),
                    }
                }
                Ok(Err(e)) => return Err(trouble(&e)),
            }
        }
        Err(other(NO_ANSWER))
    }

    /// Everything below this name, at most `LONGEST` values.
    pub async fn column(&mut self, root: &[u64]) -> Result<Column, Trouble> {
        self.some(root, LONGEST).await
    }

    /// The first values below this name: about so many.
    pub async fn some(&mut self, root: &[u64], most: usize) -> Result<Column, Trouble> {
        let (mut out, mut at) = (Vec::new(), root.to_vec());
        while out.len() < most.min(LONGEST) {
            // The first question already shows whether there is one value or a table.
            let rows = self.after(&at, if out.is_empty() { 4 } else { BULK }).await?;
            if rows.is_empty() {
                break;
            }
            for (name, got) in rows {
                // A device that goes back would keep us forever.
                if !name.starts_with(root) || name <= at {
                    return Ok(out);
                }
                out.push((name[root.len()..].to_vec(), got));
                at = name;
            }
        }
        Ok(out)
    }

    pub async fn first(&mut self, root: &[u64]) -> Result<Option<Got>, Trouble> {
        Ok(self.after(root, 1).await?.into_iter().next().filter(|(name, _)| name.starts_with(root)).map(|(_, got)| got))
    }
}

async fn ask(s: &mut AsyncSession, name: &[u64], many: u32, strict: bool) -> Result<Vec<(Vec<u64>, Got)>, Error> {
    let oid = Oid::from(name).map_err(|_| Error::AsnParse)?;
    let (old, closed) = (s.version() == snmp2::Version::V1, s.version() == snmp2::Version::V3);
    let said = if old { s.getnext(&oid).await? } else { s.getbulk(&[&oid], 0, many).await? };
    // The library also takes an answer of an older version, without a signature: anybody could have sent that.
    if closed && said.v3_msg_id == 0 {
        return Err(Error::AsnParse);
    }
    match said.error_status {
        0 => {}
        // Another error is not "nothing there": what was read before stays, for a while.
        n if strict && n != END => return Err(Error::AsnParse),
        _ => return Ok(Vec::new()),
    }
    let mut rows = Vec::new();
    for (name, value) in said.varbinds {
        let Some(name) = name.iter().map(Iterator::collect::<Vec<u64>>) else { break };
        if name.len() > NAME {
            return Err(Error::AsnParse);
        }
        let got = match value {
            Value::Integer(n) => Got::Number(n),
            Value::Counter32(n) | Value::Unsigned32(n) | Value::Timeticks(n) => Got::Number(n.into()),
            Value::Counter64(n) => Got::Number(i64::try_from(n).unwrap_or(i64::MAX)),
            Value::OctetString(t) => Got::Text(t[..t.len().min(TEXT)].to_vec()),
            Value::IpAddress(ip) => Got::Text(ip.map(|b| b.to_string()).join(".").into_bytes()),
            Value::ObjectIdentifier(id) => Got::Id(id.iter().map(|all| all.take(NAME).collect()).unwrap_or_default()),
            Value::EndOfMibView => break,
            _ => Got::Text(Vec::new()),
        };
        rows.push((name, got));
    }
    Ok(rows)
}

fn trouble(e: &Error) -> Trouble {
    match e {
        // Without a signature it says that it does not know the user or the password; without encryption, that it cannot read us.
        Error::AuthFailure(
            AuthErrorKind::NotAuthenticated | AuthErrorKind::UsernameMismatch | AuthErrorKind::ReplyNotEncrypted | AuthErrorKind::SignatureMismatch,
        ) => Trouble::Denied(REFUSED),
        Error::Send | Error::Receive => other(NO_ANSWER),
        _ => other(STRANGE),
    }
}

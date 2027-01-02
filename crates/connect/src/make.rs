//! The makers: which account a person has to add there, what is read with it, and how. Every path stands in the public description
//! of the maker, and every question only reads.

mod hass;
mod meraki;
mod mikrotik;
mod omada;
mod redfish;
pub mod snmp;
mod unifi;
mod vsphere;

use crate::reach::{Line, Trouble, other};
use base::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

/// What was typed in, by the key of the field. It is only stored sealed, and has no Debug on purpose.
#[derive(Clone, Default, PartialEq)]
pub struct Config(pub BTreeMap<String, String>);

impl Config {
    pub fn get(&self, key: &str) -> &str {
        self.0.get(key).map_or("", String::as_str)
    }
}

pub type Words = (&'static str, &'static str);

pub struct Field {
    pub key: &'static str,
    pub name: Words,
    pub secret: bool,
    /// Only one of these, if there are any.
    pub choice: &'static [&'static str],
}

/// How the devices of a kind are asked.
#[derive(Clone, Copy, PartialEq)]
pub enum By {
    /// One address, and only with a certificate that a person confirmed.
    Https,
    /// A service of the maker at one of these addresses, with a certificate that is good for everybody.
    Cloud(&'static [&'static str]),
    /// Many addresses that share one account.
    Snmp,
}

/// How far the reading of a maker was tried.
#[derive(Clone, Copy, PartialEq)]
pub enum Tried {
    /// Against answers written after the description of the maker.
    Sample,
}

pub struct Kind {
    pub id: &'static str,
    pub name: &'static str,
    pub by: By,
    pub fields: &'static [Field],
    /// What the person does at the device first.
    pub account: Words,
    /// What is seen with it.
    pub sees: Words,
    pub tried: Tried,
}

pub const KINDS: &[Kind] = &[unifi::KIND, omada::KIND, meraki::KIND, mikrotik::KIND, redfish::KIND, vsphere::KIND, hass::KIND, snmp::CLOSED, snmp::OPEN];

pub fn kind(id: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.id == id)
}

/// How the maker says that a device is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum State {
    On,
    Off,
    /// It starts, updates or is being set up.
    Busy,
    /// It refused the account, so it is left alone until a person looked.
    Refused,
    #[default]
    Unknown,
}

impl State {
    pub const ALL: [(State, &'static str); 5] =
        [(State::On, "on"), (State::Off, "off"), (State::Busy, "busy"), (State::Refused, "refused"), (State::Unknown, "unknown")];
    pub fn word(self) -> &'static str {
        Self::ALL.iter().find(|s| s.0 == self).map_or("unknown", |s| s.1)
    }
    pub fn of(word: &str) -> State {
        Self::ALL.iter().find(|s| s.1 == word).map_or(State::Unknown, |s| s.0)
    }
}

/// One device as its maker describes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thing {
    /// By this it is known again.
    pub key: String,
    pub name: String,
    /// "gateway", "controller", "switch", "ap", "router", "camera", "sensor", "printer", "ups", "storage", "server", "vm", "lock" or "device".
    pub kind: &'static str,
    pub model: String,
    pub address: String,
    pub version: String,
    pub place: String,
    pub state: State,
    /// Percent.
    pub cpu: Option<f64>,
    pub memory: Option<f64>,
    /// Seconds.
    pub uptime: Option<i64>,
    /// A newer firmware is there.
    pub newer: bool,
    /// Ports, radios, supplies and so on; nothing if there was no time to ask for them.
    pub detail: Option<Value>,
}

/// A device of which only this is known now; what was read before stays.
#[derive(Debug, PartialEq)]
pub struct Bare {
    pub key: String,
    pub state: State,
}

#[derive(Debug, Default, PartialEq)]
pub struct Seen {
    pub version: String,
    /// So many are connected. Who they are is not kept.
    pub clients: Option<i64>,
    pub things: Vec<Thing>,
    pub bare: Vec<Bare>,
}

/// What was heard before.
#[derive(Default)]
pub struct Known {
    /// When the details of a thing were read last.
    pub detailed: HashMap<String, i64>,
    /// Whose details are not old yet.
    pub fresh: HashSet<String>,
    pub refused: HashSet<String>,
    /// The details that were read last, as text; only for the kinds that read them in parts.
    pub earlier: HashMap<String, String>,
    /// It answered before, so its silence is news.
    pub met: HashSet<String>,
    /// Whole ranges may be asked, not only what was typed one by one or answered before.
    pub ranges: bool,
}

pub async fn read(kind: &str, line: &mut Line, c: &Config, known: &Known) -> Result<Seen, Trouble> {
    match kind {
        "unifi" => {
            line.sign("x-api-key", c.get("key").to_string())?;
            unifi::read(line, known).await
        }
        "meraki" => {
            line.sign("authorization", format!("Bearer {}", c.get("key")))?;
            meraki::read(line).await
        }
        "hass" => {
            line.sign("authorization", format!("Bearer {}", c.get("token")))?;
            hass::read(line).await
        }
        "omada" => omada::read(line, c, known).await,
        "mikrotik" => {
            line.sign("authorization", mikrotik::basic(c))?;
            mikrotik::read(line).await
        }
        "redfish" => {
            line.sign("authorization", mikrotik::basic(c))?;
            redfish::read(line, known).await
        }
        "vsphere" => vsphere::read(line, c).await,
        _ => Err(other("unknown kind")),
    }
}

/// A short text without signs that no name has.
fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(120).collect::<String>().trim().to_string()
}

fn percent(n: f64) -> Option<f64> {
    (0.0..=100.0).contains(&n).then_some(n)
}

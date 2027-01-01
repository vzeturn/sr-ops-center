//! The state of now in plain values, for another module that draws it.

use crate::{
    desk::reason,
    figures::{self, Mark, Now},
};
use base::{Result, asset::Park, desk::Visit, rusqlite::params};
use std::collections::HashMap;

/// A fault that is going on.
pub struct Silent {
    pub id: i64,
    pub began: i64,
    /// The devices that do not answer.
    pub lost: Vec<i64>,
}

pub struct Live {
    pub park: Park,
    /// The mark of each device, and why it does not answer ("" when that is not known).
    pub state: HashMap<i64, (Mark, String)>,
    /// How long the last answer took, in milliseconds.
    pub ms: HashMap<i64, f64>,
    pub faults: Vec<Silent>,
}

pub fn live(v: &Visit) -> Result<Live> {
    let now = Now::load(&v.c)?;
    let state = now.state.iter().map(|(id, s)| (*id, (s.mark, reason(v, &s.why)))).collect();
    let ms = now.state.iter().filter(|(_, s)| matches!(s.mark, Mark::Ok | Mark::Slow)).filter_map(|(id, s)| Some((*id, s.ms?))).collect();
    let mut lost = v.db.prepare_cached("SELECT asset FROM monitor_loss WHERE fault=?1 AND ended IS NULL ORDER BY asset")?;
    let mut faults = Vec::new();
    for f in figures::open_faults(v.db)? {
        let lost = lost.query_map(params![f.id], |r| r.get(0))?.collect::<Result<_, _>>()?;
        faults.push(Silent { id: f.id, began: f.began, lost });
    }
    Ok(Live { park: now.park, state, ms, faults })
}

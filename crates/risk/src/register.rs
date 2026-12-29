//! The register as one moment shows it, and everything that is counted from it.

use crate::LEVELS;
use base::{Ctx, Result, db, text};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Low,
    Medium,
    High,
    Critical,
}

impl Level {
    pub const ALL: [Level; 4] = [Level::Critical, Level::High, Level::Medium, Level::Low];
    /// Its colour on the wall pages of the base.
    pub fn class(self) -> &'static str {
        ["low", "med", "high", "crit"][self as usize]
    }
}

pub struct Item {
    /// 0 to 5 in the order of the framework: govern, identify, protect, detect, respond, recover.
    pub csf: Option<usize>,
    /// Likelihood and impact without and with controls.
    pub before: (i64, i64),
    pub after: (i64, i64),
    pub identified: String,
    pub review: Option<String>,
    /// The day it was closed; "" when it is closed and nobody wrote down when.
    pub closed: Option<String>,
}

impl Item {
    pub fn open(&self) -> bool {
        self.closed.is_none()
    }
}

/// Something with a day on which it should be done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Due {
    Action,
    Review,
}

pub struct Register {
    pub items: Vec<Item>,
    /// Open actions and next reviews of open risks: days from today, negative when they are over.
    pub due: Vec<(i64, Due)>,
    /// Controls of open risks, and those with evidence.
    pub controls: usize,
    pub proven: usize,
    /// Proposals nobody has decided.
    pub proposals: usize,
    from: [i64; 3],
}

impl Register {
    pub fn load(c: &Ctx) -> Result<Register> {
        let items: Vec<Item> =
            c.db.prepare_cached(
                "SELECT csf,il,ii,rl,ri,identified,NULLIF(review,''),CASE WHEN status='closed' THEN COALESCE(closed,'') END FROM risk_item ORDER BY id",
            )?
            .query_map([], |r| {
                Ok(Item {
                    csf: r.get::<_, Option<i64>>(0)?.map(|n| n as usize),
                    before: (r.get(1)?, r.get(2)?),
                    after: (r.get(3)?, r.get(4)?),
                    identified: r.get(5)?,
                    review: r.get(6)?,
                    closed: r.get(7)?,
                })
            })?
            .collect::<base::rusqlite::Result<_>>()?;
        let mut due: Vec<(i64, Due)> =
            items.iter().filter(|i| i.open()).filter_map(|i| Some((text::days_until(c.now, i.review.as_deref()?)?, Due::Review))).collect();
        let actions: Vec<String> =
            c.db.prepare_cached(
                "SELECT a.due FROM risk_action a JOIN risk_item i ON i.id=a.risk WHERE a.status NOT IN ('done','cancelled') AND i.status<>'closed' AND a.due IS NOT NULL",
            )?
            .query_map([], |r| r.get(0))?
            .collect::<base::rusqlite::Result<_>>()?;
        due.extend(actions.iter().filter_map(|d| Some((text::days_until(c.now, d)?, Due::Action))));
        due.sort();
        let count = |sql: &str| -> Result<usize> { Ok(c.db.query_row(sql, [], |r| r.get::<_, i64>(0))? as usize) };
        let mut from = [0; 3];
        for (at, (key, usual)) in from.iter_mut().zip(LEVELS) {
            *at = db::setting_or(c.db, key, usual)?;
        }
        Ok(Register {
            items,
            due,
            controls: count("SELECT COUNT(*) FROM risk_control k JOIN risk_item i ON i.id=k.risk WHERE i.status<>'closed'")?,
            proven: count("SELECT COUNT(*) FROM risk_control k JOIN risk_item i ON i.id=k.risk WHERE i.status<>'closed' AND TRIM(k.evidence)<>''")?,
            proposals: count("SELECT COUNT(*) FROM risk_proposal p JOIN risk_item i ON i.id=p.risk WHERE p.decided IS NULL AND i.status<>'closed'")?,
            from,
        })
    }

    pub fn open(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|i| i.open())
    }

    pub fn level(&self, (likelihood, impact): (i64, i64)) -> Level {
        let product = likelihood * impact;
        let [medium, high, critical] = self.from;
        if product >= critical {
            Level::Critical
        } else if product >= high {
            Level::High
        } else if product >= medium {
            Level::Medium
        } else {
            Level::Low
        }
    }

    /// Open risks of a level, by the marks that `of` picks.
    pub fn count(&self, level: Level, of: fn(&Item) -> (i64, i64)) -> usize {
        self.open().filter(|i| self.level(of(i)) == level).count()
    }

    pub fn high(&self, of: fn(&Item) -> (i64, i64)) -> usize {
        self.count(Level::High, of) + self.count(Level::Critical, of)
    }

    pub fn overdue(&self, kind: Due) -> usize {
        self.due.iter().filter(|d| d.0 < 0 && d.1 == kind).count()
    }

    /// Risks that were open at the end of a day. One that is closed without a day is left out.
    pub fn open_on(&self, day: &str) -> usize {
        self.items.iter().filter(|i| i.identified.as_str() <= day && i.closed.as_deref().is_none_or(|c| c > day)).count()
    }

    /// How many risks lie on each field of the map.
    pub fn map(&self, of: fn(&Item) -> (i64, i64)) -> BTreeMap<(i64, i64), usize> {
        let mut all = BTreeMap::new();
        for i in self.open() {
            *all.entry(of(i)).or_default() += 1;
        }
        all
    }
}

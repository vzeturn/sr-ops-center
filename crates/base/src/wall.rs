//! The frame of the wall pages: what a module can show on a TV, and one consistent picture of all of it.

use crate::{Ctx, HOUR, Lang, Module, Result, SECOND, Value, db, job, json};
use rusqlite::Connection;
use serde::Serialize;
use std::{
    cell::RefCell,
    panic::{AssertUnwindSafe, catch_unwind},
};

/// Builds a page or a part of one.
pub type Build<T> = fn(&Ctx) -> Result<T>;
pub type Alarm = fn(&Ctx, &Steps) -> Result<Option<Scene>>;
pub type StepsOf = fn(&Ctx, &str) -> Result<Vec<Step>>;
/// Time of the newest data, and the age at which it is too old.
pub type Seen = Option<(i64, i64)>;

/// The wall part of a module.
pub struct Part {
    pub pages: &'static [Page],
    /// Draws the pages: calls `wall.page(kind, d => html)` for every kind it uses.
    pub script: &'static str,
    pub style: &'static str,
    /// Its share of the page "today".
    pub today: Option<Build<Today>>,
    /// Something that takes the whole screen until it is over.
    pub alarm: Option<Alarm>,
    /// What people have done about something that another module raised under this name.
    pub steps: Option<StepsOf>,
    /// Nothing if there is nothing to measure.
    pub seen: Option<Build<Seen>>,
}

pub struct Page {
    pub id: &'static str,
    pub name: (&'static str, &'static str),
    /// On a screen whose administrator chose no pages.
    pub usual: bool,
    /// More than one scene when it does not fit on one.
    pub build: Build<Vec<Scene>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    None,
    #[default]
    Ok,
    Warn,
    Bad,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Fig {
    pub n: String,
    pub of: String,
    pub text: Vec<String>,
}

/// One full screen: the state on the left in few words, the picture of kind `kind` drawn from `d`.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Scene {
    pub page: String,
    pub kind: &'static str,
    #[serde(rename = "where")]
    pub place: String,
    pub tone: Tone,
    pub say: String,
    pub more: Vec<String>,
    pub fig: Option<Fig>,
    /// What hardly ever changes stands in `d.big` under the name `d.key`: a screen that has it does not get it again.
    pub d: Value,
    /// Tells every alarm itself: in trouble it stays alone on a screen that shows it.
    #[serde(skip)]
    pub takes: bool,
}

impl Scene {
    /// A page that has nothing to show yet, and says what to do.
    pub fn empty(place: &str, say: &str, more: &str, text: &str) -> Scene {
        Scene { kind: "empty", place: place.into(), tone: Tone::None, say: say.into(), more: vec![more.into()], d: json!({"text": text}), ..Scene::default() }
    }
}

#[derive(Default)]
pub struct Today {
    pub tone: Tone,
    /// One short sentence for each thing that needs a look.
    pub notes: Vec<String>,
    pub fig: Option<Fig>,
    /// Bands of kind "day" or "mix".
    pub bands: Vec<Value>,
}

/// Asks every module for the steps taken under a name.
pub type Steps<'a> = dyn Fn(&str) -> Vec<Step> + 'a;

#[derive(Clone, Debug, Serialize)]
pub struct Step {
    pub text: String,
    pub at: Option<String>,
    /// "done", "now" for what is missing at this moment, or "open".
    pub state: &'static str,
}

pub const TODAY: (&str, &str) = ("Phòng IT hôm nay", "IT today");

/// Everything a TV can show, from one moment of the database.
pub struct Board {
    pub at: i64,
    pub seen: Option<i64>,
    pub limit: i64,
    pub alarm: Option<Scene>,
    pub scenes: Vec<Scene>,
    /// Pages that could not be built, with the reason. Never sent to a TV.
    pub faults: Vec<(String, String)>,
}

/// Calls a module so that its error or panic stays its own.
fn guarded<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|p| {
        let text = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()));
        Err(anyhow::anyhow!("stopped: {}", text.unwrap_or_default()))
    })
}

pub fn board(db: &Connection, modules: &[Module], lang: Lang, now: i64) -> Result<Board> {
    // One read transaction: every page sees the same state.
    let tx = db.unchecked_transaction()?;
    let c = Ctx { db: &tx, now, lang };
    let beat = job::last_beat(&tx)?;
    let mut b = Board { at: now, seen: beat, limit: 3 * job::BEAT + SECOND, alarm: None, scenes: vec![], faults: vec![] };
    let mut on = Vec::new();
    for m in modules {
        if db::module_on(&tx, m.id)?
            && let Some(part) = &m.wall
        {
            on.push((m, part));
        }
    }
    let mut today = Today { tone: Tone::None, ..Today::default() };
    let mut parts = 0;
    let mut notes: Vec<Vec<String>> = Vec::new();
    // Without a beat the whole service stands still, and the wall says that its data is old.
    let mut behind = Vec::new();
    for (m, _) in &on {
        behind.push(beat.map_or(Ok(None), |beat| job::behind(&tx, m, beat))?);
    }
    for (i, (m, part)) in on.iter().enumerate() {
        let first = b.scenes.len();
        let gone = |b: &mut Board| {
            b.scenes.truncate(first);
            b.scenes.extend(part.pages.iter().map(|p| Scene { page: p.id.into(), ..broken(lang, lang.pick(p.name)) }));
        };
        let trouble = match lang {
            Lang::Vi => format!("Phần {} đang lỗi.", m.name.0),
            Lang::En => format!("{} is not working.", m.name.1),
        };
        for page in part.pages.iter().filter(|_| behind[i].is_none()) {
            match guarded(|| (page.build)(&c)) {
                Ok(scenes) => b.scenes.extend(scenes.into_iter().map(|s| Scene { page: page.id.into(), ..s })),
                Err(e) => {
                    b.faults.push((page.id.into(), format!("{e:#}")));
                    let name = lang.pick(page.name);
                    let mut s = broken(lang, name);
                    s.page = page.id.into();
                    b.scenes.push(s);
                }
            }
        }
        if let Some(why) = &behind[i] {
            b.faults.push((format!("{}.jobs", m.id), why.clone()));
            gone(&mut b);
            parts += 1;
            today.tone = today.tone.max(Tone::Warn);
            notes.push(vec![trouble.clone()]);
        } else if let Some(f) = part.today {
            match guarded(|| f(&c)) {
                Ok(t) => {
                    parts += 1;
                    today.tone = today.tone.max(t.tone);
                    notes.push(t.notes);
                    today.bands.extend(t.bands);
                    today.fig = today.fig.or(t.fig);
                }
                Err(e) => {
                    b.faults.push((format!("{}.today", m.id), format!("{e:#}")));
                    today.tone = today.tone.max(Tone::Warn);
                    notes.push(vec![trouble.clone()]);
                }
            }
        }
        if let Some(f) = part.seen {
            match guarded(|| f(&c)) {
                Ok(Some((at, limit))) => {
                    // The older of the two decides, each against its own limit.
                    // A moment in the future was written by another clock: nobody knows how old it is.
                    let left = |at: Option<i64>, limit: i64| at.filter(|at| *at <= now + 10 * SECOND).map_or(i64::MIN, |at| at.saturating_add(limit));
                    if left(Some(at), limit) < left(b.seen, b.limit) {
                        (b.seen, b.limit) = (Some(at), limit);
                    }
                }
                Ok(None) => {}
                Err(e) => b.faults.push((format!("{}.seen", m.id), format!("{e:#}"))),
            }
        }
        if b.alarm.is_none()
            && let Some(f) = part.alarm
        {
            let failed = RefCell::new(Vec::new());
            let steps = |reference: &str| {
                let mut all = Vec::new();
                for ((other, p), _) in on.iter().zip(&behind).filter(|(_, behind)| behind.is_none()) {
                    if let Some(f) = p.steps {
                        match guarded(|| f(&c, reference)) {
                            Ok(s) => all.extend(s),
                            Err(e) => failed.borrow_mut().push((format!("{}.steps", other.id), format!("{e:#}"))),
                        }
                    }
                }
                all
            };
            match guarded(|| f(&c, &steps)) {
                Ok(alarm) => b.alarm = alarm.map(|s| Scene { page: "alarm".into(), ..s }),
                Err(e) => {
                    // Whoever cannot say whether there is a fault must not say that there is none.
                    b.faults.push((format!("{}.alarm", m.id), format!("{e:#}")));
                    gone(&mut b);
                    today.tone = today.tone.max(Tone::Warn);
                    notes.retain(|n| n.first() != Some(&trouble));
                    notes.push(vec![trouble.clone()]);
                }
            }
            b.faults.extend(failed.take());
        }
    }
    // The first reason of every module comes before the second of any, so no yellow page stays unnamed.
    let most = notes.iter().map(Vec::len).max().unwrap_or(0);
    today.notes = (0..most).flat_map(|i| notes.iter().filter_map(move |n| n.get(i).cloned())).collect();
    if parts > 0 {
        let at = b.scenes.iter().position(|s| !usual(modules, &s.page)).unwrap_or(b.scenes.len());
        b.scenes.insert(at, today_scene(lang, today));
    }
    Ok(b)
}

fn usual(modules: &[Module], page: &str) -> bool {
    page == "today" || modules.iter().filter_map(|m| m.wall.as_ref()).flat_map(|w| w.pages).any(|p| p.id == page && p.usual)
}

fn broken(lang: Lang, name: &str) -> Scene {
    match lang {
        Lang::Vi => Scene::empty(name, "Trang này đang lỗi", "Các trang khác vẫn chạy.", "Chi tiết ở trang làm việc, mục Tình trạng phần mềm."),
        Lang::En => Scene::empty(name, "This page is not working", "The other pages are running.", "See the working pages, State of the software."),
    }
}

fn today_scene(lang: Lang, t: Today) -> Scene {
    let say = match (t.tone, lang) {
        (Tone::None, Lang::Vi) => "Chưa có số liệu",
        (Tone::None, Lang::En) => "No data yet",
        (Tone::Ok, Lang::Vi) => "Không có cảnh báo",
        (Tone::Ok, Lang::En) => "No warnings",
        (_, Lang::Vi) => "Có việc cần xem",
        (_, Lang::En) => "Something needs a look",
    };
    let mut notes = t.notes;
    if notes.len() > 6 {
        let rest = notes.len() - 5;
        notes.truncate(5);
        notes.push(if lang == Lang::Vi { format!("Và {rest} việc khác.") } else { format!("And {rest} more.") });
    }
    Scene {
        page: "today".into(),
        kind: "today",
        place: lang.pick(TODAY).into(),
        tone: t.tone,
        say: say.into(),
        more: notes,
        fig: t.fig,
        d: json!({"bands": t.bands}),
        takes: false,
    }
}

impl Board {
    /// What one screen gets. The clock of a TV is often wrong, so the server sends its own.
    /// `have`: the keys of the big parts that the screen has already, with commas between them.
    pub fn for_screen(&self, modules: &[Module], screen: &crate::screen::Screen, now: i64, build: &str, have: &str) -> Value {
        // A pinned page stays alone; without its module the screen shows its other pages.
        let pin = screen.pin.as_ref().filter(|p| self.scenes.iter().any(|s| s.page == **p));
        let wanted = |s: &&Scene| match pin {
            Some(p) => s.page == *p,
            None if screen.pages.is_empty() => usual(modules, &s.page),
            None => screen.pages.contains(&s.page),
        };
        let mut scenes: Vec<&Scene> = self.scenes.iter().filter(wanted).collect();
        if !screen.pages.is_empty() {
            scenes.sort_by_key(|s| screen.pages.iter().position(|p| *p == s.page));
        }
        let mut alarm = self.alarm.as_ref();
        if let Some(s) = scenes.iter().copied().find(|s| s.takes && s.tone == Tone::Bad) {
            (scenes, alarm) = (vec![s], None);
        }
        let scenes: Vec<Value> = scenes
            .into_iter()
            .map(|s| {
                let mut s = json!(s);
                if s["d"]["key"].as_str().is_some_and(|key| have.split(',').any(|h| h == key)) {
                    s["d"]["big"] = Value::Null;
                }
                s
            })
            .collect();
        json!({
            "build": build, "lang": screen.lang.code(), "now": now, "tz": crate::text::offset_minutes(now),
            "seen": self.seen, "limit": self.limit,
            "seconds": screen.seconds, "dim": [screen.dim.0, screen.dim.1],
            "alarm": alarm, "scenes": scenes,
        })
    }
}

/// Everything that repeats is cut to this window on the page "today".
pub const BAND: i64 = 24 * HOUR;

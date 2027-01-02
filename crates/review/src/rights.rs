//! Who holds high rights: the lists as they were taken in, the review of a quarter, and the tasks to remove someone.
//! Account names stay in these tables; the audit log and the faults get numbers and group names only.

use crate::{
    due,
    sheet::{self, Refused},
};
use base::{
    Result, db, json, refuse,
    rusqlite::{Connection, OptionalExtension, params},
    text,
    user::Role,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub grp: String,
    /// "" says that the group is empty.
    pub account: String,
    pub name: String,
    pub enabled: Option<bool>,
    /// Day of the last sign-in, "" when not known.
    pub seen: String,
}

impl Member {
    pub fn key(&self) -> String {
        format!("{}|{}", self.grp.to_lowercase(), self.account.to_lowercase())
    }
}

pub type Members = BTreeMap<String, Member>;

pub struct Read {
    pub members: Vec<Member>,
    pub refused: Vec<Refused>,
    /// Groups with a refused line, in small letters; None among them when a line does not even name its group.
    unsure: BTreeSet<Option<String>>,
}

const COLUMNS: [&[&str]; 5] = [
    &["group", "nhom"],
    &["account", "tai khoan", "samaccountname"],
    &["name", "ten", "ho ten", "ten hien thi", "display name"],
    &["enabled", "dang bat", "con bat", "hoat dong"],
    &["last sign in", "dang nhap lan cuoi", "lan dang nhap cuoi", "last logon", "lastlogondate"],
];

pub fn parse(text: &str, now: i64) -> Result<Read> {
    let mut read = Read { members: Vec::new(), refused: Vec::new(), unsure: BTreeSet::new() };
    for (line, [grp, account, name, enabled, seen]) in sheet::read(text, COLUMNS, 2)? {
        // A stray quote takes the lines after it into one cell: nobody knows whose lines they were.
        let swallowed = [&grp, &account, &name, &enabled, &seen].iter().any(|s| s.contains(['\n', '\r']));
        // Only a line with nothing but the group says that the group is empty.
        let bare = [&name, &enabled, &seen].iter().all(|s| s.is_empty());
        let enabled = match text::fold(&enabled).as_str() {
            "" => Some(None),
            "true" | "yes" | "1" | "co" => Some(Some(true)),
            "false" | "no" | "0" | "khong" => Some(Some(false)),
            _ => None,
        };
        let day = sheet::day(&seen, now);
        let why = if grp.is_empty() {
            Some(["Không có tên nhóm", "No group name"])
        } else if account.is_empty() && !bare {
            Some(["Không có tên tài khoản", "No account name"])
        } else if enabled.is_none() {
            Some(["Cột bật/tắt không đọc được", "The column enabled cannot be read"])
        } else if day.is_none() {
            Some(["Ngày đăng nhập không đọc được", "The day of the last sign-in cannot be read"])
        } else if [&grp, &account, &name].iter().any(|s| s.chars().count() > 200 || s.chars().any(char::is_control)) {
            Some(["Chữ quá dài hoặc có ký tự lạ", "A text is too long or has strange characters"])
        } else {
            None
        };
        match (why, enabled, day) {
            (None, Some(enabled), Some(seen)) => read.members.push(Member { grp, account, name, enabled, seen }),
            (why, ..) => {
                read.unsure.insert(Some(grp.to_lowercase()).filter(|g| !g.is_empty() && !swallowed));
                read.refused.push(Refused { line, why: why.unwrap_or(["Không đọc được", "Cannot be read"]) });
            }
        }
    }
    Ok(read)
}

/// The last list that was taken in: its number and time.
pub fn latest(db: &Connection) -> Result<Option<(i64, i64)>> {
    Ok(db.query_row("SELECT id,at FROM review_list ORDER BY id DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
}

pub fn members(db: &Connection, list: i64) -> Result<Members> {
    let all: Vec<Member> = db
        .prepare_cached("SELECT grp,account,name,enabled,seen FROM review_member WHERE list=?1")?
        .query_map([list], |r| Ok(Member { grp: r.get(0)?, account: r.get(1)?, name: r.get(2)?, enabled: r.get(3)?, seen: r.get(4)? }))?
        .collect::<std::result::Result<_, _>>()?;
    Ok(all.into_iter().map(|m| (m.key(), m)).collect())
}

/// The members of the last list, without the lines that only say that a group is empty.
pub fn current(db: &Connection) -> Result<Members> {
    let mut all = match latest(db)? {
        Some((list, _)) => members(db, list)?,
        None => Members::new(),
    };
    all.retain(|_, m| !m.account.is_empty());
    Ok(all)
}

/// What the next list would be. A group that the new text does not name, or names with a line that was refused, keeps
/// who it had: "not said" is not "gone".
fn merged(old: &Members, read: &Read) -> Members {
    let mut new: Members = read.members.iter().map(|m| (m.key(), m.clone())).collect();
    let named: BTreeSet<String> = read.members.iter().map(|m| m.grp.to_lowercase()).collect();
    for (key, m) in old {
        let grp = m.grp.to_lowercase();
        let sure = named.contains(&grp) && !read.unsure.contains(&Some(grp)) && !read.unsure.contains(&None);
        if !sure {
            new.entry(key.clone()).or_insert_with(|| m.clone());
        }
    }
    let filled: BTreeSet<String> = new.values().filter(|m| !m.account.is_empty()).map(|m| m.grp.to_lowercase()).collect();
    new.retain(|_, m| !m.account.is_empty() || !filled.contains(&m.grp.to_lowercase()));
    new
}

pub struct Look {
    pub new: Vec<Member>,
    pub gone: Vec<Member>,
    pub same: usize,
    /// Groups of the last list that the text does not name.
    pub silent: Vec<String>,
    pub refused: Vec<Refused>,
    /// Nothing would change.
    pub nothing: bool,
    next: Members,
}

pub fn look(db: &Connection, text: &str, now: i64) -> Result<Look> {
    let read = parse(text, now)?;
    let list = latest(db)?;
    let old = match list {
        Some((list, _)) => members(db, list)?,
        None => Members::new(),
    };
    let next = merged(&old, &read);
    let only =
        |a: &Members, b: &Members| -> Vec<Member> { a.iter().filter(|(k, m)| !m.account.is_empty() && !b.contains_key(*k)).map(|(_, m)| m.clone()).collect() };
    let named: BTreeSet<String> = read.members.iter().map(|m| m.grp.to_lowercase()).collect();
    let silent: BTreeSet<String> = old.values().filter(|m| !named.contains(&m.grp.to_lowercase())).map(|m| m.grp.clone()).collect();
    let new = only(&next, &old);
    Ok(Look {
        same: next.values().filter(|m| !m.account.is_empty()).count() - new.len(),
        new,
        gone: only(&old, &next),
        silent: silent.into_iter().collect(),
        nothing: read.members.is_empty() || (list.is_some() && next == old),
        refused: read.refused,
        next,
    })
}

/// So many groups are named in one text; the others are counted.
const MOST_NAMED: usize = 10;

/// The group names of some members, once each.
pub fn groups<'a>(of: impl IntoIterator<Item = &'a Member>) -> String {
    let all: Vec<&str> = of.into_iter().map(|m| m.grp.as_str()).collect::<BTreeSet<_>>().into_iter().collect();
    let more = all.len().saturating_sub(MOST_NAMED);
    let named = all[..all.len() - more].join(", ");
    if more > 0 { format!("{named} (+{more})") } else { named }
}

/// Takes the list in; the caller holds one transaction. Returns what the look showed.
pub fn take(db: &Connection, now: i64, who: &str, text: &str) -> Result<Look> {
    let first = latest(db)?.is_none();
    let look = look(db, text, now)?;
    if look.next.is_empty() {
        return Err(refuse("Không có dòng nào đọc được.", "No line can be read."));
    }
    if look.nothing {
        return Ok(look);
    }
    db.execute("INSERT INTO review_list(at,who) VALUES(?1,?2)", params![now, who])?;
    let list = db.last_insert_rowid();
    for (key, m) in &look.next {
        db.prepare_cached("INSERT INTO review_member(list,key,grp,account,name,enabled,seen) VALUES(?1,?2,?3,?4,?5,?6,?7)")?
            .execute(params![list, key, m.grp, m.account, m.name, m.enabled, m.seen])?;
    }
    for task in open_tasks(db)? {
        if !look.next.contains_key(&task.key) {
            db.execute("UPDATE review_task SET done=?2 WHERE id=?1", params![task.id, now])?;
        }
    }
    let total = look.next.values().filter(|m| !m.account.is_empty()).count();
    let detail = format!("{total} members, {} new, {} gone, groups: {}", look.new.len(), look.gone.len(), groups(look.next.values()));
    db::audit(db, now, who, "review.list", &list.to_string(), &detail)?;
    // Against nothing everyone would be new.
    if !first && !look.new.is_empty() {
        let (n, in_groups) = (look.new.len(), groups(&look.new));
        let what = [format!("{n} thành viên mới trong nhóm quyền cao: {in_groups}"), format!("{n} new member(s) of groups with high rights: {in_groups}")];
        let first = [
            "Mở trang Rà soát quyền, xem ai là người mới và ai đã thêm. Không ai nhận thì gỡ ngay.",
            "Open the page Review of rights, see who is new and who added them. If nobody did, remove them now.",
        ];
        let keys: Vec<String> = look.new.iter().map(Member::key).collect();
        due::begin(db, now, "new", &keys.join("\n"), &format!("list:{list}"), what, first, &[], false)?;
    }
    due::settle(db, now)?;
    Ok(look)
}

#[derive(Debug)]
pub struct Run {
    pub id: i64,
    pub quarter: String,
    pub opened: i64,
    pub closed: Option<i64>,
    pub closed_by: String,
    pub list: Option<i64>,
    pub control: String,
}

/// The newest first.
pub fn runs(db: &Connection) -> Result<Vec<Run>> {
    Ok(db
        .prepare_cached("SELECT id,quarter,opened,closed,coalesce(closed_by,''),list,control FROM review_run ORDER BY id DESC")?
        .query_map([], |r| {
            Ok(Run { id: r.get(0)?, quarter: r.get(1)?, opened: r.get(2)?, closed: r.get(3)?, closed_by: r.get(4)?, list: r.get(5)?, control: r.get(6)? })
        })?
        .collect::<std::result::Result<_, _>>()?)
}

pub fn quarter(now: i64) -> String {
    let day = text::day(now);
    let month: u32 = day.get(5..7).and_then(|m| m.parse().ok()).unwrap_or(1);
    format!("{}-Q{}", day.get(..4).unwrap_or(""), month.div_ceil(3))
}

/// Opens a review, or gives the one that is open.
pub fn open(db: &Connection, now: i64, who: &str) -> Result<i64> {
    if let Some(run) = runs(db)?.iter().find(|r| r.closed.is_none()) {
        return Ok(run.id);
    }
    if current(db)?.is_empty() {
        return Err(refuse("Chưa có danh sách nào để rà soát.", "There is no list to review yet."));
    }
    db.execute("INSERT INTO review_run(quarter,opened,opened_by) VALUES(?1,?2,?3)", params![quarter(now), now, who])?;
    let id = db.last_insert_rowid();
    db::audit(db, now, who, "review.open", &id.to_string(), &quarter(now))?;
    Ok(id)
}

pub struct Mark {
    pub keep: bool,
    pub reason: String,
    pub who: String,
    pub at: i64,
}

pub fn marks(db: &Connection, run: i64) -> Result<BTreeMap<String, Mark>> {
    Ok(db
        .prepare_cached("SELECT key,keep,reason,who,at FROM review_mark WHERE run=?1")?
        .query_map([run], |r| Ok((r.get(0)?, Mark { keep: r.get(1)?, reason: r.get(2)?, who: r.get(3)?, at: r.get(4)? })))?
        .collect::<std::result::Result<_, _>>()?)
}

fn is_open(db: &Connection, run: i64) -> Result<()> {
    let open = db.prepare_cached("SELECT 1 FROM review_run WHERE id=?1 AND closed IS NULL")?.exists([run])?;
    if open { Ok(()) } else { Err(refuse("Đợt rà soát này không còn mở.", "This review is not open any more.")) }
}

/// Keep or remove, with the reason. "Remove" opens a task at once.
pub fn mark(db: &Connection, now: i64, who: &str, run: i64, key: &str, keep: bool, reason: &str) -> Result<()> {
    is_open(db, run)?;
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 500 {
        return Err(refuse("Hãy ghi lý do, nhiều nhất 500 chữ.", "Write the reason, at most 500 letters."));
    }
    let members = current(db)?;
    let Some(m) = members.get(key) else {
        return Err(refuse("Dòng này không còn trong danh sách mới nhất.", "This line is not in the latest list any more."));
    };
    db.execute(
        "INSERT INTO review_mark(run,key,grp,account,keep,reason,who,at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
         ON CONFLICT(run,key) DO UPDATE SET keep=?5,reason=?6,who=?7,at=?8",
        params![run, key, m.grp, m.account, keep, reason, who, now],
    )?;
    if keep {
        db.execute("DELETE FROM review_task WHERE run=?1 AND key=?2 AND done IS NULL", params![run, key])?;
    } else if !open_tasks(db)?.iter().any(|t| t.key == key) {
        db.execute("INSERT INTO review_task(key,grp,account,reason,run,opened) VALUES(?1,?2,?3,?4,?5,?6)", params![key, m.grp, m.account, reason, run, now])?;
    }
    db::audit(db, now, who, "review.mark", &run.to_string(), &format!("{}: {}", m.grp, if keep { "keep" } else { "remove" }))
}

/// Closes a review when every line of the latest list has an answer. A closed review is a proof for a risk control.
pub fn close(db: &Connection, now: i64, who: &str, role: Role, run: i64, control: &str) -> Result<()> {
    if role < Role::Operator {
        return Err(refuse("Chỉ người vận hành trở lên được đóng đợt rà soát.", "Only an operator or more may close a review."));
    }
    is_open(db, run)?;
    let control = control.trim();
    if control.chars().count() > 50 {
        return Err(refuse("Mã biện pháp quá dài.", "The code of the control is too long."));
    }
    let members = current(db)?;
    let marks = marks(db, run)?;
    let left = members.keys().filter(|k| !marks.contains_key(*k)).count();
    if members.is_empty() || left > 0 {
        return Err(refuse(format!("Còn {left} dòng chưa có câu trả lời."), format!("{left} line(s) have no answer yet.")));
    }
    let Some((list, _)) = latest(db)? else { return Ok(()) };
    // Answers for lines that left the list meanwhile are not part of what was reviewed.
    for key in marks.keys().filter(|k| !members.contains_key(*k)) {
        db.execute("DELETE FROM review_mark WHERE run=?1 AND key=?2", params![run, key])?;
    }
    let mut removed = 0;
    for (key, mark) in marks.iter().filter(|(k, _)| members.contains_key(*k)) {
        if mark.keep {
            // A task of an earlier review is withdrawn by a later decision to keep.
            db.execute("UPDATE review_task SET done=?2 WHERE key=?1 AND done IS NULL", params![key, now])?;
        } else {
            removed += 1;
        }
    }
    db.execute("UPDATE review_run SET closed=?2,closed_by=?3,list=?4,control=?5 WHERE id=?1", params![run, now, who, list, control])?;
    let (total, kept) = (members.len(), members.len() - removed);
    let detail = format!("{total} lines, {kept} keep, {removed} remove, groups: {}", groups(members.values()));
    db::audit(db, now, who, "review.close", &run.to_string(), &detail)?;
    due::end_new(db, now)?;
    due::settle(db, now)?;
    if !control.is_empty() {
        let quarter: String = db.query_row("SELECT quarter FROM review_run WHERE id=?1", [run], |r| r.get(0))?;
        let words = format!("Rà soát quyền {quarter}: {total} dòng, giữ {kept}, gỡ {removed}");
        db::event(db, now, "control.proof", control, &json!({"control": control, "day": text::day(now), "who": who, "result": "worked", "words": words}))?;
    }
    Ok(())
}

pub struct Task {
    pub id: i64,
    pub key: String,
    pub grp: String,
    pub account: String,
    pub reason: String,
    pub opened: i64,
}

pub fn open_tasks(db: &Connection) -> Result<Vec<Task>> {
    Ok(db
        .prepare_cached("SELECT id,key,grp,account,reason,opened FROM review_task WHERE done IS NULL ORDER BY opened,id")?
        .query_map([], |r| Ok(Task { id: r.get(0)?, key: r.get(1)?, grp: r.get(2)?, account: r.get(3)?, reason: r.get(4)?, opened: r.get(5)? }))?
        .collect::<std::result::Result<_, _>>()?)
}

/// What auditors get: a closed review, line by line.
pub fn export(db: &Connection, run: &Run, heads: &[&str]) -> Result<String> {
    let members = match run.list {
        Some(list) => members(db, list)?,
        None => Members::new(),
    };
    let mut out = String::from("\u{feff}") + &text::csv_line(heads);
    let closed = run.closed.map(text::day).unwrap_or_default();
    for (key, mark) in marks(db, run.id)? {
        let Some(m) = members.get(&key) else { continue };
        let enabled = m.enabled.map_or("", |e| if e { "true" } else { "false" });
        let answer = if mark.keep { "keep" } else { "remove" };
        out += &text::csv_line(&[
            &run.quarter,
            &m.grp,
            &m.account,
            &m.name,
            enabled,
            &m.seen,
            answer,
            &mark.reason,
            &mark.who,
            &text::day(mark.at),
            &run.closed_by,
            &closed,
        ]);
    }
    Ok(out)
}

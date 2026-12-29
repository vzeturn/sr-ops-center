//! Who asks, and what this person may do. Windows says who it is; the roles stand in our own table, by SID.

use crate::{DAY, HOUR, MINUTE, Result, db, refuse, screen};
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Reader = 1,
    Operator = 2,
    Admin = 3,
}

impl Role {
    pub const ALL: [Role; 3] = [Role::Admin, Role::Operator, Role::Reader];
    pub fn of(n: i64) -> Option<Role> {
        Self::ALL.into_iter().find(|r| *r as i64 == n)
    }
    pub fn name(self) -> (&'static str, &'static str) {
        match self {
            Role::Admin => ("Quản trị", "Administrator"),
            Role::Operator => ("Vận hành", "Operator"),
            Role::Reader => ("Chỉ xem", "Reader"),
        }
    }
}

/// A person as Windows knows them: the account and every group it is in.
#[derive(Clone, Debug, Default)]
pub struct Person {
    pub name: String,
    pub sid: String,
    pub groups: Vec<String>,
}

/// How somebody came in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Windows,
    Emergency,
    Setup,
}

#[derive(Clone, Debug)]
pub struct Who {
    /// What stands in the audit log.
    pub name: String,
    pub role: Role,
    pub way: Way,
}

/// Administrators of this server, a fixed SID of Windows.
const SERVER_ADMINS: &str = "S-1-5-32-544";
const SETUP: &str = "setup";
const EMERGENCY: &str = "emergency";
const SETUP_LASTS: i64 = 7 * DAY;
pub const IDLE: i64 = 30 * MINUTE;
const LONGEST: i64 = 8 * HOUR;

pub fn setup_done(db: &Connection) -> Result<bool> {
    Ok(db::setting(db, "setup.done")?.is_some())
}

/// The role of a Windows account, the highest of its own and those of its groups.
pub fn role_of(db: &Connection, p: &Person) -> Result<Option<Role>> {
    let mut best = db
        .prepare_cached("SELECT sid,role FROM base_grant")?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .filter(|(sid, _)| *sid == p.sid || p.groups.contains(sid))
        .filter_map(|(_, role)| Role::of(role))
        .max();
    if p.groups.iter().any(|g| g == SERVER_ADMINS) && !setup_done(db)? {
        best = Some(Role::Admin);
    }
    Ok(best)
}

#[derive(Clone, Debug)]
pub struct Grant {
    pub id: i64,
    pub sid: String,
    pub name: String,
    pub group: bool,
    pub role: Role,
}

pub fn grants(db: &Connection) -> Result<Vec<Grant>> {
    let all = db
        .prepare_cached("SELECT id,sid,name,is_group,role FROM base_grant ORDER BY role DESC,name")?
        .query_map([], |r| Ok(Grant { id: r.get(0)?, sid: r.get(1)?, name: r.get(2)?, group: r.get(3)?, role: Role::of(r.get(4)?).unwrap_or(Role::Reader) }))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(all)
}

/// Gives a role, or changes the one that is there.
pub fn grant(db: &Connection, now: i64, by: &Who, me: Option<&Person>, account: &Account, role: Role) -> Result<()> {
    db.execute(
        "INSERT INTO base_grant(sid,name,is_group,role,at,by) VALUES(?1,?2,?3,?4,?5,?6)
         ON CONFLICT(sid) DO UPDATE SET role=excluded.role,name=excluded.name,at=excluded.at,by=excluded.by",
        params![account.sid, account.name, account.group, role as i64, now, by.name],
    )?;
    keep_an_admin(db, by, me)?;
    db::audit(db, now, &by.name, "role.give", &account.name, role.name().1)
}

pub fn revoke(db: &Connection, now: i64, by: &Who, me: Option<&Person>, id: i64) -> Result<()> {
    let Some(name) = db.query_row("DELETE FROM base_grant WHERE id=?1 RETURNING name", [id], |r| r.get::<_, String>(0)).optional()? else {
        return Err(refuse("Quyền này đã được thu hồi trước đó.", "This role was already taken back."));
    };
    keep_an_admin(db, by, me)?;
    db::audit(db, now, &by.name, "role.take", &name, "")
}

/// Runs inside the transaction of the change, which is undone by the refusal.
fn keep_an_admin(db: &Connection, by: &Who, me: Option<&Person>) -> Result<()> {
    if !setup_done(db)? {
        return Ok(());
    }
    if db.query_row("SELECT COUNT(*) FROM base_grant WHERE role=?1", [Role::Admin as i64], |r| r.get::<_, i64>(0))? == 0 {
        return Err(refuse("Phải còn ít nhất một quản trị. Hãy thêm người khác trước.", "At least one administrator must stay. Add another one first."));
    }
    if by.way == Way::Windows && me.is_some_and(|p| role_of(db, p).ok().flatten() != Some(Role::Admin)) {
        return Err(refuse(
            "Thay đổi này lấy mất quyền quản trị của chính bạn. Hãy nhờ một quản trị khác làm.",
            "This change would take your own administrator role. Ask another administrator to do it.",
        ));
    }
    Ok(())
}

fn digest(key: &str) -> Vec<u8> {
    Sha256::digest(screen::plain(key).as_bytes()).to_vec()
}

/// Makes a new key and ends the one before, with every session that came in with it. 100 random bits need no slow digest.
fn make_key(db: &Connection, now: i64, by: &str, kind: &str) -> Result<String> {
    let key = screen::random_groups(5)?;
    db.execute(
        "INSERT INTO base_key(kind,digest,made,proven) VALUES(?1,?2,?3,NULL) ON CONFLICT(kind) DO UPDATE SET digest=excluded.digest,made=excluded.made,proven=NULL",
        params![kind, digest(&key), now],
    )?;
    db.execute("DELETE FROM base_session WHERE kind=?1", [kind])?;
    db::audit(db, now, by, &format!("{kind}.key"), "", "")?;
    Ok(key)
}

/// A code that opens the setup. Only somebody who can write the data on the server gets here.
pub fn setup_code(db: &Connection, now: i64, by: &str) -> Result<String> {
    if setup_done(db)? {
        return Err(refuse("Cài đặt đã hoàn tất. Hãy tạo khóa khẩn cấp mới.", "Setup is complete. Make a new emergency key instead."));
    }
    make_key(db, now, by, SETUP)
}

/// A key that holds at once. For the first one, and for the console of the server when the old one is lost.
pub fn emergency_key(db: &Connection, now: i64, by: &str) -> Result<String> {
    db.execute("DELETE FROM base_key_next", [])?;
    make_key(db, now, by, EMERGENCY)
}

/// A key that takes the place of the old one only when it is typed back. Until then the paper in the envelope still opens the door.
pub fn renew_emergency(db: &Connection, now: i64, by: &str) -> Result<String> {
    if !emergency_ready(db)? {
        return emergency_key(db, now, by);
    }
    let key = screen::random_groups(5)?;
    db.execute("INSERT OR REPLACE INTO base_key_next(id,digest,made) VALUES(1,?1,?2)", params![digest(&key), now])?;
    db::audit(db, now, by, "emergency.key", "", "")?;
    Ok(key)
}

/// A key made later in another way, such as by an older version of the program, ends the waiting one.
const STILL_WAITS: &str = "made>=(SELECT made FROM base_key WHERE kind='emergency')";

/// When a new key was made that nobody has typed back yet.
pub fn emergency_waiting(db: &Connection) -> Result<Option<i64>> {
    Ok(db.query_row(&format!("SELECT made FROM base_key_next WHERE {STILL_WAITS}"), [], |r| r.get(0)).optional()?)
}

/// The key was typed back, so somebody has really written it down.
pub fn prove_emergency(db: &Connection, now: i64, typed: &str) -> Result<()> {
    let next: Option<i64> =
        db.query_row(&format!("SELECT made FROM base_key_next WHERE digest=?1 AND {STILL_WAITS}"), [digest(typed)], |r| r.get(0)).optional()?;
    if let Some(made) = next {
        db.execute("UPDATE base_key SET digest=?1,made=?2,proven=?3 WHERE kind='emergency'", params![digest(typed), made, now])?;
        db.execute("DELETE FROM base_key_next", [])?;
        // Whoever came in with the old paper has to show the new one.
        db.execute("DELETE FROM base_session WHERE kind='emergency'", [])?;
        return Ok(());
    }
    if emergency_waiting(db)?.is_some() {
        return Err(refuse(
            "Khóa gõ lại không đúng. Hãy xem lại bản bạn đã ghi. Nếu có người vừa tạo khóa khác sau bạn thì chỉ khóa mới nhất đó được nhận.",
            "This is not the key. Compare it with what you wrote down. If somebody made another one after yours, only that newest one is accepted.",
        ));
    }
    if db.execute("UPDATE base_key SET proven=?2 WHERE kind='emergency' AND digest=?1", params![digest(typed), now])? == 0 {
        return Err(refuse("Khóa gõ lại không đúng. Hãy xem lại bản bạn đã ghi.", "This is not the key. Compare it with what you wrote down."));
    }
    Ok(())
}

pub fn emergency_ready(db: &Connection) -> Result<bool> {
    Ok(db.query_row("SELECT 1 FROM base_key WHERE kind='emergency' AND proven IS NOT NULL", [], |_| Ok(())).optional()?.is_some())
}

/// Ends the setup. From here on the strict rules hold.
pub fn finish_setup(db: &Connection, now: i64, by: &Who) -> Result<()> {
    if !grants(db)?.iter().any(|g| g.role == Role::Admin) {
        return Err(refuse("Chưa có tài khoản hoặc nhóm Windows nào làm quản trị.", "No Windows account or group is administrator yet."));
    }
    if !emergency_ready(db)? {
        return Err(refuse("Chưa có khóa khẩn cấp, hoặc bạn chưa gõ lại khóa.", "There is no emergency key yet, or it was not typed back."));
    }
    db::set(db, "setup.done", &now.to_string())?;
    db.execute("DELETE FROM base_key WHERE kind='setup'", [])?;
    db.execute("DELETE FROM base_session WHERE kind='setup'", [])?;
    db::audit(db, now, &by.name, "setup.done", "", "")
}

/// Opens a session with a key. Gives the secret of the cookie.
pub fn enter(db: &Connection, now: i64, typed: &str) -> Result<Option<String>> {
    let found = db
        .query_row("SELECT kind,made FROM base_key WHERE digest=?1", [digest(typed)], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
        .optional()?
        .filter(|(kind, made)| kind != SETUP || (0..SETUP_LASTS).contains(&(now - made)));
    let Some((kind, _)) = found else {
        // One line a minute: somebody who tries for hours must not fill the disk.
        let fresh = db
            .query_row("SELECT 1 FROM base_audit WHERE id>(SELECT MAX(id)-50 FROM base_audit) AND action='key.refused' AND at>?1", [now - MINUTE], |_| Ok(()))
            .optional()?;
        if fresh.is_none() {
            db::audit(db, now, "?", "key.refused", "", "")?;
        }
        return Ok(None);
    };
    let secret = screen::random_groups(8)?.replace('-', "");
    db.execute("DELETE FROM base_session WHERE last<?1 OR began<?2", params![now - IDLE, now - LONGEST])?;
    db.execute("INSERT INTO base_session(digest,kind,began,last) VALUES(?1,?2,?3,?3)", params![digest(&secret), kind, now])?;
    db::audit(db, now, name_of(&kind), "key.used", "", "")?;
    Ok(Some(secret))
}

pub(crate) fn name_of(kind: &str) -> &'static str {
    if kind == SETUP { "Cài đặt" } else { "Khóa khẩn cấp" }
}

/// Who holds this cookie. Every key gives the administrator role.
pub fn session(db: &Connection, now: i64, secret: &str) -> Result<Option<Who>> {
    let found = db
        .query_row(
            "SELECT kind,last FROM base_session WHERE digest=?1 AND last BETWEEN ?2 AND ?4 AND began>?3",
            params![digest(secret), now - IDLE, now - LONGEST, now + MINUTE],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
        )
        .optional()?;
    let Some((kind, last)) = found else { return Ok(None) };
    if now - last > MINUTE {
        db.execute("UPDATE base_session SET last=?2 WHERE digest=?1", params![digest(secret), now])?;
    }
    Ok(Some(Who { name: name_of(&kind).into(), role: Role::Admin, way: if kind == SETUP { Way::Setup } else { Way::Emergency } }))
}

pub fn leave(db: &Connection, secret: &str) -> Result<()> {
    db.execute("DELETE FROM base_session WHERE digest=?1", [digest(secret)])?;
    Ok(())
}

/// An account or a group that Windows has found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub sid: String,
    pub name: String,
    pub group: bool,
}

/// What the program asks Windows. The tests and the example have an answer of their own.
pub trait Directory: Send + Sync {
    /// Who stands behind the token that IIS put into this process. Closes the token in any case.
    fn person(&self, token: &str) -> Result<Person>;
    /// Closes a token that nobody needs.
    fn close(&self, token: &str) -> Result<()>;
    /// Finds an account or a group by the name somebody typed.
    fn find(&self, name: &str) -> Result<Option<Account>>;
}

/// No Windows, no Windows sign-in.
pub struct Nobody;

impl Directory for Nobody {
    fn person(&self, _: &str) -> Result<Person> {
        crate::bail!("no Windows sign-in on this system")
    }
    fn close(&self, _: &str) -> Result<()> {
        Ok(())
    }
    fn find(&self, _: &str) -> Result<Option<Account>> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(sid: &str) -> Account {
        Account { sid: sid.into(), name: format!("CORP\\{sid}"), group: true }
    }
    fn person(sid: &str, groups: &[&str]) -> Person {
        Person { name: "CORP\\an".into(), sid: sid.into(), groups: groups.iter().map(|g| g.to_string()).collect() }
    }
    fn who(way: Way) -> Who {
        Who { name: "CORP\\an".into(), role: Role::Admin, way }
    }
    /// A change as the web program makes it: undone when it is refused.
    fn change(db: &mut Connection, f: impl Fn(&Connection) -> Result<()>) -> Result<()> {
        let tx = db.transaction()?;
        f(&tx)?;
        Ok(tx.commit()?)
    }
    fn finished(db: &Connection) {
        grant(db, 1, &who(Way::Setup), None, &account("S-1-5-21-1"), Role::Admin).unwrap();
        let key = emergency_key(db, 1, "an").unwrap();
        prove_emergency(db, 1, &key).unwrap();
        finish_setup(db, 1, &who(Way::Setup)).unwrap();
    }

    #[test]
    fn the_highest_role_counts_and_goes_by_sid() {
        let db = db::for_test(&[]);
        finished(&db);
        let by = who(Way::Windows);
        grant(&db, 1, &by, None, &account("S-1-5-21-2"), Role::Reader).unwrap();
        grant(&db, 1, &by, None, &account("S-1-5-21-3"), Role::Operator).unwrap();
        assert_eq!(role_of(&db, &person("S-1-5-21-9", &["S-1-5-21-2", "S-1-5-21-3"])).unwrap(), Some(Role::Operator));
        assert_eq!(role_of(&db, &person("S-1-5-21-2", &[])).unwrap(), Some(Role::Reader));
        // The name of a group says nothing, and a SID that only begins alike is another one.
        assert_eq!(role_of(&db, &person("CORP\\S-1-5-21-1", &["S-1-5-21-11"])).unwrap(), None);
        // Administrators of the server have a role only during setup.
        assert_eq!(role_of(&db, &person("S-1-5-21-9", &[SERVER_ADMINS])).unwrap(), None);
        assert_eq!(role_of(&db::for_test(&[]), &person("S-1-5-21-9", &[SERVER_ADMINS])).unwrap(), Some(Role::Admin));
    }

    #[test]
    fn setup_ends_only_when_nobody_can_be_locked_out() {
        let db = db::for_test(&[]);
        let by = who(Way::Setup);
        assert!(finish_setup(&db, 1, &by).is_err());
        grant(&db, 1, &by, None, &account("S-1-5-21-1"), Role::Admin).unwrap();
        assert!(finish_setup(&db, 1, &by).is_err());
        let key = emergency_key(&db, 1, "an").unwrap();
        assert!(finish_setup(&db, 1, &by).is_err(), "not typed back");
        assert!(prove_emergency(&db, 1, "0000-0000").is_err());
        prove_emergency(&db, 1, &format!(" {} ", key.to_uppercase())).unwrap();
        finish_setup(&db, 1, &by).unwrap();
    }

    #[test]
    fn the_setup_code_dies_with_the_setup_with_a_new_one_and_with_age() {
        let db = db::for_test(&[]);
        let first = setup_code(&db, 0, "server").unwrap();
        let open = enter(&db, 1, &first).unwrap().expect("a session");
        let second = setup_code(&db, 2, "server").unwrap();
        assert!(session(&db, 3, &open).unwrap().is_none(), "the session of the old code");
        assert!(enter(&db, 3, &first).unwrap().is_none());
        assert!(enter(&db, 2 + SETUP_LASTS, &second).unwrap().is_none());
        let open = enter(&db, 3, &second).unwrap().expect("a session");
        assert_eq!(session(&db, 4, &open).unwrap().unwrap().role, Role::Admin);
        finished(&db);
        assert!(session(&db, 5, &open).unwrap().is_none());
        assert!(enter(&db, 5, &second).unwrap().is_none());
        assert!(setup_code(&db, 6, "server").is_err());
    }

    #[test]
    fn the_last_administrator_stays() {
        let mut db = db::for_test(&[]);
        finished(&db);
        let me = person("S-1-5-21-9", &["S-1-5-21-1"]);
        let first = grants(&db).unwrap()[0].id;
        for way in [Way::Windows, Way::Emergency] {
            assert!(change(&mut db, |db| revoke(db, 2, &who(way), Some(&me), first)).is_err());
            assert!(change(&mut db, |db| grant(db, 2, &who(way), Some(&me), &account("S-1-5-21-1"), Role::Reader)).is_err());
        }
        change(&mut db, |db| grant(db, 2, &who(Way::Windows), Some(&me), &account("S-1-5-21-2"), Role::Admin)).unwrap();
        // Another group may be empty: nobody takes the role from himself.
        assert!(change(&mut db, |db| revoke(db, 2, &who(Way::Windows), Some(&me), first)).is_err());
        assert_eq!(role_of(&db, &me).unwrap(), Some(Role::Admin));
        change(&mut db, |db| revoke(db, 2, &who(Way::Emergency), None, first)).unwrap();
        assert_eq!(role_of(&db, &me).unwrap(), None);
    }

    #[test]
    fn a_new_emergency_key_ends_the_old_one_and_sessions_end_by_themselves() {
        let db = db::for_test(&[]);
        finished(&db);
        let key = emergency_key(&db, 0, "server").unwrap();
        let open = enter(&db, 0, &key).unwrap().unwrap();
        for step in 1..=16 {
            assert_eq!(session(&db, step * 29 * MINUTE, &open).unwrap().is_some(), step * 29 * MINUTE < LONGEST, "step {step}");
        }
        let idle = enter(&db, 0, &key).unwrap().unwrap();
        assert!(session(&db, IDLE + 1, &idle).unwrap().is_none());
        let open = enter(&db, 0, &key).unwrap().unwrap();
        emergency_key(&db, 1, "server").unwrap();
        assert!(session(&db, 2, &open).unwrap().is_none());
        assert!(enter(&db, 2, &key).unwrap().is_none());
    }

    #[test]
    fn the_old_emergency_key_holds_until_the_new_one_is_typed_back() {
        let db = db::for_test(&[]);
        let first = renew_emergency(&db, 0, "an").unwrap();
        assert!(emergency_waiting(&db).unwrap().is_none(), "the first one needs no waiting");
        prove_emergency(&db, 0, &first).unwrap();
        let open = enter(&db, 1, &first).unwrap().unwrap();
        let lost = renew_emergency(&db, 2, "an").unwrap();
        let new = renew_emergency(&db, 3, "an").unwrap();
        assert!(emergency_ready(&db).unwrap() && session(&db, 4, &open).unwrap().is_some(), "nothing has changed yet");
        assert!(enter(&db, 4, &new).unwrap().is_none(), "not typed back, so not a key yet");
        assert!(enter(&db, 4, &first).unwrap().is_some());
        for wrong in [&lost, &first] {
            assert!(prove_emergency(&db, 5, wrong).is_err(), "neither the one that was replaced nor the old one");
        }
        assert_eq!(emergency_waiting(&db).unwrap(), Some(3));
        prove_emergency(&db, 6, &new).unwrap();
        assert!(emergency_waiting(&db).unwrap().is_none() && session(&db, 7, &open).unwrap().is_none());
        assert!(enter(&db, 7, &first).unwrap().is_none() && enter(&db, 7, &new).unwrap().is_some());
        // The console of the server is for the day the paper is lost: at once, and nothing waits any more.
        let waiting = renew_emergency(&db, 8, "an").unwrap();
        let console = emergency_key(&db, 9, "server").unwrap();
        prove_emergency(&db, 9, &console).unwrap();
        assert!(enter(&db, 10, &new).unwrap().is_none() && prove_emergency(&db, 10, &waiting).is_err() && enter(&db, 10, &console).unwrap().is_some());
        // An older version of the program knows nothing of waiting keys and leaves one behind.
        let waiting = renew_emergency(&db, 11, "an").unwrap();
        let older = make_key(&db, 12, "server", EMERGENCY).unwrap();
        prove_emergency(&db, 12, &older).unwrap();
        assert!(emergency_waiting(&db).unwrap().is_none() && prove_emergency(&db, 13, &waiting).is_err());
        assert!(enter(&db, 13, &older).unwrap().is_some());
    }

    #[test]
    fn keys_are_nowhere_in_the_data_and_refusals_do_not_fill_the_log() {
        let db = db::for_test(&[]);
        let key = emergency_key(&db, 0, "server").unwrap();
        for i in 0..500 {
            assert!(enter(&db, i * 100, &format!("wrong{i}")).unwrap().is_none());
        }
        let log: Vec<String> =
            db.prepare("SELECT who||action||ref||detail FROM base_audit").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(log.len(), 2, "{log:?}");
        assert!(!log.iter().any(|l| l.contains(&key)));
        assert_eq!(db.query_row("SELECT COUNT(*) FROM base_key WHERE CAST(digest AS TEXT)=?1", [&key], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
}

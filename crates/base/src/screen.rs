//! TV screens. Each has an address of its own that only reads and that can be withdrawn.

use crate::{Lang, Result, bail, db};
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};

/// Without the letters i, l, o and u: the address is typed with a remote control.
const LETTERS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

#[derive(Clone, Debug)]
pub struct Screen {
    pub id: i64,
    pub name: String,
    pub lang: Lang,
    /// Empty: the pages that are on by default.
    pub pages: Vec<String>,
    pub pin: Option<String>,
    pub seconds: i64,
    pub dim: (i64, i64),
}

pub struct Wish<'a> {
    pub name: &'a str,
    pub lang: Lang,
    pub pages: &'a [String],
    pub pin: Option<&'a str>,
    pub seconds: i64,
}

/// Groups of four letters, 20 random bits each, as "k3f7-9mqt-x2bd".
pub fn random_groups(count: usize) -> Result<String> {
    let mut raw = vec![0u8; count * 4];
    getrandom::fill(&mut raw).map_err(|e| anyhow::anyhow!("no random numbers: {e}"))?;
    let groups: Vec<String> = raw.chunks(4).map(|g| g.iter().map(|b| LETTERS[(b & 31) as usize] as char).collect()).collect();
    Ok(groups.join("-"))
}

/// What somebody typed, as it was made: capitals, spaces and dashes do not matter, nor letters that look like a number.
pub fn plain(typed: &str) -> String {
    typed
        .chars()
        .filter(|c| *c != '-' && !c.is_whitespace())
        .map(|c| match c.to_ascii_lowercase() {
            'o' => '0',
            'i' | 'l' => '1',
            c => c,
        })
        .collect()
}

/// What the database keeps instead of the address. Typing it in capitals or without dashes is the same address.
fn digest(typed: &str) -> Option<[u8; 32]> {
    if typed.len() > 40 {
        return None;
    }
    let plain = plain(typed);
    (plain.len() == 12 && plain.bytes().all(|b| LETTERS.contains(&b))).then(|| Sha256::digest(plain.as_bytes()).into())
}

/// Makes a screen and returns its address. The address is shown this one time only.
pub fn create(db: &Connection, now: i64, who: &str, wish: &Wish) -> Result<(i64, String)> {
    let name = wish.name.trim();
    if name.is_empty() || name.chars().count() > 80 {
        bail!("a screen needs a name of at most 80 characters");
    }
    if !(5..=300).contains(&wish.seconds) {
        bail!("a page stays between 5 and 300 seconds");
    }
    let secret = random_groups(3)?;
    db.execute(
        "INSERT INTO base_screen(name,secret,lang,pages,pin,seconds,created,created_by) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![name, digest(&secret).expect("own format"), wish.lang.code(), wish.pages.join(","), wish.pin, wish.seconds, now, who],
    )?;
    let id = db.last_insert_rowid();
    db::audit(db, now, who, "screen.create", &id.to_string(), name)?;
    Ok((id, secret))
}

/// Closes the address of a screen for ever. An open page closes with its next request.
pub fn withdraw(db: &Connection, now: i64, who: &str, id: i64) -> Result<()> {
    if db.execute("UPDATE base_screen SET withdrawn=?2 WHERE id=?1 AND withdrawn IS NULL", params![id, now])? == 0 {
        bail!("there is no open screen {id}");
    }
    db::audit(db, now, who, "screen.withdraw", &id.to_string(), "")
}

pub fn find(db: &Connection, typed: &str) -> Result<Option<Screen>> {
    let Some(secret) = digest(typed) else { return Ok(None) };
    Ok(db
        .prepare_cached("SELECT id,name,lang,pages,pin,seconds,dim_from,dim_until FROM base_screen WHERE secret=?1 AND withdrawn IS NULL")?
        .query_row([secret], |r| {
            let pages: String = r.get(3)?;
            Ok(Screen {
                id: r.get(0)?,
                name: r.get(1)?,
                lang: Lang::parse(&r.get::<_, String>(2)?),
                pages: pages.split(',').filter(|p| !p.is_empty()).map(String::from).collect(),
                pin: r.get(4)?,
                seconds: r.get(5)?,
                dim: (r.get(6)?, r.get(7)?),
            })
        })
        .optional()?)
}

/// Remembers that the TV is alive, at most once a minute.
pub fn seen(db: &Connection, now: i64, id: i64) -> Result<()> {
    db.execute("UPDATE base_screen SET seen=?2 WHERE id=?1 AND (seen IS NULL OR seen<?2-60000)", params![id, now])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wish(name: &str) -> Wish<'_> {
        Wish { name, lang: Lang::Vi, pages: &[], pin: None, seconds: 20 }
    }

    #[test]
    fn an_address_opens_its_own_screen_until_it_is_withdrawn() {
        let db = db::for_test(&[]);
        let (a, address) = create(&db, 1, "me", &wish("IT room")).unwrap();
        let (b, other) = create(&db, 1, "me", &wish("Lobby")).unwrap();
        assert_ne!(address, other);
        assert_eq!(find(&db, &address).unwrap().unwrap().id, a);
        assert_eq!(find(&db, &address.replace('-', "").to_uppercase()).unwrap().unwrap().id, a);
        withdraw(&db, 2, "me", a).unwrap();
        assert!(find(&db, &address).unwrap().is_none());
        assert!(withdraw(&db, 3, "me", a).is_err());
        assert_eq!(find(&db, &other).unwrap().unwrap().id, b);
        let log: i64 = db.query_row("SELECT COUNT(*) FROM base_audit", [], |r| r.get(0)).unwrap();
        assert_eq!(log, 3);
    }

    #[test]
    fn the_file_does_not_contain_the_address() {
        let db = db::for_test(&[]);
        let (_, address) = create(&db, 1, "me", &wish("IT room")).unwrap();
        let kept: Vec<u8> = db.query_row("SELECT secret FROM base_screen", [], |r| r.get(0)).unwrap();
        assert_eq!(kept.len(), 32);
        assert!(!kept.windows(4).any(|w| w == &address.as_bytes()[..4]));
        for wrong in ["", "x", "aaaa-aaaa-aaa", "aaaa-aaaa-aaaaa", "aaaa-aaaa-aa!a", &"a".repeat(5000)] {
            assert!(find(&db, wrong).unwrap().is_none());
        }
    }

    #[test]
    fn wishes_outside_the_limits_are_refused() {
        let db = db::for_test(&[]);
        assert!(create(&db, 1, "me", &wish("  ")).is_err());
        assert!(create(&db, 1, "me", &Wish { seconds: 4, ..wish("a") }).is_err());
        assert!(create(&db, 1, "me", &Wish { seconds: 301, ..wish("a") }).is_err());
    }
}

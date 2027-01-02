//! What stays as it is now when somebody goes back to a copy: the keys of the connections, and which of them are off.

use base::{Result, db, rusqlite::Connection};

pub(crate) fn carry(db: &Connection, now: i64) -> Result<()> {
    const SAME: &str = "SELECT m.id FROM main.connect_link m JOIN present.connect_link p ON p.id=m.id AND p.kind=m.kind";
    let mut off = db.prepare(&format!("SELECT name FROM main.connect_link WHERE active AND id NOT IN ({SAME})"))?;
    for name in off.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()? {
        db::audit(db, now, "service", "connect.off", "connect", &name)?;
    }
    // The key is for one address and was proved against one certificate: the four stay together.
    db.execute_batch(&format!(
        "UPDATE main.connect_link SET active=0 WHERE id NOT IN ({SAME});
         UPDATE main.connect_link SET (address,config,pin,offered,rev,active,stopped)=
           (SELECT address,config,pin,offered,rev,active,stopped FROM present.connect_link p WHERE p.id=connect_link.id) WHERE id IN ({SAME});"
    ))?;
    Ok(())
}

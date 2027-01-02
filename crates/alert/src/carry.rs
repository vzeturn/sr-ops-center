//! What stays as it is now when somebody goes back to a copy: the keys of the ways, which of them are off, and the tickets.

use crate::{ON, PROXY, SNOW, ticket::tell_number};
use base::{
    Result, db,
    rusqlite::{Connection, params},
};

/// The same way in the copy and now. A number can be used again after a way was removed, so the kind has to fit too.
const SAME: &str = "SELECT m.id FROM main.alert_way m JOIN present.alert_way p ON p.id=m.id AND p.kind=m.kind";

pub(crate) fn carry(db: &Connection, now: i64) -> Result<()> {
    let off = db.prepare(&format!("SELECT name FROM main.alert_way WHERE active AND id NOT IN ({SAME})"))?;
    let off: Vec<String> = { off }.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    for name in off {
        db::audit(db, now, "service", "alert.off", "alert", &name)?;
    }
    db.execute_batch(&format!(
        "UPDATE main.alert_way SET active=0 WHERE id NOT IN ({SAME});
         UPDATE main.alert_way SET (config,shown,active,since,unread,tries,next)=
           (SELECT config,shown,active,since,unread,tries,next FROM present.alert_way p WHERE p.id=alert_way.id) WHERE id IN ({SAME});"
    ))?;
    db.execute("UPDATE main.alert_message SET given_up=?1,why='the data went back to a copy' WHERE sent IS NULL AND given_up IS NULL", [now])?;

    // A ticket made since belongs to a fault or an incident that the copy may not know; its number will be that of another one.
    db.execute_batch(&format!(
        "CREATE TEMP TABLE carry_known AS SELECT ref FROM main.alert_fault UNION SELECT ref FROM main.alert_ticket WHERE ref IS NOT NULL
           UNION SELECT ref FROM main.base_event UNION SELECT ref FROM main.base_audit;
         CREATE TEMP TABLE carry_told AS SELECT mark,number,state,who,closed FROM main.alert_ticket;
         DELETE FROM main.alert_ticket WHERE way IN ({SAME}) OR mark IN (SELECT mark FROM present.alert_ticket WHERE way IN ({SAME}));
         UPDATE main.alert_ticket SET ref=NULL WHERE ref IN (SELECT ref FROM present.alert_ticket WHERE way IN ({SAME}));
         INSERT INTO main.alert_ticket SELECT * FROM present.alert_ticket WHERE way IN ({SAME});
         UPDATE main.alert_ticket SET ref=NULL WHERE ref NOT IN (SELECT ref FROM carry_known);"
    ))?;
    let news: Vec<String> = db
        .prepare(
            "SELECT mark FROM main.alert_ticket t WHERE ref IS NOT NULL AND number<>'' AND NOT EXISTS(
               SELECT 1 FROM carry_told o WHERE o.mark=t.mark AND (o.number,o.state,o.who,o.closed)=(t.number,t.state,t.who,t.closed))",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for mark in news {
        tell_number(db, now, &mark)?;
    }
    db.execute_batch("DROP TABLE carry_known; DROP TABLE carry_told;")?;

    base::back::setting(db, PROXY)?;
    let on: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM main.alert_way WHERE kind=?1 AND active)", params![SNOW], |r| r.get(0))?;
    let on = if on { "1" } else { "" };
    if db::setting(db, ON)?.unwrap_or_default() != on {
        db::set(db, ON, on)?;
    }
    Ok(())
}

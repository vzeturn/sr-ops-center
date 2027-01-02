//! The copy made just before an import is written.

use base::{Result, copy, db, demo::Demo, desk::Visit, refuse, rusqlite::params};
use std::path::Path;

/// Makes it through a second connection, which sees the data as it was before this import. Without a copy
/// there is no import.
pub(crate) fn keep(v: &Visit) -> Result<()> {
    if v.demo != Demo::Off {
        return Ok(());
    }
    let failed = || {
        refuse(
            "Không làm được bản sao trước khi nhập, nên chưa ghi gì. Hãy kiểm tra chỗ trống trên đĩa.",
            "No copy could be made before the import, so nothing was written. Check the free space on the disk.",
        )
    };
    let folder = copy::folder(v.db).ok_or_else(failed)?;
    let path = v.db.path().filter(|p| !p.is_empty()).ok_or_else(failed)?;
    let second = db::open(Path::new(path)).map_err(|_| failed())?;
    let made = copy::make(&second, &folder, v.now).map_err(|_| failed())?;
    v.db.execute("INSERT INTO setup_run(at,who,copy) VALUES(?1,?2,?3)", params![v.now, v.who.name, made.display().to_string()])?;
    Ok(())
}

//! Made-up lists, for the demo only.

use crate::{patches, rights};
use base::{DAY, Result, rusqlite::Connection, text, user::Role};

const HEAD: &str = "group,account,name,enabled,last sign-in\n";

pub fn pretend(db: &mut Connection, now: i64) -> Result<()> {
    if rights::latest(db)?.is_some() {
        return Ok(());
    }
    let tx = db.transaction()?;
    let seen = text::day(now - 2 * DAY);
    let line = |grp: &str, account: &str, name: &str| format!("{grp},{account},{name},true,{seen}\n");
    let first = format!(
        "{HEAD}{}{}{}{}",
        line("Domain Admins", "an.nguyen", "Nguyễn Văn An"),
        line("Domain Admins", "binh.tran", "Trần Thị Bình"),
        line("Administrators", "it.support", "IT Support"),
        line("Backup Operators", "svc.backup", "Backup service")
    );
    rights::take(&tx, now - 100 * DAY, "demo", &first)?;
    let run = rights::open(&tx, now - 99 * DAY, "demo")?;
    for (key, member) in rights::current(&tx)? {
        let keep = member.account != "binh.tran";
        let reason = if keep { "Đang làm quản trị" } else { "Đã chuyển sang phòng khác" };
        rights::mark(&tx, now - 99 * DAY, "demo", run, &key, keep, reason)?;
    }
    rights::close(&tx, now - 99 * DAY, "demo", Role::Admin, run, "")?;
    let second = format!("{first}{}", line("Domain Admins", "chi.le", "Lê Minh Chi"));
    rights::take(&tx, now - DAY, "demo", &second)?;
    let names: Vec<String> = tx
        .prepare("SELECT name FROM base_asset WHERE removed IS NULL ORDER BY id LIMIT 4")?
        .query_map([], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    let mut list = String::from("machine;patched;missing;cves;looked\n");
    for (name, (age, missing)) in names.iter().zip([(75, 3), (5, 0), (20, 1), (45, 2)]) {
        let cves = if missing > 0 { "CVE-2026-10001" } else { "" };
        let name = name.replace('"', "\"\"");
        list += &format!("\"{name}\";{};{missing};{cves};{}\n", text::day(now - age * DAY), text::day(now - DAY));
    }
    list += &format!("PC-KHONG-CO;{};1;;{}\n", text::day(now - 40 * DAY), text::day(now - DAY));
    patches::take(&tx, now - DAY, "demo", &list)?;
    Ok(tx.commit()?)
}

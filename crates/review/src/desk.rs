//! The two pages in the menu, what a person may do on them, and the settings.

use crate::{due, patch_page, patches, rights, rights_page};
use base::{Result, db, desk::*, say, user::Role};

const DAYS: fn(&str) -> bool = |s| s.parse::<i64>().is_ok_and(|n| (1..=365).contains(&n));

pub const DESK: Part = Part {
    group: ("Vận hành", "Operations"),
    views: &[
        View { path: "", menu: Some(("Rà soát quyền", "Review of rights")), need: Role::Reader, build: rights_page::view },
        View { path: "patches", menu: Some(("Bản vá và lỗ hổng", "Patches and weaknesses")), need: Role::Reader, build: patch_page::view },
        View { path: "csv", menu: None, need: Role::Operator, build: rights_page::csv },
    ],
    acts: &[
        Act { path: "look", need: Role::Operator, run: rights_page::look },
        Act { path: "take", need: Role::Operator, run: rights_page::take },
        Act { path: "open", need: Role::Operator, run: rights_page::open },
        Act { path: "mark", need: Role::Operator, run: rights_page::mark },
        Act { path: "close", need: Role::Operator, run: rights_page::close },
        Act { path: "patch-look", need: Role::Operator, run: patch_page::look },
        Act { path: "patch-take", need: Role::Operator, run: patch_page::take },
    ],
    todo: Some(todo),
    settings: &[
        Setting {
            key: due::DAYS,
            name: ("Rà soát quyền cao mỗi (ngày)", "Review high rights every (days)"),
            help: (
                "Quá chừng ấy ngày chưa đóng đợt rà soát nào thì báo quá hạn. Từ 1 đến 365.",
                "Without a closed review for so many days it is overdue. From 1 to 365.",
            ),
            usual: "90",
            valid: DAYS,
        },
        Setting {
            key: patches::CRITICAL,
            name: ("Bản vá: thiết bị quan trọng (ngày)", "Patches: critical device (days)"),
            help: (
                "Thiết bị quan trọng còn thiếu bản vá sau chừng ấy ngày kể từ lần vá gần nhất thì quá hạn. Từ 1 đến 365.",
                "A critical device still lacking updates so many days after its last patch is over. From 1 to 365.",
            ),
            usual: "14",
            valid: DAYS,
        },
        Setting {
            key: patches::OTHER,
            name: ("Bản vá: thiết bị khác (ngày)", "Patches: other device (days)"),
            help: ("Như trên, cho thiết bị không đánh dấu quan trọng. Từ 1 đến 365.", "The same for a device not marked critical. From 1 to 365."),
            usual: "30",
            valid: DAYS,
        },
    ],
    ..Part::EMPTY
};

pub fn page(title: String, body: base::html::Html) -> Answer {
    Answer::Page(Page { title, body, ..Default::default() })
}

/// Numbers and group names only: the start page is read by everybody.
fn todo(v: &Visit) -> Result<Vec<Todo>> {
    let mut by_group = std::collections::BTreeMap::new();
    for task in rights::open_tasks(v.db)? {
        let slot = by_group.entry(task.grp).or_insert((0, task.opened));
        *slot = (slot.0 + 1, slot.1.min(task.opened));
    }
    let mut all: Vec<Todo> = by_group
        .into_iter()
        .map(|(grp, (n, since))| Todo {
            mark: Mark(Look::Warn, say!(v, "Gỡ quyền", "Remove rights")),
            what: say!(v, "Gỡ {n} tài khoản khỏi nhóm {grp}", "Remove {n} account(s) from the group {grp}"),
            sub: say!(v, "Xong khi danh sách mới không còn", "Done when a later list no longer has them"),
            link: "/review".into(),
            due: Some(since),
            due_text: base::text::day(since),
            who: String::new(),
        })
        .collect();
    if let Some(at) = due::due_at(v.db)? {
        let lead = db::setting_or(v.db, due::DAYS, due::USUAL_DAYS)?.min(14);
        if v.now >= at - lead * base::DAY {
            all.push(Todo {
                mark: Mark(if v.now >= at { Look::Bad } else { Look::Warn }, say!(v, "Rà soát", "Review")),
                what: say!(v, "Rà soát quyền cao", "Review the high rights"),
                sub: String::new(),
                link: "/review".into(),
                due: Some(at),
                due_text: base::text::day(at),
                who: String::new(),
            });
        }
    }
    Ok(all)
}

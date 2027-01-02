//! What a risk, an action and a control consist of, in one place: the forms, the workbook and the log all follow this list.

use base::{
    Lang, Result, db, refuse,
    rusqlite::{Connection, OptionalExtension, types::Value},
    text::{self, fold},
};
use std::collections::HashMap;

pub type Both = (&'static str, &'static str);

pub enum Kind {
    Line,
    Long,
    /// 1 to 5
    Score,
    Percent,
    Day,
    /// What is stored, and how it is called.
    One(&'static [(&'static str, Both)]),
}

pub struct Field {
    pub key: &'static str,
    pub name: Both,
    /// The heading in the workbooks of grc-dashboard, which can be read as well.
    pub old: &'static str,
    pub kind: Kind,
    pub need: bool,
}

const fn f(key: &'static str, name: Both, old: &'static str, kind: Kind) -> Field {
    Field { key, name, old, kind, need: false }
}
const fn must(key: &'static str, name: Both, old: &'static str, kind: Kind) -> Field {
    Field { key, name, old, kind, need: true }
}

pub struct Thing {
    pub table: &'static str,
    pub letter: &'static str,
    /// The name of its sheet; the English one is that of grc-dashboard.
    pub sheet: Both,
    /// In the audit log.
    pub add: &'static str,
    pub change: &'static str,
    pub fields: &'static [Field],
}

pub const CSF: &[(&str, Both)] = &[
    ("0", ("Quản trị", "Govern")),
    ("1", ("Nhận diện", "Identify")),
    ("2", ("Bảo vệ", "Protect")),
    ("3", ("Phát hiện", "Detect")),
    ("4", ("Ứng phó", "Respond")),
    ("5", ("Phục hồi", "Recover")),
];
pub const STATES: &[(&str, Both)] = &[
    ("open", ("Đang mở", "Open")),
    ("treatment", ("Đang xử lý", "In treatment")),
    ("watching", ("Theo dõi", "Monitoring")),
    ("closed", ("Đã đóng", "Closed")),
];
pub const WORK: &[(&str, Both)] =
    &[("open", ("Chưa làm", "Open")), ("doing", ("Đang làm", "In progress")), ("done", ("Đã xong", "Done")), ("cancelled", ("Đã bỏ", "Cancelled"))];
pub const EFFECT: &[(&str, Both)] = &[
    ("effective", ("Có tác dụng", "Effective")),
    ("partially effective", ("Có tác dụng một phần", "Partially effective")),
    ("ineffective", ("Không có tác dụng", "Ineffective")),
    ("not tested", ("Chưa thử", "Not tested")),
];

pub const RISKS: Thing = Thing {
    table: "risk_item",
    letter: "R",
    sheet: ("Rủi ro", "Risks"),
    add: "risk.add",
    change: "risk.change",
    fields: &[
        f("code", ("Mã", "Code"), "Risk ID", Kind::Line),
        must("title", ("Rủi ro", "Risk"), "Title", Kind::Line),
        f("description", ("Mô tả", "Description"), "Description", Kind::Long),
        f("cause", ("Nguyên nhân", "Cause"), "Cause", Kind::Long),
        f("consequence", ("Hậu quả", "Consequence"), "Consequence", Kind::Long),
        f(
            "domain",
            ("Lĩnh vực", "Domain"),
            "Domain",
            Kind::One(&[
                ("IT / Cyber", ("CNTT, an ninh mạng", "IT / Cyber")),
                ("OT / Production", ("Sản xuất, máy móc", "OT / Production")),
                ("Safety / EHS", ("An toàn, môi trường", "Safety / EHS")),
                ("Operations", ("Vận hành", "Operations")),
                ("Compliance", ("Tuân thủ", "Compliance")),
                ("Finance", ("Tài chính", "Finance")),
                ("Supply chain", ("Chuỗi cung ứng", "Supply chain")),
                ("Other", ("Khác", "Other")),
            ]),
        ),
        f("csf", ("Chức năng NIST CSF", "NIST CSF function"), "NIST CSF Function", Kind::One(CSF)),
        f("area", ("Nơi", "Area"), "Area", Kind::Line),
        must("owner", ("Người chịu trách nhiệm", "Owner"), "Owner (username)", Kind::Line),
        must("il", ("Khả năng xảy ra trước kiểm soát", "Likelihood before controls"), "Inherent Likelihood (1-5)", Kind::Score),
        must("ii", ("Tác động trước kiểm soát", "Impact before controls"), "Inherent Impact (1-5)", Kind::Score),
        must("rl", ("Khả năng xảy ra hiện nay", "Likelihood today"), "Residual Likelihood (1-5)", Kind::Score),
        must("ri", ("Tác động hiện nay", "Impact today"), "Residual Impact (1-5)", Kind::Score),
        f(
            "treatment",
            ("Cách xử lý", "Treatment"),
            "Treatment",
            Kind::One(&[
                ("mitigate", ("Giảm thiểu", "Mitigate")),
                ("accept", ("Chấp nhận", "Accept")),
                ("transfer", ("Chuyển giao", "Transfer")),
                ("avoid", ("Tránh", "Avoid")),
            ]),
        ),
        must("status", ("Trạng thái", "State"), "Status", Kind::One(STATES)),
        f("identified", ("Ngày nhận ra", "Identified on"), "Identified Date", Kind::Day),
        f("review", ("Ngày soát lại", "Next review"), "Next Review Date", Kind::Day),
        f("closed", ("Ngày đóng", "Closed on"), "Closed Date", Kind::Day),
        f("ticket", ("Phiếu liên quan", "Ticket"), "Ticket Reference", Kind::Line),
    ],
};

pub const ACTIONS: Thing = Thing {
    table: "risk_action",
    letter: "A",
    sheet: ("Việc cần làm", "Actions"),
    add: "risk.action-add",
    change: "risk.action-change",
    fields: &[
        f("code", ("Mã", "Code"), "Action ID", Kind::Line),
        must("risk", ("Mã rủi ro", "Code of the risk"), "Risk ID", Kind::Line),
        must("title", ("Việc cần làm", "Action"), "Action", Kind::Line),
        f("assignee", ("Người làm", "Assigned to"), "Assignee (username)", Kind::Line),
        f("due", ("Hạn", "Due"), "Due Date", Kind::Day),
        f("progress", ("Tiến độ %", "Progress %"), "Progress %", Kind::Percent),
        must("status", ("Trạng thái", "State"), "Status", Kind::One(WORK)),
        f("notes", ("Ghi chú", "Notes"), "Notes", Kind::Long),
    ],
};

pub const CONTROLS: Thing = Thing {
    table: "risk_control",
    letter: "C",
    sheet: ("Biện pháp", "Controls"),
    add: "risk.control-add",
    change: "risk.control-change",
    fields: &[
        f("code", ("Mã", "Code"), "Control ID", Kind::Line),
        must("risk", ("Mã rủi ro", "Code of the risk"), "Risk ID", Kind::Line),
        must("title", ("Biện pháp", "Control"), "Control", Kind::Line),
        f(
            "kind",
            ("Loại", "Type"),
            "Type",
            Kind::One(&[("preventive", ("Ngăn ngừa", "Preventive")), ("detective", ("Phát hiện", "Detective")), ("corrective", ("Khắc phục", "Corrective"))]),
        ),
        f("effectiveness", ("Hiệu quả", "Effectiveness"), "Effectiveness", Kind::One(EFFECT)),
        f("tested", ("Lần thử gần nhất", "Last tested"), "Last Tested Date", Kind::Day),
        f("evidence", ("Bằng chứng", "Evidence"), "Evidence", Kind::Long),
    ],
};

pub const ALL: [&Thing; 3] = [&RISKS, &ACTIONS, &CONTROLS];

/// One row by the keys of its fields, as text.
pub type Row = HashMap<&'static str, String>;

/// A stored value in the words of a person.
pub fn word(lang: Lang, field: &Field, stored: &str) -> String {
    match field.kind {
        Kind::One(all) => all.iter().find(|(k, _)| *k == stored).map_or_else(|| stored.to_string(), |(_, name)| lang.pick(*name).into()),
        _ => stored.to_string(),
    }
}

/// What somebody wrote, as it is stored. The names of a choice may come in either language.
fn stored(field: &Field, wrote: &str) -> Result<String> {
    let t = wrote.trim();
    let (vi, en) = field.name;
    if t.is_empty() {
        if field.need {
            return Err(refuse(format!("Hãy điền {vi}."), format!("Fill in: {en}.")));
        }
        return Ok(String::new());
    }
    let whole = |from: i64, to: i64| match t.trim_end_matches('%').trim().parse::<i64>() {
        Ok(n) if (from..=to).contains(&n) => Ok(n.to_string()),
        _ => Err(refuse(format!("{vi} phải là số từ {from} đến {to}."), format!("{en} must be a number from {from} to {to}."))),
    };
    let most = if matches!(field.kind, Kind::Long) { 4000 } else { 300 };
    match &field.kind {
        Kind::Line | Kind::Long if t.chars().count() > most => {
            Err(refuse(format!("{vi} dài quá {most} chữ."), format!("{en} is longer than {most} characters.")))
        }
        Kind::Line => Ok(t.split_whitespace().collect::<Vec<_>>().join(" ")),
        Kind::Long => Ok(t.to_string()),
        Kind::Score => whole(1, 5),
        Kind::Percent => whole(0, 100),
        Kind::Day => match text::days_until(0, t) {
            Some(_) if t.len() == 10 => Ok(t.to_string()),
            _ => Err(refuse(
                format!("{vi} phải viết dạng năm-tháng-ngày, ví dụ 2026-12-28."),
                format!("{en} must be written as year-month-day, for example 2026-12-28."),
            )),
        },
        Kind::One(all) => {
            let want = fold(t);
            all.iter().find(|(k, (vi, en))| [*k, *vi, *en].iter().any(|n| fold(n) == want)).map(|(k, _)| k.to_string()).ok_or_else(|| {
                let names = |pick: fn(Both) -> &'static str| all.iter().map(|(_, n)| pick(*n)).collect::<Vec<_>>().join(", ");
                refuse(
                    format!("{vi}: không có \"{t}\". Chọn một trong: {}.", names(|n| n.0)),
                    format!("{en}: there is no \"{t}\". One of: {}.", names(|n| n.1)),
                )
            })
        }
    }
}

fn columns(thing: &Thing) -> String {
    let cell = |f: &Field| match f.key {
        "risk" => "(SELECT code FROM risk_item i WHERE i.id=t.risk)".to_string(),
        k => format!("COALESCE(CAST(t.{k} AS TEXT),'')"),
    };
    thing.fields.iter().map(cell).collect::<Vec<_>>().join(",")
}

/// Rows with their number, in the order of `which`, a piece of SQL of this program.
pub fn rows(db: &Connection, thing: &Thing, which: &str, value: &str) -> Result<Vec<(i64, Row)>> {
    let mut query = db.prepare_cached(&format!("SELECT t.id,{} FROM {} t WHERE ?1=?1 AND {which}", columns(thing), thing.table))?;
    let all = query.query_map([value], |r| {
        let row = thing.fields.iter().enumerate().map(|(i, f)| Ok((f.key, r.get::<_, String>(i + 1)?))).collect::<base::rusqlite::Result<Row>>()?;
        Ok((r.get(0)?, row))
    })?;
    Ok(all.collect::<base::rusqlite::Result<_>>()?)
}

pub fn one(db: &Connection, thing: &Thing, id: i64) -> Result<Option<Row>> {
    Ok(rows(db, thing, "t.id=CAST(?1 AS INTEGER)", &id.to_string())?.pop().map(|r| r.1))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Did {
    Added(i64),
    Changed(i64),
    Nothing(i64),
}

/// Who saves, when, and in which language the log is written.
pub struct By<'a> {
    /// May set the level of today of a risk that is there. Everybody else proposes it and another person decides.
    pub level: bool,
    pub who: &'a str,
    pub now: i64,
    pub lang: Lang,
}

/// Adds a row, or changes the one with this number. Fields that did not come keep what they have.
pub fn save(db: &Connection, by: &By, thing: &Thing, id: Option<i64>, sent: &HashMap<&str, String>) -> Result<Did> {
    let gone = || refuse("Mục này không còn nữa.", "This is no longer there.");
    let before = id.map(|id| one(db, thing, id)?.ok_or_else(gone)).transpose()?;
    let mut now = before.clone().unwrap_or_default();
    for field in thing.fields.iter().filter(|f| f.key != "code") {
        match sent.get(field.key) {
            Some(wrote) => {
                now.insert(field.key, stored(field, wrote)?);
            }
            None if before.is_none() => {
                now.insert(
                    field.key,
                    stored(
                        field,
                        match field.key {
                            "status" => "open",
                            _ => "",
                        },
                    )?,
                );
            }
            None => {}
        }
    }
    let today = text::day(by.now);
    if thing.table == RISKS.table {
        let (state, closed) = (now["status"].clone(), now["closed"].clone());
        if now["identified"].is_empty() {
            now.insert("identified", today.clone());
        }
        // Closed without a day is closed today, and what is open has no such day.
        if state == "closed" && closed.is_empty() {
            now.insert("closed", today.clone());
        } else if state != "closed" {
            now.insert("closed", "".into());
        }
    } else if thing.table == ACTIONS.table {
        let (state, progress) = (now["status"].clone(), now["progress"].clone());
        if state == "done" {
            now.insert("progress", "100".into());
        } else if progress.is_empty() {
            now.insert("progress", "0".into());
        }
    }
    let risk: Option<i64> = if thing.table == RISKS.table {
        None
    } else {
        let code = &now["risk"];
        let found = db.query_row("SELECT id FROM risk_item WHERE code=?1", [code], |r| r.get(0)).optional()?;
        Some(found.ok_or_else(|| refuse(format!("Không có rủi ro mã {code}."), format!("There is no risk with the code {code}.")))?)
    };
    if let Some(before) = &before {
        now.insert("code", before["code"].clone());
        if let (Some(code), Some(new)) = (now.get_mut("risk"), risk) {
            *code = db.query_row("SELECT code FROM risk_item WHERE id=?1", [new], |r| r.get(0))?;
        }
        if *before == now {
            return Ok(Did::Nothing(id.unwrap_or_default()));
        }
        if !by.level && thing.table == RISKS.table && ["rl", "ri"].iter().any(|k| before[k] != now[k]) {
            let code = &now["code"];
            return Err(refuse(
                format!("Mức hiện nay của {code} chỉ đổi được bằng đề xuất trên trang của rủi ro đó, để người khác quyết định."),
                format!("The level today of {code} is changed by a proposal on the page of that risk, for somebody else to decide."),
            ));
        }
    } else {
        let code = match sent.get("code").map(|c| c.trim()).filter(|c| !c.is_empty()) {
            Some(c) => code_of(thing, c)?,
            None => next_code(db, thing)?,
        };
        now.insert("code", code);
    }
    let empty_is_none = ["csf", "review", "closed", "due", "tested"];
    let values = thing.fields.iter().map(|f| match (f.key, risk) {
        ("risk", Some(id)) => Value::Integer(id),
        (k, _) if empty_is_none.contains(&k) && now[k].is_empty() => Value::Null,
        (k, _) if matches!(f.kind, Kind::Score | Kind::Percent) || k == "csf" => now[k].parse().map_or(Value::Null, Value::Integer),
        (k, _) => Value::Text(now[k].clone()),
    });
    let mut values: Vec<Value> = values.collect();
    let keys: Vec<&str> = thing.fields.iter().map(|f| f.key).collect();
    let id = match id {
        Some(id) => {
            let set = keys.iter().enumerate().map(|(i, k)| format!("{k}=?{}", i + 1)).collect::<Vec<_>>().join(",");
            values.push(Value::Integer(id));
            db.prepare_cached(&format!("UPDATE {} SET {set} WHERE id=?{}", thing.table, values.len()))?.execute(base::rusqlite::params_from_iter(values))?;
            id
        }
        None => {
            let marks = (1..=keys.len()).map(|i| format!("?{i}")).collect::<Vec<_>>().join(",");
            db.prepare_cached(&format!("INSERT INTO {}({}) VALUES({marks})", thing.table, keys.join(",")))?
                .execute(base::rusqlite::params_from_iter(values))?;
            db.last_insert_rowid()
        }
    };
    let lang = by.lang;
    let mut detail = now["code"].clone();
    match &before {
        None => detail += &format!(" {}", now["title"]),
        Some(b) => {
            let short = |t: String| if t.chars().count() > 80 { t.chars().take(79).chain(['…']).collect() } else { t };
            let changes = thing.fields.iter().filter(|f| b[f.key] != now[f.key]);
            let say = |f: &Field, r: &Row| if r[f.key].is_empty() { "–".to_string() } else { short(word(lang, f, &r[f.key])) };
            detail += " ";
            detail += &changes.map(|f| format!("{}: {} → {}", lang.pick(f.name), say(f, b), say(f, &now))).collect::<Vec<_>>().join("; ");
        }
    }
    db::audit(db, by.now, by.who, if before.is_some() { thing.change } else { thing.add }, &format!("risk:{}", risk.unwrap_or(id)), &detail)?;
    Ok(if before.is_some() { Did::Changed(id) } else { Did::Added(id) })
}

fn code_of(thing: &Thing, wrote: &str) -> Result<String> {
    let (letter, sheet) = (thing.letter, thing.sheet);
    let good = wrote.len() <= 20 && wrote.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    if good {
        Ok(wrote.to_uppercase())
    } else {
        Err(refuse(
            format!("{}: mã \"{wrote}\" không dùng được, ví dụ đúng là {letter}-0001.", sheet.0),
            format!("{}: the code \"{wrote}\" cannot be used; {letter}-0001 would be one.", sheet.1),
        ))
    }
}

fn next_code(db: &Connection, thing: &Thing) -> Result<String> {
    let letter = thing.letter;
    let most: Option<i64> =
        db.query_row(&format!("SELECT MAX(CAST(LTRIM(SUBSTR(code,2),'-') AS INTEGER)) FROM {} WHERE code LIKE '{letter}%'", thing.table), [], |r| r.get(0))?;
    Ok(format!("{letter}-{:04}", most.unwrap_or(0) + 1))
}

// ---- the workbook

pub fn workbook(db: &Connection, lang: Lang, empty: bool) -> Result<Vec<u8>> {
    let mut sheets = Vec::new();
    for thing in ALL {
        let columns = thing.fields.iter().map(|f| sheet::Column {
            head: head(lang, f).into(),
            kind: match f.kind {
                Kind::Score => sheet::Kind::Number(1, 5),
                Kind::Percent => sheet::Kind::Number(0, 100),
                Kind::Day => sheet::Kind::Day,
                Kind::One(all) => sheet::Kind::One(all.iter().map(|(_, n)| lang.pick(*n).into()).collect()),
                Kind::Line | Kind::Long => sheet::Kind::Text,
            },
            need: f.need,
            wide: matches!(f.kind, Kind::Long) || f.key == "title",
        });
        let all = if empty { vec![] } else { rows(db, thing, "1 ORDER BY t.code", "")? };
        let rows = all.into_iter().map(|(_, r)| thing.fields.iter().map(|f| word(lang, f, &r[f.key])).collect()).collect();
        sheets.push(sheet::Sheet { name: lang.pick(thing.sheet).into(), columns: columns.collect(), rows });
    }
    let guide: &[(Both, Both)] = &[
        (("Thứ tự", "Order"), ("Điền trang Rủi ro trước, rồi Việc cần làm và Biện pháp.", "Fill in Risks first, then Actions and Controls.")),
        (
            ("Cột màu cam", "Orange headings"),
            (
                "Bắt buộc điền. Không đổi tên cột; cột bỏ đi thì giữ nguyên dữ liệu đang có.",
                "Must be filled in. Do not rename a column; one that is left out keeps what is there.",
            ),
        ),
        (
            ("Mã", "Codes"),
            (
                "Dòng có mã đã dùng sẽ sửa mục đó. Để trống thì phần mềm đặt mã mới.",
                "A row with a code that is in use changes that entry. Leave it empty and the software gives a new one.",
            ),
        ),
        (("Mã rủi ro", "Code of the risk"), ("Phải có trong trang Rủi ro hoặc trong phần mềm.", "Must stand in the sheet Risks or in the software.")),
        (("Ngày", "Days"), ("Ngày của Excel, hoặc chữ dạng 2026-12-28.", "A date of Excel, or text like 2026-12-28.")),
        (
            ("Khả năng 1 đến 5", "Likelihood 1 to 5"),
            ("1 hiếm, 2 khó xảy ra, 3 có thể, 4 dễ xảy ra, 5 gần như chắc chắn", "1 rare, 2 unlikely, 3 possible, 4 likely, 5 almost certain"),
        ),
        (("Tác động 1 đến 5", "Impact 1 to 5"), ("1 nhỏ, 2 hạn chế, 3 vừa, 4 lớn, 5 nghiêm trọng", "1 minor, 2 limited, 3 moderate, 4 major, 5 severe")),
    ];
    let guide: Vec<(&str, &str)> = guide.iter().map(|(a, b)| (lang.pick(*a), lang.pick(*b))).collect();
    sheet::write(&sheets, (lang.pick(("Hướng dẫn", "Guide")), &guide))
}

fn head(lang: Lang, f: &Field) -> &'static str {
    lang.pick((f.name.0, f.old))
}

/// A row that cannot be used: the name of the sheet in the file, the row, and why.
#[derive(Debug, PartialEq)]
pub struct Fault {
    pub sheet: String,
    pub line: usize,
    pub why: String,
}

/// What a workbook does: per kind of thing how many are added, changed and the same, and every fault with its place.
#[derive(Debug, Default, PartialEq)]
pub struct Outcome {
    pub counts: [[usize; 3]; 3],
    pub faults: Vec<Fault>,
}

/// Writes a workbook into the register. The caller takes everything back when there is a fault, or when it only wanted to look.
pub fn import(db: &Connection, by: &By, bytes: Vec<u8>) -> Result<Outcome> {
    let book = sheet::read(bytes).map_err(|_| {
        refuse(
            "Không đọc được tệp này. Hãy dùng tệp Excel dạng .xlsx, tốt nhất là từ mẫu của trang này.",
            "This file cannot be read. Use an Excel file (.xlsx), best made from the template of this page.",
        )
    })?;
    let found = ALL.into_iter().any(|t| book.iter().any(|(name, rows)| is_sheet(t, name) && !rows.is_empty()));
    if !found {
        return Err(refuse(
            "Tệp này không có trang nào tên Rủi ro, Việc cần làm hay Biện pháp. Hãy dùng tệp mẫu.",
            "This file has no sheet called Risks, Actions or Controls. Use the template.",
        ));
    }
    import_sheets(db, by, &book)
}

fn is_sheet(thing: &Thing, name: &str) -> bool {
    [thing.sheet.0, thing.sheet.1].iter().any(|s| fold(s) == fold(name))
}

/// The risks, actions and controls of sheets already read; the first row of each holds the heads.
/// Sheets with other names are passed over.
pub fn import_sheets(db: &Connection, by: &By, book: &[(String, Vec<Vec<String>>)]) -> Result<Outcome> {
    let mut out = Outcome::default();
    for (n, thing) in ALL.into_iter().enumerate() {
        let Some((name, rows)) = book.iter().find(|(name, _)| is_sheet(thing, name)) else { continue };
        let Some(heads) = rows.first() else { continue };
        let places: Vec<(usize, &Field)> = thing
            .fields
            .iter()
            .filter_map(|f| {
                let names = [f.name.0, f.name.1, f.old].map(fold);
                heads.iter().position(|h| names.contains(&fold(h))).map(|i| (i, f))
            })
            .collect();
        let mut used = std::collections::HashSet::new();
        for (i, row) in rows.iter().enumerate().skip(1).filter(|(_, r)| r.iter().any(|c| !c.is_empty())) {
            let line = i + 1;
            let sent: HashMap<&str, String> = places.iter().map(|(at, f)| (f.key, row.get(*at).cloned().unwrap_or_default())).collect();
            let code = sent.get("code").map(|c| c.trim().to_uppercase()).unwrap_or_default();
            let done = if !code.is_empty() && !used.insert(code.clone()) {
                Err(refuse(format!("mã {code} đứng hai lần."), format!("the code {code} stands there twice.")))
            } else {
                let id = db.query_row(&format!("SELECT id FROM {} WHERE code=?1", thing.table), [&code], |r| r.get(0)).optional()?;
                save(db, by, thing, id, &sent)
            };
            match done {
                Ok(Did::Added(_)) => out.counts[n][0] += 1,
                Ok(Did::Changed(_)) => out.counts[n][1] += 1,
                Ok(Did::Nothing(_)) => out.counts[n][2] += 1,
                Err(e) => match e.downcast_ref::<base::desk::Refused>() {
                    Some(r) => {
                        out.faults.push(Fault { sheet: name.clone(), line, why: r.text(by.lang).to_string() });
                    }
                    None => return Err(e),
                },
            }
        }
    }
    Ok(out)
}

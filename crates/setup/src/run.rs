//! One import, and the trial of it: the same code. The caller takes everything back after a trial or a fault.

use crate::book::{self, Book, Def, Line, Tab};
use crate::{devices, places, plans, watching};
use base::{
    Result,
    desk::{Refused, Visit, refuse},
    old::{self, Seen},
    rusqlite::{OptionalExtension, params},
    say,
};
pub(crate) use register::Put;
use std::collections::HashSet;

/// Where something in the file is wrong, and what to do about it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Fault {
    pub sheet: String,
    pub row: usize,
    pub column: String,
    pub what: String,
}

#[derive(Debug, Default)]
pub(crate) struct Report {
    pub faults: Vec<Fault>,
    pub warnings: Vec<Fault>,
    /// Per sheet: added, changed, the same.
    pub tally: Vec<(&'static str, [usize; 3])>,
    /// Columns with something in them that nothing reads: sheet, column, rows.
    pub unused: Vec<(&'static str, String, usize)>,
}

impl Report {
    pub fn total(&self) -> [usize; 3] {
        self.tally.iter().fold([0; 3], |sum, (_, n)| [sum[0] + n[0], sum[1] + n[1], sum[2] + n[2]])
    }
}

/// A row that has to be applied.
pub(crate) struct Row<'a> {
    pub tab: &'a Tab,
    pub line: &'a Line,
    /// The code in capitals, which is what tells two rows apart.
    pub code: String,
    content: Vec<String>,
}

impl<'a> Row<'a> {
    pub fn get(&self, head: &str) -> &'a str {
        self.tab.get(self.line, head)
    }

    pub fn sheet(&self) -> &'static str {
        self.tab.def.name
    }
}

pub(crate) struct Run<'v, 'a> {
    pub v: &'v Visit<'a>,
    pub report: Report,
    /// The plan of the buildings as it will be published, and as it was.
    pub doc: plan::Doc,
    version: i64,
    was: plan::Doc,
    /// Codes whose row has a fault: what names them is not reported a second time.
    bad: HashSet<(&'static str, String)>,
    codes_seen: HashSet<(&'static str, String)>,
}

/// Imports the ticked sheets. Faults are collected, every one of them; an error is what stops the whole run.
pub(crate) fn run(v: &Visit, book: &Book, ticked: &dyn Fn(&str) -> bool) -> Result<Report> {
    // The plan is taken before a device changes: without a published one it is made from the list of devices.
    let (version, doc) = plan::current(v.db)?;
    let mut run = Run { v, report: Report::default(), was: doc.clone(), doc, version, bad: HashSet::new(), codes_seen: HashSet::new() };
    let work = ticked(book::WORK) || ticked(book::WORK_ON);
    for def in book::SHEETS {
        if def.name == book::WORK && work {
            watching::work(&mut run, book)?;
        }
        let Some(tab) = book.tab(def.name).filter(|_| ticked(def.name) && ![book::WORK, book::WORK_ON].contains(&def.name)) else { continue };
        run.unused(tab);
        match def.name {
            book::BUILDINGS => run.each(tab, places::building)?,
            book::FLOORS => run.each(tab, places::floor)?,
            book::ROOMS => run.each(tab, places::room)?,
            book::RACKS => run.each(tab, places::rack)?,
            book::DEVICES => devices::all(&mut run, tab)?,
            book::CHECKS => run.each(tab, watching::check)?,
            book::ROTA => run.each(tab, watching::rota)?,
            book::RULES => run.each(tab, watching::rule)?,
            book::SETTINGS => run.each(tab, watching::setting)?,
            name if book::RISKS.contains(&name) => run.each(tab, plans::risk)?,
            _ => run.each(tab, plans::register_row)?,
        }
    }
    if work {
        for tab in [book::WORK, book::WORK_ON].iter().filter_map(|n| book.tab(n)) {
            run.unused(tab);
        }
    }
    run.publish()?;
    Ok(run.report)
}

impl<'v, 'a> Run<'v, 'a> {
    fn publish(&mut self) -> Result<()> {
        if self.report.faults.is_empty() && self.doc != self.was && !self.doc.buildings.is_empty() {
            let note = self.v.lang.pick(("Nhập từ Excel", "Set up from Excel"));
            plan::publish(self.v.db, self.v.now, &self.v.who.name, self.version, &self.doc, note)?;
        }
        Ok(())
    }

    fn unused(&mut self, tab: &Tab) {
        let def: &Def = tab.def;
        let kind = register::kind(def.name);
        for head in tab.heads.iter().filter(|h| !h.is_empty()) {
            let read = head == def.code
                || def.heads.contains(&head.as_str())
                || kind.is_some_and(|k| k.fields.iter().any(|f| f.vi == head))
                || book::TYPED_COLUMNS.iter().any(|t| t.0 == def.name && t.1 == head);
            let n = tab.lines.iter().filter(|l| !tab.get(l, head).is_empty()).count();
            if !read && n > 0 {
                self.report.unused.push((def.name, head.clone(), n));
            }
        }
    }

    pub fn fault(&mut self, sheet: &str, row: usize, column: &str, what: String) {
        let fault = Fault { sheet: sheet.to_string(), row, column: column.to_string(), what };
        if !self.report.faults.contains(&fault) {
            self.report.faults.push(fault);
        }
    }

    pub fn warn(&mut self, row: &Row, column: &str, what: String) {
        self.report.warnings.push(Fault { sheet: row.sheet().to_string(), row: row.line.no, column: column.to_string(), what });
    }

    /// Takes a refusal as the fault of this row. `column` is meant unless the refusal names another one itself.
    pub fn refused(&mut self, row: &Row, column: &str, error: base::Error) -> Result<()> {
        let Some(refused) = error.downcast_ref::<Refused>() else { return Err(error) };
        let what = refused.text(self.v.lang).to_string();
        let named = what.split_once(':').and_then(|(first, rest)| {
            // A module names the column in the language of the reader; the file has Vietnamese heads.
            let head = register::kind(row.sheet()).and_then(|k| k.fields.iter().find(|f| f.vi == first || f.en == first)).map(|f| f.vi);
            head.or_else(|| row.tab.heads.iter().find(|h| *h == first).map(String::as_str)).map(|h| (h.to_string(), rest.trim().to_string()))
        });
        let (column, what) = named.unwrap_or((column.to_string(), what));
        self.fault(row.sheet(), row.line.no, &column, what);
        self.bad.insert((row.tab.def.name, row.code.clone()));
        Ok(())
    }

    /// What every row goes through before anything is done with it. `None`: there is nothing to do for it.
    /// `also` is what belongs to the row and stands on another sheet.
    pub fn gate<'t>(&mut self, tab: &'t Tab, line: &'t Line, also: &[String]) -> Result<Option<Row<'t>>> {
        let sheet = tab.def.name;
        let code = tab.get(line, tab.def.code).split_whitespace().collect::<Vec<_>>().join(" ");
        let code = if sheet == book::SETTINGS { code } else { code.to_uppercase() };
        if code.is_empty() {
            let what = say!(self.v, "Hãy điền cột này.", "Fill in this column.");
            self.fault(sheet, line.no, tab.def.code, what);
            return Ok(None);
        }
        if !self.codes_seen.insert((sheet, code.clone())) {
            let what = say!(
                self.v,
                "Mã {code} đứng ở hai dòng của trang này. Hãy cho mỗi dòng một mã.",
                "The code {code} stands in two rows of this sheet. Give every row its own code."
            );
            self.fault(sheet, line.no, tab.def.code, what);
            return Ok(None);
        }
        // The example rows are for trying the page with the demo data.
        if self.v.demo != base::demo::Demo::Shown
            && let Some(at) = line.cells.iter().position(|c| c.contains("MẪU"))
        {
            let column = tab.heads.get(at).cloned().unwrap_or_default();
            let what = say!(
                self.v,
                "Đây là dòng mẫu. Hãy thay bằng dữ liệu thật của mình, hoặc xóa dòng.",
                "This is an example row. Replace it with your own data, or delete the row."
            );
            self.fault(sheet, line.no, &column, what);
            self.bad.insert((sheet, code));
            return Ok(None);
        }
        let mut content: Vec<String> =
            tab.heads.iter().zip(&line.cells).filter(|(h, c)| !h.is_empty() && !c.is_empty()).map(|(h, c)| format!("{h}={c}")).collect();
        content.sort();
        content.extend(also.iter().cloned());
        let row = Row { tab, line, code, content };
        if matches!(self.seen(&row)?, Seen::Same(_)) {
            self.count(sheet, Put::Same);
            return Ok(None);
        }
        Ok(Some(row))
    }

    fn seen(&self, row: &Row) -> Result<Seen> {
        let content: Vec<&str> = row.content.iter().map(String::as_str).collect();
        old::seen(self.v.db, "setup", row.sheet(), &row.code, &content)
    }

    pub fn count(&mut self, sheet: &'static str, put: Put) {
        let at = match put {
            Put::Added => 0,
            Put::Changed => 1,
            Put::Same => 2,
        };
        match self.report.tally.iter_mut().find(|t| t.0 == sheet) {
            Some(t) => t.1[at] += 1,
            None => {
                let mut n = [0; 3];
                n[at] = 1;
                self.report.tally.push((sheet, n));
            }
        }
    }

    /// The row is done: remembers what the file said, so that the same file changes nothing later.
    pub fn settle(&mut self, row: &Row, put: Put) -> Result<()> {
        let content: Vec<&str> = row.content.iter().map(String::as_str).collect();
        old::note(self.v.db, "setup", row.sheet(), &row.code, &content, 0, self.v.now)?;
        self.count(row.tab.def.name, put);
        Ok(())
    }

    pub fn each<'t>(&mut self, tab: &'t Tab, apply: fn(&mut Run<'v, 'a>, &Row<'t>) -> Result<Option<Put>>) -> Result<()> {
        for line in &tab.lines {
            let Some(row) = self.gate(tab, line, &[])? else { continue };
            // A row with a fault leaves nothing half done: its own writes are taken back at once.
            self.v.db.execute_batch("SAVEPOINT setup_row")?;
            let done = apply(self, &row);
            let keep = matches!(done, Ok(Some(_)));
            self.v.db.execute_batch(if keep { "RELEASE setup_row" } else { "ROLLBACK TO setup_row; RELEASE setup_row" })?;
            match done {
                Ok(Some(put)) => self.settle(&row, put)?,
                // Skipped with a warning, or with a fault that is written down already.
                Ok(None) => {}
                Err(e) => self.refused(&row, row.tab.def.code, e)?,
            }
        }
        Ok(())
    }

    /// What a code of this sheet became here, in this run or an earlier one.
    pub fn value(&self, sheet: &str, code: &str) -> Result<Option<String>> {
        let code = code.split_whitespace().collect::<Vec<_>>().join(" ").to_uppercase();
        Ok(self
            .v
            .db
            .query_row("SELECT value FROM setup_code WHERE sheet=?1 AND code=?2", [sheet, &code], |r| r.get(0))
            .optional()?)
    }

    pub fn remember(&self, sheet: &str, code: &str, value: &str) -> Result<()> {
        self.v.db.execute(
            "INSERT INTO setup_code(sheet,code,value) VALUES(?1,?2,?3) ON CONFLICT(sheet,code) DO UPDATE SET value=excluded.value",
            params![sheet, code.to_uppercase(), value],
        )?;
        Ok(())
    }

    /// The thing a column names by its code. A code that nothing has is refused; one whose own row has a
    /// fault is not reported again (`None`).
    pub fn look(&mut self, row: &Row, column: &str, of: &'static str) -> Result<Option<String>> {
        let code = row.get(column);
        if let Some(value) = self.value(of, code)? {
            return Ok(Some(value));
        }
        if self.bad.contains(&(of, code.split_whitespace().collect::<Vec<_>>().join(" ").to_uppercase())) {
            return Ok(None);
        }
        Err(refuse(
            format!("{column}: không có mã {code} ở trang {of}, cả trong tệp này lẫn ở lần nhập trước."),
            format!("{column}: there is no code {code} on the sheet {of}, neither in this file nor imported before."),
        ))
    }

    /// The register takes the columns its kind of the same name has. An empty cell keeps what is there.
    pub fn register(&mut self, row: &Row) -> Result<Put> {
        let Some(kind) = register::kind(row.sheet()) else { return Ok(Put::Same) };
        let values: Vec<(&str, &str)> = kind.fields.iter().map(|f| (f.vi, row.get(f.vi))).filter(|(_, v)| !v.is_empty()).collect();
        register::put(self.v.db, self.v.now, &self.v.who.name, kind.id, &row.code, &values)
    }

    /// The names of the people behind codes; a text that is no code stands as it is.
    pub fn person(&self, text: &str) -> Result<String> {
        Ok(self.value(book::PEOPLE, text)?.unwrap_or_else(|| text.to_string()))
    }

    /// A number of a cell within limits, or nothing when the cell is empty.
    pub fn number(&self, row: &Row, column: &str, least: f64, most: f64) -> Result<Option<f64>> {
        let text = row.get(column).replace(',', ".");
        if text.is_empty() {
            return Ok(None);
        }
        match text.parse::<f64>().ok().filter(|n| (least..=most).contains(n)) {
            Some(n) => Ok(Some(n)),
            None => Err(refuse(
                format!("{column}: phải là số từ {least} đến {most}."),
                format!("{column}: must be a number from {least} to {most}."),
            )),
        }
    }

    pub fn needed<'t>(&self, row: &Row<'t>, column: &str) -> Result<&'t str> {
        match row.get(column) {
            "" => Err(refuse(format!("{column}: hãy điền cột này."), format!("{column}: fill in this column."))),
            text => Ok(text),
        }
    }

    pub fn yes(&self, row: &Row, column: &str) -> Result<Option<bool>> {
        match base::text::fold(row.get(column)).as_str() {
            "" => Ok(None),
            "co" | "yes" => Ok(Some(true)),
            "khong" | "no" => Ok(Some(false)),
            _ => Err(refuse(format!("{column}: hãy ghi có hoặc không."), format!("{column}: write yes or no."))),
        }
    }
}

/// The greater of what two steps of one row did.
pub(crate) fn both(a: Put, b: Put) -> Put {
    match (a, b) {
        (Put::Added, _) | (_, Put::Added) => Put::Added,
        (Put::Changed, _) | (_, Put::Changed) => Put::Changed,
        _ => Put::Same,
    }
}

/// Names that differ in capitals or spaces only are one name.
pub(crate) fn same_name(a: &str, b: &str) -> bool {
    let plain = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    plain(a) == plain(b)
}

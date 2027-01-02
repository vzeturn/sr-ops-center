//! The working pages: what a module hands over, and the frame around it. Every page and every call names the role it needs.

use crate::{
    Ctx, Lang, Module, Result, db, html,
    html::Html,
    say, text,
    user::{Account, Person, Role, Way, Who},
};
use std::{collections::HashMap, ops::Deref};

pub use crate::pages::{action_name, has_setting, set_setting};

/// One module's share of something, for the person who asks.
pub type Share<T> = fn(&Visit) -> Result<T>;
pub type About = fn(&Visit, i64) -> Result<Vec<Line>>;
pub type Search = fn(&Visit, &str) -> Result<Vec<Hit>>;

/// The part of a module in the working pages.
pub struct Part {
    /// Heading in the menu.
    pub group: (&'static str, &'static str),
    pub views: &'static [View],
    pub acts: &'static [Act],
    /// Acts that take long. They run beside the others on a connection of their own, without a transaction: each makes its own,
    /// as short as it can.
    pub aside: &'static [Act],
    /// What somebody has to do, for the first page.
    pub todo: Option<Share<Vec<Todo>>>,
    /// The names of the people on duty now; none while nobody is planned at all.
    pub on_duty: Option<Share<Option<Vec<String>>>>,
    /// Figures of the first page.
    pub figures: Option<Share<Vec<Figure>>>,
    /// How it is with the devices, by their id, for lists of devices.
    pub marks: Option<Share<HashMap<i64, Mark>>>,
    /// What this module knows about one device.
    pub about: Option<About>,
    /// Finds things by a text that [`text::fold`] has made simple.
    pub search: Option<Search>,
    pub settings: &'static [Setting],
    /// What an auditor should know: what this module sends out, and what it keeps.
    pub facts: Option<Share<Vec<Fact>>>,
    /// Every connection this module makes or takes, for the people who watch the network.
    pub talks: Option<Share<Vec<Talk>>>,
}

impl Part {
    pub const EMPTY: Part = Part {
        group: ("", ""),
        views: &[],
        acts: &[],
        aside: &[],
        todo: None,
        on_duty: None,
        figures: None,
        marks: None,
        about: None,
        search: None,
        settings: &[],
        facts: None,
        talks: None,
    };
}

/// One connection in the network, as a security team wants to read it.
pub struct Talk {
    /// Others come to this server; otherwise this server goes to them.
    pub comes: bool,
    /// The other side: an address, or who it is.
    pub to: String,
    pub how: String,
    pub every: String,
    pub why: String,
}

/// A page. Its address is `/module/path` or `/module/path/7`.
pub struct View {
    pub path: &'static str,
    /// Name in the menu; without one it is reached from another page.
    pub menu: Option<(&'static str, &'static str)>,
    pub need: Role,
    pub build: fn(&Visit) -> Result<Answer>,
}

/// A change. It runs in one transaction, which an error undoes.
pub struct Act {
    pub path: &'static str,
    pub need: Role,
    pub run: fn(&Visit) -> Result<Done>,
}

/// A value the administrator can change.
pub struct Setting {
    pub key: &'static str,
    pub name: (&'static str, &'static str),
    pub help: (&'static str, &'static str),
    /// The value when nothing was entered.
    pub usual: &'static str,
    pub valid: fn(&str) -> bool,
}

pub enum Answer {
    Page(Page),
    File {
        name: String,
        kind: &'static str,
        bytes: Vec<u8>,
    },
    /// Another page is the right one.
    Go(String),
    Missing,
    /// For a script of a page.
    Json(crate::Value),
}

pub enum Done {
    Go(String),
    /// Something that can be seen only now.
    Show(Page),
    /// For a script of a page.
    Json(crate::Value),
}

#[derive(Default)]
pub struct Page {
    pub title: String,
    pub sub: Html,
    pub mark: Html,
    /// Buttons on the right of the title.
    pub right: Html,
    pub body: Html,
    /// The class of a page that fills the window itself: no frame, no style of the working pages.
    pub alone: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Look {
    Bad,
    Warn,
    Info,
    Good,
    Quiet,
}

#[derive(Clone, Debug)]
pub struct Mark(pub Look, pub String);

impl Mark {
    /// Colour, sign and word: nobody needs to see the colour.
    pub fn html(&self) -> Html {
        let (class, sign) = match self.0 {
            Look::Bad => ("bad", "▲"),
            Look::Warn => ("warn", "◆"),
            Look::Info => ("info", "■"),
            Look::Good => ("ok", "✓"),
            Look::Quiet => ("quiet", "–"),
        };
        html!("<span class=\"tag {}\">{} {}</span>", class, sign, self.1)
    }
}

/// One thing that waits for a person.
pub struct Todo {
    pub mark: Mark,
    pub what: String,
    pub sub: String,
    pub link: String,
    /// When it should be done, in milliseconds; the list is sorted by the look and then by this.
    pub due: Option<i64>,
    pub due_text: String,
    pub who: String,
}

pub struct Figure {
    pub value: String,
    pub name: String,
    pub sub: String,
    pub link: Option<String>,
}

/// One line in the story of a device.
pub struct Line {
    pub kind: String,
    pub text: String,
    pub sub: String,
    pub link: Option<String>,
    pub mark: Option<Mark>,
}

/// One line of the page for auditors.
pub struct Fact {
    /// It leaves this server. Otherwise it is about what is kept.
    pub goes_out: bool,
    pub what: String,
    pub text: String,
}

pub struct Hit {
    pub kind: String,
    pub text: String,
    pub sub: String,
    pub link: String,
}

/// What came with the question: the part after "?" or the fields of a form.
#[derive(Default, Debug)]
pub struct Fields(pub Vec<(String, String)>);

impl Fields {
    pub fn parse(raw: &[u8]) -> Fields {
        Fields(form_urlencoded::parse(raw).into_owned().collect())
    }
    /// Without the space around it; "" when it is missing.
    pub fn get(&self, name: &str) -> &str {
        self.0.iter().find(|(n, _)| n == name).map_or("", |(_, v)| v.trim())
    }
    /// As it was typed; "" when it is missing.
    pub fn raw(&self, name: &str) -> &str {
        self.0.iter().find(|(n, _)| n == name).map_or("", |(_, v)| v)
    }
    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.0.iter().filter(move |(n, _)| n == name).map(|(_, v)| v.trim())
    }
}

/// One question of one person.
pub struct Visit<'a> {
    pub c: Ctx<'a>,
    pub who: &'a Who,
    pub me: Option<&'a Person>,
    pub id: Option<i64>,
    pub sent: &'a Fields,
    /// The account that a new role is for, looked up before the database was locked. The network may take its time.
    pub found: &'a Result<Option<Account>>,
    /// "https://dashboard.example" as the browser wrote it.
    pub site: &'a str,
    pub demo: crate::demo::Demo,
    /// Modules that are switched on.
    pub modules: &'a [&'a Module],
    /// All of them, for the page that switches them.
    pub every: &'a [Module],
}

impl<'a> Deref for Visit<'a> {
    type Target = Ctx<'a>;
    fn deref(&self) -> &Ctx<'a> {
        &self.c
    }
}

impl Visit<'_> {
    pub fn may(&self, need: Role) -> bool {
        self.who.role >= need
    }
    /// The number in a hidden field.
    pub fn number(&self, name: &str) -> Result<i64> {
        self.sent.get(name).parse().map_err(|_| refuse("Trang này đã cũ. Hãy tải lại trang.", "This page is out of date. Load it again."))
    }
    pub fn parts(&self) -> impl Iterator<Item = (&Module, &Part)> {
        self.modules.iter().filter_map(|m| Some((*m, m.desk.as_ref()?)))
    }
    /// Asks every module for its share. One that fails is named on the server and leaves the others alone.
    pub fn gather<T>(&self, of: impl Fn(&Part) -> Option<Result<Vec<T>>>) -> (Vec<T>, Vec<&'static str>) {
        let (mut all, mut failed) = (Vec::new(), Vec::new());
        for (m, p) in self.parts() {
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| of(p))) {
                Ok(None) => {}
                Ok(Some(Ok(more))) => all.extend(more),
                other => {
                    if let Ok(Some(Err(e))) = other {
                        eprintln!("{}: {e:#}", m.id);
                    }
                    failed.push(self.lang.pick(m.name));
                }
            }
        }
        (all, failed)
    }

    /// Who is on duty now, with a link to the plan; none while nobody is planned at all.
    pub fn on_duty(&self) -> Option<Html> {
        let (on, _) = self.gather(|p| p.on_duty.map(|f| f(self).map(Vec::from_iter)));
        if on.is_empty() {
            return None;
        }
        let names = on.concat().join(", ");
        let names = if names.is_empty() { self.lang.pick(("Không có ai", "Nobody")).to_string() } else { names };
        Some(link("/alert/duty", &names))
    }
}

/// A refusal in words for the person. Everything else that goes wrong stays on the server.
#[derive(Debug)]
pub struct Refused {
    vi: String,
    en: String,
}

impl Refused {
    pub fn text(&self, lang: Lang) -> &str {
        lang.pick((&self.vi, &self.en))
    }
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.en)
    }
}

impl std::error::Error for Refused {}

pub fn refuse(vi: impl Into<String>, en: impl Into<String>) -> crate::Error {
    Refused { vi: vi.into(), en: en.into() }.into()
}

/// A form that changes something. `act` is "module/path".
pub fn form(act: &str, fields: Html) -> Html {
    html!("<form method=\"post\" action=\"/{}\">{}</form>", act, fields)
}

pub fn hidden(name: &str, value: impl html_show::Any) -> Html {
    html!("<input type=\"hidden\" name=\"{}\" value=\"{}\">", name, value.any())
}

mod html_show {
    /// What can stand in a hidden field.
    pub trait Any {
        fn any(&self) -> String;
    }
    impl Any for i64 {
        fn any(&self) -> String {
            self.to_string()
        }
    }
    impl Any for &str {
        fn any(&self) -> String {
            self.to_string()
        }
    }
    impl Any for &String {
        fn any(&self) -> String {
            self.to_string()
        }
    }
}

/// A line of text to fill in, with its name and an explanation below.
pub fn field(name: &str, label: &str, value: &str, hint: &str) -> Html {
    let below = if hint.is_empty() { Html::new() } else { html!("<p class=\"hint\" id=\"{}-hint\">{}</p>", name, hint) };
    html!(
        "<label for=\"{}\">{}</label><input id=\"{}\" name=\"{}\" value=\"{}\" autocomplete=\"off\" aria-describedby=\"{}-hint\">{}",
        name,
        label,
        name,
        name,
        value,
        name,
        below
    )
}

/// Several lines of text to fill in.
pub fn area(name: &str, label: &str, value: &str) -> Html {
    html!("<label for=\"{}\">{}</label><textarea id=\"{}\" name=\"{}\" class=\"short\">{}</textarea>", name, label, name, name, value)
}

/// The bytes of a file that the script of the page put into a field (base64).
pub fn bytes(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut held, mut bits) = (0u32, 0);
    for c in text.trim_end_matches('=').bytes() {
        let six = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        held = held << 6 | u32::from(six);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
            held &= (1 << bits) - 1;
        }
    }
    Some(out)
}

pub fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let n = three.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - three.len()));
        for i in 0..4 {
            out.push(if i <= three.len() { SIGNS[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// The part of an address after "?".
pub fn query(fields: &[(&str, &str)]) -> String {
    form_urlencoded::Serializer::new(String::new()).extend_pairs(fields).finish()
}

pub fn choice<'a>(name: &str, label: &str, now: &str, all: impl IntoIterator<Item = (String, &'a str)>) -> Html {
    let options: Html = all
        .into_iter()
        .map(|(value, text)| html!("<option value=\"{}\"{}>{}</option>", value, if value == now { html!(" selected") } else { Html::new() }, text))
        .collect();
    html!("<label for=\"{}\">{}</label><select id=\"{}\" name=\"{}\">{}</select>", name, label, name, name, options)
}

pub fn button(text: &str, main: bool) -> Html {
    html!("<button class=\"btn{}\">{}</button>", if main { " main" } else { "" }, text)
}

pub fn link_button(to: &str, text: &str) -> Html {
    html!("<a class=\"btn\" href=\"{}\">{}</a>", to, text)
}

pub fn card(title: &str, body: Html) -> Html {
    html!("<section class=\"card\"><h2>{}</h2>{}</section>", title, body)
}

pub fn row(cells: &[Html]) -> Html {
    html!("<tr>{}</tr>", cells.iter().map(|c| html!("<td>{}</td>", c)).collect::<Html>())
}

pub fn link(to: &str, text: &str) -> Html {
    html!("<a href=\"{}\">{}</a>", to, text)
}

pub fn plain(text: &str) -> Html {
    html!("{}", text)
}

/// Two lines in one cell: what it is, and the detail below.
pub fn two(first: Html, second: &str) -> Html {
    if second.is_empty() { first } else { html!("{}<br><span class=\"sub\">{}</span>", first, second) }
}

/// A bar over the width of its cell. Its parts are given by place, width (of 1000) and class.
pub fn strip(text: &str, parts: impl Iterator<Item = (f64, f64, &'static str)>) -> Html {
    let parts: Html =
        parts.map(|(x, w, class)| html!("<rect class=\"{}\" x=\"{}\" width=\"{}\" height=\"16\"/>", class, format!("{x:.1}"), format!("{w:.1}"))).collect();
    html!("<svg class=\"strip\" viewBox=\"0 0 1000 16\" preserveAspectRatio=\"none\" role=\"img\" aria-label=\"{}\">{}</svg>", text, parts)
}

/// A table with its headings, or a sentence when there is nothing to show.
pub fn table(heads: &[&str], rows: Vec<Html>, nothing: &str) -> Html {
    if rows.is_empty() {
        return html!("<p class=\"sub\">{}</p>", nothing);
    }
    let heads: Html = heads.iter().map(|h| html!("<th scope=\"col\">{}</th>", h)).collect();
    html!("<div class=\"wide\"><table><thead><tr>{}</tr></thead><tbody>{}</tbody></table></div>", heads, rows.into_iter().collect::<Html>())
}

/// "08:15" today, "28/12 08:15" this year, with the year otherwise.
pub fn moment(c: &Ctx, at: i64) -> String {
    let (t, n) = (text::local(at), text::local(c.now));
    let form = if t.date_naive() == n.date_naive() {
        "%H:%M"
    } else if t.format("%Y").to_string() == n.format("%Y").to_string() {
        "%d/%m %H:%M"
    } else {
        "%d/%m/%Y %H:%M"
    };
    t.format(form).to_string()
}

/// The menu: the pages of the base around those of the modules.
/// The view without a path is the page of its module.
pub(crate) fn address(module: &str, path: &str) -> String {
    if path.is_empty() { format!("/{module}") } else { format!("/{module}/{path}") }
}

fn menu(v: &Visit, here: &str) -> Html {
    let entry = |to: &str, name: &str| {
        let on = if to == here { html!(" class=\"on\" aria-current=\"page\"") } else { Html::new() };
        html!("<a href=\"{}\"{}>{}</a>", to, on, name)
    };
    let entries = |module: &str, views: &[View], system: bool| -> Html {
        views
            .iter()
            .filter(|w| v.may(w.need) && (w.need == Role::Admin || matches!(w.path, "log" | "auditor")) == system)
            .filter_map(|w| Some(entry(&address(module, w.path), v.lang.pick(w.menu?))))
            .collect()
    };
    let base = crate::pages::DESK.views;
    let mut out = entry("/", &say!(v, "Tổng quan", "Overview"));
    out.push(entries("base", base, false));
    let mut last = "";
    for (m, p) in v.parts() {
        let mut more = entries(m.id, p.views, false);
        more.push(entries(m.id, p.views, true));
        if more.is_empty() {
            continue;
        }
        let group = v.lang.pick(p.group);
        if group != last {
            out.push(html!("<h2>{}</h2>", group));
            last = group;
        }
        out.push(more);
    }
    let system = entries("base", base, true);
    if !system.is_empty() {
        let group = v.lang.pick(crate::pages::DESK.group);
        if group != last {
            out.push(html!("<h2>{}</h2>", group));
        }
        out.push(system);
    }
    out
}

/// The whole document around a page.
pub fn frame(v: &Visit, here: &str, page: &Page, build: &str) -> Result<String> {
    if let Some(class) = page.alone {
        return Ok(html!(
            "<!doctype html><html lang=\"{}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{} · {}</title></head><body class=\"{}\">{}</body></html>",
            v.lang.code(),
            page.title,
            crate::PRODUCT,
            class,
            page.body
        )
        .text()
        .to_string());
    }
    let mut note = Html::new();
    if !crate::user::setup_done(v.db)? && here != "/base/setup" && v.may(Role::Admin) {
        note = html!(
            "<p class=\"banner\">{} <a href=\"/base/setup\">{}</a></p>",
            say!(v, "Cài đặt chưa hoàn tất.", "Setup is not complete."),
            say!(v, "Làm tiếp", "Go on")
        );
    } else if v.who.way == Way::Emergency {
        note = html!(
            "<p class=\"banner\">{}</p>",
            say!(
                v,
                "Bạn đang dùng khóa khẩn cấp. Mọi thao tác được ghi dưới tên \"Emergency key\".",
                "You use the emergency key. Everything is logged under \"Emergency key\"."
            )
        );
    }
    let leave = if v.who.way == Way::Windows { Html::new() } else { form("leave", html!("<button class=\"plain\">{}</button>", say!(v, "Thoát", "Leave"))) };
    let (other, other_name) = match v.lang {
        Lang::Vi => ("en", "English"),
        Lang::En => ("vi", "Tiếng Việt"),
    };
    let name = match db::setting(v.db, crate::brand::NAME)? {
        Some(org) if !org.is_empty() => format!("{} · {org}", crate::PRODUCT),
        _ => crate::PRODUCT.into(),
    };
    let body = html!(
        "<a class=\"skip\" href=\"#main\">{}</a><header><button class=\"menu\" type=\"button\" aria-expanded=\"false\" aria-controls=\"menu\">{}</button>{}<b>{}</b>\
         <form class=\"find\" action=\"/base/search\" role=\"search\"><input name=\"q\" type=\"search\" value=\"{}\" placeholder=\"{}\" aria-label=\"{}\"></form>\
         <span class=\"me\">{} · {}</span><a class=\"plain\" href=\"/language/{}\" lang=\"{}\">{}</a>{}</header>\
         <div class=\"shell\"><nav id=\"menu\" aria-label=\"{}\">{}</nav><main id=\"main\" tabindex=\"-1\">{}\
         {}</main></div>",
        say!(v, "Đến nội dung", "To the content"),
        say!(v, "Mục", "Menu"),
        crate::brand::picture(v.db)?,
        name,
        if here == "/base/search" { v.sent.get("q") } else { "" },
        say!(v, "Tìm thiết bị, sự cố, rủi ro...", "Find devices, incidents, risks..."),
        say!(v, "Tìm", "Find"),
        v.who.name,
        v.lang.pick(v.who.role.name()),
        other,
        other,
        other_name,
        leave,
        say!(v, "Các mục", "Sections"),
        menu(v, here),
        note,
        inner(v, page)
    );
    Ok(document(v.lang, &page.title, build, body))
}

/// The page without its frame.
pub fn inner(v: &Visit, page: &Page) -> Html {
    let page = html!(
        "<div class=\"head\"><div><h1>{}</h1><div class=\"sub\">{}</div></div>{}<div class=\"right\">{}</div></div>{}",
        page.title,
        page.sub,
        page.mark,
        page.right,
        page.body
    );
    // Inside, because an answer without the frame takes the place of the whole page.
    html!("{}{}", crate::demo::banner(v), crate::demo::mark(v, page))
}

/// A page for somebody who is not signed in: no menu, no name, no count.
pub fn document(lang: Lang, title: &str, build: &str, body: Html) -> String {
    html!(
        "<!doctype html><html lang=\"{}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{} · {}</title>\
         <link rel=\"stylesheet\" href=\"/desk-files/{}/desk.css\"><script defer src=\"/desk-files/{}/desk.js\"></script></head><body>{}</body></html>",
        lang.code(),
        title,
        crate::PRODUCT,
        build,
        build,
        body
    )
    .text()
    .to_string()
}

/// The value of a setting that a module offers, as text.
pub fn setting(v: &Visit, s: &Setting) -> Result<String> {
    Ok(db::setting(v.db, s.key)?.unwrap_or_else(|| s.usual.into()))
}

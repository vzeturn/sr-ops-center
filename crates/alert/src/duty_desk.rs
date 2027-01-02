//! The page "On duty": who it is now and next, the coming weeks, and the forms for people, rotations and exceptions.

use crate::duty::{self, MOST, Rota, State};
use base::{
    DAY, Result,
    desk::{Answer, Done, Look, Mark, Page, Todo, Visit, button, card, choice, field, form, hidden, link, link_button, moment, plain, refuse, row, table, two},
    html,
    html::Html,
    rusqlite::params,
    say, text,
    user::Role,
};

const WEEKS: i64 = 4;
const FILE_DAYS: i64 = 90;

/// On the first page, and on the page itself.
pub(crate) fn todo(v: &Visit) -> Result<Vec<Todo>> {
    if !v.may(Role::Operator) {
        return Ok(Vec::new());
    }
    let Some(what) = State::load(v.db, v.now)?.trouble() else { return Ok(Vec::new()) };
    Ok(vec![Todo {
        mark: Mark(Look::Bad, say!(v, "Trực", "On duty")),
        what: v.lang.pick((&what.0, &what.1)).to_string(),
        sub: String::new(),
        link: "/alert/duty".into(),
        due: None,
        due_text: String::new(),
        who: String::new(),
    }])
}

/// The names of those on duty now, for other pages. None while nothing depends on the duty.
pub(crate) fn now_on(v: &Visit) -> Result<Option<Vec<String>>> {
    let state = State::load(v.db, v.now)?;
    Ok(state.used.then(|| state.on.iter().map(|p| state.name(*p).to_string()).collect()))
}

fn who_text(v: &Visit, state: &State, on: &[i64]) -> Html {
    if on.is_empty() { Mark(Look::Warn, say!(v, "Không có ai", "Nobody")).html() } else { plain(&state.names(on)) }
}

fn date_time(name: &str, label: &str) -> Html {
    html!("<div><label for=\"{}\">{}</label><input type=\"datetime-local\" id=\"{}\" name=\"{}\" required></div>", name, label, name, name)
}

fn people_choice(state: &State, name: &str, label: &str, now: &str, none: Option<&str>) -> Html {
    let all = none.map(|n| (String::new(), n)).into_iter().chain(state.people.iter().map(|p| (p.id.to_string(), p.name.as_str())));
    choice(name, label, now, all)
}

pub(crate) fn duty_page(v: &Visit) -> Result<Answer> {
    let state = State::load(v.db, v.now)?;
    let admin = v.may(Role::Admin);
    let spans = duty::spans(&state.roster, v.now, v.now + WEEKS * 7 * DAY);
    let mut body = Html::new();

    if let Some(what) = state.trouble() {
        let text = v.lang.pick((&what.0, &what.1));
        body.push(html!("<p>{} {}</p>", Mark(Look::Bad, say!(v, "Cần sửa", "To be set right")).html(), text));
    }
    if let Some(what) = state.partly() {
        body.push(html!("<p>{} {}</p>", Mark(Look::Warn, say!(v, "Lưu ý", "Note")).html(), v.lang.pick((&what.0, &what.1))));
    }
    let next = spans.iter().find(|s| s.2 != state.on);
    let next = match next {
        Some(s) => {
            let from = moment(v, s.0);
            html!("<p>{}: {} ({})</p>", say!(v, "Tiếp theo", "Next"), who_text(v, &state, &s.2), say!(v, "từ {from}", "from {from}"))
        }
        None => Html::new(),
    };
    let now = if state.used {
        html!("<p><strong>{}</strong></p>{}", who_text(v, &state, &state.on), next)
    } else {
        html!("<p>{}</p>", say!(v, "Chưa dùng lịch trực: mọi kênh cảnh báo đều nhận tin.", "The duty roster is not used yet: every way of alerting is told."))
    };
    body.push(card(&say!(v, "Đang trực", "On duty now"), now));

    let rows = if state.roster.rotas.is_empty() {
        Vec::new()
    } else {
        spans.iter().map(|s| row(&[plain(&moment(v, s.0)), plain(&moment(v, s.1)), who_text(v, &state, &s.2)])).collect()
    };
    body.push(card(
        &say!(v, "4 tuần tới", "The coming 4 weeks"),
        table(
            &[&say!(v, "Từ", "From"), &say!(v, "Đến", "To"), &say!(v, "Người trực", "On duty")],
            rows,
            &say!(v, "Chưa có vòng trực nào.", "There is no rotation yet."),
        ),
    ));

    let ways: Vec<(String, i64)> =
        v.db.prepare("SELECT name,person FROM alert_way WHERE person IS NOT NULL AND active ORDER BY name")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?;
    let (name, own) = (say!(v, "Tên", "Name"), say!(v, "Kênh cảnh báo riêng", "Own ways of alerting"));
    let user = say!(v, "Người dùng", "User");
    let heads: &[&str] = if admin { &[&name, &user, &own] } else { &[&name, &own] };
    let rows = state
        .people
        .iter()
        .map(|p| {
            let own: Vec<&str> = ways.iter().filter(|w| w.1 == p.id).map(|w| w.0.as_str()).collect();
            let own = match own.is_empty() {
                true => Mark(Look::Warn, say!(v, "Chưa có kênh", "No way yet")).html(),
                false if admin => plain(&own.join(", ")),
                false => plain(&say!(v, "Có", "Yes")),
            };
            // How to reach somebody and how they sign in is for those who set it up.
            if admin { row(&[two(link(&format!("/alert/duty-person/{}", p.id), &p.name), &p.note), plain(&p.user), own]) } else { row(&[plain(&p.name), own]) }
        })
        .collect();
    body.push(card(&say!(v, "Người trực", "People on duty"), table(heads, rows, &say!(v, "Chưa có ai.", "Nobody yet."))));

    let rows = state
        .roster
        .rotas
        .iter()
        .map(|(id, r)| {
            let name = if admin { link(&format!("/alert/duty-rota/{id}"), &r.name) } else { plain(&r.name) };
            row(&[name, plain(&state.names(&r.people)), plain(&describe(v, r))])
        })
        .collect();
    body.push(card(
        &say!(v, "Vòng trực", "Rotations"),
        table(
            &[&say!(v, "Tên", "Name"), &say!(v, "Thứ tự", "In turn"), &say!(v, "Đổi người", "Changes")],
            rows,
            &say!(v, "Chưa có vòng trực nào.", "There is no rotation yet."),
        ),
    ));

    let may_swap = v.may(Role::Operator);
    let rows = state
        .roster
        .swaps
        .iter()
        .filter(|s| s.until > v.now)
        .map(|s| {
            let remove = if may_swap {
                form("alert/duty-swap-remove", html!("{}{}", hidden("id", s.id), button(&say!(v, "Bỏ", "Remove"), false)))
            } else {
                Html::new()
            };
            let (person, instead) = (state.name(s.person), state.name(s.instead));
            row(&[
                plain(&moment(v, s.from)),
                plain(&moment(v, s.until)),
                two(plain(&say!(v, "{person} thay {instead}", "{person} instead of {instead}")), &s.note),
                remove,
            ])
        })
        .collect();
    let mut swaps = table(
        &[&say!(v, "Từ", "From"), &say!(v, "Đến", "To"), &say!(v, "Ai thay ai", "Who instead of whom"), ""],
        rows,
        &say!(v, "Không có đổi trực nào.", "There is no exception."),
    );
    if may_swap && state.people.len() > 1 {
        swaps.push(form(
            "alert/duty-swap",
            html!(
                "<h3>{}</h3>{}{}{}{}{}{}",
                say!(v, "Thêm đổi trực", "Add an exception"),
                people_choice(&state, "person", &say!(v, "Người trực thay", "Who takes over"), "", None),
                people_choice(&state, "instead", &say!(v, "Thay cho", "Instead of"), "", None),
                date_time("from", &say!(v, "Từ", "From")),
                date_time("until", &say!(v, "Đến", "To")),
                field("note", &say!(v, "Ghi chú", "Note"), "", ""),
                button(&say!(v, "Lưu", "Save"), true)
            ),
        ));
    }
    body.push(card(&say!(v, "Đổi trực", "Exceptions"), swaps));

    let mut right = link_button("/alert/duty-file", &say!(v, "Tải lịch 90 ngày", "Take the next 90 days along"));
    if admin {
        right.push(link_button("/alert/duty-person", &say!(v, "Thêm người", "Add a person")));
        if !state.people.is_empty() {
            right.push(link_button("/alert/duty-rota", &say!(v, "Thêm vòng trực", "Add a rotation")));
        }
    }
    Ok(Answer::Page(Page { title: say!(v, "Trực", "On duty"), right, body, ..Page::default() }))
}

fn clock(minute: i64) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

fn describe(v: &Visit, r: &Rota) -> String {
    let (n, hour) = (r.every, clock(r.hour));
    let mut out = if r.weeks {
        say!(v, "mỗi {n} tuần, lúc {hour}", "every {n} week(s), at {hour}")
    } else {
        say!(v, "mỗi {n} ngày, lúc {hour}", "every {n} day(s), at {hour}")
    };
    let first = &r.first;
    out += &say!(v, ", từ ngày {first}", ", from {first}");
    if !r.last.is_empty() {
        let last = &r.last;
        out += &say!(v, " đến ngày {last}", " to {last}");
    }
    let days = duty::days_text(r.days);
    if !days.is_empty() {
        out += &say!(v, "; chỉ thứ {days}", "; only weekdays {days}");
    }
    if r.begin != r.finish {
        let (a, b) = (clock(r.begin), clock(r.finish));
        out += &say!(v, "; chỉ từ {a} đến {b}", "; only from {a} to {b}");
    }
    out
}

fn remove_form(v: &Visit, act: &str, id: i64) -> Html {
    card(&say!(v, "Xóa", "Remove"), form(act, html!("{}{}", hidden("id", id), button(&say!(v, "Xóa", "Remove"), false))))
}

pub(crate) fn person_page(v: &Visit) -> Result<Answer> {
    let old = match v.id {
        Some(id) => match duty::people(v.db)?.into_iter().find(|p| p.id == id) {
            Some(p) => Some(p),
            None => return Ok(Answer::Missing),
        },
        None => None,
    };
    let of = |pick: fn(&duty::Person) -> &str| old.as_ref().map_or("", pick);
    let mut body = card(
        &say!(v, "Người trực", "Person on duty"),
        form(
            "alert/duty-person",
            html!(
                "{}{}{}{}{}",
                old.as_ref().map_or_else(Html::new, |p| hidden("id", p.id)),
                field("name", &say!(v, "Tên", "Name"), of(|p| &p.name), ""),
                field(
                    "user",
                    &say!(v, "Người dùng của phần mềm (không bắt buộc)", "User of the product (optional)"),
                    of(|p| &p.user),
                    &say!(v, "Ví dụ KHACHSAN\\an.", "For example HOTEL\\an.")
                ),
                field("note", &say!(v, "Ghi chú", "Note"), of(|p| &p.note), ""),
                button(&say!(v, "Lưu", "Save"), true)
            ),
        ),
    );
    if let Some(p) = &old {
        body.push(remove_form(v, "alert/duty-person-remove", p.id));
    }
    let title = old.map_or_else(|| say!(v, "Thêm người trực", "Add a person"), |p| p.name);
    Ok(Answer::Page(Page { title, body, ..Page::default() }))
}

pub(crate) fn rota_page(v: &Visit) -> Result<Answer> {
    let state = State::load(v.db, v.now)?;
    let old = match v.id {
        Some(id) => match state.roster.rotas.iter().find(|r| r.0 == id) {
            Some(r) => Some(r),
            None => return Ok(Answer::Missing),
        },
        None => None,
    };
    let r = old.map_or_else(|| Rota { first: text::day(v.now), ..Rota::default() }, |o| o.1.clone());
    let mut turns = Html::new();
    for i in 0..state.people.len().clamp(1, MOST) {
        let now = r.people.get(i).map_or_else(String::new, i64::to_string);
        let n = i + 1;
        let label = say!(v, "Người thứ {n}", "Person {n}");
        turns.push(people_choice(&state, &format!("p{n}"), &label, &now, Some("—")));
    }
    let whole = r.begin == r.finish;
    let input = |kind: &str, name: &str, label: &str, value: &str| {
        html!("<div><label for=\"{}\">{}</label><input type=\"{}\" id=\"{}\" name=\"{}\" value=\"{}\"></div>", name, label, kind, name, name, value)
    };
    let (days_word, weeks_word) = (say!(v, "ngày", "days"), say!(v, "tuần", "weeks"));
    let fields = html!(
        "{}{}{}{}{}{}{}{}{}{}{}{}",
        old.map_or_else(Html::new, |o| hidden("id", o.0)),
        field("name", &say!(v, "Tên vòng trực", "Name of the rotation"), &r.name, ""),
        turns,
        field("every", &say!(v, "Đổi người sau mỗi", "The turn passes on after"), &r.every.to_string(), ""),
        choice(
            "unit",
            &say!(v, "ngày hay tuần", "days or weeks"),
            if r.weeks { "week" } else { "day" },
            [("day".into(), days_word.as_str()), ("week".into(), weeks_word.as_str())]
        ),
        input("time", "hour", &say!(v, "Giờ đổi người", "Hour of change"), &clock(r.hour)),
        input("date", "first", &say!(v, "Ngày đầu tiên", "First day"), &r.first),
        input("date", "last", &say!(v, "Ngày cuối (không bắt buộc)", "Last day (optional)"), &r.last),
        field(
            "days",
            &say!(v, "Chỉ các thứ (không bắt buộc)", "Only on weekdays (optional)"),
            &duty::days_text(r.days),
            &say!(v, "Ví dụ 2-6 hoặc 7,CN. Để trống: mọi ngày.", "2 is Monday, CN is Sunday: 2-6 or 7,CN. Empty: every day.")
        ),
        input("time", "begin", &say!(v, "Chỉ từ giờ (không bắt buộc)", "Only from (optional)"), &if whole { String::new() } else { clock(r.begin) }),
        input("time", "finish", &say!(v, "Đến giờ", "Until"), &if whole { String::new() } else { clock(r.finish) }),
        button(&say!(v, "Lưu", "Save"), true)
    );
    let mut body = card(&say!(v, "Vòng trực", "Rotation"), form("alert/duty-rota", fields));
    if let Some(o) = old {
        body.push(remove_form(v, "alert/duty-rota-remove", o.0));
    }
    let title = old.map_or_else(|| say!(v, "Thêm vòng trực", "Add a rotation"), |o| o.1.name.clone());
    Ok(Answer::Page(Page { title, body, ..Page::default() }))
}

fn number(v: &Visit, name: &str) -> Result<i64> {
    v.sent.get(name).parse().map_err(|_| refuse("Hãy chọn đủ các ô.", "Fill in all the fields."))
}

fn sent_id(v: &Visit) -> Result<Option<i64>> {
    if v.sent.get("id").is_empty() { Ok(None) } else { number(v, "id").map(Some) }
}

fn back() -> Result<Done> {
    Ok(Done::Go("/alert/duty".into()))
}

/// A new entry from a form does not write over another one of the same name.
fn taken(v: &Visit, table: &str, name: &str) -> Result<()> {
    let there: bool = v.db.query_row(&format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE name=?1)"), params![name.trim()], |r| r.get(0))?;
    if there {
        return Err(refuse("Tên này đã có.", "This name is there already."));
    }
    Ok(())
}

pub(crate) fn save_person(v: &Visit) -> Result<Done> {
    let (id, name) = (sent_id(v)?, v.sent.get("name"));
    if id.is_none() {
        taken(v, "alert_person", name)?;
    }
    duty::save_person(v.db, v.now, &v.who.name, id, name, v.sent.get("user"), v.sent.get("note"))?;
    back()
}

pub(crate) fn remove_person(v: &Visit) -> Result<Done> {
    duty::remove_person(v.db, v.now, &v.who.name, number(v, "id")?)?;
    back()
}

/// "08:30" as the minute of the day.
fn minute(text: &str) -> Result<i64> {
    let wrong = || refuse("Giờ ghi như 08:30.", "Write a time like 08:30.");
    let (h, m) = text.get(..5).and_then(|t| t.split_once(':')).ok_or_else(wrong)?;
    match (h.parse::<i64>(), m.parse::<i64>()) {
        (Ok(h @ 0..=23), Ok(m @ 0..=59)) => Ok(h * 60 + m),
        _ => Err(wrong()),
    }
}

pub(crate) fn save_rota(v: &Visit) -> Result<Done> {
    let id = sent_id(v)?;
    let name = v.sent.get("name");
    if id.is_none() {
        taken(v, "alert_rota", name)?;
    }
    let people = (1..=MOST).filter_map(|n| v.sent.get(&format!("p{n}")).parse().ok()).collect();
    let (begin, finish) = match (v.sent.get("begin"), v.sent.get("finish")) {
        ("", "") => (0, 0),
        (a, b) => (minute(a)?, minute(b)?),
    };
    let days = duty::days(v.sent.get("days")).ok_or_else(|| refuse("Các thứ ghi như 2-6 hoặc 7,CN.", "Write weekdays like 2-6 or 7,CN."))?;
    let rota = Rota {
        name: name.into(),
        people,
        every: number(v, "every")?,
        weeks: v.sent.get("unit") != "day",
        hour: minute(v.sent.get("hour"))?,
        first: v.sent.get("first").into(),
        last: v.sent.get("last").into(),
        days,
        begin,
        finish,
    };
    duty::save_rota(v.db, v.now, &v.who.name, id, &rota)?;
    back()
}

pub(crate) fn remove_rota(v: &Visit) -> Result<Done> {
    duty::remove_rota(v.db, v.now, &v.who.name, number(v, "id")?)?;
    back()
}

pub(crate) fn save_swap(v: &Visit) -> Result<Done> {
    let time = |name| text::parse_local(v.sent.get(name)).ok_or_else(|| refuse("Hãy ghi ngày giờ.", "Write the day and the time."));
    duty::save_swap(v.db, v.now, &v.who.name, number(v, "person")?, number(v, "instead")?, time("from")?, time("until")?, v.sent.get("note"))?;
    back()
}

pub(crate) fn remove_swap(v: &Visit) -> Result<Done> {
    duty::remove_swap(v.db, v.now, &v.who.name, number(v, "id")?)?;
    back()
}

/// A line of an iCalendar file, folded where it gets long.
fn line(out: &mut String, text: &str) {
    let mut used = 0;
    for c in text.chars() {
        if used + c.len_utf8() > 74 {
            out.push_str("\r\n ");
            used = 1;
        }
        out.push(c);
        used += c.len_utf8();
    }
    out.push_str("\r\n");
}

fn escaped(text: &str) -> String {
    text.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace('\r', "").replace('\n', "\\n")
}

/// The coming 90 days as an iCalendar file.
pub(crate) fn calendar(state: &State, now: i64) -> String {
    let stamp = |at| text::local(at).naive_utc().format("%Y%m%dT%H%M%SZ").to_string();
    let mut out = String::new();
    for l in ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//SR Ops Center//Duty//EN"] {
        line(&mut out, l);
    }
    for (from, until, on) in duty::spans(&state.roster, now, now + FILE_DAYS * DAY).into_iter().filter(|s| !s.2.is_empty()) {
        for l in [
            "BEGIN:VEVENT".to_string(),
            format!("UID:duty-{from}@sr-ops-center"),
            format!("DTSTAMP:{}", stamp(now)),
            format!("DTSTART:{}", stamp(from)),
            format!("DTEND:{}", stamp(until)),
            format!("SUMMARY:{}", escaped(&state.names(&on))),
            "END:VEVENT".to_string(),
        ] {
            line(&mut out, &l);
        }
    }
    line(&mut out, "END:VCALENDAR");
    out
}

pub(crate) fn file(v: &Visit) -> Result<Answer> {
    let name = format!("{}-{}.ics", say!(v, "lich-truc", "on-duty"), text::day(v.now));
    let bytes = calendar(&State::load(v.db, v.now)?, v.now).into_bytes();
    Ok(Answer::File { name, kind: "text/calendar; charset=utf-8", bytes })
}

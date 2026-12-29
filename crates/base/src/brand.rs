//! Name and logo of the organisation that uses the product.

use crate::{Result, db, desk::*, html, html::Html, refuse, say};
use rusqlite::Connection;

pub const NAME: &str = "org.name";
/// The picture in base64, as the page sent it, and when it was put in: a new one gets a new address.
const LOGO: &str = "org.logo";
const SINCE: &str = "org.logo_since";
const MOST: usize = 300_000;

/// Only these two; what a file is called says nothing about it.
fn kind(file: &[u8]) -> Option<&'static str> {
    if file.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("image/png");
    }
    let text = std::str::from_utf8(file).ok()?.trim_start_matches('\u{feff}').trim_start();
    let drawing = text.starts_with("<svg") || (["<?xml", "<!--", "<!DOCTYPE svg"].iter().any(|s| text.starts_with(s)) && text.contains("<svg"));
    drawing.then_some("image/svg+xml")
}

/// The logo for the head of a page; nothing when there is none.
pub fn picture(db: &Connection) -> Result<Html> {
    Ok(db::setting(db, SINCE)?.filter(|s| !s.is_empty()).map(|since| html!("<img class=\"logo\" src=\"/base/logo?{}\" alt=\"\">", since)).unwrap_or_default())
}

pub fn logo(v: &Visit) -> Result<Answer> {
    let file = db::setting(v.db, LOGO)?.and_then(|t| bytes(&t)).unwrap_or_default();
    // Sent as a file: opened by itself it is saved and not run, whatever is inside.
    Ok(kind(&file).map_or(Answer::Missing, |kind| Answer::File { name: if kind == "image/png" { "logo.png" } else { "logo.svg" }.into(), kind, bytes: file }))
}

pub fn logo_save(v: &Visit) -> Result<Done> {
    let sent = v.sent.get("logo");
    if sent.is_empty() {
        db::set(v.db, LOGO, "")?;
        db::set(v.db, SINCE, "")?;
        db::audit(v.db, v.now, &v.who.name, "logo.out", "", "")?;
    } else {
        let file = bytes(sent).unwrap_or_default();
        if file.len() > MOST {
            return Err(refuse("Biểu trưng phải nhỏ hơn 300 KB.", "The logo must be smaller than 300 KB."));
        }
        if kind(&file).is_none() {
            return Err(refuse("Biểu trưng phải là tệp PNG hoặc SVG.", "The logo must be a PNG or SVG file."));
        }
        db::set(v.db, LOGO, sent)?;
        db::set(v.db, SINCE, &v.now.to_string())?;
        db::audit(v.db, v.now, &v.who.name, "logo.save", "", &format!("{} B", file.len()))?;
    }
    Ok(Done::Go("/base/settings".into()))
}

/// Its part of the settings, below the name.
pub fn form_of(v: &Visit) -> Result<Html> {
    let now = picture(v.db)?;
    let out = if now.is_empty() {
        Html::new()
    } else {
        form("base/logo-save", html!("{}{}", hidden("logo", ""), button(&say!(v, "Bỏ biểu trưng", "Remove the logo"), false)))
    };
    let put = form(
        "base/logo-save",
        html!(
            "<label for=\"logo-file\">{}</label><input id=\"logo-file\" type=\"file\" accept=\".png,.svg\" data-into=\"logo\" data-as=\"bytes\"><textarea id=\"logo\" name=\"logo\" hidden></textarea><p class=\"hint\">{}</p>{}",
            say!(v, "Biểu trưng", "Logo"),
            say!(
                v,
                "PNG hoặc SVG, nhỏ hơn 300 KB. Hiện ở góc trên bên trái mọi trang.",
                "PNG or SVG, smaller than 300 KB. It stands at the top left of every page."
            ),
            button(&say!(v, "Dùng biểu trưng này", "Use this logo"), false)
        ),
    );
    Ok(html!("{}{}{}", put, now, out))
}

#[cfg(test)]
mod tests {
    use super::kind;

    #[test]
    fn a_logo_is_known_by_its_content() {
        assert_eq!(kind(b"\x89PNG\r\n\x1a\nxx"), Some("image/png"));
        assert_eq!(kind("\u{feff} <svg xmlns='http://www.w3.org/2000/svg'/>".as_bytes()), Some("image/svg+xml"));
        assert_eq!(kind(b"<?xml version='1.0'?><svg/>"), Some("image/svg+xml"));
        for no in [&b"<html><svg/>"[..], b"GIF89a", b"", b"\xff\xfe<svg", b"<?xml version='1.0'?><html/>"] {
            assert_eq!(kind(no), None);
        }
    }
}

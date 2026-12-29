//! Text for the browser. Whatever comes from data is made harmless here, in one place.

use std::fmt::{self, Display, Write};

/// Finished HTML. Only [`crate::html!`] and the functions of this file make it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Html(String);

impl Html {
    /// A text that stands in this program, never one from data.
    pub const fn new() -> Html {
        Html(String::new())
    }
    #[doc(hidden)]
    pub fn trusted(text: String) -> Html {
        Html(text)
    }
    pub fn push(&mut self, more: Html) {
        self.0.push_str(&more.0);
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn text(&self) -> &str {
        &self.0
    }
}

impl FromIterator<Html> for Html {
    fn from_iter<I: IntoIterator<Item = Html>>(all: I) -> Html {
        let mut out = Html::new();
        all.into_iter().for_each(|h| out.push(h));
        out
    }
}

/// How a value is written into HTML: as text, unless it is HTML already.
pub trait Show {
    fn show(&self) -> String;
}

impl Show for Html {
    fn show(&self) -> String {
        self.0.clone()
    }
}

impl<T: Show> Show for Option<T> {
    fn show(&self) -> String {
        self.as_ref().map(Show::show).unwrap_or_default()
    }
}

impl<T: Show + ?Sized> Show for &T {
    fn show(&self) -> String {
        (*self).show()
    }
}

macro_rules! as_text { ($($t:ty),*) => { $(impl Show for $t { fn show(&self) -> String { escape(self) } })* } }
as_text!(str, String, i64, usize, u64, i32, char);

/// Harmless between tags and inside a quoted attribute.
pub fn escape(value: &(impl Display + ?Sized)) -> String {
    struct Safe(String);
    impl Write for Safe {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            for c in s.chars() {
                match c {
                    '&' => self.0.push_str("&amp;"),
                    '<' => self.0.push_str("&lt;"),
                    '>' => self.0.push_str("&gt;"),
                    '"' => self.0.push_str("&quot;"),
                    '\'' => self.0.push_str("&#39;"),
                    c => self.0.push(c),
                }
            }
            Ok(())
        }
    }
    let mut out = Safe(String::new());
    let _ = write!(out, "{value}");
    out.0
}

/// `html!("<b>{}</b>", name)`: the frame is a literal of the program, every value goes through [`Show`].
#[macro_export]
macro_rules! html {
    ($frame:literal $(, $value:expr)* $(,)?) => {
        $crate::html::Html::trusted(format!($frame $(, $crate::html::Show::show(&$value))*))
    };
}

#[cfg(test)]
mod tests {
    #[test]
    fn data_stays_text() {
        let name = "<script>alert('x')</script>\" onload=\"y";
        let h = html!("<a title=\"{}\">{}</a>", name, Some(html!("<b>{}</b>", 5_i64)));
        assert_eq!(h.text(), "<a title=\"&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt;&quot; onload=&quot;y\"><b>5</b></a>");
    }
}

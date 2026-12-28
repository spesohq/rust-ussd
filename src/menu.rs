use std::fmt::{self, Display, Write};

use crate::Page;

/// The text of a screen, built line by line.
///
/// ```
/// use rust_ussd::Menu;
///
/// let menu = Menu::new().line("Welcome").list(["Airtime", "Data"]).text("0. Back");
///
/// assert_eq!(menu.to_string(), "Welcome\n1. Airtime\n2. Data\n0. Back");
/// ```
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Menu {
    content: String,
}

impl Menu {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds text, with no new line after it.
    #[must_use]
    pub fn text(mut self, text: impl Display) -> Self {
        self.push(format_args!("{text}"));
        self
    }

    /// Adds text, then a new line.
    #[must_use]
    pub fn line(mut self, text: impl Display) -> Self {
        self.push(format_args!("{text}\n"));
        self
    }

    /// Adds a blank line.
    #[must_use]
    pub fn blank_line(self) -> Self {
        self.line("")
    }

    /// Adds a numbered list that starts at 1.
    #[must_use]
    pub fn list<T: Display>(self, items: impl IntoIterator<Item = T>) -> Self {
        self.numbered(1, items)
    }

    /// Adds the items of one [page](crate::Context::page), numbered by their place in the whole list.
    #[must_use]
    pub fn page<T: Display>(self, page: &Page<'_, T>) -> Self {
        self.numbered(page.offset() + 1, page.items())
    }

    /// Adds a list with your own labels, such as `("#", "More")`.
    #[must_use]
    pub fn options<K: Display, V: Display>(mut self, options: impl IntoIterator<Item = (K, V)>) -> Self {
        for (key, label) in options {
            self.push(format_args!("{key}. {label}\n"));
        }

        self
    }

    /// Adds another menu.
    #[must_use]
    pub fn append(self, menu: &Self) -> Self {
        self.text(&menu.content)
    }

    /// Changes the menu only when `condition` holds.
    #[must_use]
    pub fn when(self, condition: bool, change: impl FnOnce(Self) -> Self) -> Self {
        if condition {
            return change(self);
        }

        self
    }

    fn numbered<T: Display>(self, first: usize, items: impl IntoIterator<Item = T>) -> Self {
        self.options((first..).zip(items))
    }

    fn push(&mut self, text: fmt::Arguments<'_>) {
        self.content.write_fmt(text).expect("writing to a String never fails");
    }
}

impl Display for Menu {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.content)
    }
}

impl<T: Into<String>> From<T> for Menu {
    fn from(text: T) -> Self {
        Self { content: text.into() }
    }
}

use std::collections::HashMap;

use crate::Result;

/// Text in several languages, one JSON object per language that maps the English text to its
/// translation, like Laravel's `lang` files.
#[derive(Debug, Default, Clone)]
pub struct Translations {
    locales: HashMap<String, HashMap<String, String>>,
}

impl Translations {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a language, such as `.add("fr", include_str!("../lang/fr.json"))?`.
    ///
    /// # Errors
    ///
    /// Returns an error when `json` is not an object of strings.
    pub fn add(mut self, locale: &str, json: &str) -> Result<Self> {
        let texts: HashMap<String, String> = serde_json::from_str(json)
            .map_err(|error| format!("the `{locale}` translations are not valid: {error}"))?;
        self.locales.entry(locale.to_owned()).or_default().extend(texts);

        Ok(self)
    }

    /// Translates `text`, or returns it unchanged when `locale` has no translation for it.
    #[must_use]
    pub fn translate(&self, locale: Option<&str>, text: &str, values: &[(&str, &str)]) -> String {
        let translated = locale
            .and_then(|locale| self.locales.get(locale))
            .and_then(|texts| texts.get(text))
            .map_or(text, String::as_str);

        fill(translated, values)
    }
}

/// Replaces each `:name` once, so a value that contains `:other` is never replaced again.
fn fill(text: &str, values: &[(&str, &str)]) -> String {
    let mut filled = String::with_capacity(text.len());
    let mut rest = text;

    while let Some(at) = rest.find(':') {
        filled.push_str(&rest[..at]);
        rest = &rest[at + 1..];

        let name_end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(rest.len());

        match values.iter().find(|(name, _)| *name == &rest[..name_end]) {
            Some((_, value)) => {
                filled.push_str(value);
                rest = &rest[name_end..];
            }
            None => filled.push(':'),
        }
    }

    filled.push_str(rest);

    filled
}

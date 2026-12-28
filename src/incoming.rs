use std::fmt;

use serde_json::{Map, Value};

/// A provider's HTTP request, read from JSON, a form or a query string.
#[derive(Clone, Default)]
pub struct Incoming {
    fields: Map<String, Value>,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl fmt::Debug for Incoming {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The values are left out, because one of them is the customer's answer.
        f.debug_struct("Incoming").field("fields", &self.fields.keys().collect::<Vec<_>>()).finish_non_exhaustive()
    }
}

impl Incoming {
    /// Reads the fields of `query`, then those of `body`, which win. The body may be a JSON object
    /// or a form, and anything else has no fields.
    #[must_use]
    pub fn new(query: &str, body: impl Into<Vec<u8>>) -> Self {
        let body = body.into();
        let mut fields = form(query.as_bytes());

        match serde_json::from_slice(&body) {
            Ok(Value::Object(object)) => fields.extend(object),
            Ok(_) => {}
            Err(_) => fields.extend(form(&body)),
        }

        Self { fields, headers: Vec::new(), body }
    }

    #[must_use]
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_ascii_lowercase(), value.to_owned()));
        self
    }

    /// Reads a field as text. Numbers and booleans become text too.
    #[must_use]
    pub fn text(&self, field: &str) -> Option<String> {
        match self.fields.get(field)? {
            Value::String(text) => Some(text.clone()),
            value @ (Value::Number(_) | Value::Bool(_)) => Some(value.to_string()),
            _ => None,
        }
    }

    /// Reads a field as yes or no. `1` and `"true"` are yes, `0` and `"false"` are no.
    #[must_use]
    pub fn flag(&self, field: &str) -> Option<bool> {
        match self.text(field)?.to_ascii_lowercase().as_str() {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        }
    }

    #[must_use]
    pub fn header_value(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(known, _)| known.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    /// The body exactly as it arrived, for checking a signature.
    #[must_use]
    pub fn body(&self) -> &[u8] {
        &self.body
    }
}

fn form(bytes: &[u8]) -> Map<String, Value> {
    form_urlencoded::parse(bytes).map(|(key, value)| (key.into_owned(), Value::String(value.into_owned()))).collect()
}

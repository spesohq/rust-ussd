use std::cmp::Ordering;
use std::fmt;

use regex::Regex;

/// Looks at what the customer typed and says yes or no.
///
/// Text such as `"1"` is a decision too: it matches exactly that answer.
pub trait Decision: Send + Sync + 'static {
    fn decide(&self, input: &str) -> bool;

    /// How lint messages and diagrams name this decision.
    fn describe(&self) -> String {
        "custom".to_owned()
    }

    /// Whether this matches every answer, so nothing after it can match.
    fn is_anything(&self) -> bool {
        false
    }
}

impl Decision for &'static str {
    fn decide(&self, input: &str) -> bool {
        input.trim() == *self
    }

    fn describe(&self) -> String {
        format!("'{self}'")
    }
}

impl Decision for String {
    fn decide(&self, input: &str) -> bool {
        input.trim() == self
    }

    fn describe(&self) -> String {
        format!("'{self}'")
    }
}

impl Decision for Box<dyn Decision> {
    fn decide(&self, input: &str) -> bool {
        (**self).decide(input)
    }

    fn describe(&self) -> String {
        (**self).describe()
    }

    fn is_anything(&self) -> bool {
        (**self).is_anything()
    }
}

/// A number or text to compare an answer with.
///
/// With a number, an answer that is not a number, such as `"7#"`, never matches.
#[derive(Debug, Clone, PartialEq)]
pub enum Operand {
    Number(f64),
    Text(String),
}

impl Operand {
    fn compare(&self, input: &str) -> Option<Ordering> {
        match self {
            Self::Number(number) => parse_number(input)?.partial_cmp(number),
            Self::Text(text) => Some(input.trim().cmp(text.as_str())),
        }
    }

    fn equals(&self, input: &str) -> bool {
        self.compare(input) == Some(Ordering::Equal)
    }
}

impl fmt::Display for Operand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(number) => write!(f, "{number}"),
            Self::Text(text) => write!(f, "'{text}'"),
        }
    }
}

macro_rules! number_operands {
    ($($number:ty),*) => {
        $(impl From<$number> for Operand {
            fn from(number: $number) -> Self {
                Self::Number(f64::from(number))
            }
        })*
    };
}

number_operands!(i8, i16, i32, u8, u16, u32, f32, f64);

impl From<&str> for Operand {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for Operand {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

/// Reads whole numbers and decimals, including `" 1"`, `".5"` and `"1."`.
fn parse_number(input: &str) -> Option<f64> {
    let input = input.trim();
    let digits = input.strip_prefix(['+', '-']).unwrap_or(input);

    let is_number =
        digits.chars().all(|c| c.is_ascii_digit() || c == '.') && digits.chars().any(|c| c.is_ascii_digit());

    is_number.then(|| input.parse().ok()).flatten()
}

/// A decision made by one of the functions in this crate, such as [`between`] or [`when`].
pub struct Check {
    label: String,
    matches: Box<dyn Fn(&str) -> bool + Send + Sync>,
    anything: bool,
}

impl fmt::Debug for Check {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Check").field(&self.label).finish()
    }
}

impl Decision for Check {
    fn decide(&self, input: &str) -> bool {
        (self.matches)(input)
    }

    fn describe(&self) -> String {
        self.label.clone()
    }

    fn is_anything(&self) -> bool {
        self.anything
    }
}

/// Your own decision. The label names it in lint messages and diagrams.
pub fn when(label: impl Into<String>, matches: impl Fn(&str) -> bool + Send + Sync + 'static) -> Check {
    Check { label: label.into(), matches: Box::new(matches), anything: false }
}

/// Matches every answer. [`Routes::otherwise`](crate::Routes::otherwise) is the shorter way to say it.
#[must_use]
pub fn anything() -> Check {
    Check { anything: true, ..when("anything", |_| true) }
}

/// Equals `expected`. A number matches however it is typed, so `equal(5)` matches `"05"` and
/// `"5.0"`. Use text for PINs and codes, where `"0000"` is not `"0"`.
pub fn equal(expected: impl Into<Operand>) -> Check {
    let expected = expected.into();

    when(format!("equal({expected})"), move |input| expected.equals(input))
}

pub fn not_equal(expected: impl Into<Operand>) -> Check {
    let expected = expected.into();

    when(format!("not_equal({expected})"), move |input| !expected.equals(input))
}

/// From `low` to `high`, including both.
pub fn between(low: impl Into<Operand>, high: impl Into<Operand>) -> Check {
    let (low, high) = (low.into(), high.into());

    when(format!("between({low}, {high})"), move |input| is_between(&low, &high, input))
}

/// Everything [`between`] does not match, including answers that are not numbers.
pub fn not_between(low: impl Into<Operand>, high: impl Into<Operand>) -> Check {
    let (low, high) = (low.into(), high.into());

    when(format!("not_between({low}, {high})"), move |input| !is_between(&low, &high, input))
}

fn is_between(low: &Operand, high: &Operand, input: &str) -> bool {
    low.compare(input).is_some_and(Ordering::is_ge) && high.compare(input).is_some_and(Ordering::is_le)
}

pub fn more_than(limit: impl Into<Operand>) -> Check {
    let limit = limit.into();

    when(format!("more_than({limit})"), move |input| limit.compare(input).is_some_and(Ordering::is_gt))
}

pub fn at_least(limit: impl Into<Operand>) -> Check {
    let limit = limit.into();

    when(format!("at_least({limit})"), move |input| limit.compare(input).is_some_and(Ordering::is_ge))
}

pub fn less_than(limit: impl Into<Operand>) -> Check {
    let limit = limit.into();

    when(format!("less_than({limit})"), move |input| limit.compare(input).is_some_and(Ordering::is_lt))
}

pub fn at_most(limit: impl Into<Operand>) -> Check {
    let limit = limit.into();

    when(format!("at_most({limit})"), move |input| limit.compare(input).is_some_and(Ordering::is_le))
}

pub fn one_of<T: Into<Operand>>(values: impl IntoIterator<Item = T>) -> Check {
    let values: Vec<Operand> = values.into_iter().map(Into::into).collect();

    when(format!("one_of({})", list(&values)), move |input| values.iter().any(|value| value.equals(input)))
}

pub fn not_one_of<T: Into<Operand>>(values: impl IntoIterator<Item = T>) -> Check {
    let values: Vec<Operand> = values.into_iter().map(Into::into).collect();

    when(format!("not_one_of({})", list(&values)), move |input| !values.iter().any(|value| value.equals(input)))
}

fn list(values: &[Operand]) -> String {
    values.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
}

/// The number of an item in a list of `items`, counting from 1. Unlike [`between`], it refuses
/// decimals such as `"2.5"`. [`Context::choice`](crate::Context::choice) returns the item.
#[must_use]
pub fn choice(items: usize) -> Check {
    when(format!("choice({items})"), move |input| parse_choice(input).is_some_and(|number| number <= items))
}

/// Reads the number of an item, which is never 0.
pub(crate) fn parse_choice(input: &str) -> Option<usize> {
    let input = input.trim();

    // `parse` would accept a leading `+`.
    input.bytes().all(|byte| byte.is_ascii_digit()).then(|| input.parse().ok()).flatten().filter(|number| *number > 0)
}

/// A whole number or a decimal.
#[must_use]
pub fn numeric() -> Check {
    when("numeric", |input| parse_number(input).is_some())
}

/// Exactly `characters` long.
#[must_use]
pub fn length(characters: usize) -> Check {
    when(format!("length({characters})"), move |input| input.chars().count() == characters)
}

/// Matches a regular expression, such as `matches(r"^0\d{9}$")`.
///
/// # Panics
///
/// Panics when `pattern` is not a valid regular expression. This happens while the app is built,
/// not while a customer is on the line.
#[must_use]
pub fn matches(pattern: &str) -> Check {
    let regex = Regex::new(pattern).unwrap_or_else(|error| panic!("`{pattern}` is not a valid pattern: {error}"));

    when(format!("matches({pattern})"), move |input| regex.is_match(input))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_matches_exactly() {
        assert!("0".decide(" 0 "));
        assert!(!"0".decide("0000"));
        assert!(!"1".decide("1#"));
    }

    #[test]
    fn numbers_compare_as_numbers() {
        assert!(equal(5).decide("05"));
        assert!(equal(0.5).decide(".5"));
        assert!(between(1, 10).decide("9"));
        assert!(between(1, 10).decide("10"));
        assert!(between(1, 10).decide("1."));
        assert!(!between(1, 100).decide("1#"));
        assert!(!less_than(5).decide(""));
        assert!(!at_least(0).decide("inf"));
        assert!(!at_least(0).decide("1e5"));
        assert!(more_than(5).decide("5.1"));
        assert!(!more_than(5).decide("5"));
        assert!(at_most(5).decide("5"));
    }

    #[test]
    fn negations_match_answers_that_are_not_numbers() {
        assert!(not_between(1, 10).decide("abc"));
        assert!(not_between(1, 10).decide("11"));
        assert!(not_equal(1).decide("abc"));
        assert!(!not_one_of([1, 2]).decide("2"));
    }

    #[test]
    fn text_bounds_compare_as_text() {
        assert!(between("a", "f").decide("c"));
        assert!(!between("a", "f").decide("z"));
    }

    #[test]
    fn choices_are_whole_numbers_in_the_list() {
        assert!(choice(7).decide("7"));
        assert!(choice(7).decide(" 07 "));

        for wrong in ["0", "8", "2.5", "+2", "", "one"] {
            assert!(!choice(7).decide(wrong), "{wrong}");
        }
    }

    #[test]
    fn length_counts_characters() {
        assert!(length(4).decide("éééé"));
        assert!(length(4).decide("0000"));
    }

    #[test]
    fn descriptions_name_the_values() {
        assert_eq!("1".describe(), "'1'");
        assert_eq!(between(1, 10).describe(), "between(1, 10)");
        assert_eq!(one_of(["a", "b"]).describe(), "one_of('a', 'b')");
    }
}

//! Splits long text into parts, for [`Routes::truncate`](crate::Routes::truncate).

/// Counts characters as the phone network does: a letter with a separate accent is two.
pub(crate) fn size(text: &str) -> usize {
    text.chars().count()
}

/// Splits `text` into parts of at most `width` characters.
///
/// A line that fits in one part is never cut, so the options of a menu stay whole. A longer line
/// breaks at a space, and a single word longer than `width` is cut.
pub(crate) fn parts(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut rest = text.trim();
    let mut parts = Vec::new();

    while size(rest) > width {
        let part = next_part(rest, width);
        parts.push(part.to_owned());
        rest = rest[part.len()..].trim_start();
    }

    if !rest.is_empty() || parts.is_empty() {
        parts.push(rest.to_owned());
    }

    parts
}

fn next_part(rest: &str, width: usize) -> &str {
    let head = take(rest, width + 1);

    whole_lines(rest, head, width).or_else(|| whole_words(head)).unwrap_or_else(|| cut_word(rest, width))
}

fn take(text: &str, count: usize) -> &str {
    text.char_indices().nth(count).map_or(text, |(end, _)| &text[..end])
}

/// Returns `None` when the next line is too long for any part, so it has to be cut anyway.
fn whole_lines<'a>(rest: &str, head: &'a str, width: usize) -> Option<&'a str> {
    let end = head.rfind('\n')?;
    let next_line = rest[end + 1..].split('\n').next().unwrap_or_default();

    (size(next_line.trim()) <= width).then(|| head[..end].trim_end())
}

fn whole_words(head: &str) -> Option<&str> {
    let end = head.rfind(char::is_whitespace)?;
    let part = head[..end].trim_end();

    (!part.is_empty()).then_some(part)
}

/// A letter stays together with its accents.
fn cut_word(rest: &str, width: usize) -> &str {
    let part = take(rest, width);

    if !rest[part.len()..].starts_with(is_accent) {
        return part;
    }

    let letter = part.char_indices().rev().find(|(_, c)| !is_accent(*c)).map_or(0, |(at, _)| at);

    if letter > 0 {
        return &part[..letter];
    }

    let accents = rest[part.len()..].find(|c| !is_accent(c)).unwrap_or(rest.len() - part.len());

    &rest[..part.len() + accents]
}

fn is_accent(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}' | '\u{20D0}'..='\u{20FF}' | '\u{FE20}'..='\u{FE2F}')
}

#[cfg(test)]
mod tests {
    use super::parts;

    #[test]
    fn packs_words_up_to_the_width() {
        assert_eq!(parts("the quick brown fox", 10), ["the quick", "brown fox"]);
    }

    #[test]
    fn breaks_a_menu_between_its_lines() {
        assert_eq!(parts("one\ntwo\nthree", 100), ["one\ntwo\nthree"]);
        assert_eq!(parts("1.Airtime\n2.Data\n3.Bills\n4.Help", 18), ["1.Airtime\n2.Data", "3.Bills\n4.Help"]);
    }

    #[test]
    fn never_cuts_an_option_that_fits() {
        assert_eq!(parts("This is long text\n1. Buy now\n0. Back", 21), ["This is long text", "1. Buy now\n0. Back"]);
        assert_eq!(
            parts("Café moulu très fin\n1. Acheter\n0. Retour", 22),
            ["Café moulu très fin", "1. Acheter\n0. Retour"]
        );
        assert_eq!(parts("Beans\none two three four\n1. Buy", 17), ["Beans\none two", "three four\n1. Buy"]);
        assert_eq!(parts("Beans\r\n1. Buy now\r\n0. Back", 12), ["Beans", "1. Buy now", "0. Back"]);
    }

    #[test]
    fn counts_characters_and_keeps_accents_on_their_letter() {
        assert_eq!(parts("éééé éé", 4), ["éééé", "éé"]);
        assert_eq!(parts("ɔ\u{303}ɔ\u{303}ɔ\u{303}", 3), ["ɔ\u{303}"; 3]);
        assert_eq!(parts("ɔ\u{303}ɔ\u{303} ɔ\u{303}", 4), ["ɔ\u{303}ɔ\u{303}", "ɔ\u{303}"]);
        assert_eq!(parts("ɔ\u{303}", 1).concat(), "ɔ\u{303}");
    }

    #[test]
    fn cuts_a_word_that_is_too_long() {
        assert_eq!(parts("supercalifragilistic", 10), ["supercalif", "ragilistic"]);
    }

    #[test]
    fn blank_text_is_one_empty_part() {
        assert_eq!(parts("   ", 10), [""]);
    }
}

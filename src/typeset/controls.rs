//! Control characters replaced with U+FFFD, the one rule that keeps the text
//! kiri shows from sending escape sequences to the terminal.

/// What a line break or a tab becomes where a text replaces control
/// characters. Any other control character is always U+FFFD.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Special {
    /// Kept as it is.
    Kept,
    /// A space.
    Space,
    /// U+FFFD, as any other control character.
    Replacement,
}

/// `c` as a text shows it: a line break and a tab as `line_break` and `tab`
/// say, any other control character as U+FFFD, and every other character as
/// it is.
pub fn shown_char(c: char, line_break: Special, tab: Special) -> char {
    let special = match c {
        '\n' => line_break,
        '\t' => tab,
        c if c.is_control() => Special::Replacement,
        c => return c,
    };
    match special {
        Special::Kept => c,
        Special::Space => ' ',
        Special::Replacement => char::REPLACEMENT_CHARACTER,
    }
}

/// `text` as a text shows it, with each character as `shown_char` gives it.
pub fn shown(text: &str, line_break: Special, tab: Special) -> String {
    text.chars()
        .map(|c| shown_char(c, line_break, tab))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_break_and_a_tab_take_the_choice_given_and_other_controls_do_not() {
        assert_eq!(shown("a\nb\tc", Special::Kept, Special::Space), "a\nb c");
        assert_eq!(
            shown("a\nb\tc", Special::Replacement, Special::Replacement),
            "a\u{fffd}b\u{fffd}c"
        );
        assert_eq!(
            shown("a\u{1b}\u{9b}ä", Special::Kept, Special::Kept),
            "a\u{fffd}\u{fffd}ä"
        );
    }
}

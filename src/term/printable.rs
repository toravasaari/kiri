//! Control characters of a document replaced, so that text printed on
//! standard error cannot act on the terminal: done before a warning is
//! written. Direction controls and tag characters are replaced too, so that a
//! message cannot turn its text.

use crate::typeset::controls::{Special, shown};
use crate::typeset::hidden::disarmed;

/// `text` with every control character except newline and tab, every
/// direction control and every tag character outside a flag replaced by
/// U+FFFD. Text told on standard error may quote a document, such as an image
/// path or a formula's source, which must not send escape sequences to the
/// terminal.
pub fn printable(text: &str) -> String {
    disarmed(&shown(text, Special::Kept, Special::Kept)).into_owned()
}

#[cfg(test)]
mod tests {
    use super::printable;

    #[test]
    fn control_characters_become_replacement_characters() {
        assert_eq!(
            printable("a\x1bb\x07c\x7fd\u{9b}e"),
            "a\u{fffd}b\u{fffd}c\u{fffd}d\u{fffd}e"
        );
    }

    #[test]
    fn newline_tab_and_letters_stay() {
        assert_eq!(printable("a\n\tä"), "a\n\tä");
    }

    #[test]
    fn direction_controls_and_tag_characters_become_replacement_characters() {
        assert_eq!(printable("a\u{202e}b\u{e0041}c"), "a\u{fffd}b\u{fffd}c");
    }
}

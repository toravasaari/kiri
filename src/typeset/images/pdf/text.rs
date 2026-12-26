//! The text strings of a PDF as text: UTF-16, UTF-8 or the encoding PDF has
//! of its own.

/// The byte order marks a string of Unicode starts with.
const UTF_16_BE: [u8; 2] = [0xfe, 0xff];
const UTF_16_LE: [u8; 2] = [0xff, 0xfe];
const UTF_8: [u8; 3] = [0xef, 0xbb, 0xbf];

/// The characters of the bytes from 0x18 on in PDF's own encoding.
const ACCENTS: [char; 8] = [
    '\u{2d8}', '\u{2c7}', '\u{2c6}', '\u{2d9}', '\u{2dd}', '\u{2db}', '\u{2da}', '\u{2dc}',
];

/// Those of the bytes from 0x80 on, up to where it is Latin 1 again.
const SIGNS: [char; 33] = [
    '\u{2022}', '\u{2020}', '\u{2021}', '\u{2026}', '\u{2014}', '\u{2013}', '\u{192}', '\u{2044}',
    '\u{2039}', '\u{203a}', '\u{2212}', '\u{2030}', '\u{201e}', '\u{201c}', '\u{201d}', '\u{2018}',
    '\u{2019}', '\u{201a}', '\u{2122}', '\u{fb01}', '\u{fb02}', '\u{141}', '\u{152}', '\u{160}',
    '\u{178}', '\u{17d}', '\u{131}', '\u{142}', '\u{153}', '\u{161}', '\u{17e}', '\u{fffd}',
    '\u{20ac}',
];

/// The character that a language tag inside a string of Unicode starts and
/// ends with.
const ESCAPE: char = '\u{1b}';

/// The text string `bytes` as one line of at most `longest` characters:
/// white space is spaces, and there are no control characters. It is
/// decoded only as far as that.
pub(super) fn line(bytes: &[u8], longest: usize) -> String {
    if let Some(rest) = bytes.strip_prefix(&UTF_16_BE) {
        let (units, _) = rest.as_chunks();
        untagged(
            utf_16(units.iter().copied().map(u16::from_be_bytes)),
            longest,
        )
    } else if let Some(rest) = bytes.strip_prefix(&UTF_16_LE) {
        let (units, _) = rest.as_chunks();
        untagged(
            utf_16(units.iter().copied().map(u16::from_le_bytes)),
            longest,
        )
    } else if let Some(rest) = bytes.strip_prefix(&UTF_8) {
        let chunks = rest.utf8_chunks().flat_map(|chunk| {
            let damaged = (!chunk.invalid().is_empty()).then_some(char::REPLACEMENT_CHARACTER);
            chunk.valid().chars().chain(damaged)
        });
        untagged(chunks, longest)
    } else {
        shown(bytes.iter().map(|&byte| own(byte)), longest)
    }
}

/// The characters of `units`, those that are half a pair replaced.
fn utf_16(units: impl Iterator<Item = u16>) -> impl Iterator<Item = char> {
    char::decode_utf16(units).map(|read| read.unwrap_or(char::REPLACEMENT_CHARACTER))
}

/// [`shown`] of Unicode `text` with its language tags left out.
fn untagged(text: impl Iterator<Item = char>, longest: usize) -> String {
    let mut in_tag = false;
    let text = text.filter(move |&c| {
        in_tag ^= c == ESCAPE;
        !in_tag && c != ESCAPE
    });
    shown(text, longest)
}

/// The first `longest` characters of `text` that are shown, white space as
/// spaces.
fn shown(text: impl Iterator<Item = char>, longest: usize) -> String {
    text.map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control())
        .take(longest)
        .collect()
}

/// The character `byte` is in the encoding of PDF, which is Latin 1 but for
/// two ranges.
fn own(byte: u8) -> char {
    let at = |from: u8| usize::from(byte - from);
    match byte {
        0x18..=0x1f => ACCENTS[at(0x18)],
        0x80..=0xa0 => SIGNS[at(0x80)],
        _ => char::from(byte),
    }
}

#[cfg(test)]
mod tests;

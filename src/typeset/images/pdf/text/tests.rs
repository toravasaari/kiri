use super::*;

/// `text` in UTF-16, the high byte first, after its byte order mark.
fn utf_16_be(text: &str) -> Vec<u8> {
    let units = text.encode_utf16().flat_map(u16::to_be_bytes);
    UTF_16_BE.into_iter().chain(units).collect()
}

#[test]
fn a_string_is_read_in_the_encoding_it_is_in() {
    let text = "Žluťoučký 🐎 kůň";
    assert_eq!(line(&utf_16_be(text), 100), text);
    let units = text.encode_utf16().flat_map(u16::to_le_bytes);
    let little: Vec<u8> = UTF_16_LE.into_iter().chain(units).collect();
    assert_eq!(line(&little, 100), text);
    let utf_8: Vec<u8> = UTF_8.into_iter().chain(text.bytes()).collect();
    assert_eq!(line(&utf_8, 100), text);
}

#[test]
fn a_string_with_no_mark_is_in_the_encoding_of_pdf() {
    assert_eq!(
        line(b"caf\xe9 \x84 \x93\x94 \xa0 \x18\x1f", 100),
        "café — ﬁﬂ € ˘˜"
    );
    // The byte that starts a language tag in Unicode is an accent here.
    assert_eq!(line(b"a\x1bb\x1bc", 100), "a˙b˙c");
}

#[test]
fn a_language_tag_is_no_part_of_a_string_of_unicode() {
    assert_eq!(line(&utf_16_be("\u{1b}fi\u{1b}Kissa"), 100), "Kissa");
    let bytes = b"\xef\xbb\xbfa\x1ben-GB\x1bb";
    assert_eq!(line(bytes, 100), "ab");
}

#[test]
fn a_string_is_one_line_with_no_control_characters() {
    assert_eq!(line(b"a\tb\r\nc\x07\x7fd", 100), "a b  cd");
    assert_eq!(line(&utf_16_be("a\u{2028}b\u{9b}c"), 100), "a bc");
}

#[test]
fn a_string_is_cut_at_the_longest() {
    assert_eq!(line(b"abcdef", 3), "abc");
    assert_eq!(line(&utf_16_be("🐎🐎🐎"), 2), "🐎🐎");
    let utf_8: Vec<u8> = UTF_8.into_iter().chain("🐎🐎🐎".bytes()).collect();
    assert_eq!(line(&utf_8, 2), "🐎🐎");
}

#[test]
fn a_string_that_is_damaged_keeps_the_rest_of_it() {
    // Half a pair of surrogates, and half a character at the end.
    assert_eq!(line(b"\xfe\xff\xd8\x00\x00a\x00", 100), "\u{fffd}a");
    assert_eq!(line(b"\xef\xbb\xbfa\xffb", 100), "a\u{fffd}b");
    assert_eq!(line(b"", 100), "");
}

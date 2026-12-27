use proptest::prelude::*;

use super::*;
use crate::testing::props_config;
use crate::typeset::style::{Origin, Span, Style, push_at};

use Bidi::{Off, On};
use HiddenCharacters::{Keep, Mark};

/// `parts` as spans that show the text they make up, each in a style that no
/// neighbour has, so that they stay apart.
fn spans(parts: &[&str]) -> Vec<Span> {
    let (mut spans, mut at) = (Vec::new(), 0);
    for (index, part) in parts.iter().enumerate() {
        let style = Style {
            bold: index % 2 == 1,
            ..Style::default()
        };
        let end = at + part.len() as u32;
        push_at(&mut spans, part, &style, Origin::exact(0, at..end));
        at = end;
    }
    spans
}

/// The text of `parts` as the settings show it, with turned text between `[`
/// and `]` and a mark between `<` and `>`.
fn shown(parts: &[&str], place: Place, settings: (HiddenCharacters, Bidi)) -> String {
    let Some(marking) = Marking::new(settings.0, settings.1) else {
        return parts.concat();
    };
    let style = |span: Span, shown| {
        let text = match shown {
            Highlighted::Turned => format!("[{}]", span.text),
            Highlighted::Mark => format!("<{}>", span.text),
        };
        Span { text, ..span }
    };
    let pieces = marking.apply(spans(parts), place, false, style);
    pieces.iter().map(|span| span.text.as_str()).collect()
}

#[test]
fn each_pair_of_the_two_settings_shows_the_characters_its_own_way() {
    // A turned stretch with a hidden character in it, and one outside it.
    let code = "a\u{202E}b\u{200B}c\u{202C}d\u{E0041}\u{E0042}e";
    let of = |settings| shown(&[code], Place::Code, settings);
    assert_eq!(of((Mark, On)), "a[\u{202E}b]<▯>[c\u{202C}]d<▯>e");
    assert_eq!(of((Mark, Off)), "a<▯>b<▯>c<▯>d<▯>e");
    assert_eq!(of((Keep, On)), code);
    assert_eq!(of((Keep, Off)), "ab\u{200B}cd\u{E0041}\u{E0042}e");
}

#[test]
fn text_without_such_characters_stays_in_the_pieces_it_was_in() {
    for text in [["a", "b"], ["ä", "漢\u{200D}"]] {
        for settings in [(Mark, On), (Mark, Off), (Keep, Off)] {
            let marking = Marking::new(settings.0, settings.1).unwrap();
            let pieces = marking.apply(spans(&text), Place::Code, false, |_, _| {
                panic!("nothing is highlighted")
            });
            assert_eq!(pieces, spans(&text));
        }
    }
}

#[test]
fn turned_text_and_a_mark_go_on_over_several_pieces() {
    // The control is in one piece and what it turns in the next ones.
    assert_eq!(
        shown(&["a\u{202E}", "b", "c\u{202C}d"], Place::Code, (Mark, On)),
        "a[\u{202E}][b][c\u{202C}]d"
    );
    // One run of hidden characters over two pieces is one mark.
    assert_eq!(
        shown(&["a\u{E0041}", "\u{E0042}b"], Place::Code, (Mark, On)),
        "a<▯>b"
    );
}

#[test]
fn a_mark_shows_the_whole_of_the_characters_it_stands_for() {
    let marking = Marking::new(Mark, On).unwrap();
    let parts = ["a\u{E0041}", "\u{E0042}b"];
    let pieces = marking.apply(spans(&parts), Place::Code, false, |span, _| span);
    let origins: Vec<_> = (pieces.iter())
        .flat_map(|span| &span.origins)
        .map(|origin| (origin.shown.clone(), origin.doc.clone(), origin.exact))
        .collect();
    assert_eq!(
        origins,
        [(0..1, 0..1, true), (0..3, 1..9, false), (0..1, 9..10, true)]
    );
}

#[test]
fn a_picture_is_not_cut_and_parts_the_characters_on_its_sides() {
    let marking = Marking::new(Mark, On).unwrap();
    let picture = Span::image("alt\u{E0041}text", 3, Style::default());
    let mut pieces = spans(&["a\u{202E}\u{E0041}"]);
    pieces.push(picture.clone());
    pieces.extend(spans(&["\u{E0042}b"]));
    let mut turned = picture.clone();
    turned.style.reverse = true;
    let out = marking.apply(pieces, Place::TEXT, false, |span, shown| match shown {
        Highlighted::Turned => Span {
            style: Style {
                reverse: true,
                ..span.style
            },
            ..span
        },
        Highlighted::Mark => span,
    });
    let texts: Vec<&str> = out.iter().map(|span| span.text.as_str()).collect();
    assert_eq!(texts, ["a", "\u{202E}", "▯", "alt\u{E0041}text", "▯", "b"]);
    assert_eq!(out[3], turned);
}

#[test]
fn a_blank_of_no_width_is_marked_in_inline_code_and_not_beside_it() {
    let parts = ["a\u{200B}", "b\u{200B}"];
    assert_eq!(
        shown(
            &parts,
            Place::Text {
                code: std::slice::from_ref(&(4..8)),
                before: &[],
            },
            (Mark, On)
        ),
        "a\u{200B}b<▯>"
    );
}

#[test]
fn the_notices_follow_the_marks_and_the_start_of_a_file() {
    let code = "\u{FEFF}a\nb\u{202E}c\r\nd\u{200B}\n";
    let of = |hidden, bidi, starts| match Marking::new(hidden, bidi) {
        Some(marking) => marking.notices(code, starts),
        None => Vec::new(),
    };
    let turning = "⚠ line 2: direction controls reorder the text";
    assert_eq!(
        of(Mark, On, true),
        [turning, "⚠ line 3: 1 hidden character"]
    );
    assert_eq!(
        of(Mark, On, false),
        [turning, "⚠ lines 1, 3: 2 hidden characters"]
    );
    // With bidi off the control on line 2 is a hidden character too.
    assert_eq!(of(Mark, Off, true), ["⚠ lines 2-3: 2 hidden characters"]);
    assert_eq!(of(Mark, Off, false), ["⚠ lines 1-3: 3 hidden characters"]);
    assert!(of(Keep, On, false).is_empty());
    assert!(of(Keep, Off, false).is_empty());
}

fn part() -> impl Strategy<Value = String> {
    let character = prop_oneof![
        4 => "[a-c ]",
        1 => Just("\u{202E}".to_owned()),
        1 => Just("\u{202C}".to_owned()),
        1 => Just("\u{2066}".to_owned()),
        1 => Just("\u{2069}".to_owned()),
        2 => Just("\u{200B}".to_owned()),
        1 => Just("\u{E0041}".to_owned()),
        2 => Just("\u{FE0F}".to_owned()),
        1 => Just("1".to_owned()),
        1 => Just("\u{200D}".to_owned()),
        1 => Just("❤".to_owned()),
        1 => Just("é漢".to_owned()),
    ];
    prop::collection::vec(character, 1..6).prop_map(|parts| parts.concat())
}

proptest! {
    #![proptest_config(props_config())]

    /// However the highlighter cuts a line, the marked pieces are the same
    /// text, and each byte of it shows the byte it was made from.
    #[test]
    fn the_marked_text_is_the_same_however_the_line_was_cut(
        parts in prop::collection::vec(part(), 0..6),
        mark in any::<bool>(),
        on in any::<bool>(),
    ) {
        let settings = (if mark { Mark } else { Keep }, if on { On } else { Off });
        let Some(marking) = Marking::new(settings.0, settings.1) else {
            return Ok(());
        };
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        let line = parts.concat();
        let pieces = marking.apply(spans(&parts), Place::Code, false, |span, _| span);
        let text = text_of(&pieces);
        prop_assert_eq!(&text, &marking.code_text(&line, false));
        prop_assert_eq!(marking.changes_code(&line, false), text != line || {
            // Turned text is highlighted and keeps its characters.
            mark && on && !hidden::marks(&line, Place::Code, false).turned.is_empty()
        });
        let mut after = 0;
        for piece in &pieces {
            for origin in &piece.origins {
                prop_assert!(origin.doc.start >= after, "{:?}", pieces);
                after = origin.doc.end;
                let drawn = &piece.text[origin.shown.start as usize..origin.shown.end as usize];
                let doc = &line[origin.doc.start as usize..origin.doc.end as usize];
                match origin.exact {
                    true => prop_assert_eq!(drawn, doc),
                    false => prop_assert_eq!(drawn, MARK),
                }
            }
            let covered: u32 = piece.origins.iter().map(|o| o.shown.end - o.shown.start).sum();
            prop_assert_eq!(covered as usize, piece.text.len());
        }
    }
}

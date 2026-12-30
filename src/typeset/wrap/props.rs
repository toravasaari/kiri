//! Property tests of `wrap`: whatever the text and the width, the lines fit,
//! keep every character that is not a space, and collapse spaces as the
//! style says. They are the safety net of a faster wrapper.

use proptest::prelude::*;

use super::*;
use crate::testing::props_config;

/// Pieces of text that reach the wrapper's cases: words, wide, combining and
/// joined characters, long words, spaces and newlines.
fn piece() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => "[a-z]{1,8}",
        2 => Just(" ".to_owned()),
        1 => Just("   ".to_owned()),
        1 => Just("\n".to_owned()),
        1 => Just("漢字かな".to_owned()),
        1 => Just("😀".to_owned()),
        1 => Just("e\u{301}\u{301}".to_owned()),
        1 => Just("👨\u{200d}👩\u{200d}👧".to_owned()),
        1 => Just("🇫🇮".to_owned()),
        1 => Just("a\u{200b}b".to_owned()),
        1 => Just("https://example.com/a/very/long/path?with=query&and=more#anchor".to_owned()),
        1 => "\\PC{1,6}",
    ]
}

fn style(spaces: Spaces) -> Style {
    Style {
        spaces,
        ..Style::default()
    }
}

fn any_spaces() -> impl Strategy<Value = Spaces> {
    prop_oneof![
        3 => Just(Spaces::Collapse),
        1 => Just(Spaces::Keep),
        1 => Just(Spaces::KeepTogether),
        1 => Just(Spaces::KeepTogetherToEdges),
    ]
}

/// Spans of text, each in a style of its own.
fn spans() -> impl Strategy<Value = Vec<Span>> {
    proptest::collection::vec((piece(), any_spaces()), 0..14).prop_map(|parts| {
        (parts.into_iter())
            .map(|(text, spaces)| Span::new(&text, style(spaces)))
            .collect()
    })
}

/// Spans in the collapsing style only.
fn collapsing_spans() -> impl Strategy<Value = Vec<Span>> {
    proptest::collection::vec(piece(), 0..14).prop_map(|parts| {
        (parts.into_iter())
            .map(|text| Span::new(&text, style(Spaces::Collapse)))
            .collect()
    })
}

fn text(line: &[Span]) -> String {
    line.iter().map(|span| span.text.as_str()).collect()
}

fn letters(text: &str) -> Vec<char> {
    text.chars().filter(|c| !matches!(c, ' ' | '\n')).collect()
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    fn lines_fit_unless_one_grapheme_is_wider_than_the_width(
        spans in spans(),
        max in 1usize..40,
    ) {
        for line in wrap(&spans, max) {
            // A grapheme wider than the width stands alone, but a
            // grapheme without width, as a lone combining mark or a
            // zero-width space, may share its line.
            if width(&line) > max {
                let shown = text(&line);
                let wide = shown.graphemes(true).filter(|g| g.width() > 0).count();
                prop_assert_eq!(wide, 1, "line {:?} is wider than {}", shown, max);
            }
        }
    }

    #[test]
    fn the_lines_keep_every_character_that_is_not_a_space(
        spans in spans(),
        max in 1usize..40,
    ) {
        let input: String = spans.iter().map(|span| span.text.as_str()).collect();
        let lines: String = wrap(&spans, max).iter().map(|line| text(line)).collect();
        prop_assert_eq!(letters(&lines), letters(&input));
    }

    #[test]
    fn collapsing_spans_wrap_without_stray_spaces(
        spans in collapsing_spans(),
        max in 1usize..40,
    ) {
        for line in wrap(&spans, max) {
            let line = text(&line);
            prop_assert!(!line.starts_with(' '), "{line:?} starts with a space");
            prop_assert!(!line.ends_with(' '), "{line:?} ends with a space");
            prop_assert!(!line.contains("  "), "{line:?} has two spaces in a row");
        }
    }

    #[test]
    fn there_is_a_line_for_each_newline(spans in spans(), max in 1usize..40) {
        let newlines: usize = spans.iter().map(|span| span.text.matches('\n').count()).sum();
        prop_assert!(wrap(&spans, max).len() >= newlines);
    }
}

proptest! {
    #![proptest_config(props_config())]

    /// The lines of a plain text are counted as `wrap` makes them.
    #[test]
    fn the_rows_of_plain_text_are_those_wrap_makes(
        pieces in proptest::collection::vec(piece(), 0..12),
        max in 1usize..30,
    ) {
        let text: String = pieces.concat().replace('\n', " ");
        prop_assume!(!text.chars().any(char::is_control));
        let made = wrap(&[Span::new(&text, Style::default())], max).len();
        prop_assert_eq!(plain_rows(&text, max), made, "{:?} in {}", text, max);
    }
}

/// An image `columns` wide, whose alt text is `text`.
fn image(text: &str, style: Style, columns: u16) -> Span {
    use crate::typeset::images::ImageKey;
    use crate::typeset::images::size::{Placement, Shows, Size};
    let size = Size {
        width: u32::from(columns) * 10,
        height: 20,
        columns,
        rows: 1,
    };
    let placement = Placement::block(ImageKey::from("e.png"), size, Shows::Image);
    let embed = crate::typeset::style::Embed::new(std::rc::Rc::new(placement), 0, 1);
    Span::embed(text, style, embed)
}

/// Text in one of a few sizes: the normal one, three fractions that pack, and
/// one fraction that is a group of its own. Most of it is plain, and some is
/// bold, in a colour or in another kind of spaces, so that spans of one size
/// differ in style, and some spans are images, which no text joins.
fn sized_span() -> impl Strategy<Value = Span> {
    use crate::typeset::color::Color;
    use crate::typeset::size::{Fraction, HorizontalAlign, TextSize, VerticalAlign};
    let sizes = {
        let at = |numerator, denominator| {
            TextSize::new(1).unwrap().with_fraction(
                Fraction::new(numerator, denominator).unwrap(),
                VerticalAlign::Top,
            )
        };
        vec![
            TextSize::NORMAL,
            at(1, 2),
            at(1, 2),
            at(2, 3),
            at(5, 8),
            at(2, 3).as_one_group(HorizontalAlign::Left),
        ]
    };
    let colour = prop_oneof![
        5 => Just(None),
        1 => Just(Some(Color::Palette(1))),
        1 => Just(Some(Color::Rgb(200, 10, 10))),
    ];
    let bold = prop_oneof![3 => Just(false), 1 => Just(true)];
    let spaces = prop_oneof![
        4 => Just(Spaces::Collapse),
        1 => Just(Spaces::Keep),
        1 => Just(Spaces::KeepTogether),
        1 => Just(Spaces::KeepTogetherToEdges),
    ];
    let columns = prop_oneof![7 => Just(None), 1 => (1u16..5).prop_map(Some)];
    (
        piece(),
        proptest::sample::select(sizes),
        (bold, colour, spaces),
        columns,
    )
        .prop_map(|(text, size, (bold, fg, spaces), columns)| {
            let style = Style {
                size,
                bold,
                fg,
                spaces,
                ..Style::default()
            };
            match columns {
                Some(columns) => image(&text, style, columns),
                None => Span::new(&text, style),
            }
        })
}

/// The cells `line` takes with `gap` and then `word` appended, measured as
/// the wrapper did before it kept the packing of the last span: the last
/// span is cloned, the spans are merged into it, and the whole is measured
/// afresh. It is the reference of `Open::width_after` and `width_after`.
fn width_after_by_cloning(line: &[Span], used: usize, gap: &[Span], word: &[Span]) -> usize {
    if (gap.iter().chain(word)).all(|span| span.style.size.fraction().is_none()) {
        return used + width(gap) + width(word);
    }
    let mut tail: Vec<Span> = line.last().cloned().into_iter().collect();
    let before = width(&tail);
    for span in gap.iter().chain(word) {
        push_span(&mut tail, span.clone());
    }
    used + width(&tail) - before
}

proptest! {
    #![proptest_config(props_config())]

    /// A line that keeps the packing of its last span measures what is
    /// appended to it as the reference does, which clones the last span and
    /// measures it afresh, whatever was appended before, and leaves its
    /// packing as it was.
    #[test]
    fn an_open_line_measures_as_the_spans_of_the_line_do(
        spans in proptest::collection::vec(sized_span(), 0..10),
        gap in proptest::collection::vec(sized_span(), 0..3),
        word in proptest::collection::vec(sized_span(), 0..3),
    ) {
        let mut open = Open::default();
        for span in spans {
            let (used, fresh) = (width(&open.spans), open.spans.clone());
            let expected = width_after_by_cloning(&fresh, used, &gap, &word);
            prop_assert_eq!(open.width_after(used, &gap, &word), expected);
            prop_assert_eq!(width_after(&fresh, used, &gap, &word), expected);
            // Asking again gives the same: the packing was left alone.
            prop_assert_eq!(open.width_after(used, &gap, &word), expected);
            open.push(span);
            prop_assert_eq!(open.width_after(width(&open.spans), &[], &[]), width(&open.spans));
        }
    }
}

/// What `fill` did before it tried the spaces on one packing: the most
/// spaces that fit, each count measured afresh by cloning.
fn fill_by_cloning(spans: &mut Vec<Span>, max: usize, style: &Style) {
    let used = width(spans);
    let room = max.saturating_sub(used);
    let size = style.size;
    let (numerator, denominator) = (size.fraction()).map_or((1, 1), |fraction| {
        (fraction.numerator(), fraction.denominator())
    });
    let most =
        (room / usize::from(size.scale()) + 1) * usize::from(denominator) / usize::from(numerator);
    let spaces = (0..=most)
        .rev()
        .find(|&spaces| {
            let spaces = [Span::new(&" ".repeat(spaces), style.clone())];
            width_after_by_cloning(spans, used, &[], &spaces) <= used + room
        })
        .unwrap_or(0);
    crate::typeset::style::push(spans, &" ".repeat(spaces), style);
}

fn filled_like_the_reference(spans: &[Span], filler: &Style, max: usize) -> Result<(), String> {
    let (mut filled, mut expected) = (spans.to_vec(), spans.to_vec());
    fill(&mut filled, max, filler);
    fill_by_cloning(&mut expected, max, filler);
    let shown = |spans: &[Span]| -> Vec<(String, Style)> {
        (spans.iter())
            .map(|span| (span.text.clone(), span.style.clone()))
            .collect()
    };
    match shown(&filled) == shown(&expected) {
        true => Ok(()),
        false => Err(format!(
            "{:?} against {:?}",
            shown(&filled),
            shown(&expected)
        )),
    }
}

proptest! {
    #![proptest_config(props_config())]

    /// `fill` appends as many spaces as the reference, whatever the line
    /// ends in.
    #[test]
    fn fill_appends_the_spaces_the_reference_does(
        spans in proptest::collection::vec(sized_span(), 0..6),
        filler in sized_span(),
        max in 0usize..40,
    ) {
        prop_assert_eq!(filled_like_the_reference(&spans, &filler.style, max), Ok(()));
    }
}

#[test]
#[ignore = "slow"]
fn fill_appends_the_spaces_the_reference_does_at_a_small_fraction() {
    use crate::typeset::size::{Fraction, TextSize, VerticalAlign};
    let size = TextSize::new(1)
        .unwrap()
        .with_fraction(Fraction::new(1, 15).unwrap(), VerticalAlign::Top);
    let style = Style {
        size,
        ..Style::default()
    };
    let other = Style {
        bold: true,
        ..style.clone()
    };
    for max in [2, 6] {
        for spans in [
            vec![Span::new("abc", style.clone())],
            vec![
                Span::new("abc", other.clone()),
                Span::new("de", style.clone()),
            ],
            vec![Span::new("ab", Style::default())],
        ] {
            assert_eq!(
                filled_like_the_reference(&spans, &style, max),
                Ok(()),
                "{max}"
            );
        }
    }
}

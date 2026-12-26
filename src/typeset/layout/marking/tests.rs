use crate::typeset::caps::Capabilities;
use crate::typeset::color::Color;
use crate::typeset::driver::layout;
use crate::typeset::inputs::{Bidi, HiddenCharacters, Inputs};
use crate::typeset::parse::{file, parse};
use crate::typeset::style::{Line, Span, text};
use crate::typeset::theme::{AlertColor, AlertColors};

/// The colour of a warning on a dark page, and the panel of the code theme.
const WARNING: Color = Color::Rgb(0xd2, 0x99, 0x22);
const PANEL: Color = Color::Rgb(0x2b, 0x30, 0x3b);

/// Rust with a turned stretch, a mark in it, and a mark after it.
const CODE: &str = "let a = \"\u{202E}b\u{200B}c\u{202C}\";\u{E0041}\u{E0042}\n";

fn fenced(language: &str) -> String {
    format!("```{language}\n{CODE}```\n")
}

fn inputs() -> Inputs {
    Inputs::new(Capabilities::kitty(60))
}

/// The spans of the lines that `source` is laid out in.
fn spans(source: &str, inputs: &Inputs) -> Vec<Span> {
    let lines = layout(&parse(source), inputs);
    lines.into_iter().flat_map(|line| line.spans).collect()
}

/// The lines' text without the spaces round it, those that have some.
fn texts(lines: &[Line]) -> Vec<String> {
    (lines.iter())
        .map(|line| text(&line.spans).trim().to_owned())
        .filter(|text| !text.is_empty())
        .collect()
}

/// The text of the spans that `is` picks.
fn those(spans: &[Span], is: impl Fn(&Span) -> bool) -> String {
    let picked = spans.iter().filter(|span| is(span));
    picked.map(|span| span.text.as_str()).collect()
}

#[test]
fn code_that_turns_or_hides_is_highlighted_with_a_message_below_the_block() {
    for (language, whole) in [("rust", "rust"), ("", "")] {
        let inputs = inputs();
        let lines = layout(&parse(&fenced(language)), &inputs);
        let mut want = vec![
            "let a = \"\u{202E}b▯c\u{202C}\";▯",
            "⚠ line 1: characters that turn the text",
            "⚠ line 1: 3 hidden characters",
        ];
        if !whole.is_empty() {
            want.insert(0, whole);
        }
        assert_eq!(texts(&lines), want);
        let spans: Vec<Span> = lines.into_iter().flat_map(|line| line.spans).collect();
        assert_eq!(those(&spans, |span| span.style.bg == Some(WARNING)), "▯▯");
        let turned = those(&spans, |span| {
            !matches!(span.style.bg, None | Some(PANEL | WARNING))
        });
        assert_eq!(turned, "\u{202E}bc\u{202C}");
        // The messages are in the colour of the highlight.
        let messages: Vec<&Span> = (spans.iter())
            .filter(|span| span.text.starts_with('⚠'))
            .collect();
        assert!(messages.iter().all(|span| span.style.fg == Some(WARNING)));
    }
}

#[test]
fn each_pair_of_the_two_settings_shows_code_its_own_way() {
    use {Bidi::*, HiddenCharacters::*};
    let of = |hidden_characters, bidi| {
        let inputs = Inputs {
            hidden_characters,
            bidi,
            ..inputs()
        };
        texts(&layout(&parse(&fenced("")), &inputs))
    };
    let messages = [
        "⚠ line 1: characters that turn the text",
        "⚠ line 1: 3 hidden characters",
    ];
    let with = |code: &'static str| [&[code], &messages[..]].concat();
    assert_eq!(of(Mark, On), with("let a = \"\u{202E}b▯c\u{202C}\";▯"));
    assert_eq!(of(Mark, Off), with("let a = \"▯b▯c▯\";▯"));
    assert_eq!(of(Keep, On), [CODE.trim_end()]);
    assert_eq!(of(Keep, Off), ["let a = \"b\u{200B}c\";\u{E0041}\u{E0042}"]);
}

#[test]
fn without_a_colour_to_mix_the_highlight_is_reverse_video_in_the_blocks_colours() {
    let mut palette = inputs();
    palette.theme.alerts.colors = AlertColors::Terminal;
    let mut none = inputs();
    none.theme.alerts.warning = AlertColor::Color(None);
    let mut colourless = inputs();
    colourless.caps.color = false;
    for (what, inputs) in [
        ("palette", palette),
        ("none", none),
        ("NO_COLOR", colourless),
    ] {
        let spans = spans(&fenced("rust"), &inputs);
        let reversed: Vec<&Span> = spans.iter().filter(|span| span.style.reverse).collect();
        let text: String = reversed.iter().map(|span| span.text.as_str()).collect();
        // A mark is a cell of a palette colour, which needs no mixing.
        let want = match what {
            "palette" => "\u{202E}bc\u{202C}",
            _ => "\u{202E}b▯c\u{202C}▯",
        };
        assert_eq!(text, want, "{what}");
        // Every piece is in one colour, not in those of its tokens.
        let colours: Vec<_> = reversed.iter().map(|span| span.style.fg).collect();
        assert!(colours.windows(2).all(|pair| pair[0] == pair[1]), "{what}");
    }
}

#[test]
fn output_without_styling_has_the_characters_and_no_message() {
    let inputs = Inputs::new(Capabilities::plain(60));
    let lines = texts(&layout(&parse(&fenced("rust")), &inputs));
    assert_eq!(lines, [CODE.trim_end()]);
}

#[test]
fn a_byte_order_mark_is_marked_unless_it_starts_a_file() {
    let source = "\u{FEFF}a\n\u{FEFF}b\n";
    let of_file = texts(&layout(&file(source, None), &inputs()));
    assert_eq!(of_file, ["\u{FEFF}a", "▯b", "⚠ line 2: 1 hidden character"]);
    let fenced = format!("```\n{source}```\n");
    let in_fence = texts(&layout(&parse(&fenced), &inputs()));
    assert_eq!(in_fence, ["▯a", "▯b", "⚠ lines 1-2: 2 hidden characters"]);
}

#[test]
fn a_long_block_with_marks_on_every_other_line_has_one_line_of_each_kind_below_it() {
    let code = "a\u{200B}\u{202E}b\nc\n".repeat(700);
    let inputs = Inputs::new(Capabilities::kitty(80));
    let lines = texts(&layout(&parse(&format!("```\n{code}```\n")), &inputs));
    let messages: Vec<&String> = lines.iter().filter(|line| line.starts_with('⚠')).collect();
    assert_eq!(lines.len(), 1402, "each message is one line");
    assert_eq!(
        messages,
        [
            "⚠ lines 1, 3, 5, 7, 9 and 695 more: characters that turn the text",
            "⚠ lines 1, 3, 5, 7, 9 and 695 more: 700 hidden characters"
        ]
    );
}

/// `source` as it is written to a terminal of `inputs`.
fn written(source: &str, inputs: &Inputs) -> String {
    let sending = crate::present::adapter::Sending::default();
    let mut out = Vec::new();
    crate::present::render::render(&parse(source), inputs, (&sending, &mut 0), &mut out).unwrap();
    String::from_utf8(out).unwrap()
}

/// `inputs` with the characters that turn or hide text written as they are.
fn kept(inputs: Inputs) -> Inputs {
    Inputs {
        hidden_characters: HiddenCharacters::Keep,
        bidi: Bidi::On,
        ..inputs
    }
}

#[test]
fn a_document_without_such_characters_is_written_in_the_same_bytes_as_with_them_kept() {
    use crate::typeset::hidden::{Marks, Place, marks};
    use crate::typeset::reading::testing::{inputs as reading, kitty};
    let mut compared = 0;
    for path in crate::testing::documents() {
        let source = std::fs::read_to_string(&path).unwrap();
        if (source.lines()).any(|line| marks(line, Place::Code, false) != Marks::default()) {
            continue;
        }
        compared += 1;
        for make in [
            || Inputs::new(Capabilities::plain(80)),
            || Inputs::new(Capabilities::ansi(80)),
            || Inputs::new(Capabilities::kitty(80)),
            || reading(kitty(80)),
        ] {
            let (marked, kept) = (written(&source, &make()), written(&source, &kept(make())));
            assert!(marked == kept, "{}", path.display());
        }
    }
    assert!(compared > 30, "{compared} documents");
}

#[test]
fn output_without_styling_is_the_same_bytes_whatever_the_settings() {
    use {Bidi::*, HiddenCharacters::*};
    for (hidden_characters, bidi) in [(Mark, On), (Mark, Off), (Keep, On), (Keep, Off)] {
        let inputs = Inputs {
            hidden_characters,
            bidi,
            ..Inputs::new(Capabilities::plain(60))
        };
        assert_eq!(
            written(&format!("Before.\n\n{}", fenced("rust")), &inputs),
            format!("  Before.\n\n    {CODE}")
        );
    }
}

#[test]
fn the_message_below_a_whole_file_starts_and_wraps_where_its_code_does() {
    let notice = "⚠ line 1: characters that turn the text";
    // A line of code as wide as the message, so that both wrap alike.
    let code = format!("\u{202E}{}\n", "a".repeat(notice.chars().count()));
    for color in [false, true] {
        for language in [None, Some("rust")] {
            for width in 36..48 {
                let mut inputs = Inputs::new(Capabilities::kitty(width));
                inputs.caps.color = color;
                let lines = layout(&file(&code, language), &inputs);
                let rows: Vec<String> = lines.iter().map(|line| text(&line.spans)).collect();
                let of = rows.iter().position(|row| row.contains('⚠')).unwrap();
                let what = format!("{color} {language:?} {width}: {rows:?}");
                assert!(rows[of].starts_with('⚠'), "{what}");
                assert_eq!(rows.len() - of == 1, of == 1, "{what}");
            }
        }
    }
}

#[test]
fn the_language_label_is_marked_as_code_and_has_no_message_of_its_own() {
    use {Bidi::*, HiddenCharacters::*};
    let source = "```js\u{202E}\u{200B}x\nlet a = 1;\n```\n";
    for (hidden_characters, bidi, label) in [
        (Mark, On, "js\u{202E}▯x"),
        (Mark, Off, "js▯▯x"),
        (Keep, On, "js\u{202E}\u{200B}x"),
        (Keep, Off, "js\u{200B}x"),
    ] {
        let inputs = Inputs {
            hidden_characters,
            bidi,
            ..inputs()
        };
        let lines = layout(&parse(source), &inputs);
        assert_eq!(texts(&lines), [label, "let a = 1;"]);
        // The label's row is as wide as the box.
        let widths: Vec<usize> = (lines.iter())
            .map(|line| crate::typeset::wrap::width(&line.spans))
            .collect();
        assert!(widths.iter().all(|width| *width == widths[1]), "{widths:?}");
        let marks = those(&lines[0].spans, |span| span.style.bg == Some(WARNING));
        assert_eq!(marks.chars().count(), label.matches('▯').count());
    }
}

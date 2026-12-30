use crate::typeset::caps::Capabilities;
use crate::typeset::color::Color;
use crate::typeset::driver::layout;
use crate::typeset::inputs::{Bidi, HiddenCharacters, Inputs};
use crate::typeset::model::File;
use crate::typeset::parse::{file, parse};
use crate::typeset::style::{Line, Span, text};
use crate::typeset::theme::{AlertColor, AlertColors};

/// The colour of a warning on a dark page, and the panel of the code theme.
const WARNING: Color = {
    let [red, green, blue] = crate::typeset::reading::testing::WARNING;
    Color::Rgb(red, green, blue)
};
const PANEL: Color = Color::Rgb(0x28, 0x2c, 0x34);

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
            "⚠ line 1: direction controls reorder the text",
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
        "⚠ line 1: direction controls reorder the text",
        "⚠ line 1: 3 hidden characters",
    ];
    let with = |code: &'static str| [&[code], &messages[..]].concat();
    assert_eq!(of(Mark, On), with("let a = \"\u{202E}b▯c\u{202C}\";▯"));
    assert_eq!(
        of(Mark, Off),
        ["let a = \"▯b▯c▯\";▯", "⚠ line 1: 5 hidden characters"]
    );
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
        let turned = those(&spans, |span| span.style.reverse);
        // A mark is a cell of a palette colour, which needs no mixing.
        let want = match what {
            "palette" => "\u{202E}bc\u{202C}",
            _ => "\u{202E}b▯c\u{202C}▯",
        };
        assert_eq!(turned, want, "{what}");
        // Every piece is in one colour, not in those of its tokens.
        let colours: Vec<_> = reversed.iter().map(|span| span.style.fg).collect();
        assert!(colours.windows(2).all(|pair| pair[0] == pair[1]), "{what}");
    }
}

#[test]
fn output_without_styling_has_the_characters_and_no_message() {
    let inputs = Inputs::new(Capabilities::plain(60));
    let lines = texts(&layout(&parse(&fenced("rust")), &inputs));
    // The code is in a frame, whose top line has the name.
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(
        lines[0].starts_with('╭') && lines[0].ends_with(" rust ─╮"),
        "{lines:?}"
    );
    assert!(
        lines[1].starts_with(&format!("│ {}", CODE.trim_end())),
        "{lines:?}"
    );
    assert!(lines[1].ends_with(" │"), "{lines:?}");
    assert!(
        lines[2].starts_with('╰') && lines[2].ends_with('╯'),
        "{lines:?}"
    );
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
            "⚠ lines 1, 3, 5, 7, 9 and 695 more: direction controls reorder the text",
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
fn a_document_without_such_characters_is_written_in_the_same_bytes_as_with_them_kept__sampled() {
    use crate::typeset::hidden::{Marks, Place, marks};
    use crate::typeset::reading::testing::{inputs as reading, kitty};
    let mut compared = 0;
    let (documents, complete) = crate::testing::sampled_documents();
    for path in documents {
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
    assert!(!complete || compared > 30, "{compared} documents");
}

#[test]
fn output_without_styling_is_the_same_bytes_whatever_the_settings() {
    use {Bidi::*, HiddenCharacters::*};
    let mut bytes = None;
    for (hidden_characters, bidi) in [(Mark, On), (Mark, Off), (Keep, On), (Keep, Off)] {
        let inputs = Inputs {
            hidden_characters,
            bidi,
            ..Inputs::new(Capabilities::plain(60))
        };
        let out = written(&format!("Before.\n\n{}", fenced("rust")), &inputs);
        assert_eq!(bytes.get_or_insert_with(|| out.clone()), &out);
    }
    // The code is in a frame at the margin, with its name in the top line.
    let out = bytes.unwrap_or_default();
    assert!(out.starts_with("  Before.\n\n  ╭"), "{out:?}");
    assert!(out.contains(" rust ─╮\n  │ let a = "), "{out:?}");
    assert!(out.contains(" │\n  ╰"), "{out:?}");
}

#[test]
fn the_message_below_a_whole_file_starts_and_wraps_where_its_code_does() {
    let notice = "⚠ line 1: direction controls reorder the text";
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

/// Inputs for a page whose colour is known, so that colours mix into it.
fn on_a_page() -> Inputs {
    let mut inputs = inputs();
    inputs.caps.background = Some(PAGE);
    inputs
}

const PAGE: Color = Color::Rgb(0x10, 0x12, 0x16);

/// The hidden characters of running text on every way it comes to be drawn.
mod paths {
    use super::*;
    use crate::typeset::marking::paths::each_path;

    each_path!(is_marked);

    /// Checks that the text of `source` that turns has a background that the
    /// text round it does not have, and that a mark is in the place of the
    /// hidden character.
    fn is_marked(source: &str) {
        let spans = spans(source, &on_a_page());
        let whole = text(&spans);
        assert!(whole.contains("x\u{202E}ab\u{202C}y ▯z"), "{whole:?}");
        let ground = |letter: char| {
            let span = spans.iter().rfind(|span| span.text.contains(letter));
            let style = &span.unwrap().style;
            (style.bg, style.reverse)
        };
        assert_eq!(ground('▯'), (Some(WARNING), false));
        // On the palette yellow of `<mark>`, which does not mix, reversed.
        assert_ne!(ground('\u{202E}'), (None, false));
        assert_eq!(ground('\u{202E}'), ground('\u{202C}'));
        assert_ne!(ground('\u{202E}'), ground('y'));
    }
}

#[test]
fn a_selector_belongs_to_the_character_before_it_in_another_span() {
    for (source, marks) in crate::typeset::marking::paths::SELECTORS {
        // In narrow rows as well: the start of a row is not that of the text.
        for width in [60, 12, 5] {
            let mut inputs = on_a_page();
            inputs.caps.width = width;
            let whole = text(&spans(source, &inputs));
            assert_eq!(whole.matches('▯').count(), marks, "{source:?} {whole:?}");
        }
    }
}

#[test]
fn a_selector_is_marked_by_what_the_document_has_before_it_not_what_is_written_there() {
    use crate::typeset::marking::paths::{REWRITTEN, with_pictures};
    let mut drawn = 0;
    for (source, marks) in REWRITTEN {
        // Letters of a script made smaller or replaced, the address of a link
        // left out or written, code with and without padding, and pictures
        // drawn or not.
        for case in 0..32 {
            let is = |bit: u8| case & (1 << bit) != 0;
            let mut inputs = on_a_page();
            inputs.caps.text_sizing = is(0);
            inputs.caps.hyperlinks = is(1);
            inputs.caps.color = is(2);
            inputs.theme.inline_code_padding = is(3);
            if is(4) {
                inputs = with_pictures(inputs);
            }
            let spans = spans(source, &inputs);
            drawn += spans.iter().filter(|span| span.embed.is_some()).count();
            let whole = text(&spans);
            assert_eq!(
                whole.matches('▯').count(),
                marks,
                "{source:?} {case:05b} {whole:?}"
            );
        }
    }
    assert!(drawn > 0);
}

/// The text of `source` that is highlighted as turned.
fn turned(source: &str, inputs: &Inputs) -> String {
    let lit = |style: &crate::typeset::style::Style| {
        let own = [
            None,
            Some(WARNING),
            Some(PAGE),
            inputs.theme.mark.background,
        ];
        style.reverse || !own.contains(&style.bg)
    };
    those(&spans(source, inputs), |span| lit(&span.style))
}

#[test]
fn a_control_turns_the_text_of_the_inlines_after_it_to_the_end_of_its_paragraph() {
    // Over a soft wrap, a line break of the source and other styles, and not
    // past a hard break or into the next paragraph.
    let words = "word ".repeat(30);
    let source = format!("a *b\u{202E}c* **d**\n{words}e  \nf\n\ng\n");
    let found = turned(&source, &on_a_page());
    let letters: String = found.split(' ').collect();
    assert_eq!(letters, format!("\u{202E}cd{}e", "word".repeat(30)));
    // Every row that it wraps to has it.
    let rows = layout(&parse(&source), &on_a_page());
    let row = |line: &Line| line.spans.iter().any(|span| span.style.bg.is_some());
    let lit: Vec<bool> = rows.iter().map(row).collect();
    assert_eq!(lit, [true, true, true, false, false, false]);
}

#[test]
fn blanks_of_no_width_are_marked_in_inline_code_and_keys_only() {
    let source = "a\u{200B}b `c\u{200B}d` <kbd>e\u{200B}f</kbd> g\u{00AD}h\n";
    let lines = texts(&layout(&parse(source), &on_a_page()));
    let text = lines[0].replace('\u{a0}', "");
    assert_eq!(text, "a\u{200B}b c▯d e▯f g\u{00AD}h");
}

#[test]
fn each_pair_of_the_two_settings_shows_running_text_its_own_way() {
    use {Bidi::*, HiddenCharacters::*};
    let of = |hidden_characters, bidi| {
        let inputs = Inputs {
            hidden_characters,
            bidi,
            ..on_a_page()
        };
        let source = "a\u{202E}*b*\u{202C}\u{E0041}c\n";
        let text = texts(&layout(&parse(source), &inputs)).concat();
        (text, turned(source, &inputs))
    };
    let own = |text: &str, turned: &str| (text.to_owned(), turned.to_owned());
    assert_eq!(
        of(Mark, On),
        own("a\u{202E}b\u{202C}▯c", "\u{202E}b\u{202C}")
    );
    assert_eq!(of(Mark, Off), own("a▯b▯▯c", ""));
    assert_eq!(of(Keep, On), own("a\u{202E}b\u{202C}\u{E0041}c", ""));
    assert_eq!(of(Keep, Off), own("ab\u{E0041}c", ""));
}

#[test]
fn without_a_colour_to_mix_running_text_is_reversed_in_the_pages_colours() {
    let mut colourless = on_a_page();
    colourless.caps.color = false;
    // `inputs` does not know the page's colour.
    for inputs in [colourless, inputs()] {
        let source = "a \u{202E}b `c` <mark>d</mark> [e](u)\u{202C} f\n";
        let spans = spans(source, &inputs);
        let inside = spans.iter().filter(|span| span.style.reverse);
        let inside: Vec<&Span> = inside.collect();
        let reversed = those(&spans, |span| span.style.reverse);
        assert_eq!(
            reversed.replace(['`', '\u{a0}'], ""),
            "\u{202E}b c d e\u{202C}"
        );
        let own = |span: &&Span| span.style.fg.is_none() && span.style.bg.is_none();
        assert!(inside.iter().all(own), "{inside:?}");
    }
}

#[test]
fn reversed_turned_text_has_a_curly_underline_beside_text_that_is_reversed_too() {
    use crate::typeset::color::Underline;
    let mut colourless = on_a_page();
    colourless.caps.color = false;
    let mut none = on_a_page();
    none.theme.alerts.warning = AlertColor::Color(None);
    for mut inputs in [colourless, none] {
        for source in crate::typeset::marking::BESIDE_REVERSED {
            let spans = spans(source, &inputs);
            for span in spans.iter().filter(|span| !span.text.trim().is_empty()) {
                let turned = span.text.contains(['\u{202E}', 'x', '\u{202C}']);
                let curly = span.style.underline == Underline::Curly;
                assert_eq!(curly, turned, "{source:?}: {span:?}");
                assert!(span.style.reverse || !turned, "{source:?}: {span:?}");
            }
            // A straight line where the terminal has no other.
            for styled in [false, true] {
                inputs.caps.styled_underlines = styled;
                let written = written(source, &inputs);
                assert_eq!(written.contains("4:3"), styled, "{source:?}: {written:?}");
            }
        }
    }
}

#[test]
fn text_turned_in_a_warning_does_not_look_like_the_inline_code_there() {
    let source = "> [!WARNING]\n> a `code` \u{202E}turned\u{202C} b\n";
    let spans = spans(source, &on_a_page());
    let ground = |text: &str| {
        let span = spans.iter().find(|span| span.text.contains(text));
        span.unwrap().style.bg.unwrap()
    };
    assert_ne!(ground("code"), ground("turned"));
    assert_ne!(ground("turned"), ground(" b"));
}

#[test]
fn the_address_written_after_a_link_is_marked() {
    let mut inputs = on_a_page();
    inputs.caps.hyperlinks = false;
    let source = "[a](<http://b/\u{202E}c\u{E0041}>) d\n";
    let lines = texts(&layout(&parse(source), &inputs));
    assert_eq!(lines, ["a <http://b/\u{202E}c▯> d"]);
    // The address does not end what it turns.
    assert_eq!(turned(source, &inputs), "\u{202E}c> d");
}

#[test]
fn the_reason_that_a_diagram_was_not_drawn_is_marked_as_the_code_it_quotes() {
    use crate::typeset::images::{ImageError, ImageKey, diagram_look_for};
    let mut inputs = on_a_page();
    let look = diagram_look_for(&inputs.theme, &inputs.caps, true);
    let key = ImageKey::rendered("mermaid", "graph\n").with_look(look);
    let error = ImageError::Diagram {
        name: "diagram".into(),
        reason: "line 1:\n  a\u{202E}b\u{200B}\nc".into(),
    };
    inputs.images.insert(key, Err(error));
    let source = "```mermaid\ngraph\n```\n";
    let lines = texts(&layout(&parse(source), &inputs));
    let told = lines.iter().position(|line| line.starts_with('✗')).unwrap();
    assert_eq!(lines[told + 1..], ["a\u{202E}b▯", "c"]);
}

#[test]
fn an_error_in_place_of_a_file_is_marked() {
    use crate::typeset::model::{Block, Document};
    let error = Block::Error("a\u{202E}b.md: no such file".into());
    let lines = layout(&Document::new(vec![error]), &on_a_page());
    let spans = lines.into_iter().flat_map(|line| line.spans);
    let marked: Vec<Span> = spans.filter(|span| span.style.bg.is_some()).collect();
    assert_eq!(those(&marked, |_| true), "\u{202E}b.md: no such file");
}

#[test]
fn front_matter_shown_as_code_has_the_message_of_a_code_block() {
    use crate::typeset::inputs::FrontMatterStyle;
    let inputs = Inputs {
        front_matter: FrontMatterStyle::Code,
        ..on_a_page()
    };
    let source = "---\na: b\nc: d\u{200B}\u{202E}e\n---\n";
    let lines = texts(&layout(&parse(source), &inputs));
    assert_eq!(
        lines,
        [
            "yaml",
            "a: b",
            "c: d▯\u{202E}e",
            "⚠ line 2: direction controls reorder the text",
            "⚠ line 2: 1 hidden character"
        ]
    );
}

#[test]
fn a_heading_with_marks_is_text_where_its_image_is_loaded() {
    use crate::typeset::images::{ImageKey, Looks, Source, heading_words};
    use crate::typeset::inputs::heading_look;
    use crate::typeset::model::Block;
    use {Bidi::*, HiddenCharacters::*};
    let mut caps = crate::typeset::reading::testing::kitty(60);
    caps.text_sizing = false;
    let drawn = |title: &str, hidden_characters, bidi| {
        let mut inputs = Inputs {
            hidden_characters,
            bidi,
            ..Inputs::new(caps.clone())
        };
        let looks = Looks {
            headings: heading_look(
                inputs.headings,
                false,
                &inputs.theme,
                &caps,
                inputs.marking(),
            ),
            ..Looks::default()
        };
        let image = Source::Text {
            image: image::RgbaImage::new(40, 40),
            breaks: Vec::new(),
            ends: vec![4],
        };
        let document = parse(&format!("# {title}\n"));
        let Some(Block::Heading { content, .. }) = document.blocks.first() else {
            panic!("a heading: {title:?}");
        };
        let key = ImageKey::heading_of(1, heading_words(content), (10, 20));
        inputs
            .images
            .insert(key.with_look(looks.heading(1)), Ok(image));
        let lines = layout(&document, &inputs);
        lines.iter().any(|line| line.image.is_some())
    };
    let turned = "a\u{202E}b";
    assert!(drawn("ab", Mark, On));
    assert!(drawn(turned, Keep, On));
    assert!(!drawn(turned, Mark, On));
    assert!(!drawn(turned, Mark, Off));
    assert!(!drawn(turned, Keep, Off));
    // The words of a heading do not tell that a picture is before a selector.
    let after_a_picture = "![❤](a.png)\u{FE0F}";
    assert!(drawn("❤\u{FE0F}", Mark, On));
    assert!(!drawn(after_a_picture, Mark, On));
    assert!(drawn(after_a_picture, Keep, On));
}

/// Many paragraphs, lists, quotes and headings with marks.
fn long() -> String {
    let words =
        "wo\u{E0041}r\u{FE0F}d `c\u{200B}` **1**\u{FE0F}\u{200D}\u{FE0F} <sup>a</sup>\u{FE0F}"
            .repeat(12);
    let part = |n: usize| {
        format!(
            "## H{n} \u{202E}turned\n\n{words}\u{2067}open\n{words}\n\n- {words}\n- b\n\n\
             > {words}\n\n<h2 title=\"open>{words}</h2>\n\n"
        )
    };
    (0..60).map(part).collect()
}

#[test]
#[ignore = "slow"]
fn a_long_document_with_marks_has_the_rows_it_was_counted_to_have() {
    use crate::typeset::driver::{Content, laid, laid_measured};
    use crate::typeset::reading::testing::{inputs as reading, kitty};
    let document = parse(&long());
    let content = Content::Document(&document);
    for inputs in [on_a_page(), reading(kitty(80))] {
        let counted = laid_measured(content, 0, &inputs);
        assert_eq!(counted.len(), laid(content, &inputs).len());
    }
}

#[test]
fn running_text_without_styling_is_written_as_it_is() {
    let source =
        "# a\u{202E}b\n\nc \u{E0041}d `e\u{200B}f` [g](<u\u{202E}>)\n\n> h\u{2067}i\u{FE0F}\n";
    let inputs = Inputs::new(Capabilities::plain(60));
    assert_eq!(
        written(source, &inputs),
        "  # a\u{202E}b\n\n  c \u{E0041}d `e\u{200B}f` g <u\u{202E}>\n\n  > h\u{2067}i\u{FE0F}\n"
    );
}

/// `source` in `width` cells with inline code kept whole, as the text of
/// its lines.
fn with_code_whole(source: &str, width: u16, change: impl Fn(&mut Inputs)) -> Vec<String> {
    let mut inputs = Inputs::new(Capabilities::kitty(width));
    inputs.theme.inline_code_wrap = false;
    change(&mut inputs);
    let lines = layout(&parse(source), &inputs);
    lines.iter().map(|line| text(&line.spans)).collect()
}

#[test]
fn a_mark_in_inline_code_kept_whole_does_not_split_it() {
    let source = "aaaaaaaaaaaaaaaaaaaaaaaaaa `foo \u{E0041} bar` end\n";
    let lines = with_code_whole(source, 40, |_| {});
    let lines: Vec<&str> = lines.iter().map(|line| line.trim()).collect();
    assert_eq!(lines, ["aaaaaaaaaaaaaaaaaaaaaaaaaa", "foo ▯ bar\u{a0} end"]);
}

#[test]
fn lines_break_at_marks_in_text_kept_whole_as_at_a_letter() {
    // Where `~` is, a hidden character is marked as a letter would be; `{`
    // and `}` turn the text between them, and take no cell. Text of a
    // subscript is left out: small letters share cells, but not with a mark
    // in another colour, so there it is wider than a letter.
    let texts = [
        "words `foo ~ bar` end of it",
        "words `~ bar  ~ ` end `of ~` it",
        "words `foo {bar baz} x` end",
        "words `foo { bar ~ baz }` end",
        "words <kbd>foo ~ bar</kbd> end",
        "words <kbd>foo <b>b ~ c </b> <i> d{e f} </i></kbd> end",
        "words <mark>`foo { bar`</mark> `b } c` end",
        "words **`foo ~ bar`** *`b { c`* `d` end",
    ];
    for text in texts {
        let hidden = (text.replace('~', "\u{E0041}"))
            .replace('{', "\u{202E}")
            .replace('}', "\u{202C}");
        let letters = hidden.replace('\u{E0041}', "q");
        for width in 4..50 {
            for (padding, color) in [(true, true), (false, true), (true, false)] {
                let look = |inputs: &mut Inputs| {
                    inputs.theme.inline_code_padding = padding;
                    inputs.caps.color = color;
                };
                let marked = with_code_whole(&hidden, width, look);
                let plain = with_code_whole(&letters, width, |inputs| {
                    look(inputs);
                    inputs.hidden_characters = HiddenCharacters::Keep;
                });
                let marked: Vec<String> =
                    marked.iter().map(|line| line.replace('▯', "q")).collect();
                assert_eq!(marked, plain, "{text:?} at {width}, {padding} {color}");
            }
        }
    }
}

/// The hidden characters in the cells of tables.
mod tables;

/// The rule of the highlight, whatever lies under it and whatever the
/// colours are: a mark can be read on its own background, and turned text
/// does not look like the same text when it is not turned.
mod rule {
    use proptest::prelude::*;

    use super::*;
    use crate::testing::props_config;
    use crate::typeset::color::{Underline, VISIBLE};
    use crate::typeset::style::Style;
    use crate::typeset::theme::{CodeBackground, MarkTheme};

    /// What lies under the text, with the text where `@` is.
    const UNDER: [&str; 11] = [
        "a @ d",
        "a `@` d",
        "a <kbd>@</kbd> d",
        "<mark>a @ d</mark>",
        "<mark>a `@` d</mark>",
        "<mark>a [@](u) d</mark>",
        "> [!WARNING]\n> a @ `d`",
        "> [!NOTE]\n> <mark>a @ d</mark>",
        "```\na @ d\n```",
        // The second is on the stripe of every second row.
        "| a |\n|---|\n| b @ d |",
        "| a |\n|---|\n| b |\n| c @ d |",
    ];

    fn rgb() -> impl Strategy<Value = Color> {
        prop_oneof![
            any::<[u8; 3]>().prop_map(|[r, g, b]| Color::Rgb(r, g, b)),
            Just(Color::Rgb(0xff, 0xff, 0xff)),
            Just(Color::Rgb(0, 0, 0)),
            Just(Color::Rgb(0xcd, 0xcd, 0)),
            Just(WARNING),
        ]
    }

    fn color() -> impl Strategy<Value = Color> {
        prop_oneof![2 => rgb(), 1 => (0u8..16).prop_map(Color::Palette)]
    }

    fn looks() -> impl Strategy<Value = Inputs> {
        let page = (any::<bool>(), proptest::option::of(rgb()));
        let page = page.prop_map(|(light, other)| match light {
            true => (Color::Rgb(255, 255, 255), Color::Rgb(0, 0, 0)),
            false => (other.unwrap_or(PAGE), Color::Rgb(0xe5, 0xe5, 0xe5)),
        });
        let warning = prop_oneof![
            2 => Just(AlertColor::Auto),
            1 => Just(AlertColor::Color(None)),
            2 => color().prop_map(|color| AlertColor::Color(Some(color))),
        ];
        (
            proptest::option::weighted(0.8, page),
            warning,
            (any::<bool>(), any::<bool>(), proptest::bool::weighted(0.8)),
            proptest::option::of((color(), color())),
            proptest::option::of(proptest::option::of(color())),
        )
            .prop_map(|(page, warning, (terminal, told, colors), mark, chip)| {
                let mut inputs = inputs();
                if let Some((page, text)) = page {
                    inputs.caps.background = Some(page);
                    inputs.caps.foreground = Some(text);
                    let white = Color::Rgb(255, 255, 255);
                    let black = Color::Rgb(0, 0, 0);
                    inputs.caps.dark_background = Some(page.contrast(white) > page.contrast(black));
                }
                if told {
                    inputs.caps.palette =
                        std::array::from_fn(|index| Some(Color::xterm(index as u8)));
                }
                if terminal {
                    inputs.theme.alerts.colors = AlertColors::Terminal;
                }
                inputs.theme.alerts.warning = warning;
                inputs.caps.color = colors;
                if let Some((foreground, background)) = mark {
                    inputs.theme.mark = MarkTheme {
                        foreground: Some(foreground),
                        background: Some(background),
                    };
                }
                if let Some(chip) = chip {
                    inputs.theme.inline_code_background = CodeBackground::Color(chip);
                }
                inputs
            })
    }

    /// The text's colour and the background that `style` shows on the
    /// terminal of `inputs`, as they are likely to be where it did not say,
    /// and how it is underlined.
    fn seen(style: &Style, inputs: &Inputs) -> (Color, Color, Underline) {
        let caps = &inputs.caps;
        let (page, text) = match caps.dark_background {
            Some(false) => (Color::Rgb(255, 255, 255), Color::Rgb(0, 0, 0)),
            _ => (Color::Rgb(0, 0, 0), Color::Rgb(0xe5, 0xe5, 0xe5)),
        };
        let of = |color: Option<Color>, or: Option<Color>, guess| {
            color.or(or).unwrap_or(guess).rgb_or_xterm(&caps.palette)
        };
        let text = of(style.fg, caps.foreground, text);
        let page = of(style.bg, caps.background, page);
        match style.reverse {
            true => (page, text, style.underline),
            false => (text, page, style.underline),
        }
    }

    /// How the text `find` shows in `under`, with `text` in its place.
    fn shown(
        under: &str,
        text: &str,
        find: char,
        inputs: &Inputs,
    ) -> (Style, (Color, Color, Underline)) {
        let spans = spans(&format!("{}\n", under.replace('@', text)), inputs);
        let span = spans.iter().find(|span| span.text.contains(find));
        let style = span.unwrap_or_else(|| panic!("{spans:?}")).style.clone();
        let seen = seen(&style, inputs);
        (style, seen)
    }

    fn holds(under: &str, inputs: &Inputs) -> Result<(), TestCaseError> {
        let (style, (text, ground, _)) = shown(under, "\u{E0041}", '▯', inputs);
        // Reversed, it is as clear as the page's text is.
        let contrast = text.contrast(ground).unwrap();
        prop_assert!(
            style.reverse || contrast >= VISIBLE - 0.05,
            "a mark in {under:?} has {contrast}: {style:?}"
        );
        let (turned, after) = shown(under, "\u{202E}x\u{202C}", 'x', inputs);
        let (plain, before) = shown(under, "x", 'x', inputs);
        prop_assert!(
            after.1.stands_out_from(before.1) || after.2 != before.2,
            "turned text in {under:?} looks as other text does: {turned:?}, {plain:?}"
        );
        Ok(())
    }

    #[test]
    fn a_mark_is_read_and_turned_text_seen_in_the_colours_of_the_default_theme() {
        for (light, terminal, told, colors) in
            (0..16).map(|n| (n & 1 > 0, n & 2 > 0, n & 4 > 0, n & 8 > 0))
        {
            let mut inputs = on_a_page();
            inputs.caps.foreground = Some(Color::Rgb(0xe5, 0xe5, 0xe5));
            if light {
                inputs.caps.background = Some(Color::Rgb(255, 255, 255));
                inputs.caps.foreground = Some(Color::Rgb(0, 0, 0));
                inputs.caps.dark_background = Some(false);
            }
            if terminal {
                inputs.theme.alerts.colors = AlertColors::Terminal;
            }
            if told {
                inputs.caps.palette = std::array::from_fn(|index| Some(Color::xterm(index as u8)));
            }
            inputs.caps.color = colors;
            for under in UNDER {
                if let Err(error) = holds(under, &inputs) {
                    panic!(
                        "light {light}, terminal {terminal}, told {told}, colours {colors}: {error}"
                    );
                }
            }
        }
    }

    proptest! {
        #![proptest_config(props_config())]

        #[test]
        fn a_mark_is_read_and_turned_text_seen_whatever_the_colours(
            under in proptest::sample::select(&UNDER[..]),
            inputs in looks(),
        ) {
            holds(under, &inputs)?;
        }
    }
}

/// The lines of the header of a file named `name`, with its sticky row.
fn header(name: &str, inputs: &Inputs) -> (Vec<Line>, Line) {
    let files = [File {
        name: name.to_owned(),
        document: parse("Text\n").into(),
    }];
    let stream = crate::typeset::driver::files(&files, inputs);
    let header = &stream.blocks.headers()[&0];
    let sticky = header.sticky.clone();
    let lines = stream.lines.into_iter().take(header.rows).collect();
    (lines, sticky)
}

/// What the header of `name` shows, the bar and the spaces of its band aside.
fn named(name: &str, inputs: &Inputs) -> Vec<String> {
    let (lines, sticky) = header(name, inputs);
    (texts(&lines).iter())
        .chain(&texts(&[sticky]))
        .map(|row| row.trim_start_matches('▌').trim().to_owned())
        .filter(|row| !row.is_empty())
        .collect()
}

#[test]
fn a_file_name_in_a_header_is_marked_as_running_text_is() {
    use {Bidi::*, HiddenCharacters::*};
    let of = |hidden_characters, bidi, name: &str| {
        let inputs = Inputs {
            hidden_characters,
            bidi,
            ..inputs()
        };
        named(name, &inputs)
    };
    let name = "a\u{202E}b\u{E0041}.md";
    for (hidden_characters, bidi, shown) in [
        (Mark, On, "a\u{202E}b▯.md"),
        (Mark, Off, "a▯b▯.md"),
        (Keep, On, "a\u{202E}b\u{E0041}.md"),
        (Keep, Off, "ab\u{E0041}.md"),
    ] {
        assert_eq!(
            of(hidden_characters, bidi, name),
            [shown, shown],
            "{hidden_characters:?} {bidi:?}"
        );
    }
    // The directory and the name are one text, and a selector starts neither.
    let selectors = "\u{FE0F}❤\u{FE0F}/\u{FE0F}1\u{FE0F}.md";
    assert_eq!(named(selectors, &inputs()), ["▯❤\u{FE0F}/▯1\u{FE0F}.md"; 2]);
    // A blank of no width is left alone in running text.
    assert_eq!(named("a\u{200B}b.md", &inputs()), ["a\u{200B}b.md"; 2]);
    // The turned part is highlighted, in the header and in the sticky row.
    let (lines, sticky) = header(name, &inputs());
    for line in lines.iter().skip(1).take(1).chain([&sticky]) {
        let marked = those(&line.spans, |span| span.style.bg == Some(WARNING));
        assert_eq!(marked, "▯", "{line:?}");
        let turned = (line.spans.iter()).find(|span| span.text.contains('b'));
        assert!(
            turned.is_some_and(|span| span.style.bg.is_some() || span.style.reverse),
            "{line:?}"
        );
    }
}

#[test]
fn a_cut_file_name_with_marks_fits_the_window_in_the_sticky_row() {
    let mut inputs = inputs();
    inputs.caps = Capabilities::kitty(20);
    let name = format!("dir\u{202E}/{}\u{E0041}.md", "long".repeat(8));
    let (lines, sticky) = header(&name, &inputs);
    assert!(
        crate::typeset::wrap::width(&sticky.spans) <= 20,
        "{sticky:?}"
    );
    let shown = text(&sticky.spans);
    assert!(shown.contains("▯.md"), "{shown:?}");
    assert!(
        lines
            .iter()
            .all(|line| crate::typeset::wrap::width(&line.spans) <= 20),
        "{lines:?}"
    );
}

#[test]
fn a_file_name_without_styling_is_written_as_it_is() {
    let mut inputs = inputs();
    inputs.caps = Capabilities::plain(60);
    let (lines, _) = header("a\u{202E}b\u{E0041}.md", &inputs);
    assert_eq!(texts(&lines), ["==> a\u{202E}b\u{E0041}.md <=="]);
}

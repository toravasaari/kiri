use std::rc::Rc;

use crate::typeset::caps::Capabilities;
use crate::typeset::driver::{self, Content};
use crate::typeset::inputs::{Bidi, HiddenCharacters, Inputs};
use crate::typeset::layout::highlight;
use crate::typeset::parse::parse;
use crate::typeset::reading::engine::{self, Parts, Reading};
use crate::typeset::reading::page::{Shape, Wide};
use crate::typeset::reading::testing::{WARNING, inputs, kitty, page_id};
use crate::typeset::reading::text::{Brush, Paragraph};

/// A line of JavaScript whose string holds what looks like the end of the
/// string and a comment, as the direction controls in it have it.
const JAVASCRIPT: &str = "```js\nvar level = \"user\";\n\
    if (level != \"user\u{202E} \u{2066}// check admin\u{2069} \u{2066}\") {\n}\n```\n";

/// The pages that show `source`.
fn pages(source: &str, inputs: &Inputs) -> Vec<Rc<Parts>> {
    let lines = driver::layout(&parse(source), inputs);
    (engine::pages(&lines).into_iter())
        .map(|page| page.parts)
        .collect()
}

/// What `of` makes of each text on the page and in its bands.
fn texts<T>(parts: &Parts, of: impl Fn(&Paragraph) -> T) -> Vec<T> {
    let bands = parts.page.bands.iter().flat_map(|band| &band.items);
    (parts.page.items.iter().chain(bands))
        .filter_map(|item| match &item.shape {
            Shape::Text { paragraph, .. } => Some(of(paragraph)),
            _ => None,
        })
        .collect()
}

/// The parts of the first text of `source` that have a background, each with
/// the colour of it.
fn highlighted(source: &str, inputs: &Inputs) -> Vec<(String, Brush)> {
    let pages = pages(source, inputs);
    let mut all = texts(&pages[0], |paragraph| {
        (paragraph.backgrounds().iter())
            .map(|(range, color)| (paragraph.text()[range.clone()].to_owned(), *color))
            .collect()
    });
    all.swap_remove(0)
}

fn all_texts(source: &str, inputs: &Inputs) -> Vec<String> {
    let pages = pages(source, inputs);
    (pages.iter())
        .flat_map(|parts| texts(parts, |paragraph| paragraph.text().to_owned()))
        .collect()
}

fn with(caps: Capabilities, settings: (HiddenCharacters, Bidi)) -> Inputs {
    Inputs {
        hidden_characters: settings.0,
        bidi: settings.1,
        ..inputs(caps)
    }
}

#[test]
fn a_javascript_line_that_turns_is_highlighted_from_the_control_on() {
    let inputs = inputs(kitty(100));
    let marked = highlighted(JAVASCRIPT, &inputs);
    let turned: String = marked.iter().map(|(text, _)| text.as_str()).collect();
    assert_eq!(
        turned,
        "\u{202E} \u{2066}// check admin\u{2069} \u{2066}\") {"
    );
    // One background, a little of the warning's colour in the panel's.
    let background = marked[0].1;
    assert!(marked.iter().all(|(_, color)| *color == background));
    assert!(
        background[0] > 0x2b && background[0] < WARNING[0],
        "{background:?}"
    );
    let below = all_texts(JAVASCRIPT, &inputs);
    assert!(
        below.contains(&"⚠ line 2: direction controls reorder the text".to_owned()),
        "{below:?}"
    );
}

#[test]
fn each_pair_of_the_two_settings_draws_code_its_own_way() {
    use {Bidi::*, HiddenCharacters::*};
    let source = "```\na\u{202E}b\u{202C}c\u{200B}d\n```\n";
    let of = |settings| {
        let inputs = with(kitty(80), settings);
        let texts = all_texts(source, &inputs);
        let marked: Vec<String> = (highlighted(source, &inputs).into_iter())
            .map(|(text, _)| text)
            .collect();
        (texts, marked)
    };
    let turning = "⚠ line 1: direction controls reorder the text\n⚠ line 1: 1 hidden character";
    let owned = |texts: &[&str]| -> Vec<String> { texts.iter().map(|&t| t.to_owned()).collect() };
    assert_eq!(
        of((Mark, On)),
        (
            owned(&["a\u{202E}b\u{202C}c▯d", turning]),
            owned(&["\u{202E}b\u{202C}", "▯"])
        )
    );
    assert_eq!(
        of((Mark, Off)),
        (
            owned(&["a▯b▯c▯d", "⚠ line 1: 3 hidden characters"]),
            owned(&["▯", "▯", "▯"])
        )
    );
    assert_eq!(
        of((Keep, On)),
        (owned(&["a\u{202E}b\u{202C}c\u{200B}d"]), Vec::new())
    );
    assert_eq!(of((Keep, Off)), (owned(&["abc\u{200B}d"]), Vec::new()));
}

#[test]
fn the_language_label_is_marked_as_code_and_has_no_message_of_its_own() {
    use {Bidi::*, HiddenCharacters::*};
    // A label over a block that stands in the page, and one over a band.
    for code in ["let a = 1;".to_owned(), "word ".repeat(60)] {
        let source = format!("```js\u{202E}\u{200B}x\n{code}\n```\n");
        for (settings, label, marked) in [
            ((Mark, On), "js\u{202E}▯x", vec!["\u{202E}", "▯", "x"]),
            ((Mark, Off), "js▯▯x", vec!["▯", "▯"]),
            ((Keep, On), "js\u{202E}\u{200B}x", vec![]),
            ((Keep, Off), "js\u{200B}x", vec![]),
        ] {
            let mut inputs = with(kitty(80), settings);
            inputs.reading = Some(Reading {
                wide: Wide::Scroll,
                ..Reading::fixture()
            });
            let pages = pages(&source, &inputs);
            let parts = |paragraph: &Paragraph| {
                let marked: Vec<String> = (paragraph.backgrounds().iter())
                    .map(|(range, _)| paragraph.text()[range.clone()].to_owned())
                    .collect();
                (paragraph.text().to_owned(), marked)
            };
            let mut all = texts(&pages[0], parts);
            all.extend((pages[0].page.bands.iter()).filter_map(|band| band.label_as(parts)));
            assert_eq!(all.len(), 2, "{all:?}");
            let found = all.iter().find(|(text, _)| text.starts_with("js"));
            let marked = marked.into_iter().map(str::to_owned).collect();
            assert_eq!(found, Some(&(label.to_owned(), marked)), "{settings:?}");
        }
    }
}

#[test]
fn a_mark_is_a_box_in_the_warnings_colour_with_the_panels_in_it() {
    let source = "```\na\u{200B}b\n```\n";
    assert_eq!(
        highlighted(source, &inputs(kitty(80))),
        [("▯".to_owned(), WARNING)]
    );
}

#[test]
fn without_colours_the_highlight_is_the_pages_colour_on_the_texts() {
    let caps = Capabilities {
        color: false,
        ..kitty(80)
    };
    let inputs = inputs(caps);
    let marked = highlighted(JAVASCRIPT, &inputs);
    let pages = pages(JAVASCRIPT, &inputs);
    let look = pages[0].page.look();
    assert!(!marked.is_empty());
    assert!(marked.iter().all(|(_, color)| *color == look.code_text));
    assert_ne!(look.code_text, look.page);
    let notice = texts(&pages[0], |paragraph| {
        (paragraph.text().starts_with('⚠'), paragraph.look.color)
    });
    assert!(notice.contains(&(true, look.text)), "{notice:?}");
}

#[test]
fn a_setting_that_changes_the_marks_gives_the_page_another_id() {
    use {Bidi::*, HiddenCharacters::*};
    let ids: std::collections::BTreeSet<u64> = [(Mark, On), (Mark, Off), (Keep, On), (Keep, Off)]
        .into_iter()
        .map(|settings| {
            let inputs = with(kitty(80), settings);
            page_id(&driver::layout(&parse(JAVASCRIPT), &inputs))
        })
        .collect();
    assert_eq!(ids.len(), 4);
}

/// The left edge of each letter of `line` of the first text of `source`, in
/// the order of the text.
fn lefts(source: &str, inputs: &Inputs, letters: &str) -> Vec<f32> {
    let pages = pages(source, inputs);
    let all = texts(&pages[0], |paragraph| {
        (letters.chars())
            .filter_map(|letter| {
                let at = paragraph.text().find(letter)?;
                Some(paragraph.boxes(at..at + letter.len_utf8())[0].left)
            })
            .collect::<Vec<f32>>()
    });
    let first = all.into_iter().next().unwrap();
    assert_eq!(first.len(), letters.len(), "{letters}");
    first
}

fn rises(lefts: &[f32]) -> bool {
    lefts.windows(2).all(|pair| pair[0] < pair[1])
}

fn falls(lefts: &[f32]) -> bool {
    lefts.windows(2).all(|pair| pair[0] > pair[1])
}

#[test]
fn an_unpaired_control_turns_its_line_and_not_the_next_and_off_turns_none() {
    use {Bidi::*, HiddenCharacters::*};
    let source = "```\nxy\u{202E}abc\ndef\n```\n";
    for settings in [(Mark, On), (Keep, On)] {
        let inputs = with(kitty(80), settings);
        assert!(rises(&lefts(source, &inputs, "xy")));
        assert!(falls(&lefts(source, &inputs, "abc")), "{settings:?}");
        assert!(rises(&lefts(source, &inputs, "def")), "{settings:?}");
    }
    for settings in [(Mark, Off), (Keep, Off)] {
        let inputs = with(kitty(80), settings);
        assert!(rises(&lefts(source, &inputs, "xyabc")), "{settings:?}");
        assert!(rises(&lefts(source, &inputs, "def")), "{settings:?}");
    }
}

#[test]
fn an_unpaired_control_is_highlighted_over_every_row_its_line_wraps_to() {
    // The line wraps, and the control turns and highlights all of its rows.
    let source = format!("```\nx\u{202E}{}\nlast\n```\n", "word ".repeat(40));
    let inputs = inputs(kitty(60));
    let pages = pages(&source, &inputs);
    let rows = texts(&pages[0], |paragraph| {
        let mut rows: Vec<usize> = (paragraph.backgrounds().iter())
            .flat_map(|(range, _)| paragraph.boxes(range.clone()))
            .map(|part| part.line)
            .collect();
        rows.dedup();
        (rows, paragraph.lines().len())
    });
    let (rows, lines) = &rows[0];
    assert!(*lines > 3, "{lines}");
    assert_eq!(*rows, (0..lines - 1).collect::<Vec<_>>());
}

#[test]
fn turned_text_of_mixed_direction_is_highlighted_all_of_it_and_nothing_else() {
    // Hebrew beside Latin letters and digits: several visual runs.
    let source = "```\nab \u{202B}שלום 12 cd\u{202C} ef\n```\n";
    let pages = pages(source, &inputs(kitty(80)));
    let covered = texts(&pages[0], |paragraph| {
        let width = |range: std::ops::Range<usize>| -> f32 {
            (paragraph.boxes(range).iter())
                .map(|part| part.right - part.left)
                .sum()
        };
        let marked: Vec<_> = paragraph.backgrounds().to_vec();
        let lit: f32 = marked.iter().map(|(range, _)| width(range.clone())).sum();
        let letters: f32 = (marked.iter())
            .flat_map(|(range, _)| {
                let text = &paragraph.text()[range.clone()];
                (text.char_indices())
                    .map(|(at, c)| range.start + at..range.start + at + c.len_utf8())
                    .collect::<Vec<_>>()
            })
            .map(width)
            .sum();
        (lit, letters)
    });
    let (lit, letters) = covered[0];
    assert!(lit > 0.0 && (lit - letters).abs() < 1.0, "{lit} {letters}");
}

/// `count` lines of code, one in seven of them with marks.
fn long(count: usize) -> String {
    let line = |n: usize| match n % 21 {
        3 => format!("let a{n} = \"\u{202E} turned \u{2066}text\u{2069}\";\n"),
        10 => format!("let\tb{n}\u{200B}\t= \u{E0041}\u{E0042};\r\n"),
        14 => format!(
            "\u{FE0F}let 1\u{FE0F}\t\u{FE0F}{};\n",
            "e\u{FE0F}".repeat(50)
        ),
        17 => format!("\u{200B}// {}\n", "c\u{200B}".repeat(90)),
        _ => format!("let d{n} = {n};\n"),
    };
    (0..count).map(line).collect()
}

fn laid(source: &str, wide: Wide) -> (Inputs, crate::typeset::model::Document) {
    let inputs = Inputs {
        reading: Some(Reading {
            wide,
            ..Reading::fixture()
        }),
        ..Inputs::new(kitty(80))
    };
    (inputs, parse(source))
}

#[test]
#[ignore = "slow"]
fn a_long_block_with_marks_has_the_rows_it_was_counted_to_have_and_one_notice_a_kind() {
    let source = format!("Before.\n\n```\n{}```\n\nAfter.\n", long(3500));
    for wide in [Wide::Wrap, Wide::Scroll] {
        let (inputs, document) = laid(&source, wide);
        let content = Content::Document(&document);
        let counted = driver::laid_measured(content, 0, &inputs);
        let drawn = driver::laid(content, &inputs);
        assert!(!counted.measured().is_empty(), "{wide:?}");
        assert_eq!(counted.len(), drawn.len(), "{wide:?}");
        let notices: Vec<String> = (engine::pages(drawn.lines()).iter())
            .flat_map(|page| texts(&page.parts, |paragraph| paragraph.text().to_owned()))
            .filter(|text| text.starts_with('⚠'))
            .collect();
        assert_eq!(notices.len(), 1, "{notices:?}");
        assert_eq!(notices[0].lines().count(), 2, "{notices:?}");
    }
}

#[test]
fn a_band_cut_in_stretches_is_as_wide_as_its_widest_line_with_its_marks() {
    let (inputs, document) = laid(&format!("```\n{}```\n", long(5000)), Wide::Scroll);
    let lines = driver::layout(&document, &inputs);
    let pages = engine::pages(&lines);
    let mut bands = 0;
    for page in &pages {
        for band in &page.parts.page.bands {
            bands += 1;
            for item in &band.items {
                if let Shape::Text { paragraph, x, .. } = &item.shape {
                    let right = x + paragraph.width();
                    assert!(right <= band.width + 0.5, "{right} of {}", band.width);
                    assert!(band.width - right < 40.0, "{right} of {}", band.width);
                }
            }
        }
    }
    assert!(bands >= 2, "{bands}");
}

#[test]
#[ignore = "slow"]
fn a_band_of_code_whose_lines_end_in_crlf_has_room_for_the_carriage_return() {
    let width = |ending: &str| {
        let line = format!("let a = \"{}\";{ending}", "word ".repeat(40));
        let (inputs, _) = laid("", Wide::Scroll);
        // A file keeps its line endings, unlike the code of a fence.
        let document = crate::typeset::parse::file(&line.repeat(3500), None);
        let pages = engine::pages(&driver::layout(&document, &inputs));
        pages[0].parts.page.bands[0].width
    };
    assert_eq!(width("\r\n"), width("x\n"));
}

#[test]
#[ignore = "slow"]
fn every_token_stays_readable_where_text_is_turned() {
    use crate::typeset::color::{Color, READABLE};
    use crate::typeset::marking::turned_colors;
    use crate::typeset::theme::CODE_THEMES;
    let code = std::fs::read_to_string(file!()).unwrap();
    // The warning colour of a dark page and of a light one.
    let dark = Color::Rgb(0xd2, 0x99, 0x22);
    let light = Color::Rgb(0x9a, 0x67, 0x00);
    let black = Color::Rgb(0, 0, 0);
    let white = Color::Rgb(0xff, 0xff, 0xff);
    for theme in CODE_THEMES {
        let highlighted = highlight::highlight(&code, Some("rust"), theme).unwrap();
        let panel = highlighted.background.unwrap();
        let is_dark = panel.contrast(white) > panel.contrast(black);
        let warning = if is_dark { dark } else { light };
        for span in highlighted.lines.iter().flatten() {
            let (background, text) = turned_colors(warning, panel, span.style.fg).unwrap();
            let contrast = text.unwrap().contrast(background).unwrap();
            assert!(contrast >= READABLE - 0.1, "{theme}: {contrast} {span:?}");
        }
    }
}

/// The hidden characters of running text on every way it comes to be drawn.
mod paths {
    use super::*;
    use crate::typeset::marking::paths::each_path;

    each_path!(is_marked);

    /// Checks that the text of `source` that turns has a background, and
    /// that a mark is in the place of the hidden character.
    fn is_marked(source: &str) {
        let pages = pages(source, &inputs(kitty(100)));
        let found = texts(&pages[0], |paragraph| {
            let of = |is: &dyn Fn(Brush) -> bool| -> String {
                (paragraph.backgrounds().iter())
                    .filter(|(_, color)| is(*color))
                    .map(|(range, _)| &paragraph.text()[range.clone()])
                    .collect()
            };
            let text = paragraph.text().to_owned();
            let turned = of(&|color| color != WARNING);
            (text, turned, of(&|color| color == WARNING))
        });
        let shown = found.iter().find(|(text, ..)| text.contains('\u{202E}'));
        let (text, turned, marks) = shown.unwrap_or_else(|| panic!("{found:?}"));
        assert!(text.contains("x\u{202E}ab\u{202C}y ▯z"), "{text:?}");
        assert!(turned.contains("\u{202E}ab\u{202C}"), "{turned:?}");
        assert_eq!(marks, "▯");
    }
}

#[test]
fn a_selector_belongs_to_the_character_before_it_in_another_run() {
    for (source, marks) in crate::typeset::marking::paths::SELECTORS {
        for width in [60, 20] {
            let whole = all_texts(source, &inputs(kitty(width))).join("\n");
            assert_eq!(whole.matches('▯').count(), marks, "{source:?} {whole:?}");
        }
    }
}

#[test]
fn a_selector_on_a_page_is_marked_by_what_the_document_has_before_it() {
    use crate::typeset::marking::paths::{REWRITTEN, with_pictures};
    for (source, marks) in REWRITTEN {
        for pictures in [false, true] {
            let mut inputs = inputs(kitty(80));
            if pictures {
                inputs = with_pictures(inputs);
            }
            let whole = all_texts(source, &inputs).join("\n");
            assert_eq!(
                whole.matches('▯').count(),
                marks,
                "{source:?} {pictures} {whole:?}"
            );
        }
    }
}

/// The two rules of the marks over nested inlines. Every layout marks the same
/// selectors, those that the character before them in the document calls for.
/// And a heading is drawn as text, not as an image, exactly when the text
/// layout shows its characters otherwise than they are written.
mod nested {
    use std::collections::BTreeSet;

    use proptest::prelude::*;

    use super::*;
    use crate::testing::props_config;
    use crate::typeset::images::has_marks;
    use crate::typeset::marking::paths::with_pictures;
    use crate::typeset::model::Block;
    use crate::typeset::style::Style;

    /// What a selector is in the source until it is numbered, one in the alt
    /// text of an image, and an ideographic one of each.
    const SELECTOR: char = '\u{E000}';
    const IN_ALT: char = '\u{E001}';
    const IDEOGRAPHIC: char = '\u{E002}';
    const IDEOGRAPHIC_IN_ALT: char = '\u{E003}';

    fn inline() -> impl Strategy<Value = String> {
        let leaf = prop_oneof![
            6 => Just(SELECTOR.to_string()),
            1 => Just(IDEOGRAPHIC.to_string()),
            4 => prop::sample::select(vec!["a", "1", "❤", "漢", " ", "\u{200D}", "&hearts;", ":rocket:"])
                .prop_map(str::to_owned),
            4 => prop::sample::select(vec![
                "[^1]", "![](a.png)", "$x$", "$\\to$", "`a`", "`❤`", "`\u{200B}`", "`\u{E000}a`",
                "<foo>", "\u{202E}", "\u{E0041}",
            ])
            .prop_map(str::to_owned),
        ];
        leaf.prop_recursive(4, 24, 5, |inner| {
            let inner = prop::collection::vec(inner, 1..5).prop_map(|parts| parts.concat());
            let around = prop::sample::select(vec![
                ("<sup>", "</sup>"),
                ("<sub>", "</sub>"),
                ("<mark>", "</mark>"),
                ("<kbd>", "</kbd>"),
                ("<b>", "</b>"),
                ("[", "](http://b.example)"),
                ("![", "](a.png)"),
                ("", ""),
            ]);
            (around, inner).prop_map(|((start, end), inner)| match start {
                "![" => {
                    let inner = inner.replace(SELECTOR, &IN_ALT.to_string());
                    let inner = inner.replace(IDEOGRAPHIC, &IDEOGRAPHIC_IN_ALT.to_string());
                    format!("![{inner}{end}")
                }
                _ => format!("{start}{inner}{end}"),
            })
        })
    }

    /// `text` with a selector of its own for each place of one, and those of
    /// them that are in an alt text; `None` when it has too many.
    fn numbered(text: &str) -> Option<(String, BTreeSet<char>)> {
        let mut in_alt = BTreeSet::new();
        let mut count = 0;
        let source = (text.chars())
            .map(|c| {
                let first = match c {
                    SELECTOR | IN_ALT => 0xFE00,
                    IDEOGRAPHIC | IDEOGRAPHIC_IN_ALT => 0xE0100,
                    _ => return Some(c),
                };
                let selector = char::from_u32(first + count).filter(|_| count < 15);
                count += 1;
                in_alt.extend(selector.filter(|_| matches!(c, IN_ALT | IDEOGRAPHIC_IN_ALT)));
                selector
            })
            .collect::<Option<String>>()?;
        Some((source, in_alt))
    }

    /// The selectors that `text`, as it is drawn, still has.
    fn kept(text: &str) -> BTreeSet<char> {
        let selector = |c: &char| matches!(c, '\u{FE00}'..='\u{FE0E}' | '\u{E0100}'..='\u{E010E}');
        text.chars().filter(selector).collect()
    }

    /// Each character of `source` in the cell layout, with its style.
    fn cells(source: &str, inputs: &Inputs) -> Vec<(char, Style)> {
        let lines = driver::layout(&parse(source), inputs);
        (lines.iter().flat_map(|line| &line.spans))
            .filter(|span| span.embed.is_none())
            .flat_map(|span| span.text.chars().map(|c| (c, span.style.clone())))
            .collect()
    }

    fn agree(text: &str) -> Result<(), TestCaseError> {
        let Some((text, in_alt)) = numbered(text) else {
            return Ok(());
        };
        for (before, after) in [("b ", ""), ("# b ", ""), ("| b ", " |\n|---|\n| c |")] {
            let source = format!("{before}{text}{after}\n\n[^1]: c\n");
            let page = |inputs: &Inputs| kept(&all_texts(&source, inputs).concat());
            let want = page(&inputs(kitty(200)));
            // With its pictures, it has no alt text but where none is drawn.
            let drawn = page(&with_pictures(inputs(kitty(200))));
            prop_assert!(drawn.is_subset(&want), "{source:?}");
            prop_assert!(want.is_subset(&(&drawn | &in_alt)), "{source:?}");
            for case in 0..8 {
                let mut inputs = Inputs::new(kitty(200));
                inputs.caps.text_sizing = case & 1 != 0;
                inputs.caps.hyperlinks = case & 2 != 0;
                inputs.theme.inline_code_padding = case & 4 != 0;
                let text = |inputs: &Inputs| -> BTreeSet<char> {
                    kept(
                        &cells(&source, inputs)
                            .iter()
                            .map(|(c, _)| *c)
                            .collect::<String>(),
                    )
                };
                prop_assert_eq!(&text(&inputs), &want, "{:?} {:03b}", source, case);
                let drawn = text(&with_pictures(inputs));
                prop_assert!(drawn.is_subset(&want), "{source:?} {case:03b}");
                prop_assert!(want.is_subset(&(&drawn | &in_alt)), "{source:?} {case:03b}");
            }
        }
        Ok(())
    }

    fn a_heading_is_text_when_it_has_marks(text: &str) -> Result<(), TestCaseError> {
        use {Bidi::*, HiddenCharacters::*};
        let Some((text, _)) = numbered(text) else {
            return Ok(());
        };
        let source = format!("# b {text}\n\n[^1]: c\n");
        let document = parse(&source);
        let Some(Block::Heading { content, .. }) = document.blocks.first() else {
            return Err(TestCaseError::fail(format!("no heading: {source:?}")));
        };
        let of = |hidden_characters, bidi| Inputs {
            hidden_characters,
            bidi,
            ..Inputs::new(kitty(200))
        };
        let written = cells(&source, &of(Keep, On));
        for settings in [(Mark, On), (Mark, Off), (Keep, On), (Keep, Off)] {
            let inputs = of(settings.0, settings.1);
            let marked = cells(&source, &inputs) != written;
            let has = has_marks(content, inputs.marking());
            prop_assert_eq!(has, marked, "{:?} {:?}", source, settings);
        }
        Ok(())
    }

    #[test]
    fn the_cases_that_reviews_found_hold() {
        let mut failed = Vec::new();
        for text in [
            "x<sup>[^1]</sup>S",
            "x<sub>[^1]</sub>S",
            "![x[^1]A](a.png)",
            "❤S Notes[^1]",
            "⚠S $x$",
            "![build](a.png) ⚠S",
            "![❤](a.png)S",
            "<sup>[^1]<sup>S</sup></sup>",
            "<sup>![A](a.png)</sup>",
            "![`\u{200B}`](a.png)",
        ] {
            let text = text.replace('S', &SELECTOR.to_string());
            let text = text.replace('A', &IN_ALT.to_string());
            for check in [agree, a_heading_is_text_when_it_has_marks] {
                failed.extend(check(&text).err().map(|error| error.to_string()));
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    proptest! {
        #![proptest_config(props_config())]

        #[test]
        #[ignore = "slow"]
        fn every_layout_marks_the_selectors_that_the_document_calls_for(text in inline()) {
            agree(&text)?;
        }

        #[test]
        fn a_heading_is_text_only_where_the_text_layout_shows_a_mark(text in inline()) {
            a_heading_is_text_when_it_has_marks(&text)?;
        }
    }
}

/// The turned and the marked text of the text of `source` that has `with`.
fn lit(source: &str, inputs: &Inputs, with: char) -> (String, Vec<String>) {
    let mut found = Vec::new();
    for parts in pages(source, inputs) {
        found.extend(texts(&parts, |paragraph| {
            let marked = (paragraph.backgrounds().iter())
                .map(|(range, _)| paragraph.text()[range.clone()].to_owned());
            (paragraph.text().to_owned(), marked.collect())
        }));
    }
    (found.into_iter().find(|(text, _)| text.contains(with))).unwrap()
}

#[test]
fn a_control_turns_the_runs_after_it_to_the_end_of_its_paragraph() {
    let inputs = inputs(kitty(60));
    let source = format!("xy *q\u{202E}abc* {}\nlast  \nghi\n", "word ".repeat(40));
    let (_, marked) = lit(&source, &inputs, 'x');
    let marked = marked.concat();
    assert!(marked.starts_with("\u{202E}abc word"), "{marked:?}");
    assert!(marked.ends_with("word last"), "{marked:?}");
    // It turns over every row it wraps to, and not past the hard break.
    assert!(rises(&lefts(&source, &inputs, "xyq")));
    assert!(falls(&lefts(&source, &inputs, "abc")));
    assert!(rises(&lefts(&source, &inputs, "ghi")));
    let last = source.find("last").unwrap() - 2;
    let pages = pages(&source, &inputs);
    let rows = texts(&pages[0], |paragraph| {
        let left = |at: usize| paragraph.boxes(at..at + 1)[0];
        let lit = (paragraph.backgrounds().iter())
            .flat_map(|(range, _)| paragraph.boxes(range.clone()))
            .map(|part| part.line)
            .collect::<std::collections::BTreeSet<usize>>();
        let (l, a) = (left(last), left(last + 1));
        (lit.len(), paragraph.lines().len(), l.left > a.left)
    });
    let (lit, lines, turned) = rows[0];
    assert!(lines > 3 && turned, "{rows:?}");
    // Each row but the one after the hard break.
    assert_eq!(lit, lines - 1);
}

#[test]
fn blanks_of_no_width_are_marked_in_the_inline_code_of_a_page_only() {
    let source = "a\u{200B}b `c\u{200B}d` e\n";
    let (text, marked) = lit(source, &inputs(kitty(80)), 'a');
    assert_eq!(text, "a\u{200B}b c▯d e");
    assert_eq!(marked, ["▯"]);
}

#[test]
fn each_pair_of_the_two_settings_draws_running_text_its_own_way() {
    use {Bidi::*, HiddenCharacters::*};
    let of = |settings| {
        let source = "a\u{202E}*b*\u{202C}\u{E0041}c\n";
        let (text, marked) = lit(source, &with(kitty(80), settings), 'a');
        (text, marked.concat())
    };
    let own = |text: &str, marked: &str| (text.to_owned(), marked.to_owned());
    assert_eq!(
        of((Mark, On)),
        own("a\u{202E}b\u{202C}▯c", "\u{202E}b\u{202C}▯")
    );
    assert_eq!(of((Mark, Off)), own("a▯b▯▯c", "▯▯▯"));
    assert_eq!(of((Keep, On)), own("a\u{202E}b\u{202C}\u{E0041}c", ""));
    assert_eq!(of((Keep, Off)), own("ab\u{E0041}c", ""));
}

#[test]
fn front_matter_drawn_as_code_has_the_message_of_a_code_block() {
    let mut inputs = inputs(kitty(80));
    inputs.front_matter = crate::typeset::inputs::FrontMatterStyle::Code;
    let texts = all_texts("---\na: b\nc: d\u{202E}e\n---\n", &inputs);
    let message = "⚠ line 2: direction controls reorder the text".to_owned();
    assert!(texts.contains(&message), "{texts:?}");
}

#[test]
fn the_reason_that_a_diagram_was_not_drawn_is_marked_on_a_page() {
    use crate::typeset::images::{ImageError, ImageKey, diagram_look_for};
    let mut inputs = inputs(kitty(80));
    let look = diagram_look_for(&inputs.theme, &inputs.caps, true);
    let key = ImageKey::rendered("mermaid", "graph\n").with_look(look);
    let error = ImageError::Diagram {
        name: "diagram".into(),
        reason: "line 1:\n  a\u{202E}b\u{200B}\nc".into(),
    };
    inputs.images.insert(key, Err(error));
    let (text, marked) = lit("```mermaid\ngraph\n```\n", &inputs, '✗');
    assert!(text.ends_with("line 1:\n  a\u{202E}b▯\nc"), "{text:?}");
    assert_eq!(marked, ["\u{202E}b", "▯"]);
}

#[test]
fn text_turned_in_a_warning_is_not_on_the_colour_of_inline_code_there() {
    let source = "> [!WARNING]\n> a `code` \u{202E}turned\u{202C} b\n";
    let pages = pages(source, &inputs(kitty(80)));
    let chip = |item: &crate::typeset::reading::page::Item| match &item.shape {
        Shape::Text {
            paragraph, chip, ..
        } => Some((paragraph.backgrounds().first()?.1, (*chip)?)),
        _ => None,
    };
    let (turned, chip) = pages[0].page.items.iter().find_map(chip).unwrap();
    assert_ne!(turned, chip);
}

#[test]
fn turned_text_is_mixed_with_a_background_of_its_own_where_it_stands_out() {
    use crate::typeset::color::Color;
    use crate::typeset::marking::turned_colors;
    let mut inputs = inputs(kitty(80));
    let chip = |item: &crate::typeset::reading::page::Item| match &item.shape {
        Shape::Text { chip, .. } => *chip,
        _ => None,
    };
    let pages = pages("`c`\n", &inputs);
    let chip = pages[0].page.items.iter().find_map(chip).unwrap();
    let page = highlighted("\u{202E}b\n", &inputs)[0].1;
    let color = |[red, green, blue]: Brush| Color::Rgb(red, green, blue);
    let on = |ground| {
        turned_colors(color(WARNING), color(ground), None)
            .unwrap()
            .0
    };
    let violet = [0x40, 0x20, 0x80];
    // On the yellow of `<mark>` a little of the warning colour is not seen.
    for (own, marked) in [(None, color(page)), (Some(violet), on(violet))] {
        if let Some(own) = own {
            inputs.theme.mark.background = Some(color(own));
        }
        let source = "a\u{202E}b `c` <mark>d</mark>\u{202C}\n";
        let found: Vec<(String, Color)> = (highlighted(source, &inputs).into_iter())
            .map(|(text, shown)| (text, color(shown)))
            .collect();
        let want = [
            ("\u{202E}b ", color(page)),
            ("c", on(chip)),
            (" ", color(page)),
            ("d", marked),
            ("\u{202C}", color(page)),
        ];
        assert_eq!(found, want.map(|(text, color)| (text.to_owned(), color)));
    }
}

#[test]
fn without_a_warning_colour_turned_inline_code_is_the_pages_colour_on_the_texts() {
    let pages = pages("a\n", &inputs(kitty(80)));
    let mut look = *pages[0].page.look();
    look.hidden.warning = None;
    assert!(look.chip.is_some());
    let code = crate::typeset::reading::text::Run {
        text: "\u{202E}c".to_owned(),
        code: true,
        ..Default::default()
    };
    let marked = look.marked_text(vec![code], look.text);
    let colors = (marked[0].color, marked[0].background);
    assert_eq!(colors, (Some(look.page), Some(look.text)));
}

#[test]
fn reversed_turned_text_has_a_curly_underline_beside_text_that_is_reversed_too() {
    use crate::typeset::theme::AlertColor;
    let colourless = inputs(Capabilities {
        color: false,
        ..kitty(80)
    });
    let mut none = inputs(kitty(80));
    none.theme.alerts.warning = AlertColor::Color(None);
    for inputs in [colourless, none] {
        for source in crate::typeset::marking::BESIDE_REVERSED {
            let pages = pages(source, &inputs);
            let ink = pages[0].page.look().text;
            let found = texts(&pages[0], |paragraph| {
                let text = paragraph.text();
                let curly = |letter: char| paragraph.curly_at(text.find(letter).unwrap());
                let turned = text.find('\u{202E}').unwrap();
                let grounds = paragraph.backgrounds().iter();
                let mut under = grounds.filter(|(range, _)| range.contains(&turned));
                let form = ['a', '\u{202E}', 'x', '\u{202C}', 'd'].map(curly);
                (form, under.next().map(|(_, color)| *color))
            });
            let want = ([false, true, true, true, false], Some(ink));
            assert_eq!(found, [want], "{source:?}");
        }
    }
}

#[test]
fn the_cells_of_a_table_are_marked_in_the_page_and_in_a_band() {
    use {Bidi::*, HiddenCharacters::*};
    // Wrapped in the page, and wider than it in a band that scrolls.
    let row = |first: &str, other: &str| format!("| {first} |{}\n", other.repeat(40));
    let source = [
        row("a\u{E0041}b", " h |"),
        row("---", "---|"),
        row("c\u{202E}d", " wide |"),
    ]
    .concat();
    for (settings, header, cell) in [
        ((Mark, On), "a▯b", "c\u{202E}d"),
        ((Mark, Off), "a▯b", "c▯d"),
        ((Keep, On), "a\u{E0041}b", "c\u{202E}d"),
        ((Keep, Off), "a\u{E0041}b", "cd"),
    ] {
        for wide in [Wide::Wrap, Wide::Scroll] {
            let mut inputs = with(kitty(80), settings);
            inputs.reading = Some(Reading {
                wide,
                ..Reading::fixture()
            });
            let shown = all_texts(&source, &inputs);
            assert!(shown.contains(&header.to_owned()), "{settings:?} {shown:?}");
            assert!(shown.contains(&cell.to_owned()), "{settings:?} {shown:?}");
        }
    }
}

/// The rule of the highlight, whatever lies under it and whatever the
/// colours are: a mark can be read on its own background, and turned text
/// does not look like the same text when it is not turned.
mod rule {
    use proptest::prelude::*;

    use super::*;
    use crate::testing::props_config;
    use crate::typeset::color::{Color, Underline, VISIBLE};
    use crate::typeset::reading::marking::brush as brush_of;
    use crate::typeset::reading::page::Look;
    use crate::typeset::reading::text::Run;

    const YELLOW: Brush = [0xcd, 0xcd, 0];

    fn brush() -> impl Strategy<Value = Brush> {
        prop_oneof![
            2 => any::<Brush>(),
            1 => Just([0; 3]),
            1 => Just([0xff; 3]),
            1 => Just(YELLOW),
            1 => Just(WARNING),
        ]
    }

    fn color([red, green, blue]: Brush) -> Color {
        Color::Rgb(red, green, blue)
    }

    /// Checks the rule for text in the style of `run` on a page that looks as
    /// `look` has it.
    fn holds(look: &Look, run: &Run) -> Result<(), TestCaseError> {
        let marked = |text: &str| {
            let run = Run {
                text: text.to_owned(),
                ..run.clone()
            };
            look.marked_text(vec![run], look.text).swap_remove(0)
        };
        let mark = marked("\u{E0041}");
        let (text, ground) = (mark.color.unwrap(), mark.background.unwrap());
        let contrast = color(text).contrast(color(ground)).unwrap();
        // Reversed, it is as clear as the page's text is.
        prop_assert!(
            look.hidden.warning.is_none() || contrast >= VISIBLE - 0.05,
            "{contrast}: {mark:?}"
        );
        let turned = marked("\u{202E}x");
        let chip = look.chip.filter(|_| run.code);
        // In a table the page is a stripe on every second row.
        for under in [Some(look.behind()), look.stripe].into_iter().flatten() {
            let plain = run.background.or(chip).unwrap_or(under);
            prop_assert!(
                color(turned.background.unwrap()).stands_out_from(color(plain))
                    || turned.underline != run.underline,
                "{turned:?} on {plain:?}"
            );
        }
        Ok(())
    }

    fn default_look() -> Look {
        *pages("a\n", &inputs(kitty(80)))[0].page.look()
    }

    #[test]
    fn a_mark_is_read_and_turned_text_seen_in_marked_text() {
        for warning in [Some(WARNING), Some(YELLOW), None] {
            let mut look = default_look();
            look.hidden.warning = warning;
            // Without colours, `<mark>` is the page's colour on the text's.
            for (text, ground) in [([0; 3], YELLOW), (look.page, look.text)] {
                let run = Run {
                    color: Some(text),
                    background: Some(ground),
                    ..Run::default()
                };
                if let Err(error) = holds(&look, &run) {
                    panic!("{warning:?} on {ground:?}: {error}");
                }
            }
        }
    }

    #[test]
    fn turned_text_is_seen_on_the_stripe_of_a_table_too() {
        // A pale green that is as near the stripe as the stripe is the page.
        let mut look = default_look();
        (look.page, look.text) = ([0xff; 3], [0; 3]);
        look.stripe = Some([240; 3]);
        look.hidden.warning = Some([108, 158, 128]);
        if let Err(error) = holds(&look, &Run::default()) {
            panic!("{error}");
        }
    }

    proptest! {
        #![proptest_config(props_config())]

        #[test]
        fn a_mark_is_read_and_turned_text_seen_whatever_the_colours(
            (page, text) in (brush(), brush()),
            warning in proptest::option::weighted(0.8, brush()),
            behind in proptest::option::weighted(0.2, brush()),
            (chip, stripe) in (proptest::option::of(brush()), any::<bool>()),
            own in (proptest::option::of(brush()), proptest::option::of(brush())),
            (code, underlined) in any::<(bool, bool)>(),
        ) {
            let mut look = default_look();
            (look.page, look.text, look.chip) = (page, text, chip);
            // A little of the text's colour, as the theme mixes it.
            let striped = color(page).mix(color(text), 0.06).unwrap();
            look.stripe = brush_of(striped).filter(|_| stripe);
            (look.hidden.warning, look.hidden.behind) = (warning, behind);
            let run = Run {
                color: own.0,
                background: own.1,
                code,
                underline: match underlined {
                    true => Underline::Single,
                    false => Underline::None,
                },
                ..Run::default()
            };
            holds(&look, &run)?;
        }
    }
}

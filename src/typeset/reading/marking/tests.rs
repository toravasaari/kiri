use std::rc::Rc;

use crate::typeset::caps::Capabilities;
use crate::typeset::driver::{self, Content};
use crate::typeset::inputs::{Bidi, HiddenCharacters, Inputs};
use crate::typeset::layout::highlight;
use crate::typeset::parse::parse;
use crate::typeset::reading::engine::{self, Parts, Reading};
use crate::typeset::reading::page::{Shape, Wide};
use crate::typeset::reading::testing::{inputs, kitty, page_id};
use crate::typeset::reading::text::{Brush, Paragraph};

/// The colour of a warning on a dark page.
const WARNING: Brush = [0xd2, 0x99, 0x22];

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
        below.contains(&"⚠ line 2: characters that turn the text".to_owned()),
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
    let turning = "⚠ line 1: characters that turn the text\n⚠ line 1: 1 hidden character";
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
        (owned(&["a▯b▯c▯d", turning]), owned(&["▯", "▯", "▯"]))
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
fn every_token_stays_readable_where_text_is_turned() {
    use crate::typeset::color::{Color, READABLE};
    use crate::typeset::marking::turned_colors;
    let code = std::fs::read_to_string(file!()).unwrap();
    for (theme, warning) in [
        ("base16-ocean.dark", Color::Rgb(0xd2, 0x99, 0x22)),
        ("base16-eighties.dark", Color::Rgb(0xd2, 0x99, 0x22)),
        ("base16-mocha.dark", Color::Rgb(0xd2, 0x99, 0x22)),
        ("Solarized (dark)", Color::Rgb(0xd2, 0x99, 0x22)),
        ("InspiredGitHub", Color::Rgb(0x9a, 0x67, 0x00)),
        ("base16-ocean.light", Color::Rgb(0x9a, 0x67, 0x00)),
        ("Solarized (light)", Color::Rgb(0x9a, 0x67, 0x00)),
    ] {
        let highlighted = highlight::highlight(&code, Some("rust"), theme).unwrap();
        let panel = highlighted.background.unwrap();
        for span in highlighted.lines.iter().flatten() {
            let (background, text) = turned_colors(warning, panel, span.style.fg).unwrap();
            let contrast = text.unwrap().contrast(background).unwrap();
            assert!(contrast >= READABLE - 0.1, "{theme}: {contrast} {span:?}");
        }
    }
}

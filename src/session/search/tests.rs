use super::*;
use crate::session::layers::{Highlights, stack};
use crate::typeset::caps::Capabilities;
use crate::typeset::driver::{Content, Stream, content};
use crate::typeset::inputs::{FrontMatterStyle, Inputs};
use crate::typeset::layers::{Look, Reach, paint};
use crate::typeset::layout::layers::Marks;
use crate::typeset::locate::Map;
use crate::typeset::model::{Block, Document, File};
use crate::typeset::parse::parse;
use crate::typeset::reading::engine::Reading;
use crate::typeset::reading::page::Wide;
use crate::typeset::theme::Theme;
use std::rc::Rc;

#[derive(Debug, Clone, Copy)]
enum Engine {
    Text(u16),
    Reading(u16, Wide),
}

const BOTH: [Engine; 3] = [
    Engine::Text(80),
    Engine::Reading(80, Wide::Wrap),
    Engine::Reading(80, Wide::Scroll),
];

fn inputs(engine: Engine) -> Inputs {
    match engine {
        Engine::Text(width) => Inputs::new(Capabilities::kitty(width)),
        Engine::Reading(width, wide) => Inputs {
            reading: Some(Reading {
                pictures: Default::default(),
                glyphs: Default::default(),
                fonts: Rc::new(crate::typeset::reading::Fonts::fixture()),
                wide,
                snap: false,
            }),
            ..Inputs::new(Capabilities {
                cell_pixels: Some((10, 20)),
                ..Capabilities::kitty(width)
            })
        },
    }
}

/// The text of `content`, as the state's edition has it.
fn text_of(content: Content) -> DocumentText {
    DocumentText::new(crate::session::edition::documents(content))
}

/// A search for `term` in `content` laid out with `inputs`, from the top
/// line `top`, and what it came from.
fn search_in(
    content_of: Content,
    inputs: &Inputs,
    (term, case, top): (&str, SearchCase, usize),
) -> (Search, Stream) {
    let stream = content(content_of, inputs);
    let map = Map::new(&stream.lines, &stream.blocks);
    let text = text_of(content_of);
    let search = Search::new((&map, &stream.lines), &text, term, (case, top), None);
    (search, stream)
}

/// The bytes of the text of line `line` that the matches of `search`
/// mark, left to right, each with whether it is the current one: what the
/// map says of where each match is shown.
fn on(search: &Search, stream: &Stream, line: usize) -> Vec<(Range<usize>, bool)> {
    let map = Map::new(&stream.lines, &stream.blocks);
    let mut found = Vec::new();
    for (range, current) in search.ranges() {
        for (at, bytes) in map.line_bytes(&range) {
            if at == line {
                found.push((bytes, current));
            }
        }
    }
    found.sort_by_key(|(bytes, _)| bytes.start);
    found
}

/// `n` with the lines `shown` in view; whether it went round the end.
fn forward(search: &mut Search, shown: Range<usize>) -> bool {
    go(search, Search::forward, shown)
}

/// `N` with the lines `shown` in view; whether it went round the start.
fn backward(search: &mut Search, shown: Range<usize>) -> bool {
    go(search, Search::backward, shown)
}

fn go(search: &mut Search, to: fn(&mut Search, &InView) -> Moved, lines: Range<usize>) -> bool {
    let map = Map::new(&[], &Default::default());
    match to(search, &InView { map: &map, lines }) {
        Moved::To { around } => around,
        Moved::Waits => panic!("a document has no pages to read"),
        Moved::Nowhere => false,
    }
}

/// How many matches `term` has in `source` in `engine`.
fn count(source: &str, engine: Engine, term: &str) -> usize {
    let document = parse(source);
    let (search, _) = search_in(
        Content::Document(&document),
        &inputs(engine),
        (term, SearchCase::Smart, 0),
    );
    search.matches.len()
}

/// `source` in a text window of `width` columns and `term`'s matches in
/// it: the line and the bytes of each, as the line's text says.
fn found_in_text(source: &str, width: u16, term: &str) -> Vec<(usize, Range<usize>)> {
    let document = parse(source);
    let (search, stream) = search_in(
        Content::Document(&document),
        &inputs(Engine::Text(width)),
        (term, SearchCase::Smart, 0),
    );
    (0..stream.lines.len())
        .flat_map(|line| {
            let on = on(&search, &stream, line);
            on.into_iter().map(move |(b, _)| (line, b))
        })
        .collect()
}

#[test]
fn a_match_is_kept_in_a_few_numbers_and_not_in_two_places_with_paths() {
    // A common term in a log of a million lines has millions of matches.
    assert!(
        std::mem::size_of::<Found>() <= 40,
        "{}",
        std::mem::size_of::<Found>()
    );
}

#[test]
fn a_term_is_found_in_a_table_cell_and_in_the_front_matter_that_is_shown() {
    let source =
        "---\ntitle: A needle\n---\n\n| a | b |\n|---|---|\n| one | needle |\n\nA needle.\n";
    for engine in BOTH {
        assert_eq!(count(source, engine, "needle"), 3, "{engine:?}");
    }
    // The cell is on the line of its row.
    let found = found_in_text(source, 80, "needle");
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found[0].0 < found[1].0 && found[1].0 < found[2].0);
}

#[test]
fn a_term_is_not_found_in_front_matter_that_is_hidden_or_shown_as_its_source() {
    let source = "---\ntitle: A needle\n---\n\nA needle.\n";
    let document = parse(source);
    for engine in BOTH {
        for (style, found) in [
            (FrontMatterStyle::Table, 2),
            (FrontMatterStyle::Hide, 1),
            (FrontMatterStyle::Code, 1),
        ] {
            let inputs = Inputs {
                front_matter: style,
                ..inputs(engine)
            };
            let (search, _) = search_in(
                Content::Document(&document),
                &inputs,
                ("needle", SearchCase::Smart, 0),
            );
            assert_eq!(search.matches.len(), found, "{engine:?} {style:?}");
            assert_eq!(search.count().map(|(_, total)| total), Some(found));
        }
    }
}

#[test]
fn a_term_across_the_wrap_of_a_line_is_found_in_the_text_layout_and_marked_on_both() {
    let source = "alpha beta gamma delta epsilon zeta eta theta\n";
    let document = parse(source);
    let inputs = inputs(Engine::Text(22));
    let (search, stream) = search_in(
        Content::Document(&document),
        &inputs,
        ("gamma delta epsilon", SearchCase::Smart, 0),
    );
    assert_eq!(search.matches.len(), 1);
    let lines: Vec<usize> = (0..stream.lines.len())
        .filter(|&line| !on(&search, &stream, line).is_empty())
        .collect();
    assert!(lines.len() >= 2, "{lines:?}");
    // The break between the lines is no part of either mark, and the
    // text each marks is the term's words.
    let marked: Vec<String> = lines
        .iter()
        .flat_map(|&line| {
            let text = crate::typeset::style::text(&stream.lines[line].spans);
            on(&search, &stream, line)
                .into_iter()
                .map(move |(bytes, _)| text[bytes].to_owned())
        })
        .collect();
    assert_eq!(marked.join(" "), "gamma delta epsilon");
    // Both lines are painted.
    let marks = Marks::new(&Theme::default(), &Capabilities::kitty(22));
    let highlights = Highlights {
        tint: None,
        search: Some(&search),
        fade: None,
        selected: None,
    };
    let map = Map::new(&stream.lines, &stream.blocks);
    let all = 0..stream.lines.len();
    let layers = stack(&highlights, &map, all.clone());
    let look = Look {
        marks: &marks,
        rgb: None,
        reach: Reach {
            columns: 22,
            behind_images: false,
        },
    };
    let painted = paint(&stream.lines, all, &map, &layers, &look);
    for &line in &lines {
        assert!(
            painted[line].spans.iter().any(|span| span.style.reverse),
            "line {line} is not painted: {:?}",
            painted[line]
        );
    }
    // The reading mode finds it too.
    assert_eq!(
        count(
            source,
            Engine::Reading(22, Wide::Wrap),
            "gamma delta epsilon"
        ),
        1
    );
}

#[test]
fn a_term_is_not_found_in_the_name_in_the_header_of_a_file() {
    let files = [
        File {
            name: "notes-needle.md".to_owned(),
            document: parse("First file.\n").into(),
        },
        File {
            name: "second.md".to_owned(),
            document: parse("A needle in the second file.\n").into(),
        },
    ];
    for engine in [Engine::Text(80), Engine::Reading(80, Wide::Wrap)] {
        let (search, stream) = search_in(
            Content::Files(&files),
            &inputs(engine),
            ("needle", SearchCase::Smart, 0),
        );
        assert_eq!(search.matches.len(), 1, "{engine:?}");
        let current = search.current().unwrap();
        assert_eq!(current.range.start.file, 1);
        assert!(current.line.is_some_and(|line| line < stream.lines.len()));
    }
}

#[test]
fn a_term_is_not_found_in_what_the_layout_makes_up_nor_in_what_kiri_says() {
    let source =
        "1. one\n2. two\n\n- [x] done\n\n```rust\nlet a = 1;\n```\n\n> [!NOTE]\n> Careful.\n";
    for engine in BOTH {
        for term in ["2.", "[x]", "rust", "NOTE", "Note", "[image", "# "] {
            assert_eq!(count(source, engine, term), 0, "{engine:?} {term:?}");
        }
        assert_eq!(count(source, engine, "careful"), 1, "{engine:?}");
    }
    let document = Document::new(vec![
        Block::Note("3 rows are left out".to_owned()),
        Block::Error("could not read".to_owned()),
        Block::Paragraph(vec![crate::typeset::model::Inline::Text("rows".to_owned())]),
    ]);
    for engine in BOTH {
        let (search, _) = search_in(
            Content::Document(&document),
            &inputs(engine),
            ("rows", SearchCase::Smart, 0),
        );
        assert_eq!(search.matches.len(), 1, "{engine:?}");
    }
}

#[test]
fn the_text_behind_a_picture_is_found_when_the_picture_is_not_drawn() {
    use crate::typeset::images::{ImageKey, Source};
    let code = "flowchart LR\n  a --> b\n";
    let source = format!(
        "before ![the alt](p.png) after\n\n$$x + needle$$\n\n```mermaid\n{code}```\n\n![lone alt](p.png)\n"
    );
    let document = parse(&source);
    for engine in [Engine::Text(60), Engine::Reading(60, Wide::Wrap)] {
        let drawn = |term: &str, draw: bool| {
            let mut with = inputs(engine);
            if draw {
                for key in [
                    ImageKey::from("p.png"),
                    ImageKey::rendered("math", "x + needle\n"),
                    ImageKey::rendered("mermaid", code),
                ] {
                    let key = with.drawn(key);
                    with.images.insert(
                        key,
                        Ok(Source::Raster((::image::RgbaImage::new(40, 40)).into())),
                    );
                }
            }
            let (search, _) = search_in(
                Content::Document(&document),
                &with,
                (term, SearchCase::Smart, 0),
            );
            search.matches.len()
        };
        for term in ["the alt", "lone alt", "needle", "flowchart"] {
            assert_eq!(drawn(term, true), 0, "{engine:?} {term:?} drawn");
            assert_eq!(drawn(term, false), 1, "{engine:?} {term:?} as text");
        }
        // What is around the picture is found either way.
        assert_eq!(drawn("after", true), 1, "{engine:?}");
    }
}

/// Terms that the fixtures and examples have, to find in both engines.
const TERMS: [&str; 8] = ["the", "e", "a b", "text", "code", "table", "|", "kiri"];

#[test]
fn both_engines_find_the_same_number_of_matches_in_every_fixture__sampled() {
    let mut total = 0;
    let (documents, complete) = crate::testing::sampled_documents();
    for path in documents {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let source = std::fs::read_to_string(&path).unwrap();
        for term in TERMS {
            let text = count(&source, Engine::Text(120), term);
            let page = count(&source, Engine::Reading(120, Wide::Wrap), term);
            let band = count(&source, Engine::Reading(120, Wide::Scroll), term);
            assert_eq!((text, band), (page, page), "{name} {term:?}");
            total += text;
        }
    }
    assert!(!complete || total > 2000, "{total}");
}

#[test]
fn a_match_in_a_page_is_on_the_row_of_its_line_of_text() {
    let filler = "words that fill a line ".repeat(20);
    let source = format!(
        "{filler} needle at the end of a long paragraph.\n\nShort.\n\n| a |\n|---|\n| needle |\n\n> [!NOTE]\n> Another needle.\n"
    );
    let document = parse(&source);
    let (search, stream) = search_in(
        Content::Document(&document),
        &inputs(Engine::Reading(80, Wide::Scroll)),
        ("needle", SearchCase::Smart, 0),
    );
    let (_, total) = search.count().unwrap();
    assert_eq!(total, 3);
    let rows: Vec<usize> = search
        .matches()
        .iter()
        .filter_map(|found| found.line)
        .collect();
    // Not on the first row of the long paragraph, but on the row of
    // the line of text the word is on, and the others below in order.
    assert!(rows[0] >= 3, "{rows:?}");
    assert!(rows[0] < rows[1] && rows[1] < rows[2], "{rows:?}");
    // None is a match in the spans of a line, which are marked there.
    assert!((0..stream.lines.len()).all(|row| on(&search, &stream, row).is_empty()));
    // The page's marks: all three, the first the current.
    let map = Map::new(&stream.lines, &stream.blocks);
    let page = crate::typeset::reading::engine::pages(&stream.lines);
    let marks: Vec<bool> = (search.ranges())
        .filter(|(range, _)| !map.page_spots(&page[0].parts, range).is_empty())
        .map(|(_, current)| current)
        .collect();
    assert_eq!(marks, [true, false, false]);
}

#[test]
fn a_match_in_a_scrolling_band_tells_where_in_the_band() {
    let long = "a".repeat(200);
    let document = parse(&format!("Text.\n\n```\n{long} needle\n```\n"));
    let (search, _) = search_in(
        Content::Document(&document),
        &inputs(Engine::Reading(80, Wide::Scroll)),
        ("needle", SearchCase::Smart, 0),
    );
    let across = search
        .current()
        .and_then(|found| found.band.clone())
        .expect("in a band");
    assert!(across.pixels.start > 1000 && across.pixels.end > across.pixels.start);
}

#[test]
fn the_current_match_stays_when_the_window_is_resized() {
    let source = "needle one\n\nneedle two\n\nneedle three\n".repeat(3);
    let document = parse(&source);
    for width in [60, 100, 30] {
        let (mut search, _) = search_in(
            Content::Document(&document),
            &inputs(Engine::Text(80)),
            ("needle", SearchCase::Smart, 0),
        );
        forward(&mut search, 0..100);
        forward(&mut search, 0..100);
        let range = search.current().unwrap().range.clone();
        assert_eq!(search.count(), Some((3, 9)));
        let narrow = inputs(Engine::Text(width));
        let stream = content(Content::Document(&document), &narrow);
        let map = Map::new(&stream.lines, &stream.blocks);
        let text = text_of(Content::Document(&document));
        let shown = (&map, &stream.lines[..]);
        let again = search.again(shown, &text, (SearchCase::Smart, 0), None, None);
        assert_eq!(again.current().unwrap().range, range, "{width}");
    }
}

#[test]
fn a_heading_shown_as_an_image_is_found_on_its_rows_and_a_term_across_its_lines_too() {
    let mut inputs = Inputs::new(Capabilities {
        text_sizing: false,
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(30)
    });
    inputs.theme = crate::typeset::theme::Theme::large_headings();
    let image = image::RgbaImage::from_pixel(900, 40, image::Rgba([200, 30, 30, 255]));
    let text = crate::typeset::images::Source::Text {
        image,
        breaks: vec![30, 60],
        ends: vec![28, 58, 90],
    };
    let key = inputs.drawn(crate::typeset::images::ImageKey::heading(
        1,
        "One two three",
        (10, 20),
    ));
    inputs.images.insert(key, Ok(text));
    let document = parse("# One two three\n");
    let found = |term| {
        let (search, stream) = search_in(
            Content::Document(&document),
            &inputs,
            (term, SearchCase::Smart, 0),
        );
        assert_eq!(stream.lines.len(), 6, "{:?}", stream.lines);
        search
            .matches
            .iter()
            .filter_map(|found| found.line)
            .collect::<Vec<_>>()
    };
    // Two rows for each of three lines of the image: a word is on the
    // first row of its line, and a term across two lines starts there.
    assert_eq!(found("one"), [0]);
    assert_eq!(found("two"), [2]);
    assert_eq!(found("three"), [4]);
    assert_eq!(found("two three"), [2]);
}

/// The matches `term` has in `source` in the text layout, with the
/// current one at `top`.
fn text_search(source: &str, term: &str, top: usize) -> Search {
    text_laid(source, term, top).0
}

/// As `text_search`, and the lines.
fn text_laid(source: &str, term: &str, top: usize) -> (Search, Stream) {
    let document = parse(source);
    search_in(
        Content::Document(&document),
        &inputs(Engine::Text(80)),
        (term, SearchCase::Smart, top),
    )
}

#[test]
fn finds_every_place_of_the_term_line_by_line() {
    let found = found_in_text("kiri and kiri\n\na kiri\n", 80, "kiri");
    let bytes: Vec<_> = found.iter().map(|(_, bytes)| bytes.clone()).collect();
    assert_eq!(bytes, [0..4, 9..13, 2..6]);
    assert_eq!(found[0].0, found[1].0);
    assert!(found[1].0 < found[2].0);
}

#[test]
fn finds_a_term_whose_style_changes_in_the_middle() {
    assert_eq!(found_in_text("a **ki**ri\n", 80, "kiri").len(), 1);
    let found = found_in_text("a **ki**ri\n", 80, "kiri");
    assert_eq!(found[0].1, 2..6);
}

#[test]
fn places_do_not_overlap() {
    let found = found_in_text("aaaa\n", 80, "aa");
    let bytes: Vec<_> = found.iter().map(|(_, bytes)| bytes.clone()).collect();
    assert_eq!(bytes, [0..2, 2..4]);
}

#[test]
fn a_term_without_upper_case_ignores_case_by_default() {
    let document = parse("Kiri KIRI kiri\n");
    let case = |term, case| {
        search_in(
            Content::Document(&document),
            &inputs(Engine::Text(80)),
            (term, case, 0),
        )
        .0
        .matches
        .len()
    };
    assert_eq!(case("kiri", SearchCase::Smart), 3);
    assert_eq!(case("Kiri", SearchCase::Smart), 1);
    assert_eq!(case("kiri", SearchCase::Literal), 1);
}

#[test]
fn a_no_break_space_matches_a_space() {
    let found = found_in_text("run\u{a0}make\u{a0}check\n", 80, "make check");
    assert_eq!(found[0].1, 5..16);
}

#[test]
fn places_are_in_bytes_of_the_original_text() {
    // `İ` is two bytes and lower-cases to two characters.
    let found = found_in_text("İ Äiti äiti\n", 80, "äiti");
    let bytes: Vec<_> = found.iter().map(|(_, bytes)| bytes.clone()).collect();
    assert_eq!(bytes, [3..8, 9..14]);
}

/// Lines `0..` of `kiri` paragraphs with one blank line between.
const PARAGRAPHS: &str = "kiri\n\na\n\nkiri kiri\n";

#[test]
fn a_search_starts_at_the_first_match_from_the_top_line() {
    let search = text_search(PARAGRAPHS, "kiri", 2);
    assert_eq!(search.term(), "kiri");
    assert_eq!(search.count(), Some((2, 3)));
    assert_eq!(search.current().unwrap().line, Some(4));
    let search = text_search(PARAGRAPHS, "kiri", 0);
    assert_eq!(search.current().unwrap().line, Some(0));
}

#[test]
fn a_search_with_no_match_below_the_top_starts_at_the_first() {
    let search = text_search("kiri\n\na\n", "kiri", 2);
    assert_eq!(search.current().unwrap().line, Some(0));
    let search = text_search("kiri\n\na\n", "xyz", 0);
    assert_eq!(search.current(), None);
    assert_eq!(search.count(), None);
}

#[test]
fn next_and_previous_go_around_the_ends() {
    let mut search = text_search("kiri\n\nkiri kiri\n", "kiri", 2);
    assert_eq!(search.count(), Some((2, 3)));
    assert!(!forward(&mut search, 0..4));
    assert_eq!(search.count(), Some((3, 3)));
    assert!(forward(&mut search, 0..4));
    assert_eq!(search.count(), Some((1, 3)));
    assert!(backward(&mut search, 0..4));
    assert_eq!(search.count(), Some((3, 3)));
    assert!(!backward(&mut search, 0..4));
    assert_eq!(search.count(), Some((2, 3)));
}

#[test]
fn next_and_previous_start_from_the_view_when_the_current_match_is_out_of_it() {
    let source = "kiri\n\na\n\nkiri\n\na\n\nkiri\n\na\n";
    let line = |search: &Search| search.current().unwrap().line;
    // Matches on the lines 0, 4 and 8. Scrolled away from the current
    // match to lines 3 to 5: the next match is the first in the view, the
    // previous the last above it.
    let mut search = text_search(source, "kiri", 0);
    assert!(!forward(&mut search, 3..6));
    assert_eq!(line(&search), Some(4));
    let mut search = text_search(source, "kiri", 8);
    assert!(!backward(&mut search, 3..6));
    assert_eq!(line(&search), Some(0));
    // With no match from the view down, or above it, around the end.
    let mut search = text_search(source, "kiri", 0);
    assert!(forward(&mut search, 9..11));
    assert_eq!(line(&search), Some(0));
    let mut search = text_search(source, "kiri", 8);
    assert!(backward(&mut search, 0..1));
    assert_eq!(line(&search), Some(8));
}

#[test]
fn next_and_previous_without_matches_stay() {
    let mut search = text_search("a\n", "kiri", 0);
    assert!(!forward(&mut search, 0..2));
    assert!(!backward(&mut search, 0..2));
    assert_eq!(search.current(), None);
}

#[test]
fn an_empty_term_finds_nothing() {
    assert_eq!(text_search("kiri\n", "", 0).count(), None);
}

#[test]
fn the_matches_on_a_line_tell_the_current_one() {
    let (mut search, stream) = text_laid("kiri\n\nkiri a kiri\n\nkiri\n", "kiri", 2);
    assert_eq!(on(&search, &stream, 2), [(0..4, true), (7..11, false)]);
    forward(&mut search, 0..5);
    assert_eq!(on(&search, &stream, 2), [(0..4, false), (7..11, true)]);
    assert_eq!(on(&search, &stream, 0), [(0..4, false)]);
    assert_eq!(on(&search, &stream, 1), []);
}

#[test]
#[ignore = "slow"]
fn a_search_over_reading_pages_let_go_finds_each_match_on_the_line_the_page_has_it() {
    let source: String = (0..1500)
        .map(|n| {
            format!(
                "## Section {n}\n\nA paragraph of section {n} with a needle, long enough to \
                 wrap over two lines.\n\n```\nlet wide = \"{}\"; // needle {n}\n```\n\n",
                "x".repeat(90)
            )
        })
        .collect();
    let document = parse(&source);
    let content = Content::Document(&document);
    let inputs = inputs(Engine::Reading(60, Wide::Scroll));
    let text = text_of(content);
    let whole = crate::typeset::driver::laid(content, &inputs);
    let laid = crate::typeset::driver::laid_measured(content, 0, &inputs);
    let stand_ins = (laid.lines().iter())
        .filter(|line| {
            matches!(
                line.measured.as_deref(),
                Some(crate::typeset::style::Measured::Page(_))
            )
        })
        .count();
    assert!(
        stand_ins > 100,
        "pages are let go: {stand_ins} stand-in lines"
    );
    let search = |laid: &crate::typeset::laid::Laid| {
        Search::new(
            (laid.map(), laid.lines()),
            &text,
            "needle",
            (SearchCase::Smart, 0),
            None,
        )
    };
    let (own, let_go) = (search(&whole), search(&laid));
    // Each match is on the line the page has it on, and in the same order;
    // where in a band a match is, the page that is let go does not say.
    let lines = |search: &Search| -> Vec<_> {
        (search.matches().into_iter())
            .map(|found| (found.range, found.line))
            .collect()
    };
    assert_eq!(lines(&let_go), lines(&own));
    assert!(own.matches().len() > 2000, "{}", own.matches().len());
    let in_bands = |search: &Search| {
        search
            .matches()
            .iter()
            .filter(|found| found.band.is_some())
            .count()
    };
    assert!(
        in_bands(&let_go) < in_bands(&own),
        "the bands of the pages let go"
    );
}

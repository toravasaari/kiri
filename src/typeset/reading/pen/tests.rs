use super::*;
use crate::testing::RUST_OVER_LINES;
use crate::typeset::model::Inline;

#[test]
fn a_held_block_that_a_wrapper_centres_is_laid_out_without_a_copy() {
    let block = Block::Paragraph(vec![Inline::Text("x".into())]);
    let piece = Piece {
        shape: Shape::Centred(&block),
        path: vec![0, 0],
    };
    let held = Pixels::entry(piece).expect("held");
    let laid = held.laid();
    assert!(laid.centred);
    assert!(std::ptr::eq(laid.block, &block), "a copy");
}

// Blocks bigger than a page: what a long code block or text shows, as the
// layout lays it out whole. These are pins: the rows, the colours of the
// code and the places of its lines stay what they are when such a block
// is laid out a stretch at a time.

use crate::typeset::caps::Capabilities;
use crate::typeset::color::Color;
use crate::typeset::driver::{self, Content};
use crate::typeset::images::ReadingKey;
use crate::typeset::inputs::Inputs;
use crate::typeset::parse;
use crate::typeset::position::Pos;
use crate::typeset::reading::engine::pages;
use crate::typeset::reading::fonts::Fonts;
use crate::typeset::reading::page::Shape as Drawn;
use crate::typeset::reading::page::Wide;
use crate::typeset::reading::text::Brush;
use crate::typeset::style::ImageRow;
use parley::PositionedLayoutItem;
use std::rc::Rc;

/// The theme the highlighting of these tests is in.
const THEME: &str = "base16-ocean.dark";

/// Rust of `count` lines in which a block comment and a string of several
/// lines come and go, so that the state of the highlighting at a line
/// depends on the lines before it, wherever a cut falls.
fn rust(count: usize) -> String {
    // The unit of eight lines and an empty one.
    let unit: Vec<&str> = RUST_OVER_LINES.into_iter().chain([""]).collect();
    (0..count)
        .map(|n| match n {
            // A line wider than the area, which makes the block a band.
            12_347 => format!("// {}\n", "wide ".repeat(60)),
            // A word of its own to look for, in the last line of each unit.
            _ if n % unit.len() == unit.len() - 1 => format!("// ends here: m{n}z\n"),
            _ => format!("{}\n", unit[n % unit.len()]),
        })
        .collect()
}

/// Plain text of `count` lines, some of them long.
fn text(count: usize) -> String {
    (0..count)
        .map(|n| match n % 50 {
            0 => format!("line {n} {}\n", "long ".repeat(70)),
            _ => format!("line {n} of a plain text, with some words in it\n"),
        })
        .collect()
}

fn caps() -> Capabilities {
    Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(80)
    }
}

fn inputs(wide: Wide) -> Inputs {
    Inputs {
        reading: Some(Reading {
            fonts: Rc::new(Fonts::fixture()),
            wide,
            snap: false,
            zoom: 100,
            pictures: Default::default(),
            glyphs: Default::default(),
        }),
        ..Inputs::new(caps())
    }
}

/// The colour of each glyph on the pages of `lines`, in order, as runs of
/// one colour: (colour, glyphs).
fn glyph_colours(lines: &[crate::typeset::style::Line]) -> Vec<(Brush, usize)> {
    let mut runs: Vec<(Brush, usize)> = Vec::new();
    for page in pages(lines) {
        let items = page.parts.page.items.iter();
        let bands = page
            .parts
            .page
            .bands
            .iter()
            .flat_map(|band| band.items.iter());
        for item in items.chain(bands) {
            let Drawn::Text { paragraph, .. } = &item.shape else {
                continue;
            };
            // The language label of the block is not its code.
            if paragraph.text() == "rust" {
                continue;
            }
            for piece in &paragraph.pieces {
                for line in piece.layout.lines() {
                    for item in line.items() {
                        let PositionedLayoutItem::GlyphRun(glyphs) = item else {
                            continue;
                        };
                        let (brush, count) =
                            (glyphs.style().brush, glyphs.positioned_glyphs().count());
                        match runs.last_mut() {
                            Some((last, taken)) if *last == brush => *taken += count,
                            _ => runs.push((brush, count)),
                        }
                    }
                }
            }
        }
    }
    runs
}

/// What the highlighting gives for `code` in `language`, as the runs of
/// colour that the glyphs of the page should have: the oracle of what a
/// code block's colours are, made by one highlighter fed all the lines.
fn oracle(code: &str, language: Option<&str>) -> Vec<(Brush, usize)> {
    let spread: String = code
        .lines()
        .map(|line| crate::typeset::layout::expand_tabs(line) + "\n")
        .collect();
    let highlighted = crate::typeset::layout::highlight::highlight(&spread, language, THEME)
        .expect("a bundled theme");
    let mut runs: Vec<(Brush, usize)> = Vec::new();
    for span in highlighted.lines.iter().flatten() {
        let Some(Color::Rgb(red, green, blue)) = span.style.fg else {
            panic!("a colour of the theme: {:?}", span.style.fg);
        };
        let count = span.text.chars().count();
        match runs.last_mut() {
            Some((last, taken)) if *last == [red, green, blue] => *taken += count,
            _ => runs.push(([red, green, blue], count)),
        }
    }
    runs
}

/// The layout of `document` in reading mode, whole, with the code in `THEME`.
fn long_laid(document: &crate::typeset::model::Document, wide: Wide) -> crate::typeset::laid::Laid {
    driver::laid(Content::Document(document), &inputs(wide))
}

/// The rows of the layout `laid`, the rows that show a band, and how far
/// the first band scrolls, which the width of the block says.
fn shape(laid: &crate::typeset::laid::Laid) -> (usize, usize, u32) {
    let lines = laid.lines();
    let banded = lines
        .iter()
        .filter(|line| matches!(line.image.as_deref(), Some(ImageRow { placement, .. }) if matches!(placement.key.reading(), Some(ReadingKey::Band { .. }))))
        .count();
    let most = crate::typeset::reading::engine::bands(lines)
        .first()
        .map_or(0, |band| band.parts.band_most(band.band));
    (lines.len(), banded, most)
}

/// The lines of `source` that a test looks at: the first, the last and
/// those around where a cut of a thousand lines or so may fall.
const LOOKED_AT: [usize; 12] = [
    0, 1, 127, 128, 999, 1000, 2999, 3000, 5000, 12_347, 19_000, 19_999,
];

/// The row of the layout `laid` that shows the line `line` of the code
/// block that `source` is, counted from the first row of the block.
fn row_of_line(laid: &crate::typeset::laid::Laid, source: &str, line: usize) -> usize {
    let at: usize = source.split_inclusive('\n').take(line).map(str::len).sum();
    let map = laid.map();
    let first = map.line_of(&Pos::block(0, &[0])).expect("the block");
    map.line_of(&Pos::text(0, &[0], 0, at)).expect("the line") - first
}

/// Whether `rows` are the `whole` rows of a block laid out in one piece, or
/// a few more: where the block is cut, the page above ends on a whole row,
/// which a page of about 3000 rows has to round.
fn rows_are_the_whole_blocks(rows: usize, whole: usize) -> bool {
    (whole..=whole + whole / 2000 + 1).contains(&rows)
}

/// The rows that the lines `LOOKED_AT` of the code `source` are at when the
/// block is laid out in one piece, counted from the block's first row.
const CODE_ROWS: [usize; 12] = [
    0, 1, 126, 127, 985, 986, 2957, 2958, 4930, 12174, 18734, 19719,
];
const CODE_ROWS_WRAPPED: [usize; 12] = [
    0, 1, 126, 127, 985, 986, 2957, 2958, 4930, 12174, 18737, 19722,
];
const TEXT_ROWS_WRAPPED: [usize; 12] = [
    0, 4, 134, 135, 1044, 1045, 3135, 3136, 5226, 12951, 20036, 21100,
];

/// Each of `rows` is the row `whole` says, or as many more as the cuts above
/// it may add.
fn places_are_the_whole_blocks(rows: &[usize], whole: &[usize]) {
    for ((row, want), line) in rows.iter().zip(whole).zip(LOOKED_AT) {
        let cuts = want / 2000 + 1;
        assert!(
            (*want..=want + cuts).contains(row),
            "line {line} is at row {row}; the whole block has it at {want}"
        );
    }
}

fn within(value: u32, want: u32, by: u32) -> bool {
    value.abs_diff(want) <= by
}

#[test]
fn a_long_code_block_has_the_colours_of_one_highlighter_fed_all_of_its_lines() {
    let source = rust(20_000);
    let want = oracle(&source, Some("rust"));
    for wide in [Wide::Scroll, Wide::Wrap] {
        let laid = long_laid(&parse::code(&source, Some("rust")), wide);
        assert!(glyph_colours(laid.lines()) == want, "{wide:?}");
    }
}

#[test]
fn a_long_text_has_the_colours_of_its_highlighting_too() {
    let source = text(20_000);
    let want = oracle(&source, None);
    for wide in [Wide::Scroll, Wide::Wrap] {
        let laid = long_laid(&parse::file(&source, None), wide);
        assert!(glyph_colours(laid.lines()) == want, "{wide:?}");
    }
}

#[test]
fn a_long_code_block_has_its_rows_its_band_and_the_places_of_its_lines() {
    let source = rust(20_000);
    let document = parse::code(&source, Some("rust"));
    // It scrolls sideways, as one band: the rows are all band rows, and the
    // band is as wide as the longest line, whichever stretch has it.
    let laid = long_laid(&document, Wide::Scroll);
    let (rows, banded, most) = shape(&laid);
    assert!(rows_are_the_whole_blocks(rows, 19_723), "{rows}");
    assert!(banded >= 19_723 && banded <= rows, "{banded} of {rows}");
    assert!(within(most, 1745, 2), "{most}");
    let at: Vec<usize> = LOOKED_AT
        .iter()
        .map(|&line| row_of_line(&laid, &source, line))
        .collect();
    places_are_the_whole_blocks(&at, &CODE_ROWS);
    // Wrapped, the long line takes more rows and nothing scrolls.
    let laid = long_laid(&document, Wide::Wrap);
    let (rows, banded, _) = shape(&laid);
    assert!(rows_are_the_whole_blocks(rows, 19_725), "{rows}");
    assert_eq!(banded, 0);
    let at: Vec<usize> = LOOKED_AT
        .iter()
        .map(|&line| row_of_line(&laid, &source, line))
        .collect();
    places_are_the_whole_blocks(&at, &CODE_ROWS_WRAPPED);
}

#[test]
fn a_long_text_has_its_rows_its_band_and_the_places_of_its_lines() {
    let source = text(20_000);
    let document = parse::file(&source, None);
    let laid = long_laid(&document, Wide::Scroll);
    let (rows, banded, most) = shape(&laid);
    assert!(rows_are_the_whole_blocks(rows, 19_723), "{rows}");
    assert!(banded >= 19_723 && banded <= rows, "{banded} of {rows}");
    assert!(within(most, 2218, 2), "{most}");
    let at: Vec<usize> = LOOKED_AT
        .iter()
        .map(|&line| row_of_line(&laid, &source, line))
        .collect();
    places_are_the_whole_blocks(&at, &CODE_ROWS);
    let laid = long_laid(&document, Wide::Wrap);
    let (rows, banded, _) = shape(&laid);
    assert!(rows_are_the_whole_blocks(rows, 21_103), "{rows}");
    assert_eq!(banded, 0);
    let at: Vec<usize> = LOOKED_AT
        .iter()
        .map(|&line| row_of_line(&laid, &source, line))
        .collect();
    places_are_the_whole_blocks(&at, &TEXT_ROWS_WRAPPED);
}

#[test]
fn the_first_frame_of_a_long_code_block_lays_out_a_window_of_stretches_and_no_more() {
    let source = rust(20_000);
    let document = parse::code(&source, Some("rust"));
    let inputs = inputs(Wide::Scroll);
    let content = Content::Document(&document);
    let mut laid = crate::typeset::laid::Laid::begin_measured(content, 0, &inputs);
    laid.extend(content, &inputs, 1);
    assert!(
        !laid.is_whole(),
        "the block is laid out whole before the first frame"
    );
    // A page is about 3000 rows, and the layout stops after the page that
    // brings it past the row asked for.
    assert!(laid.len() < 4_000, "{} rows are laid out", laid.len());
}

/// A paragraph of many lines is not a code block, and the pen does not cut
/// it: it is one page, as it was. A text file is a code block of its own
/// (see `text`), and a Markdown paragraph of thousands of lines without a
/// blank one is rare.
#[test]
fn a_paragraph_of_twenty_thousand_lines_is_still_laid_out_whole() {
    let source: String = (0..20_000)
        .map(|n| format!("line {n} of one paragraph, with some words in it to wrap around\n"))
        .collect();
    let document = parse::parse(&source);
    let inputs = inputs(Wide::Wrap);
    let content = Content::Document(&document);
    let mut laid = crate::typeset::laid::Laid::begin_measured(content, 0, &inputs);
    laid.extend(content, &inputs, 1);
    assert!(laid.is_whole());
    assert_eq!(laid.len(), 19_599);
}

/// Where two stretches of a code block meet, the page above ends on a whole
/// row and the one below starts on one, so the first line of the stretch
/// below is a little further from the last above than a line is from the
/// line above it. That gap is less than a row, which is what the rows of the
/// lines show: a line is a row or the same row from the one above, and across
/// a seam two rows from it.
#[test]
fn the_gap_where_two_stretches_of_code_meet_is_less_than_a_row() {
    let source: String = (0..8_000).map(|n| format!("let v{n} = {n};\n")).collect();
    let document = parse::code(&source, None);
    for wide in [Wide::Scroll, Wide::Wrap] {
        let laid = long_laid(&document, wide);
        let seams = pages(laid.lines()).len() - 1;
        assert!(seams >= 2, "{wide:?}: {seams} seams");
        let rows: Vec<usize> = (0..8_000)
            .map(|line| row_of_line(&laid, &source, line))
            .collect();
        let steps: Vec<usize> = rows.windows(2).map(|pair| pair[1] - pair[0]).collect();
        assert!(
            steps.iter().all(|step| *step <= 2),
            "{wide:?}: a gap of a row or more"
        );
        let jumps = steps.iter().filter(|step| **step == 2).count();
        assert_eq!(
            jumps, seams,
            "{wide:?}: a line two rows from the one above only at a seam"
        );
    }
}

//! Clicks on code blocks: a click copies the block under it.

use std::ops::Range;
use std::sync::Arc;

use super::reading::reading;
use super::*;
use crate::session::fade::{FADE_OUT, STAY};
use crate::session::step::harness::Harness;
use crate::typeset::inputs::FrontMatterStyle;
use crate::typeset::model::{Block, Document, File};
use crate::typeset::position::Pos;
use crate::typeset::reading::page::Wide;
use crate::typeset::theme::Theme;

/// The wide window of most tests, so that the margins show.
const SIZE: (u16, u16) = (100, 24);

fn harness(source: &str, window: (u16, u16), in_pages: bool) -> Harness {
    let caps = Capabilities::kitty_with_cells(window.0);
    let mut harness = Harness::new(source, window).caps(caps);
    if in_pages {
        harness = harness.reading(reading());
    }
    harness.seen();
    harness
}

/// A press and a release of the left button at `column` and `row`, both
/// counted from 1.
fn click(column: usize, row: usize) -> Vec<u8> {
    format!("\x1b[<0;{column};{row}M\x1b[<0;{column};{row}m").into_bytes()
}

/// The rows of the box of top-level block `number`, and the columns of the
/// box on each, counted from 0.
fn box_of(harness: &mut Harness, number: usize) -> (Range<usize>, Vec<Range<usize>>) {
    let laid = harness.laid();
    let at = Pos::block(0, &[number]);
    let rows = (laid.map().code_box(laid.lines(), &at)).expect("a box");
    let columns = (rows.clone())
        .map(|line| {
            let over: Vec<usize> = (0..200)
                .filter(|&column| laid.map().code_at(laid.lines(), line, column).is_some())
                .collect();
            over[0]..over[over.len() - 1] + 1
        })
        .collect();
    (rows, columns)
}

const CODE: &str = "Before the block.\n\n```sh\nmake build\nmake check\n```\n\nAfter the block.\n";

#[test]
fn a_click_on_a_code_block_copies_it() {
    for in_pages in [false, true] {
        let mut harness = harness(CODE, SIZE, in_pages);
        let (rows, columns) = box_of(&mut harness, 1);
        // The top row, a row of code and the bottom row; on each, the padding
        // at both ends and the middle.
        for line in [rows.start, rows.start + 1, rows.end - 1] {
            let columns = columns[line - rows.start].clone();
            for column in [columns.start, columns.start + 8, columns.end - 1] {
                let before = harness.copied().len();
                harness.keys(&click(column + 1, line + 1));
                assert_eq!(
                    &harness.copied()[before..],
                    ["make build\nmake check"],
                    "{in_pages}: line {line}, column {column}"
                );
            }
        }
        let told = harness.seen().last().expect("a frame").row(SIZE.1);
        assert!(told.contains("copied 2 lines"), "{in_pages}: {told:?}");
        assert!(told.contains("make build"), "{in_pages}: {told:?}");
    }
}

#[test]
fn a_click_on_the_top_row_copies_a_block_whose_code_is_below_the_window() {
    for in_pages in [false, true] {
        let filler: String = (0..8).map(|n| format!("Paragraph {n}\n\n")).collect();
        let tail: String = (0..20).map(|n| format!("Tail {n}\n\n")).collect();
        let source = format!("{filler}```\nline 0\nline 1\n```\n\n{tail}");
        let mut harness = harness(&source, (80, 10), in_pages);
        let (rows, columns) = box_of(&mut harness, 8);
        for _ in 0..40 {
            if harness.view().visible().end == rows.start + 1 {
                break;
            }
            harness.keys(b"j");
        }
        assert_eq!(harness.view().visible().end, rows.start + 1, "{in_pages}");
        let row = rows.start - harness.view().top() + 1;
        harness.keys(&click(columns[0].start + 2, row));
        assert_eq!(harness.copied(), ["line 0\nline 1"], "{in_pages}");
    }
}

#[test]
fn a_click_beside_the_box_and_on_the_notice_below_copies_nothing() {
    let source = "```\nabc\u{202e}def\n```\n\nAfter.\n";
    for in_pages in [false, true] {
        let mut harness = harness(source, SIZE, in_pages);
        let (rows, columns) = box_of(&mut harness, 0);
        for line in 0..usize::from(SIZE.1) - 1 {
            let over = (rows.contains(&line)).then(|| columns[line - rows.start].clone());
            for column in [0, 1, 5, 20, 50, 80, 98, 99] {
                if over.as_ref().is_some_and(|over| over.contains(&column)) {
                    continue;
                }
                harness.keys(&click(column + 1, line + 1));
                assert!(
                    harness.copied().is_empty(),
                    "{in_pages}: line {line}, column {column}"
                );
            }
        }
        // The columns beside the box are some of those tried.
        assert!(columns[0].start > 0 || columns[0].end < 99, "{columns:?}");
    }
}

#[test]
fn without_margins_a_click_anywhere_on_a_row_of_code_copies_it() {
    for in_pages in [false, true] {
        let mut harness = Harness::new(CODE, SIZE)
            .caps(Capabilities::kitty_with_cells(SIZE.0))
            .theme(Theme::default().without_margins());
        if in_pages {
            harness = harness.reading(reading());
        }
        harness.seen();
        let (rows, columns) = box_of(&mut harness, 1);
        for (line, columns) in rows.zip(columns) {
            // Far wider than the code, which is ten cells.
            assert!(columns.len() > 40, "{in_pages}: {columns:?}");
            for column in [columns.start, columns.end - 1] {
                let before = harness.copied().len();
                harness.keys(&click(column + 1, line + 1));
                assert_eq!(
                    &harness.copied()[before..],
                    ["make build\nmake check"],
                    "{in_pages}: line {line}, column {column}"
                );
            }
        }
    }
}

#[test]
fn a_click_on_front_matter_shown_as_source_copies_nothing() {
    let source = "---\ntitle: x\n---\n\nText.\n";
    for in_pages in [false, true] {
        let mut harness = Harness::new(source, (40, 10))
            .caps(Capabilities::kitty_with_cells(40))
            .front_matter(FrontMatterStyle::Code);
        if in_pages {
            harness = harness.reading(reading());
        }
        let shown = harness.seen().last().expect("a frame").text();
        // On a page the text is in the picture: the front matter takes rows
        // there, which a page without it does not have.
        match in_pages {
            false => assert!(shown.contains("title: x"), "{shown:?}"),
            true => {
                let mut without = Harness::new(source, (40, 10))
                    .caps(Capabilities::kitty_with_cells(40))
                    .front_matter(FrontMatterStyle::Hide)
                    .reading(reading());
                without.seen();
                let rows = (harness.laid().lines().len(), without.laid().lines().len());
                assert!(rows.0 > rows.1 + 2, "{rows:?}");
            }
        }
        for row in 1..10 {
            for column in (1..=40).step_by(3) {
                harness.keys(&click(column, row));
            }
        }
        assert!(harness.copied().is_empty(), "{in_pages}");
    }
}

#[test]
fn a_click_on_a_whole_file_front_matter_or_blank_lines_copies_nothing() {
    let code = |code: &str, whole_file| Block::CodeBlock {
        language: None,
        code: code.into(),
        whole_file,
    };
    let documents = [
        Document::new(vec![code("file one\nfile two\n", true)]),
        crate::typeset::parse::parse("---\ntitle: x\n---\n\nText.\n"),
        Document::new(vec![code("\n   \n\n", false)]),
    ];
    for (number, document) in documents.into_iter().enumerate() {
        for in_pages in [false, true] {
            let mut harness = Harness::new("", (40, 10))
                .caps(Capabilities::kitty_with_cells(40))
                .document(document.clone());
            if in_pages {
                harness = harness.reading(reading());
            }
            harness.seen();
            for row in 1..10 {
                for column in (1..=40).step_by(3) {
                    harness.keys(&click(column, row));
                }
            }
            assert!(harness.copied().is_empty(), "{number}, {in_pages}");
        }
    }
}

#[test]
fn a_click_on_a_block_that_scrolls_sideways_selects_it_for_the_arrows() {
    let long = "wide ".repeat(60);
    let source = format!("```\n{long}\n```\n\n```\nsecond {long}\n```\n");
    let mut harness = Harness::new(&source, SIZE)
        .caps(Capabilities::kitty_with_cells(SIZE.0))
        .reading(crate::typeset::reading::engine::Reading {
            wide: Wide::Scroll,
            ..reading()
        });
    harness.seen();
    let (rows, columns) = box_of(&mut harness, 1);
    harness.keys(&click(columns[0].start + 3, rows.start + 1));
    assert_eq!(harness.copied(), [format!("second {long}")]);
    let second = Pos::block(0, &[1]);
    let first = Pos::block(0, &[0]);
    // The frame of the click already shows the clicked block as the chosen.
    assert!(super::reading::band_at(&mut harness, &second).1);
    assert!(!super::reading::band_at(&mut harness, &first).1);
    harness.keys(b"\x1b[C");
    assert!(super::reading::band_at(&mut harness, &second).0 > 0);
    assert_eq!(super::reading::band_at(&mut harness, &first).0, 0);
}

#[test]
fn a_click_on_a_block_beside_the_contents_bar_copies_it() {
    let source = format!("# Head\n\n{CODE}");
    let mut harness = harness(&source, SIZE, false);
    harness.keys(b"T");
    let frame = harness.seen().last().expect("a frame");
    let (row, column) = (frame.rows.iter().enumerate())
        .find_map(|(row, cells)| {
            let text: Vec<&str> = cells.cells.iter().map(|cell| cell.text.as_str()).collect();
            let column =
                (0..text.len()).find(|&at| text[at..].concat().starts_with("make build"))?;
            Some((row + 1, column + 1))
        })
        .expect("the code");
    harness.keys(&click(column, row));
    assert_eq!(harness.copied(), ["make build\nmake check"]);
}

#[test]
fn a_click_that_closes_the_help_copies_nothing() {
    let mut harness = harness("```\ncode\n```\n", (200, 40), false);
    harness.keys(b"?");
    let open = harness.seen().last().expect("a frame").text();
    let (rows, columns) = box_of(&mut harness, 0);
    harness.keys(&click(columns[0].start + 1, rows.start + 1));
    assert_ne!(
        harness.seen().last().expect("a frame").text(),
        open,
        "the help closed"
    );
    assert!(harness.copied().is_empty(), "{:?}", harness.copied());
    harness.keys(&click(columns[0].start + 1, rows.start + 1));
    assert_eq!(harness.copied(), ["code"]);
}

/// How many code boxes of the last frame show the check mark for their icon:
/// the `✓` on the screen of the text layout, the overlays of reading mode
/// that draw it.
fn checks(harness: &mut Harness, in_pages: bool) -> usize {
    if in_pages {
        let frame = harness.frame();
        let marked = frame.lines.iter().any(|line| {
            (line.image.as_ref())
                .and_then(|image| image.overlay.as_ref())
                .is_some_and(|overlay| !overlay.check_rows.is_empty())
        });
        return usize::from(marked);
    }
    harness
        .seen()
        .last()
        .expect("a frame")
        .text()
        .matches('✓')
        .count()
}

/// A harness that shows copy icons.
fn with_icons(source: &str, window: (u16, u16), in_pages: bool) -> Harness {
    let mut harness = Harness::new(source, window)
        .caps(Capabilities::kitty_with_cells(window.0))
        .copy_icon();
    if in_pages {
        harness = harness.reading(reading());
    }
    harness.seen();
    harness
}

#[test]
fn the_icon_is_a_check_mark_until_the_message_goes() {
    for in_pages in [false, true] {
        let mut harness = with_icons(CODE, SIZE, in_pages);
        assert_eq!(checks(&mut harness, in_pages), 0, "{in_pages}");
        let (rows, columns) = box_of(&mut harness, 1);
        let at = click(columns[0].start + 2, rows.start + 2);
        harness.keys(&at);
        assert_eq!(checks(&mut harness, in_pages), 1, "{in_pages}: copied");
        // The block is selected already, and its highlight is the same.
        harness.keys(&at);
        assert_eq!(checks(&mut harness, in_pages), 1, "{in_pages}: again");
        // The next key takes the message away, and the check with it.
        harness.keys(b"x");
        assert_eq!(checks(&mut harness, in_pages), 0, "{in_pages}: a key");
        // So does the end of its fade.
        harness.keys(&at);
        harness.pass(STAY + FADE_OUT / 2).idle();
        assert_eq!(checks(&mut harness, in_pages), 1, "{in_pages}: fading");
        harness.pass(FADE_OUT).idle();
        assert_eq!(checks(&mut harness, in_pages), 0, "{in_pages}: faded");
        // `c` and Enter show it as a click does.
        for key in [b"c", b"\r"] {
            harness.keys(key);
            assert_eq!(checks(&mut harness, in_pages), 1, "{in_pages}: {key:?}");
            harness.keys(b"x");
        }
    }
}

#[test]
fn a_text_too_long_to_copy_shows_no_check_mark() {
    let code = "a line of code\n".repeat(40_000);
    let source = format!("```\n{code}```\n");
    let mut harness = with_icons(&source, SIZE, false);
    harness.keys(b"c");
    assert!(harness.copied().is_empty());
    let told = harness.seen().last().expect("a frame").row(SIZE.1);
    assert!(told.contains("too long to copy"), "{told:?}");
    assert_eq!(checks(&mut harness, false), 0);
}

#[test]
fn a_copy_of_a_whole_file_marks_no_block_selected_earlier() {
    let file = |name: &str, document| File {
        name: name.into(),
        document: Arc::new(document),
    };
    let whole = Block::CodeBlock {
        language: None,
        code: "whole\nfile\n".into(),
        whole_file: true,
    };
    let filler: String = (0..12).map(|n| format!("Row {n}\n\n")).collect();
    let files = vec![
        file(
            "a.md",
            crate::typeset::parse::parse(&format!("{CODE}\n{filler}")),
        ),
        file("b.rs", Document::new(vec![whole])),
    ];
    let mut harness = Harness::new("", (60, 12))
        .caps(Capabilities::kitty_with_cells(60))
        .stream(files)
        .copy_icon();
    harness.seen();
    // The block is selected, and stays so as the view goes past it.
    harness.keys(b"c");
    assert_eq!(checks(&mut harness, false), 1);
    harness.keys(b"G");
    harness.keys(b"c");
    assert_eq!(
        harness.copied().last().map(String::as_str),
        Some("whole\nfile")
    );
    // A taller window brings the block back, and keeps the message.
    harness.resize(60, 60).idle();
    let shown = harness.seen().last().expect("a frame").text();
    assert!(
        shown.contains("make build") && shown.contains("copied 2"),
        "{shown}"
    );
    assert_eq!(checks(&mut harness, false), 0, "{shown}");
}

#[test]
fn a_view_gone_back_to_with_a_click_shows_no_check_mark() {
    let other = "```\nin the other\n```\n";
    let source = format!("[go](other.md)\n\n{CODE}");
    let mut harness = Harness::new(&source, SIZE)
        .caps(Capabilities::kitty_with_cells(SIZE.0))
        .with_file("other.md", other)
        .copy_icon();
    harness.seen();
    harness.keys(b"\t\r");
    harness.keys(b"c");
    assert_eq!(harness.copied(), ["in the other"]);
    assert_eq!(checks(&mut harness, false), 1);
    let status = harness.seen().last().expect("a frame").row(SIZE.1);
    let column = status.find("document").or_else(|| status.find(".md"));
    let column = status[..column.expect("the first name")].chars().count();
    harness.keys(&click(column + 1, usize::from(SIZE.1)));
    let shown = harness.seen().last().expect("a frame").text();
    assert!(
        shown.contains("make build") && shown.contains("copied 1"),
        "{shown}"
    );
    assert_eq!(checks(&mut harness, false), 0, "{shown}");
}

#[test]
fn without_colors_every_row_of_a_box_on_a_page_answers_a_click() {
    let source = include_str!("../../../examples/S04a-code.md");
    let mut boxes = 0;
    let mut missed = Vec::new();
    // Widths that wrap the text above the boxes differently, so that their
    // edges fall at many places of a row.
    for width in [40, 60, 80, 100] {
        let mut harness = Harness::new(source, (width, 24))
            .caps(Capabilities {
                color: false,
                ..Capabilities::kitty_with_cells(width)
            })
            .theme(Theme::default().without_colors())
            .reading(crate::typeset::reading::engine::Reading {
                snap: true,
                ..reading()
            });
        harness.seen();
        let laid = harness.laid();
        let (map, lines) = (laid.map(), laid.lines());
        for number in 0..60 {
            let at = Pos::block(0, &[number]);
            let Some(rows) = map.code_box(lines, &at) else {
                continue;
            };
            boxes += 1;
            let hit = |line| {
                (0..usize::from(width)).any(|column| map.code_at(lines, line, column).is_some())
            };
            missed.extend(
                rows.filter(|&line| !hit(line))
                    .map(|line| (width, number, line)),
            );
        }
    }
    assert!(boxes > 30, "{boxes}");
    assert_eq!(
        missed,
        [],
        "rows of a box, by width and block, that no click hits"
    );
}

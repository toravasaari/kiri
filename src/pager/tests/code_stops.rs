//! Code blocks as stops of Tab.

use super::reading::{WINDOW, reading};
use super::*;
use crate::session::step::harness::Harness;
use crate::typeset::position::Pos;
use crate::typeset::reading::page::Wide;

const TAB: &[u8] = b"\t";
const BACK_TAB: &[u8] = b"\x1b[Z";

/// Two links with a code block between them.
const BETWEEN: &str = "A [first](https://one.example/) link.\n\n```sh\nmake build\nmake check\n```\n\n\
     A [second](https://two.example/) link.\n";

/// The harness on `source` in a window of `window`, in text or in reading
/// mode, with the first frame drawn.
fn harness(source: &str, window: (u16, u16), in_pages: bool) -> Harness {
    let caps = Capabilities::kitty_with_cells(window.0);
    let mut harness = Harness::new(source, window).caps(caps);
    if in_pages {
        harness = harness.reading(reading());
    }
    harness.seen();
    harness
}

/// The status line of the last frame, a window `rows` high.
fn status(harness: &mut Harness, rows: u16) -> String {
    harness.seen().last().expect("a frame").row(rows)
}

#[test]
fn tab_stops_at_a_code_block_between_two_links() {
    for in_pages in [false, true] {
        let rows = WINDOW.1;
        let mut harness = harness(BETWEEN, WINDOW, in_pages);
        let mut told = Vec::new();
        for keys in [TAB, TAB, TAB, BACK_TAB] {
            harness.keys(keys);
            told.push(status(&mut harness, rows));
        }
        let expected = [
            "https://one.example/",
            "make build",
            "https://two.example/",
            "make build",
        ];
        for (line, expected) in told.iter().zip(expected) {
            assert!(line.contains(expected), "{in_pages}: {told:#?}");
        }
    }
}

#[test]
fn tab_stops_at_a_code_block_where_links_are_no_stops() {
    // As in xterm in text mode, B49: the text shows no hyperlinks, so links
    // are no stops.
    let caps = Capabilities {
        hyperlinks: false,
        ..Capabilities::kitty(80)
    };
    let mut harness = Harness::new(BETWEEN, WINDOW).caps(caps);
    for keys in [TAB, TAB] {
        harness.keys(keys);
        let told = status(&mut harness, WINDOW.1);
        assert!(told.contains("make build"), "{told:?}");
    }
}

#[test]
fn the_status_line_shows_the_first_line_of_the_code_that_is_not_blank() {
    let long = "x".repeat(300);
    let source = format!("```\n\n   \n\t{long}\nsecond\n```\n");
    let mut harness = harness(&source, (400, 24), false);
    harness.keys(TAB);
    let told = status(&mut harness, 24);
    // Without its indentation, and cut at 200 characters.
    assert!(told.contains(&format!(" {} ", "x".repeat(200))), "{told:?}");
    assert!(!told.contains(&"x".repeat(201)), "{told:?}");
    assert!(!told.contains("second"), "{told:?}");
}

/// `before` paragraphs, then a code block of `lines` lines, then as many
/// paragraphs.
fn around(before: usize, lines: usize) -> String {
    let filler: String = (0..before).map(|n| format!("Paragraph {n}\n\n")).collect();
    let code: String = (0..lines).map(|n| format!("line {n}\n")).collect();
    format!("{filler}```\n{code}```\n\n{filler}")
}

/// The rows of the box of the block that is block `number` of the harness's
/// document.
fn box_of(harness: &mut Harness, number: usize) -> std::ops::Range<usize> {
    let laid = harness.laid();
    let at = Pos::block(0, &[number]);
    (laid.map().code_box(laid.lines(), &at)).expect("a box")
}

#[test]
fn tab_shows_the_whole_box_of_a_code_block_top_row_and_all() {
    for in_pages in [false, true] {
        // The first line of code is on the last row of the window, the
        // bottom row of the box below it.
        let source = around(3, 3);
        let mut harness = harness(&source, (80, 10), in_pages);
        harness.keys(TAB);
        let block = box_of(&mut harness, 3);
        let visible = harness.view().visible();
        assert!(
            visible.start <= block.start && block.end <= visible.end,
            "{in_pages}: {block:?} in {visible:?}"
        );
    }
}

#[test]
fn tab_shows_a_code_block_taller_than_the_window_from_its_top_row() {
    for in_pages in [false, true] {
        let source = around(5, 30);
        let mut harness = harness(&source, (80, 10), in_pages);
        harness.keys(TAB);
        let block = box_of(&mut harness, 5);
        assert_eq!(harness.view().top(), block.start, "{in_pages}");
        let told = status(&mut harness, 10);
        assert!(told.contains("line 0"), "{in_pages}: {told:?}");
    }
}

#[test]
fn tab_leaves_a_wide_block_where_the_reader_scrolled_it() {
    let source = format!(
        "A [first](https://one.example/) link.\n\n```\n{}\n```\n",
        "wide ".repeat(60)
    );
    let mut harness = Harness::new(&source, WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .reading(crate::typeset::reading::engine::Reading {
            wide: Wide::Scroll,
            ..reading()
        });
    harness.seen();
    harness.keys(b"\x1b[C");
    let (scrolled, _) = harness.state().document().bands.scrolled_and_selected();
    assert!(!scrolled.is_empty(), "the block is scrolled");
    for keys in [TAB, TAB] {
        harness.keys(keys);
    }
    assert!(status(&mut harness, WINDOW.1).contains("wide wide"));
    let (after, _) = harness.state().document().bands.scrolled_and_selected();
    assert_eq!(after, scrolled);
}

#[test]
fn the_selected_code_block_stays_after_a_reload_that_adds_lines_above() {
    for in_pages in [false, true] {
        let source = "```\nalpha\n```\n\n```\nomega\n```\n";
        let caps = Capabilities::kitty_with_cells(WINDOW.0);
        let mut harness = Harness::new(source, WINDOW).caps(caps).reloadable();
        if in_pages {
            harness = harness.reading(reading());
        }
        harness.keys(TAB);
        harness.keys(TAB);
        assert!(
            status(&mut harness, WINDOW.1).contains("omega"),
            "{in_pages}"
        );
        let added = format!("Added above.\n\nAnd more.\n\n{source}");
        harness.edit(&added).keys(b"r");
        let told = status(&mut harness, WINDOW.1);
        assert!(told.contains("omega"), "{in_pages}: {told:?}");
    }
}

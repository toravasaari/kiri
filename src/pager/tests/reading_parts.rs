//! Reading mode lays out the first page first: the first frame of a long
//! document hands the layout of pages only what the view needs, and the rest
//! is laid out near the view, in idle time and on the way to a place.

use super::reading::reading;
use super::*;
use crate::session::sidebar::Visibility;
use crate::session::step::harness::Harness;
use crate::session::view::Need;
use crate::typeset::parse::parse;
use crate::typeset::position::Pos;
use crate::typeset::reading::pen::handed;

/// The window of these tests: wide enough for reading mode's text, 24 rows.
const WINDOW: (u16, u16) = (80, 24);

/// Kitty with the cells reading mode needs.
fn kitty() -> Capabilities {
    Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(WINDOW.0)
    }
}

/// `count` paragraphs, a few rows each, so that a document of some thousands
/// is many pages (a page ends after 3000 rows).
fn long(count: usize) -> String {
    (0..count)
        .map(|n| format!("Paragraph {n} of a long document, with words to wrap.\n\n"))
        .collect()
}

/// How many blocks laying out the first page of `source` hands to the layout
/// of pages, as the layout in steps does it.
fn first_page_costs(source: &str) -> usize {
    let document = parse(source);
    let inputs = Inputs {
        reading: Some(reading()),
        caps: kitty(),
        ..Inputs::new(kitty())
    };
    let before = handed();
    let mut laid = Laid::begin_measured(Content::Document(&document), 0, &inputs);
    laid.extend(Content::Document(&document), &inputs, 1);
    assert!(!laid.is_whole(), "the document is more than one page");
    handed() - before
}

#[test]
fn the_first_frame_of_a_long_document_hands_only_the_first_window_of_blocks_to_the_page_layout() {
    let source = long(9000);
    let page = first_page_costs(&source);
    assert!(page > 0, "the first page hands blocks");
    let before = handed();
    let mut harness = Harness::new(&source, WINDOW)
        .caps(kitty())
        .reading(reading());
    assert_eq!(harness.seen().len(), 1, "the first frame is drawn");
    let given = handed() - before;
    assert!(
        given <= page,
        "{given} blocks handed for the first frame; the first page takes {page}"
    );
}

/// How many sections `sections` has: some pages of reading mode, with room
/// to jump into the middle and still have pages after it.
const SECTIONS: usize = 1500;

/// `count` sections, each a heading and a paragraph that has its own word,
/// `m{n}z`, and the first with `top` before them.
fn sections(count: usize, top: &str) -> String {
    let body: String = (0..count)
        .map(|n| {
            format!("## Section {n}\n\nParagraph m{n}z of section {n}, with words to wrap.\n\n")
        })
        .collect();
    format!("{top}{body}")
}

/// The place of the heading of section `n` in `sections`, whatever is before
/// them in `top` as `blocks` blocks.
fn heading(n: usize, blocks: usize) -> Pos {
    Pos::block(0, &[blocks + 2 * n])
}

/// The harness on `source` in reading mode, the first frame drawn.
fn reading_harness(source: &str) -> Harness {
    let mut harness = Harness::new(source, WINDOW)
        .caps(kitty())
        .reading(reading());
    harness.seen();
    harness
}

/// The line of the layout `harness` has where `pos` is shown.
fn line_of(harness: &mut Harness, pos: &Pos) -> usize {
    harness
        .laid()
        .map()
        .line_of(pos)
        .expect("a line shows the place")
}

#[test]
fn the_percent_of_a_layout_that_is_not_whole_is_under_100_and_g_makes_it_100() {
    let source = sections(SECTIONS, "");
    let mut harness = reading_harness(&source);
    assert!(!harness.laid().is_whole(), "the first frame is a page");
    assert!(harness.view().position().percent <= 99);
    assert!(!harness.view().at_end());
    harness.keys(b"G");
    assert!(
        harness.laid().is_whole(),
        "G waits for the layout to reach the end"
    );
    assert_eq!(harness.view().position().percent, 100);
    assert!(harness.view().at_end());
    let screen = harness.seen().last().unwrap().text();
    assert!(screen.contains("100%"), "{screen}");
}

#[test]
fn g_at_the_frontier_goes_to_the_end_of_the_document_and_g_back_to_the_start() {
    let source = sections(SECTIONS, "");
    let mut harness = reading_harness(&source);
    let first = harness.laid().len();
    harness.keys(b"G");
    let whole = harness.laid().len();
    assert!(whole > 2 * first, "{first} {whole}");
    let (top, rows) = (harness.view().top(), harness.view().rows());
    assert!(
        top + rows >= whole - 2 && top + rows <= whole + rows,
        "the last page: {top}"
    );
    harness.keys(b"g");
    assert_eq!(harness.view().top(), 0);
    assert!(harness.view().position().percent < 100);
}

#[test]
fn a_page_down_at_the_frontier_lays_out_the_next_page_and_shows_it() {
    let source = sections(SECTIONS, "");
    let mut harness = reading_harness(&source);
    let first = harness.laid().len();
    let mut presses = 0;
    while harness.laid().len() == first {
        // The press that reaches the frontier wants the line below it.
        let mut probe = harness.view().clone();
        probe.scroll(crate::session::view::Motion::PageDown);
        let wanted = match probe.need() {
            Some(Need::Line(line)) => Some(*line),
            _ => None,
        };
        harness.keys(b" ");
        presses += 1;
        assert!(presses < 600, "the layout never went on");
        if let Some(line) = wanted {
            assert_eq!(harness.view().top(), line, "the next page");
        }
    }
    assert!(!harness.laid().is_whole(), "one page more, not the rest");
    assert!(harness.laid().len() < 3 * first);
    assert_eq!(harness.view().need(), None);
}

#[test]
fn a_search_jump_to_a_match_past_the_frontier_waits_for_the_layout_and_shows_it() {
    let source = sections(SECTIONS, "");
    let mut harness = reading_harness(&source);
    let first = harness.laid().len();
    harness.keys(b"/").keys(b"m900z").keys(b"\r");
    let line = line_of(&mut harness, &Pos::block(0, &[2 * 900 + 1]));
    assert!(line > first, "the match is past the first page");
    assert!(
        harness.view().visible().contains(&line),
        "{line} {:?}",
        harness.view().visible()
    );
    assert!(!harness.laid().is_whole());
    // `n` goes on to the next match, which there is not: the view stays.
    let top = harness.view().top();
    harness.keys(b"n");
    assert_eq!(harness.view().top(), top);
}

#[test]
fn a_link_to_a_heading_past_the_frontier_goes_there_and_backspace_comes_back() {
    let source = sections(SECTIONS, "[far](#section-1000)\n\n");
    let mut harness = reading_harness(&source);
    harness.keys(b"\t").keys(b"\r");
    let line = line_of(&mut harness, &heading(1000, 1));
    assert_eq!(harness.view().top(), line, "the heading is on the top line");
    assert!(!harness.laid().is_whole());
    let screen = harness.seen().last().unwrap().text();
    assert!(!screen.contains("is not shown"), "{screen}");
    // Backspace goes back to where the link was.
    harness.keys(b"\x7f");
    assert_eq!(harness.view().top(), 0);
}

#[test]
fn the_contents_bar_goes_to_a_heading_past_the_frontier() {
    let source = sections(SECTIONS, "");
    let settings = PagerSettings {
        sidebar: Visibility::Auto,
        ..PagerSettings::new(SearchCase::Smart)
    };
    let mut harness = Harness::new(&source, (120, 24))
        .caps(Capabilities {
            cell_pixels: Some((10, 20)),
            ..Capabilities::kitty(120)
        })
        .reading(reading())
        .settings(settings);
    harness.seen();
    let first = harness.laid().len();
    // The bar takes the keys, `G` selects its last entry, and Enter goes
    // there.
    harness.keys(b"t").keys(b"G").keys(b"\r");
    let line = line_of(&mut harness, &heading(SECTIONS - 1, 0));
    assert!(line > first, "the last heading is past the first page");
    assert!(
        harness.view().visible().contains(&line),
        "{line} {:?}",
        harness.view().visible()
    );
}

#[test]
fn a_resize_at_a_place_past_the_frontier_lays_out_the_pages_down_to_it() {
    let source = sections(SECTIONS, "");
    let mut harness = reading_harness(&source);
    harness.keys(b"/").keys(b"m900z").keys(b"\r");
    let place = Pos::block(0, &[2 * 900 + 1]);
    let before = line_of(&mut harness, &place);
    harness.resize(40, 24);
    harness.keys(b"\x1b");
    let after = line_of(&mut harness, &place);
    assert_ne!(before, after, "the lines are of another width");
    assert!(
        harness.view().visible().contains(&after),
        "{after} {:?}",
        harness.view().visible()
    );
    assert!(
        !harness.laid().is_whole(),
        "the pages after it are not laid out"
    );
}

#[test]
fn m_at_a_place_past_the_frontier_lays_out_the_new_layout_down_to_it_and_back() {
    let source = sections(SECTIONS, "");
    let mut harness = Harness::new(&source, WINDOW)
        .caps(kitty())
        .reading_on_m(reading());
    harness.seen();
    assert!(harness.laid().is_whole(), "the text layout is whole");
    harness.keys(b"/").keys(b"m900z").keys(b"\r");
    let place = Pos::block(0, &[2 * 900 + 1]);
    harness.keys(b"M");
    let line = line_of(&mut harness, &place);
    assert!(
        !harness.laid().is_whole(),
        "reading mode lays out as far as the place"
    );
    assert!(
        harness.view().visible().contains(&line),
        "{line} {:?}",
        harness.view().visible()
    );
    harness.keys(b"M");
    assert!(harness.laid().is_whole());
    let line = line_of(&mut harness, &place);
    assert!(harness.view().visible().contains(&line));
}

#[test]
fn a_reload_at_a_place_past_the_frontier_keeps_the_place() {
    let source = sections(SECTIONS, "");
    let mut harness = Harness::new(&source, WINDOW)
        .caps(kitty())
        .reading(reading())
        .reloadable();
    harness.seen();
    harness.keys(b"/").keys(b"m900z").keys(b"\r");
    let place = Pos::block(0, &[2 * 900 + 1]);
    let top = harness.view().top();
    harness.edit(&format!("{source}\nThe end, one more.\n"));
    harness.keys(b"r");
    let line = line_of(&mut harness, &place);
    assert!(
        harness.view().visible().contains(&line),
        "{line} {:?}",
        harness.view().visible()
    );
    assert_eq!(harness.view().top(), top, "the same lines");
    assert!(!harness.laid().is_whole());
}

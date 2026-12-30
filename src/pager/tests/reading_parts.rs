//! Reading mode lays out the first page first: the first frame of a long
//! document hands the layout of pages only what the view needs, and the rest
//! is laid out near the view, in idle time and on the way to a place.

use super::reading::{
    WINDOW, band_at, line_of, percent_of, percents_after_m, reading, reading_harness,
};
use super::*;
use crate::session::sidebar::Visibility;
use crate::session::step::harness::Harness;
use crate::session::view::Need;
use crate::testing::long;
use crate::typeset::parse::parse;
use crate::typeset::position::Pos;
use crate::typeset::reading::engine::Reading;
use crate::typeset::reading::pen::handed;

/// How many blocks laying out the first page of `source` hands to the layout
/// of pages, as the layout in steps does it.
fn first_page_costs(source: &str) -> usize {
    let document = parse(source);
    let inputs = Inputs {
        reading: Some(reading()),
        caps: Capabilities::kitty_with_cells(WINDOW.0),
        ..Inputs::new(Capabilities::kitty_with_cells(WINDOW.0))
    };
    let before = handed();
    let mut laid = Laid::begin_measured(Content::Document(&document), 0, &inputs);
    laid.extend(Content::Document(&document), &inputs, 1);
    assert!(!laid.is_whole(), "the document is more than one page");
    handed() - before
}

#[test]
#[ignore = "slow"]
fn the_first_frame_of_a_long_document_hands_only_the_first_window_of_blocks_to_the_page_layout() {
    let source = long(9000);
    let page = first_page_costs(&source);
    assert!(page > 0, "the first page hands blocks");
    let before = handed();
    let mut harness = Harness::new(&source, WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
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
pub(super) const SECTIONS: usize = 1500;

/// `count` sections, each a heading and a paragraph that has its own word,
/// `m{n}z`, and the first with `top` before them.
pub(super) fn sections(count: usize, top: &str) -> String {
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

#[test]
fn the_percent_of_a_layout_that_is_not_whole_is_under_100_and_g_makes_it_100() {
    let source = sections(SECTIONS, "");
    let mut harness = reading_harness(&source);
    assert!(!harness.laid().is_whole(), "the first frame is a page");
    assert!(harness.view().position().percent <= 99);
    assert!(!harness.view().at_end());
    harness.keys(b"G").waited_out();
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
    harness.keys(b"G").waited_out();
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
        harness.keys(b" ").waited_out();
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
    harness.keys(b"/").keys(b"m900z").keys(b"\r").waited_out();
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
    harness.keys(b"\t").keys(b"\r").waited_out();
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
    harness.keys(b"t").keys(b"G").keys(b"\r").waited_out();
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
    harness.keys(b"/").keys(b"m900z").keys(b"\r").waited_out();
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
fn a_resize_during_the_wait_for_a_jump_keeps_the_jump_and_lays_out_to_the_match() {
    let source = sections(SECTIONS, "");
    let mut harness = reading_harness(&source);
    // Enter starts the wait: the layout reaches the match a piece at a time.
    harness.keys(b"/").keys(b"m900z").keys(b"\r");
    assert!(
        matches!(harness.view().need(), Some(Need::Reveal(..))),
        "the jump waits: {:?}",
        harness.view().need()
    );
    harness.resize(40, 24);
    harness.keys(b"\x1b").waited_out();
    let place = Pos::block(0, &[2 * 900 + 1]);
    let line = line_of(&mut harness, &place);
    assert!(
        harness.view().visible().contains(&line),
        "{line} {:?}",
        harness.view().visible()
    );
}

#[test]
fn a_resize_during_the_wait_for_the_end_keeps_the_wait_and_goes_to_the_end() {
    let source = sections(SECTIONS, "");
    let mut harness = reading_harness(&source);
    harness.keys(b"G");
    assert_eq!(harness.view().need(), Some(&Need::End), "G waits");
    harness.resize(40, 24);
    harness.keys(b"\x1b").waited_out();
    assert!(harness.laid().is_whole(), "the layout reached the end");
    assert!(harness.view().at_end(), "the view is at the end");
}

#[test]
#[ignore = "slow"]
fn a_wait_for_the_end_goes_to_it_in_a_layout_that_is_whole_at_once() {
    let mut harness = reading_harness(&sections(SECTIONS, ""));
    harness.keys(b"G");
    assert_eq!(harness.view().need(), Some(&Need::End), "the view waits");
    // Without reading mode the layout is whole from its first frame.
    harness.keys(b"M");
    assert!(harness.laid().is_whole());
    assert!(harness.view().at_end(), "{}", harness.view().top());
}

#[test]
#[ignore = "slow"]
fn a_resize_during_the_wait_for_a_line_keeps_the_anchor_and_not_the_old_line() {
    let source = sections(SECTIONS, "");
    let mut harness = reading_harness(&source);
    let mut wanted = None;
    for _ in 0..500 {
        if let Some(Need::Line(line)) = harness.view().need() {
            wanted = Some(*line);
            break;
        }
        harness.keys(b" ");
    }
    let wanted = wanted.expect("a page down past the laid lines waits for a line");
    harness.resize(40, 24);
    harness.keys(b"\x1b").waited_out();
    assert_eq!(harness.view().need(), None, "the line of the old layout");
    // The anchor puts the top where the reader was, in the new width; the
    // old line number names another place there.
    assert_ne!(harness.view().top(), wanted, "the old line, not the anchor");
}

#[test]
#[ignore = "slow"]
fn a_reload_during_the_wait_for_a_jump_keeps_the_jump_when_its_place_is_still_there() {
    let source = sections(SECTIONS, "");
    let mut harness = Harness::new(&source, WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .reading(reading())
        .reloadable();
    harness.seen();
    harness.keys(b"/").keys(b"m900z").keys(b"\r");
    assert!(
        matches!(harness.view().need(), Some(Need::Reveal(..))),
        "{:?}",
        harness.view().need()
    );
    // A paragraph before the place moves it one block on.
    harness.edit(&format!("A new first paragraph.\n\n{source}"));
    harness.keys(b"r").waited_out();
    let place = Pos::block(0, &[2 * 900 + 2]);
    let line = line_of(&mut harness, &place);
    assert!(
        harness.view().visible().contains(&line),
        "{line} {:?}",
        harness.view().visible()
    );
}

#[test]
fn a_reload_during_the_wait_for_a_jump_drops_it_when_the_place_is_gone() {
    let source = sections(SECTIONS, "");
    let mut harness = Harness::new(&source, WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .reading(reading())
        .reloadable();
    harness.seen();
    harness.keys(b"/").keys(b"m900z").keys(b"\r");
    harness.edit(&sections(100, ""));
    harness.keys(b"r").waited_out();
    assert_eq!(harness.view().need(), None, "no place to wait for");
}

#[test]
#[ignore = "slow"]
fn m_at_a_place_past_the_frontier_lays_out_the_new_layout_down_to_it_and_back() {
    let source = sections(SECTIONS, "");
    let mut harness = Harness::new(&source, WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .reading_on_m(reading());
    harness.seen();
    assert!(harness.laid().is_whole(), "the text layout is whole");
    harness.keys(b"/").keys(b"m900z").keys(b"\r").waited_out();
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
#[ignore = "slow"]
fn a_reload_at_a_place_past_the_frontier_keeps_the_place() {
    let source = sections(SECTIONS, "");
    let mut harness = Harness::new(&source, WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .reading(reading())
        .reloadable();
    harness.seen();
    harness.keys(b"/").keys(b"m900z").keys(b"\r").waited_out();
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

/// `count` sections, each with a heading, a paragraph and a code block too
/// wide for the area, which is a band in reading mode when wide blocks
/// scroll, with the word `needle{n}x` far to its right.
fn banded(count: usize) -> String {
    let wide = "x".repeat(160);
    (0..count)
        .map(|n| {
            format!(
                "## Section {n}\n\nParagraph m{n}z of section {n}.\n\n```\n{wide} needle{n}x\n```\n\n"
            )
        })
        .collect()
}

/// The harness on `banded` sections in reading mode where wide blocks
/// scroll sideways.
fn banded_harness() -> Harness {
    let wide = Reading {
        wide: crate::typeset::reading::page::Wide::Scroll,
        ..reading()
    };
    let mut harness = Harness::new(&banded(900), WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .reading(wide);
    harness.seen();
    harness
}

#[test]
#[ignore = "slow"]
fn a_jump_to_a_match_in_a_band_on_a_page_past_the_frontier_scrolls_the_band_to_it() {
    let mut harness = banded_harness();
    assert!(!harness.laid().is_whole());
    harness
        .keys(b"/")
        .keys(b"needle700x")
        .keys(b"\r")
        .waited_out();
    let code = Pos::block(0, &[3 * 700 + 2]);
    let (offset, selected) = band_at(&mut harness, &code);
    assert!(
        offset > 0 && selected,
        "the band shows the match: {offset} {selected}"
    );
    // The session has the same band state as the lines.
    let (offsets, selected) = harness.state().document().bands.scrolled_and_selected();
    assert_eq!((offsets, selected), (vec![offset], true));
}

#[test]
#[ignore = "slow"]
fn a_band_scrolled_on_a_page_that_was_let_go_is_scrolled_again_when_the_page_is_laid_out() {
    let mut harness = banded_harness();
    harness
        .keys(b"/")
        .keys(b"needle700x")
        .keys(b"\r")
        .waited_out();
    let code = Pos::block(0, &[3 * 700 + 2]);
    let (offset, _) = band_at(&mut harness, &code);
    assert!(offset > 0);
    // The end of the document lets the page go, a jump to its paragraph,
    // which is no part of the band, lays it out again.
    harness.keys(b"G").waited_out();
    harness.keys(b"/").keys(b"m700z").keys(b"\r").waited_out();
    let (again, _) = band_at(&mut harness, &code);
    assert_eq!(again, offset, "the band is as the session has it");
}

/// `sections` with a link in the paragraph of section 1000, which is on a page
/// the first frame does not lay out.
fn linked() -> String {
    let body = sections(SECTIONS, "");
    body.replace(
        "Paragraph m1000z of section 1000,",
        "Paragraph m1000z [far](https://far.example/) of section 1000,",
    )
}

#[test]
#[ignore = "slow"]
fn a_jump_past_the_frontier_is_placed_as_it_is_when_the_place_is_laid_out() {
    // Shift+Tab goes to the last link, which no laid line shows yet: it is
    // shown whole, in the middle of the window, as one that is laid out.
    let mut far = reading_harness(&linked());
    far.keys(b"\x1b[Z").waited_out();
    assert!(!far.laid().is_whole(), "the layout stops past the link");
    // The same on a layout that is whole.
    let mut near = reading_harness(&linked());
    near.keys(b"G").waited_out().keys(b"g");
    assert!(near.laid().is_whole());
    near.keys(b"\x1b[Z");
    let link = Pos::block(0, &[2 * 1000 + 1]);
    let (far_line, near_line) = (line_of(&mut far, &link), line_of(&mut near, &link));
    assert_eq!(far_line, near_line, "the same lines");
    assert!(
        near.view().top() < near_line,
        "a place of its own in the window"
    );
    assert_eq!(far.view().top(), near.view().top(), "placed alike");
}

#[test]
#[ignore = "slow"]
fn the_percent_while_a_layout_goes_on_to_a_place_is_the_place_in_the_document() {
    let source = sections(2 * SECTIONS, "");
    let mut harness = Harness::new(&source, WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .reading_on_m(reading());
    let shown = percents_after_m(&mut harness, "m300z");
    assert!(shown.len() > 2, "frames were drawn on the way: {shown:?}");
    assert!(
        shown.iter().all(|percent| (7..=13).contains(percent)),
        "every percent shown is about a tenth: {shown:?}"
    );
}

#[test]
#[ignore = "slow"]
fn the_percent_to_a_place_is_the_same_when_a_note_is_defined_at_the_top() {
    // The footnotes list ends at the note, which is defined first: it must
    // not make the source look short, and every place 99 %.
    let source = sections(2 * SECTIONS, "x[^1]\n\n[^1]: note\n\n");
    let mut harness = Harness::new(&source, WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .reading_on_m(reading());
    let shown = percents_after_m(&mut harness, "m300z");
    assert!(
        shown.iter().all(|percent| (7..=13).contains(percent)),
        "every percent shown is about a tenth: {shown:?}"
    );
}

#[test]
#[ignore = "slow"]
fn the_status_line_shows_the_rows_percent_when_the_work_makes_the_layout_whole() {
    // The match is at a tenth of the bytes, but the short lines after it
    // are many rows, so the share of the bytes and of the rows differ.
    let source = format!(
        "{}{}",
        sections(300, ""),
        "a\n\n".repeat(20_000) + &sections(1200, "")
    );
    let mut harness = Harness::new(&source, WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .reading_on_m(reading());
    harness.seen();
    harness.keys(b"/").keys(b"m100z").keys(b"\r").waited_out();
    harness.keys(b"M").waited_out();
    assert!(!harness.laid().is_whole(), "laid to the place");
    // Nothing but the work: no key is pressed until the layout is whole.
    while !harness.laid().is_whole() {
        harness.idle();
    }
    let drawn = percent_of(&harness.seen().last().unwrap().text());
    // A key draws the frame again, with the rows' percent.
    harness.keys(b"j").keys(b"k");
    let rows = percent_of(&harness.seen().last().unwrap().text());
    assert_eq!(drawn, rows, "the last frame drawn on the way");
}

//! The reader's place in text stays until the reader moves: a new layout, as
//! for a window of another size or `M`, puts the view at it.
//!
//! The tests run on the harness, in text mode and in reading mode. A blank
//! line at the top is of text mode only, as every row of a reading page has
//! a place.

use super::reading::reading;
use super::reading_parts::{SECTIONS, sections};
use super::replaced::{note, on_both, pages, replaced, stream, text, top_of};
use crate::session::settings::{Follow, PagerSettings, SearchCase};
use crate::session::sidebar::Visibility;
use crate::session::step::harness::Harness;
use crate::session::view::Need;
use crate::typeset::caps::Capabilities;
use crate::typeset::parse::parse;
use crate::typeset::position::Pos;

/// The window of the tests.
const WINDOW: (u16, u16) = (80, 12);

/// The harness on `source`, in reading mode when `read`, with `M` to turn the
/// other mode on, and the first frame drawn.
fn shown(source: &str, read: bool) -> Harness {
    let harness = Harness::new(source, WINDOW).caps(Capabilities::kitty_with_cells(WINDOW.0));
    let mut harness = match read {
        true => harness.reading(reading()),
        false => harness.reading_on_m(reading()),
    };
    harness.seen();
    harness
}

/// `count` paragraphs, each with a word of its own.
fn paragraphs(count: usize) -> String {
    (1..=count)
        .map(|n| format!("Paragraph w{n}z.\n\n"))
        .collect()
}

/// Whether the line at the top shows nothing of the document.
fn blank_top(harness: &mut Harness) -> bool {
    let top = harness.view().top();
    harness.laid().map().first_on(top).is_none()
}

/// The place on the top line, or else below it.
fn top_place(harness: &mut Harness) -> Pos {
    let top = harness.view().top();
    let place = harness.laid().map().first_from(top).cloned();
    place.expect("a place below the top")
}

/// Scrolls until a blank line is at the top, past the first few paragraphs,
/// and gives the place below it.
fn to_a_blank_line(harness: &mut Harness) -> Pos {
    harness.keys(b"jjjjjj");
    for _ in 0..6 {
        if blank_top(harness) {
            return top_place(harness);
        }
        harness.keys(b"j");
    }
    panic!("no blank line");
}

#[test]
fn a_blank_top_line_stays_blank_through_windows_of_other_sizes() {
    let mut harness = shown(&paragraphs(30), false);
    let below = to_a_blank_line(&mut harness);
    for columns in [47, WINDOW.0] {
        harness.resize(columns, WINDOW.1).keys(b"").waited_out();
        assert!(blank_top(&mut harness), "{columns} columns");
        assert_eq!(top_place(&mut harness), below, "{columns} columns");
    }
}

#[test]
fn a_blank_top_line_is_the_top_again_after_reading_mode_and_back() {
    let mut harness = shown(&paragraphs(30), false);
    to_a_blank_line(&mut harness);
    let top = harness.view().top();
    harness.keys(b"M").waited_out().keys(b"M").waited_out();
    assert_eq!(harness.view().top(), top);
}

#[test]
fn backspace_comes_back_to_a_blank_top_line() {
    let mut harness = shown(&paragraphs(30), false);
    to_a_blank_line(&mut harness);
    let top = harness.view().top();
    harness.keys(b":41\r").waited_out();
    assert_ne!(harness.view().top(), top, "the jump moved");
    harness.keys(b"\x7f").waited_out();
    assert!(blank_top(&mut harness));
    assert_eq!(harness.view().top(), top);
}

/// The document's rows on the screen: all but the status line.
fn rows(harness: &mut Harness) -> Vec<String> {
    let rows = harness.view().rows();
    let seen = harness.seen().last().expect("a frame").clone();
    (1..=rows)
        .map(|row| seen.row(u16::try_from(row).expect("a row")).to_owned())
        .collect()
}

/// A paragraph of so many numbered words that it is many rows long at any
/// width here.
fn long_paragraph() -> String {
    let words: Vec<String> = (1..=300).map(|n| format!("w{n}")).collect();
    words.join(" ")
}

/// Sets the window to each of `sizes` in turn, each taken in.
fn resized(harness: &mut Harness, sizes: &[(u16, u16)]) {
    for &(columns, rows) in sizes {
        harness.resize(columns, rows).keys(b"").waited_out();
    }
}

#[test]
fn a_window_made_narrow_and_wide_again_leaves_the_top_row_as_it_was() {
    on_both(|read| {
        for columns in [47, 55, 63] {
            let mut harness = shown(&long_paragraph(), read);
            harness.keys(b"jjjjj");
            let before = rows(&mut harness);
            resized(&mut harness, &[(columns, WINDOW.1), WINDOW]);
            assert_eq!(rows(&mut harness), before, "read {read}, {columns}");
        }
    });
}

#[test]
fn reading_mode_turned_off_and_on_again_leaves_the_top_row_as_it_was() {
    on_both(|read| {
        for down in [3, 5, 7, 9] {
            let mut harness = shown(&long_paragraph(), read);
            for _ in 0..down {
                harness.keys(b"j");
            }
            let before = rows(&mut harness);
            harness.keys(b"M").waited_out().keys(b"M").waited_out();
            assert_eq!(rows(&mut harness), before, "read {read}, down {down}");
        }
    });
}

#[test]
fn a_window_that_grew_past_the_end_and_shrank_gives_the_row_back() {
    on_both(|read| {
        let mut harness = shown(&paragraphs(30), read);
        // The top is near the end, but not at it.
        harness.keys(b"G").waited_out().keys(b"kkkkk");
        assert!(!harness.view().at_end(), "read {read}");
        let before = rows(&mut harness);
        resized(&mut harness, &[(WINDOW.0, 24)]);
        assert!(
            harness.view().at_end(),
            "read {read}: the end holds it back"
        );
        resized(&mut harness, &[WINDOW]);
        assert_eq!(rows(&mut harness), before, "read {read}");
    });
}

#[test]
fn help_opened_in_a_narrow_window_leaves_the_rows_and_the_place() {
    on_both(|read| {
        let mut harness = shown(&long_paragraph(), read);
        harness.keys(b"jjjjj");
        let wide = rows(&mut harness);
        resized(&mut harness, &[(47, WINDOW.1)]);
        let narrow = rows(&mut harness);
        // The help is laid out with the same content.
        harness.keys(b"?").waited_out().keys(b"q").waited_out();
        assert_eq!(rows(&mut harness), narrow, "read {read}");
        resized(&mut harness, &[WINDOW]);
        assert_eq!(rows(&mut harness), wide, "read {read}");
    });
}

#[test]
fn a_file_replaced_in_a_narrow_window_leaves_the_reader_their_place() {
    on_both(|read| {
        let long = parse(&long_paragraph());
        let mut harness = stream(vec![text("a", 3), long, note()], read);
        harness.keys(b":n").waited_out().keys(b"jjjjjjjj");
        let wide = top_of(&mut harness);
        harness.resize(47, 12).keys(b"").waited_out();
        let narrow = top_of(&mut harness);
        harness.replace(vec![replaced(2, pages(2))]).waited_out();
        assert_eq!(top_of(&mut harness), narrow, "read {read}");
        harness.resize(60, 12).keys(b"").waited_out();
        assert_eq!(top_of(&mut harness), wide, "read {read}");
    });
}

#[test]
fn an_end_is_read_anew_when_a_file_is_replaced_and_stays_where_it_was() {
    on_both(|read| {
        let mut harness = stream(vec![text("a", 30), note()], read);
        harness.keys(b"G").waited_out();
        harness.replace(vec![replaced(1, pages(9))]).waited_out();
        let there = top_of(&mut harness);
        for columns in [47, 60] {
            harness.resize(columns, 12).keys(b"").waited_out();
        }
        assert_eq!(top_of(&mut harness), there, "read {read}");
    });
}

#[test]
fn a_place_the_end_holds_back_is_read_anew_when_a_file_is_replaced() {
    on_both(|read| {
        let mut harness = stream(vec![text("a", 30), note()], read);
        // The top is near the end, but not at it, and a taller window holds
        // the view back from it.
        harness.keys(b"G").waited_out().keys(b"kkk");
        harness.resize(60, 24).keys(b"").waited_out();
        assert!(harness.view().at_end(), "read {read}");
        harness.replace(vec![replaced(1, pages(9))]).waited_out();
        let there = top_of(&mut harness);
        harness.resize(60, 12).keys(b"").waited_out();
        assert_eq!(top_of(&mut harness), there, "read {read}");
    });
}

#[test]
fn a_resize_after_a_followed_change_stays_at_the_change() {
    on_both(|read| {
        let source = paragraphs(60);
        let settings = PagerSettings {
            follow: Follow::Auto,
            ..PagerSettings::new(SearchCase::Smart)
        };
        let mut harness = Harness::new(&source, WINDOW)
            .caps(Capabilities::kitty_with_cells(WINDOW.0))
            .settings(settings)
            .reloadable();
        if read {
            harness = harness.reading(reading());
        }
        harness.seen();
        harness.keys(b"jj");
        let before = harness.view().top();
        harness.edit(&source.replace("w30z", "w30z and more words here"));
        harness.keys(b"r").waited_out();
        assert_ne!(harness.view().top(), before, "read {read}: it followed");
        let there = rows(&mut harness);
        resized(&mut harness, &[(47, WINDOW.1), WINDOW]);
        assert_eq!(rows(&mut harness), there, "read {read}");
    });
}

#[test]
fn g_in_a_document_that_fits_goes_to_the_end_of_a_smaller_window() {
    on_both(|read| {
        let mut harness = shown(&paragraphs(4), read);
        harness.keys(b"G").waited_out();
        assert_eq!(harness.view().top(), 0, "read {read}: it fits");
        // A key that moves nothing is no move from the end.
        harness.keys(b"j");
        resized(&mut harness, &[(WINDOW.0, 5)]);
        assert!(harness.view().at_end(), "read {read}: not at the end");
    });
}

#[test]
fn g_to_the_top_of_the_last_page_of_a_stream_stays_at_the_end_through_a_zoom() {
    // In a window of 17 rows the last top of the stream is the top of the
    // last page, where `G` means the end and not that page.
    on_both(|read| {
        let mut harness = stream(vec![text("a", 6), pages(6)], read);
        resized(&mut harness, &[(60, 17)]);
        harness.keys(b"G").waited_out();
        let (top, map) = (harness.view().top(), harness.laid().map());
        let on = map.first_on(top).expect("a page on the top line").clone();
        assert_eq!(map.line_of(&Pos::block(on.file, &on.path)), Some(top));
        harness.keys(b"z").waited_out();
        assert!(harness.view().at_end(), "read {read}: not at the end");
    });
}

/// The harness on a long document in reading mode, which lays it out a part
/// at a time.
fn long() -> Harness {
    shown(&sections(SECTIONS, ""), true)
}

#[test]
fn n_to_a_match_on_the_screen_while_g_waits_stays_at_the_match() {
    // What `G` comes to at once is the end of the lines laid, so a match on
    // the screen has less than a window of lines after it, and `n` waits for
    // it instead of the end.
    let mut harness = long();
    harness.keys(b"/words\r").waited_out();
    harness.keys(b"G");
    assert_eq!(harness.view().need(), Some(&Need::End), "G waits");
    harness.keys(b"n");
    harness.waited_out();
    assert!(!harness.view().at_end(), "not at the end");
}

#[test]
fn space_while_g_waits_goes_one_page_on_and_not_to_the_end() {
    let mut harness = long();
    harness.keys(b"G");
    let waiting = harness.view().top();
    let rows = harness.view().rows();
    harness.keys(b" ").waited_out();
    let top = harness.view().top();
    assert!(top > waiting && top <= waiting + rows, "{waiting} {top}");
    resized(&mut harness, &[(50, 12), (WINDOW.0, WINDOW.1)]);
    assert_eq!(harness.view().top(), top);
}

#[test]
fn k_while_g_waits_stays_on_the_row_above() {
    let mut harness = long();
    harness.keys(b"G");
    let waiting = harness.view().top();
    harness.keys(b"k");
    assert_eq!(harness.view().need(), None, "the wait is over");
    let top = harness.view().top();
    assert_eq!(top, waiting - 1);
    let above = top_place(&mut harness);
    harness.resize(50, WINDOW.1).keys(b"x");
    assert!(!harness.laid().is_whole(), "not laid out whole");
    assert_eq!(top_place(&mut harness), above);
}

#[test]
#[ignore = "slow"]
fn a_place_deep_in_a_long_document_stays_through_resizes_and_a_key_that_does_nothing() {
    let mut harness = long();
    harness.keys(b"/m900z\r").waited_out();
    harness.keys(b"jjj");
    let before = rows(&mut harness);
    resized(&mut harness, &[(47, WINDOW.1)]);
    harness.keys(b"x");
    resized(&mut harness, &[WINDOW]);
    assert_eq!(rows(&mut harness), before);
}

#[test]
fn backspace_to_a_row_that_cannot_be_the_top_keeps_the_row_for_a_window_that_can() {
    on_both(|read| {
        let mut harness = shown(&paragraphs(30), read);
        harness.keys(b"G").waited_out().keys(b"kkk");
        let row = top_place(&mut harness);
        harness.keys(b":1\r").waited_out();
        resized(&mut harness, &[(WINDOW.0, 24)]);
        harness.keys(b"\x7f").waited_out();
        assert!(
            harness.view().at_end(),
            "read {read}: the end holds it back"
        );
        resized(&mut harness, &[WINDOW]);
        assert_eq!(top_place(&mut harness), row, "read {read}");
    });
}

#[test]
#[ignore = "slow"]
fn backspace_to_the_end_while_the_layout_goes_on_ends_at_the_end() {
    let mut harness = long();
    harness.keys(b"G").waited_out();
    harness.keys(b":1\r").waited_out();
    // A layout of another width has not laid out the end.
    resized(&mut harness, &[(50, WINDOW.1)]);
    harness.keys(b"\x7f");
    assert_eq!(harness.view().need(), Some(&Need::KeptEnd), "it waits");
    harness.resize(60, WINDOW.1).keys(b"x");
    assert!(!harness.laid().is_whole(), "laid out a part at a time");
    harness.waited_out();
    assert!(harness.view().at_end());
    resized(&mut harness, &[(70, WINDOW.1)]);
    assert!(harness.view().at_end());
}

#[test]
fn a_resize_while_g_waits_does_not_lay_out_the_whole_document() {
    let mut harness = long();
    harness.keys(b"G");
    harness.resize(50, WINDOW.1).keys(b"x");
    assert_eq!(harness.view().need(), Some(&Need::End), "still waits");
    assert!(!harness.laid().is_whole(), "a part at a time");
    harness.waited_out();
    assert!(harness.view().at_end());
}

#[test]
fn a_resize_while_g_waits_in_a_pdf_alone_does_not_lay_out_the_whole_of_it() {
    let tall = crate::pager::tests::pdf_place::pages_of(&[(600.0, 1700.0); 60]);
    let mut harness = Harness::new("", WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .document(tall)
        .reading(reading());
    harness.seen();
    harness.keys(b"G");
    assert_eq!(harness.view().need(), Some(&Need::End), "G waits");
    harness.resize(50, WINDOW.1).keys(b"x");
    assert_eq!(harness.view().need(), Some(&Need::End), "still waits");
    assert!(!harness.laid().is_whole(), "a part at a time");
    harness.waited_out();
    assert!(harness.view().at_end());
}

#[test]
fn the_bars_list_scrolled_while_g_waits_stays_where_it_was() {
    let settings = PagerSettings {
        sidebar: Visibility::Auto,
        ..PagerSettings::new(SearchCase::Smart)
    };
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(120)
    };
    let mut harness = Harness::new(&sections(SECTIONS, ""), (120, 24))
        .caps(caps)
        .reading(reading())
        .settings(settings);
    harness.seen();
    harness.keys(b"G");
    assert_eq!(harness.view().need(), Some(&Need::End), "G waits");
    for _ in 0..3 {
        harness.keys(b"\x1b[<65;5;3M");
    }
    let first = harness.state().document().bar.first;
    assert!(first > 0, "the bar is scrolled");
    harness.waited_out();
    assert_eq!(harness.state().document().bar.first, first);
}

#[test]
#[ignore = "slow"]
fn a_place_gone_back_to_stands_where_the_layout_takes_the_view_to() {
    let mut harness = long();
    harness.keys(b"G").waited_out().keys(b"kkk");
    let row = top_place(&mut harness);
    harness.keys(b":1\r").waited_out();
    // A layout of another width has not come to the place.
    resized(&mut harness, &[(50, 24)]);
    harness.keys(b"\x7f");
    assert!(harness.view().need().is_some(), "it waits");
    harness.waited_out();
    assert!(harness.view().at_end(), "the end holds it back");
    resized(&mut harness, &[WINDOW]);
    assert_eq!(top_place(&mut harness), row);
}

#[test]
fn a_move_to_a_file_already_on_the_screen_drops_the_place() {
    on_both(|read| {
        let mut harness = stream(vec![text("a", 30), note()], read);
        harness.keys(b"G").waited_out().keys(b"kkkkkk");
        assert_eq!(top_of(&mut harness).0, 0, "read {read}");
        // In a taller window the end holds the view back, so `:n` moves nothing.
        harness.resize(WINDOW.0, 40).keys(b"").waited_out();
        harness.keys(b":n").waited_out();
        harness.resize(WINDOW.0, WINDOW.1).keys(b"").waited_out();
        assert!(harness.view().at_end(), "read {read}: the file is off");
    });
}

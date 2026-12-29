//! The reader's place in text stays until the reader moves: a new layout, as
//! for a window of another size or `M`, puts the view at it.
//!
//! The tests run on the harness, in text mode and in reading mode. A blank
//! line at the top is of text mode only, as every row of a reading page has
//! a place.

use super::reading::reading;
use crate::session::step::harness::Harness;
use crate::typeset::caps::Capabilities;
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

//! The status line's row in a window with the contents bar: a click on it
//! is the status line's own over the bar's columns too, and the wheel
//! there goes to the document, or nowhere over the bar's columns for the
//! sideways wheel. The window is 120 × 12: the bar is 30 columns wide, the
//! document's rows are 1 to 11 and the status line is row 12.

use super::sidebar::{click, many, status_of, wheel_down};
use super::*;
use crate::session::areas::Role;
use crate::session::sidebar::Visibility;
use crate::session::step::harness::Harness;

const STATUS: usize = 12;

/// The screens of a run of `source` in a window of 120 × `rows` with the
/// bar, as the reads `keys` give them.
fn run(source: &str, rows: u16, keys: &[&[u8]]) -> Vec<Seen> {
    ran(source, rows, keys).0
}

/// [`run`], and the area that has the keys at the end.
fn ran(source: &str, rows: u16, keys: &[&[u8]]) -> (Vec<Seen>, Role) {
    let pager = PagerSettings {
        sidebar: Visibility::Auto,
        ..PagerSettings::new(SearchCase::Smart)
    };
    let mut harness = Harness::new(source, (120, rows))
        .caps(screen_caps(120))
        .settings(pager);
    for keys in keys {
        harness.keys(keys);
    }
    let focus = harness.state().key_area;
    (harness.seen().to_vec(), focus)
}

/// The document's cells of the rows above the status line.
fn document(seen: &Seen) -> String {
    super::sidebar::document_of(seen)
}

#[test]
fn a_press_on_the_borders_column_of_the_status_row_does_not_take_hold_of_the_border() {
    // The click on a name of the path over the bar's columns is pinned in
    // `opening.rs`; here the status row is not the bar's.
    let press = format!("\x1b[<0;30;{STATUS}M").into_bytes();
    let mut harness = Harness::new(&many(30), (120, 12))
        .caps(screen_caps(120))
        .settings(PagerSettings {
            sidebar: Visibility::Auto,
            ..PagerSettings::new(SearchCase::Smart)
        });
    harness.keys(&press);
    assert!(!harness.state().sidebar.dragging);
    assert_eq!(harness.state().key_area, Role::Document);
}

#[test]
fn on_the_last_row_of_a_window_with_no_status_row_the_bar_has_the_press_and_the_wheel() {
    // A window of one row has no row for the status line: the bar has it
    // all, and a click in its columns chooses an entry.
    // A press on the border takes hold of it, as it does on any row.
    let pager = PagerSettings {
        sidebar: Visibility::Auto,
        ..PagerSettings::new(SearchCase::Smart)
    };
    let mut harness = Harness::new(&many(30), (120, 1))
        .caps(screen_caps(120))
        .settings(pager);
    harness.keys(b"\x1b[<0;30;1M");
    assert!(harness.state().sidebar.dragging);
    // The wheel over the bar's columns on that row scrolls the bar's list.
    harness.keys(b"\x1b[<0;30;1m");
    harness.keys(&wheel_down(5, 1));
    assert!(harness.state().document().scrolled.is_some());
}

#[test]
fn the_vertical_wheel_on_the_status_row_scrolls_the_document_in_both_columns() {
    for column in [5, 60] {
        let screens = run(&many(30), 12, &[&wheel_down(column, STATUS), b"q"]);
        let (before, after) = (&screens[0], screens.last().unwrap());
        assert_ne!(document(after), document(before), "column {column}");
    }
}

#[test]
fn the_wheel_with_shift_on_the_status_row_scrolls_the_document_beside_the_bar_only() {
    let shift = |column: usize| format!("\x1b[<69;{column};{STATUS}M").into_bytes();
    let beside = run(&many(30), 12, &[&shift(60), b"q"]);
    assert_ne!(document(beside.last().unwrap()), document(&beside[0]));
    let over = run(&many(30), 12, &[&shift(5), b"q"]);
    assert_eq!(over.last().unwrap().text(), over[0].text());
}

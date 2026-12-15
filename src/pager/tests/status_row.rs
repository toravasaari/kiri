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
fn a_click_on_the_status_row_over_the_bars_columns_is_not_a_click_on_the_bar() {
    let (screens, focus) = ran(&many(30), 12, &[&click(5, STATUS)]);
    assert_eq!(focus, Role::Document);
    let (before, after) = (&screens[0], screens.last().unwrap());
    assert_eq!(status_of(after), status_of(before));
    assert!(
        status_of(after).starts_with(" kiri "),
        "{}",
        status_of(after)
    );
    assert_eq!(after.text(), before.text());
    // The border's column on that row does not take hold of the border.
    let press = format!("\x1b[<0;30;{STATUS}M").into_bytes();
    let mut harness = Harness::new(&many(30), (120, 12))
        .caps(screen_caps(120))
        .settings(PagerSettings {
            sidebar: Visibility::Auto,
            ..PagerSettings::new(SearchCase::Smart)
        });
    harness.keys(&press);
    assert!(!harness.state().sidebar.dragging);
}

#[test]
fn a_click_on_the_last_row_of_a_window_with_no_status_row_goes_to_the_bar() {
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

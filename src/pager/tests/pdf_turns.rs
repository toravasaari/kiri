//! The page turns of a PDF: Space and `b` stop at the tops of the pages, PgDn
//! and PgUp move a window, and a last page that fits in the window is the last
//! stop.

use super::pdf_ahead::{ROWS, pages_sized};
use super::pdf_place::{PORTRAIT, SHEET, SHORT, TINY, pages_of, run};
use super::{PAGE_DOWN, PAGE_UP};

#[test]
fn pages_that_fit_are_turned_one_at_a_time_both_ways() {
    for points in [SHORT, SHEET] {
        let ran = run(&pages_sized(6, points), 120, &[b" ", b" ", b"b", b"b"]);
        assert_eq!(
            ran.tops,
            ["p1 r0", "p2 r0", "p3 r0", "p2 r0", "p1 r0"],
            "{points:?}"
        );
    }
}

#[test]
fn a_zoom_that_makes_the_pages_taller_than_the_window_turns_them_in_windows() {
    // At 110 % a page is 26 rows.
    let keys: [&[u8]; 5] = [b"z", b" ", b" ", b"b", b"b"];
    let ran = run(&pages_sized(3, SHEET), 120, &keys);
    assert_eq!(ran.tops, ["p1 r0", "p1 r23", "p2 r0", "p1 r3", "p1 r0"]);
}

#[test]
fn a_taller_page_is_turned_a_window_at_a_time_and_nothing_of_it_is_skipped() {
    // Rows 0, 23 and 46 of 57, and the next page's top; back, a window up
    // from the last row of the page above, and then to its top.
    let keys: [&[u8]; 6] = [b" ", b" ", b" ", b"b", b"b", b"b"];
    let ran = run(&pages_sized(3, PORTRAIT), 120, &keys);
    assert_eq!(
        ran.tops,
        [
            "p1 r0", "p1 r23", "p1 r46", "p2 r0", "p1 r34", "p1 r11", "p1 r0"
        ]
    );
}

#[test]
fn a_turn_from_inside_a_page_takes_that_page_or_the_next() {
    let keys: [&[u8]; 6] = [b" ", b"j", b"j", b"b", b"j", b" "];
    let ran = run(&pages_sized(4, SHEET), 120, &keys);
    assert_eq!(
        ran.tops,
        [
            "p1 r0", "p2 r0", "p2 r1", "p2 r2", "p2 r0", "p2 r1", "p3 r0"
        ]
    );
}

#[test]
fn page_down_and_page_up_move_a_window() {
    let keys: [&[u8]; 3] = [PAGE_DOWN, PAGE_DOWN, PAGE_UP];
    // A tall page: the rest of it does not fit, so a window moves.
    let ran = run(&pages_sized(3, PORTRAIT), 120, &keys);
    assert_eq!(ran.tops, ["p1 r0", "p1 r23", "p1 r46", "p1 r23"]);
    // Pages shorter than the window: a window moves too, from row 0 to row 23,
    // which is row 9 of the second page (14 rows a page, no blank line), then
    // to row 46, row 4 of the fourth page, and back to row 23.
    let ran = run(&pages_sized(6, SHORT), 120, &keys);
    assert_eq!(ran.tops, ["p1 r0", "p2 r9", "p4 r4", "p2 r9"]);
}

#[test]
fn a_document_that_is_no_pdf_keeps_a_window_on_space() {
    // A paragraph a line: 23 rows are 11 and a half paragraphs.
    let words: Vec<String> = (0..40).map(|at| format!("Line {at}.")).collect();
    let document = crate::typeset::parse::parse(&words.join("\n\n"));
    let typed = [b"x".as_slice(), b" ", b"q"];
    let (seen, _) = super::pdf_ahead::drive_window(
        &document,
        (super::pdf_zoom::text(120), (120, ROWS)),
        &typed,
        None,
        |_, _| {},
        || {},
    );
    let row = seen.last().expect("a frame").row(2);
    assert!(row.contains("Line 12."), "{row}");
}

#[test]
fn the_top_of_a_last_page_that_fits_is_the_last_stop() {
    // `G` and `End` do not cut its top, and a page turn, a page down and a
    // line down end there.
    for keys in [
        [b"G".as_slice()].as_slice(),
        &[b"\x1b[F"],
        &[b" ", b" ", b" ", b"j"],
        &[PAGE_DOWN, PAGE_DOWN, PAGE_DOWN, PAGE_DOWN],
    ] {
        let ran = run(&pages_sized(3, SHEET), 120, keys);
        assert_eq!(ran.tops.last().unwrap(), "p3 r0", "{keys:?}");
    }
    // A last page much shorter than the window stands at the top all the
    // same, with nothing below it, also when all of the document is in
    // the window at the start.
    let ran = run(&pages_of(&[PORTRAIT, SHORT]), 120, &[b"G"]);
    assert_eq!(ran.tops.last().unwrap(), "p2 r0");
    let ran = run(&pages_of(&[TINY, TINY]), 120, &[b"G"]);
    assert_eq!(ran.tops.last().unwrap(), "p2 r0");
}

#[test]
fn the_last_stop_is_the_last_pages_top_at_any_zoom() {
    // At 90 % a page is 21 rows and fits; at 110 % it is 26 and does not.
    let ran = run(&pages_sized(3, SHEET), 120, &[b"Z", b"G"]);
    assert_eq!(ran.tops.last().unwrap(), "p3 r0", "{:?}", ran.tops);
    let ran = run(&pages_sized(3, SHEET), 120, &[b"z", b"G"]);
    assert_eq!(ran.tops.last().unwrap(), "p3 r5", "{:?}", ran.tops);
}

#[test]
fn a_last_page_taller_than_the_window_ends_as_before() {
    // Two empty rows under the end: row 36 of 57.
    let ran = run(&pages_sized(2, PORTRAIT), 120, &[b"G"]);
    assert_eq!(ran.tops.last().unwrap(), "p2 r36");
}

#[test]
fn v_then_page_down_three_times_shows_each_page_from_its_top() {
    // A4 pages: after `v` each page is as high as the window, and no blank line
    // lies between it and the next, so a window of rows is a page, and each
    // press lands on the next page's top.
    let ran = run(
        &pages_sized(5, PORTRAIT),
        120,
        &[b"v", PAGE_DOWN, PAGE_DOWN, PAGE_DOWN],
    );
    assert_eq!(
        ran.tops,
        ["p1 r0", "p2 r0", "p3 r0", "p4 r0"],
        "{:?}",
        ran.tops
    );
}

#[test]
fn a_document_that_is_no_pdf_moves_a_window_on_page_down_as_on_space() {
    // Markdown paragraphs: PgDn moves a window, as Space does.
    let words: Vec<String> = (0..40).map(|at| format!("Line {at}.")).collect();
    let document = crate::typeset::parse::parse(&words.join("\n\n"));
    let typed = [b"x".as_slice(), PAGE_DOWN, b"q"];
    let (seen, _) = super::pdf_ahead::drive_window(
        &document,
        (super::pdf_zoom::text(120), (120, ROWS)),
        &typed,
        None,
        |_, _| {},
        || {},
    );
    let row = seen.last().expect("a frame").row(2);
    assert!(row.contains("Line 12."), "{row}");
}

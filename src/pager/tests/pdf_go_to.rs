//! Going to a page of a PDF by its number: `:12` and Enter, typed after the
//! colon, goes to the top of page 12, and a number past the last page says
//! so and leaves the view where it was.

use super::files::{show_files, two_files};
use super::pdf_ahead::{ROWS, drive_window, pages_sized};
use super::pdf_far::no_stand_in;
use super::pdf_place::{
    PORTRAIT, SHEET, SHORT, TINY, arriving, driven_on, pages_of, rested, run, top,
};
use super::pdf_zoom::text;
use super::*;

#[test]
fn a_colon_number_and_enter_go_to_the_top_of_that_page() {
    // In one read, as a terminal sends it: `:2` and Enter.
    let ran = run(&pages_of(&[PORTRAIT, PORTRAIT, PORTRAIT]), 120, &[b":2\r"]);
    assert_eq!(
        ran.tops.last().map(String::as_str),
        Some("p2 r0"),
        "{ran:?}"
    );
    assert_eq!(
        ran.numbers.last().map(String::as_str),
        Some("2/3"),
        "{ran:?}"
    );
}

#[test]
fn a_far_page_of_a_long_pdf_is_reached_and_no_frame_of_the_jump_shows_a_stand_in() {
    let keys: [&[u8]; 4] = [b"x", b":1000\r", b"", b"q"];
    let (seen, _) = drive_window(
        &pages_sized(1000, SHEET),
        (text(120), (120, ROWS)),
        &keys,
        None,
        arriving,
        || {},
    );
    let tops: Vec<String> = seen.iter().filter_map(top).collect();
    assert_eq!(
        tops.last().map(String::as_str),
        Some("p1000 r0"),
        "{tops:?}"
    );
    for (frame, seen) in seen.iter().enumerate() {
        no_stand_in(seen, frame);
    }
}

#[test]
fn a_last_page_shorter_and_taller_than_the_window_is_gone_to_at_its_top() {
    for pages in [[PORTRAIT, TINY], [TINY, PORTRAIT], [SHORT, SHORT]] {
        let ran = run(&pages_of(&pages), 120, &[b":2\r"]);
        assert_eq!(
            ran.tops.last().map(String::as_str),
            Some("p2 r0"),
            "{pages:?} {ran:?}"
        );
    }
}

#[test]
fn a_number_on_the_last_page_then_a_zoom_stays_at_the_top_of_that_page() {
    let ran = run(&pages_sized(3, SHEET), 120, &rested(&[b"G", b":3\r", b"z"]));
    assert_eq!(
        ran.tops.last().map(String::as_str),
        Some("p3 r0"),
        "{ran:?}"
    );
}

#[test]
fn escape_closes_the_number_and_the_view_stays() {
    let ran = run(
        &pages_of(&[PORTRAIT, PORTRAIT, PORTRAIT]),
        120,
        &[b":2", b"\x1b"],
    );
    assert_eq!(ran.tops, ["p1 r0"], "{ran:?}");
}

#[test]
fn backspace_takes_the_digit_off_then_closes_the_number_and_the_view_stays() {
    // `:2`, then Backspace takes the 2 off and leaves the number open, and
    // the next Backspace, with no digit left, closes it.
    let ran = run(
        &pages_of(&[PORTRAIT, PORTRAIT, PORTRAIT]),
        120,
        &[b":2", b"\x7f", b"\x7f"],
    );
    assert_eq!(ran.tops, ["p1 r0"], "{ran:?}");
}

#[test]
fn a_number_past_the_last_page_says_so_and_the_view_stays() {
    let document = pages_of(&[PORTRAIT, PORTRAIT, PORTRAIT]);
    let (tops, seen) = driven_on(
        &document,
        (120, ROWS),
        &[b"x", b":9999\r", b"q"],
        &[],
        arriving,
    );
    assert_eq!(tops, ["p1 r0"]);
    assert!(
        seen.text().contains("no page 9999, the last is 3"),
        "{}",
        seen.text()
    );
}

#[test]
fn a_number_too_large_to_read_is_past_the_last_page_too() {
    let document = pages_of(&[PORTRAIT, PORTRAIT, PORTRAIT]);
    let big = "9".repeat(30);
    let typed = [b"x".as_slice(), b":", big.as_bytes(), b"\r", b"q"];
    let (tops, seen) = driven_on(&document, (120, ROWS), &typed, &[], arriving);
    assert_eq!(tops, ["p1 r0"]);
    assert!(seen.text().contains("no page "), "{}", seen.text());
}

#[test]
fn an_enter_on_an_emptied_number_moves_nothing() {
    // The digit goes, which cancels the number: Enter then is the document's.
    let ran = run(
        &pages_of(&[PORTRAIT, PORTRAIT]),
        120,
        &[b":2", b"\x7f", b"\r"],
    );
    assert_eq!(ran.tops, ["p1 r0"], "{ran:?}");
}

#[test]
fn a_number_in_a_document_that_is_no_pdf_says_there_are_no_pages_and_stays() {
    let mut terminal = Fake::new(40, 6, &[b":2\r"]);
    show(&numbers(30), &mut terminal);
    let screens = terminal.screens();
    let last = screens.last().unwrap();
    assert!(
        screen_text(last).contains("no pages to go to"),
        "{screens:#?}"
    );
    assert_eq!(
        screen_above(last, 6),
        screen_above(&screens[0], 6),
        "{screens:#?}"
    );
}

#[test]
fn a_colon_and_a_digit_open_the_number_with_several_files_too() {
    let mut terminal = Fake::new(40, 6, &[b":1"]);
    show_files(&two_files(), &mut terminal);
    let screens = terminal.screens();
    assert!(
        screens
            .iter()
            .any(|screen| screen_text(screen).contains(" :1▏")),
        "{screens:#?}"
    );
}

#[test]
fn a_zero_after_a_colon_opens_no_number() {
    let mut terminal = Fake::new(40, 6, &[b":0"]);
    show(&numbers(30), &mut terminal);
    let screens = terminal.screens();
    assert!(
        screens
            .iter()
            .all(|screen| !screen_text(screen).contains(":0▏")),
        "{screens:#?}"
    );
}

#[test]
fn a_window_with_no_status_line_opens_no_number() {
    let mut terminal = Fake::new(40, 1, &[b":1"]);
    show(&numbers(30), &mut terminal);
    let screens = terminal.screens();
    assert!(
        screens
            .iter()
            .all(|screen| !screen_text(screen).contains(":1▏")),
        "{screens:#?}"
    );
}

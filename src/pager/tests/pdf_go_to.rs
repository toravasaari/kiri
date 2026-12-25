//! Going to a page of a PDF by its number: `:12` and Enter, typed after the
//! colon, goes to the top of page 12, and a number past the last page says
//! so and leaves the view where it was.

use super::files::{show_files, two_files};
use super::pdf_ahead::{ROWS, caps, drive_window, pages, pages_sized, planner};
use super::pdf_far::no_stand_in;
use super::pdf_place::{
    PORTRAIT, SHEET, SHORT, TINY, arriving, driven_on, number, pages_of, rested, run, top,
    unplanned,
};
use super::pdf_zoom::text;
use super::*;
use crate::images::Loads;
use crate::load::testing::Expecting;
use crate::load::watch::Reloaded;
use crate::typeset::inputs::Inputs;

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
    // One Backspace takes the digit off and leaves the number open and empty;
    // Enter then cancels it and does nothing else.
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
    // Without a status line the colon does not open, so `j` after it is the
    // document's and scrolls a line.
    let mut terminal = Fake::new(40, 1, &[b":1", b"j"]);
    show(&numbers(30), &mut terminal);
    let texts: Vec<Vec<String>> = (terminal.seen().iter())
        .map(|seen| vec![seen.row(1).trim_end().to_owned()])
        .collect();
    assert_eq!(texts, [["  Line 1"], [""]], "{texts:#?}");
}

/// Every page fails to draw: the page that is gone to shows its reason.
fn all_fail(terminal: &mut Fake, asked: &Expecting) {
    let asked = asked.clone();
    terminal.hook = Some(Box::new(move |_| {
        for (_, arrival) in asked.0.borrow_mut().drain(..) {
            if !arrival.stopped() {
                arrival.come(Err(ImageError::PageLimit("too slow".into())));
            }
        }
    }));
}

#[test]
fn a_number_that_goes_to_a_failed_page_shows_its_reason_and_the_number() {
    let (seen, _) = drive_window(
        &pages_of(&[PORTRAIT; 5]),
        (pictures(), (120, ROWS)),
        &[b"x", b":3\r", b"", b"", b"", b"q"],
        None,
        all_fail,
        || {},
    );
    // The frame after the jump shows the reason on the top row, and the status
    // line the page. Later all five pages have failed and the whole document
    // fits in the window, so the last frame is at page 1.
    let jumped = seen.iter().any(|frame| {
        frame.row(1).contains("✗ page 3: too slow") && number(frame).as_deref() == Some("3/5")
    });
    assert!(jumped, "{seen:#?}");
}

#[test]
fn a_g_still_waiting_for_pages_is_done_waiting_when_a_number_goes_somewhere() {
    // `G` waits for pages the layout has not reached. `:50` is a move: the
    // view goes to page 50, not to the end that `G` was waiting for.
    let tall = (600.0, 1700.0);
    let mut typed = vec![b"x".as_slice(), b"G"];
    typed.extend([b"".as_slice(); 8]);
    typed.push(b":50\r");
    typed.extend([b"".as_slice(); 100]);
    typed.push(b"q");
    let seen = unplanned(&pages_of(&[tall; 100]), &typed);
    let mut tops: Vec<String> = seen.iter().filter_map(top).collect();
    tops.dedup();
    assert_eq!(tops, ["p1 r0", "p3 r93", "p50 r0"], "{tops:?}");
}

/// Inputs of a terminal that draws pictures, as a failed page needs to show
/// its reason.
fn pictures() -> Inputs {
    let mut inputs = Inputs::new(caps());
    inputs.caps.height = Some(ROWS);
    inputs
}

/// The pages at the top of the window of a run of `typed` on `document`, as
/// the pager's reload tests drive it: `then` answers the `r` among them.
fn tops_reloaded(document: &Document, then: &mut Then, typed: &[&[u8]]) -> Vec<String> {
    let runner = Expecting::default();
    let mut terminal = Fake::new(120, ROWS, typed);
    arriving(&mut terminal, &runner);
    let mut inputs = text(120);
    let options = Options {
        planner: Some(planner()),
        files: Some(then),
        ..Options::new(SearchCase::Smart)
    };
    let mut loads = Loads::with(Box::new(runner));
    let session = session_for(&options);
    let mut driver = Driver::new(
        Content::Document(document),
        None,
        session,
        &mut inputs,
        options,
        &mut loads,
        &mut terminal,
    );
    while driver.round().unwrap() {}
    drop(driver);
    loads.halt();
    let mut tops: Vec<String> = terminal.seen().iter().filter_map(top).collect();
    tops.dedup();
    tops
}

#[test]
fn backspace_after_a_far_jump_goes_back_to_the_same_page_and_row() {
    // Five rows into page 2, then page 500; Backspace is back in page 2.
    let keys = rested(&[b":2\r", b"j", b"j", b"j", b"j", b"j", b":500\r", b"\x7f"]);
    let ran = run(&pages_sized(1000, SHEET), 120, &keys);
    assert_eq!(
        ran.tops.last().map(String::as_str),
        Some("p2 r5"),
        "{ran:?}"
    );
}

#[test]
fn backspace_after_a_zoom_in_between_comes_back_to_the_same_place_in_proportion() {
    // Row 5 of 23 rows at 100 % is row 6 of 26 at 110 %, rounded: the place
    // is kept as a share of the page, not as a row.
    let keys = rested(&[
        b":2\r", b"j", b"j", b"j", b"j", b"j", b":500\r", b"z", b"\x7f",
    ]);
    let ran = run(&pages_sized(1000, SHEET), 120, &keys);
    assert_eq!(
        ran.tops.last().map(String::as_str),
        Some("p2 r6"),
        "{ran:?}"
    );
}

#[test]
fn two_numbers_and_two_backspaces_come_back_in_order() {
    let keys = rested(&[b":5\r", b":9\r", b"\x7f", b"\x7f"]);
    let ran = run(&pages_sized(10, SHEET), 120, &keys);
    assert_eq!(
        ran.tops,
        ["p1 r0", "p5 r0", "p9 r0", "p5 r0", "p1 r0"],
        "{ran:?}"
    );
}

#[test]
fn backspace_after_a_number_while_a_g_still_waits_goes_back_and_ends_the_wait() {
    // `G` waits for pages the layout has not reached; Backspace goes to page
    // 1, where the reader was before `:5`, and the wait does not take the
    // view to the end.
    let tall = (600.0, 1700.0);
    let mut typed = vec![b"x".as_slice(), b":5\r"];
    typed.extend([b"".as_slice(); 8]);
    typed.push(b"G");
    typed.extend([b"".as_slice(); 8]);
    typed.push(b"\x7f");
    typed.extend([b"".as_slice(); 40]);
    typed.push(b"q");
    let seen = unplanned(&pages_of(&[tall; 100]), &typed);
    let mut tops: Vec<String> = seen.iter().filter_map(top).collect();
    tops.dedup();
    assert_eq!(tops.last().map(String::as_str), Some("p1 r0"), "{tops:?}");
}

#[test]
fn backspace_after_a_number_from_a_view_held_at_the_end_goes_back_to_the_end() {
    // The top the reader has at the end, zoomed once, before the number.
    let before = rested(&[b"G", b"z"]);
    let held = run(&pages_sized(2, PORTRAIT), 120, &before);
    let held = held.tops.last().unwrap().clone();
    let keys = rested(&[b"G", b"z", b":1\r", b"\x7f"]);
    let ran = run(&pages_sized(2, PORTRAIT), 120, &keys);
    assert_eq!(ran.tops.last(), Some(&held), "{ran:?}");
}

#[test]
fn backspace_after_a_number_goes_back_to_the_place_of_a_pdf_read_again_in_between() {
    // Page 2, five rows down, then page 3; the PDF is read again with `r`,
    // and Backspace is back in page 2.
    let mut then = Then::new([Reloaded::Document(pages(5))]);
    let typed: Vec<&[u8]> = [
        b"x".as_slice(),
        b":2\r",
        b"j",
        b"j",
        b"j",
        b"j",
        b"j",
        b":3\r",
        b"r",
        b"",
        b"",
        b"",
        b"",
        b"\x7f",
        b"",
        b"",
        b"",
        b"",
        b"q",
    ]
    .to_vec();
    let tops = tops_reloaded(&pages(5), &mut then, &typed);
    assert_eq!(tops.last().map(String::as_str), Some("p2 r5"), "{tops:?}");
}

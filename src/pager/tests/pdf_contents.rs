//! The contents bar of a PDF, with entries that are given to it, as
//! bookmarks are: Enter and a click go to the top of an entry's page,
//! Backspace comes back, and the preview and Escape move the view as they do
//! among headings.

use super::pdf_ahead::{A4_HEIGHT, ROWS, pages_tall, planner};
use super::pdf_place::{arriving, rested, top};
use super::pdf_zoom::text;
use super::sidebar::{click, status_of};
use super::*;
use crate::load::testing::Expecting;
use crate::present::seen::Seen;
use crate::typeset::contents::{Contents, Given};

/// The frames of a PDF of three pages in a window of 120 columns, with the
/// entries `One` (page 1), `Two` (page 2), `Lost` (no page) and `Three`
/// (page 3) in the contents bar, as `typed` is typed, with the preview set
/// to `preview`.
fn listed(preview: bool, typed: &[&[u8]]) -> Vec<Seen> {
    let document = pages_tall(3, A4_HEIGHT);
    let keys = rested(typed);
    let keys: Vec<&[u8]> = [b"x".as_slice()]
        .into_iter()
        .chain(keys)
        .chain([b"q".as_slice()])
        .collect();
    let runner = Expecting::default();
    let mut terminal = Fake::new(120, ROWS, &keys);
    arriving(&mut terminal, &runner);
    let mut options = Options {
        planner: Some(planner()),
        ..Options::new(SearchCase::Smart)
    };
    let mut loads = Loads::with(Box::new(runner));
    let session = session_for(&options);
    let mut inputs = text(120);
    let content = Content::Document(&document);
    let mut driver = Driver::new(
        content,
        None,
        session,
        &mut inputs,
        options,
        &mut loads,
        &mut terminal,
    );
    driver.state.show(content, &driver.session);
    let given = |text: &str, page| Given {
        level: 1,
        text: text.to_owned(),
        page,
        folded: false,
    };
    let edition = driver.state.document_mut().edition.as_mut().unwrap();
    edition.contents = Contents::listed([
        given("One", Some(0)),
        given("Two", Some(1)),
        given("Lost", None),
        given("Three", Some(2)),
    ]);
    driver.state.sidebar.preview = preview;
    while driver.round().unwrap() {}
    drop(driver);
    loads.halt();
    terminal.seen().to_vec()
}

/// The page at the top of the window on each frame, once while it stays.
fn tops(seen: &[Seen]) -> Vec<String> {
    let mut tops: Vec<String> = seen.iter().filter_map(top).collect();
    tops.dedup();
    tops
}

#[test]
fn enter_on_an_entry_goes_to_the_top_of_its_page_and_backspace_comes_back() {
    let seen = listed(false, &[b"t", b"j", b"\r", b"\x7f"]);
    assert_eq!(tops(&seen), ["p1 r0", "p2 r0", "p1 r0"]);
}

#[test]
fn a_click_on_an_entry_goes_to_the_top_of_its_page() {
    let seen = listed(false, &[&click(5, 4)]);
    assert_eq!(tops(&seen), ["p1 r0", "p3 r0"]);
}

#[test]
fn enter_on_an_entry_with_no_page_says_so_and_the_view_stays() {
    let seen = listed(false, &[b"t", b"jj", b"\r"]);
    assert_eq!(tops(&seen), ["p1 r0"]);
    let said = (seen.iter()).any(|seen| status_of(seen).contains("no page for this entry"));
    assert!(said, "{}", seen.last().unwrap().text());
}

#[test]
fn the_preview_shows_the_page_of_the_selected_entry_and_escape_comes_back() {
    let seen = listed(true, &[b"t", b"j", b"\x1b", b""]);
    assert_eq!(tops(&seen), ["p1 r0", "p2 r0", "p1 r0"]);
}

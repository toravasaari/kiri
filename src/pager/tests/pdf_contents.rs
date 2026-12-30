//! The contents bar of a PDF, with entries that are given to it, as
//! bookmarks are: Enter and a click go to the top of an entry's page,
//! Backspace comes back, and the preview and Escape move the view as they do
//! among headings.

use super::pdf_ahead::{A4_HEIGHT, ROWS, pages_tall, planner};
use super::pdf_place::{arriving, arriving_with, number, rested, top, tops};
use super::pdf_zoom::text;
use super::sidebar::{click, marked, status_of};
use super::*;
use crate::load::testing::Expecting;
use crate::present::seen::Seen;
use crate::typeset::contents::{Contents, Given};
use crate::typeset::images::bookmarks::Bookmarks;
use crate::typeset::images::page_links::{LinkTarget, PageLink, Piece};

/// The frames of a PDF of three pages in a window of 120 columns, with the
/// entries `One` (page 1), `Two` (page 2), `Lost` (no page) and `Three`
/// (page 3) in the contents bar, as `typed` is typed, with the preview set
/// to `preview`.
fn listed(preview: bool, typed: &[&[u8]]) -> Vec<Seen> {
    let entries = [
        ("One", Some(0)),
        ("Two", Some(1)),
        ("Lost", None),
        ("Three", Some(2)),
    ];
    listing(&entries, preview, typed)
}

/// [`listed`] with `entries` in the bar, each its text and its page.
fn listing(entries: &[(&str, Option<usize>)], preview: bool, typed: &[&[u8]]) -> Vec<Seen> {
    listing_on(entries, preview, typed, None, arriving)
}

/// [`listing`] with `files` to read the document again from, and the pages
/// coming as `pictures` has them.
pub(super) fn listing_on(
    entries: &[(&str, Option<usize>)],
    preview: bool,
    typed: &[&[u8]],
    files: Option<&mut dyn SourceFiles>,
    pictures: impl FnOnce(&mut Fake, &Expecting),
) -> Vec<Seen> {
    listing_pages(3, entries, preview, typed, files, pictures)
}

/// [`listing_on`] for a PDF of `count` pages.
fn listing_pages(
    count: usize,
    entries: &[(&str, Option<usize>)],
    preview: bool,
    typed: &[&[u8]],
    files: Option<&mut dyn SourceFiles>,
    pictures: impl FnOnce(&mut Fake, &Expecting),
) -> Vec<Seen> {
    let document = pages_tall(count, A4_HEIGHT);
    let keys = rested(typed);
    let keys: Vec<&[u8]> = [b"x".as_slice()]
        .into_iter()
        .chain(keys)
        .chain([b"q".as_slice()])
        .collect();
    let runner = Expecting::default();
    let mut terminal = Fake::new(120, ROWS, &keys);
    pictures(&mut terminal, &runner);
    let options = Options {
        planner: Some(planner()),
        files,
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
    let given = entries.iter().map(|&(text, page)| Given {
        level: 1,
        text: text.to_owned(),
        page,
        folded: false,
    });
    let edition = driver.state.document_mut().edition.as_mut().unwrap();
    edition.contents = Contents::listed(given, false);
    driver.state.sidebar.preview = preview;
    while driver.round().unwrap() {}
    drop(driver);
    loads.halt();
    terminal.seen().to_vec()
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
#[ignore = "slow"]
fn escape_from_a_preview_of_a_far_entry_comes_back_to_the_row_of_a_long_pdf() {
    // Forty pages, the reader down page 2, then the bar's last entry on
    // page 40 previewed, and Esc.
    let entries = [("One", Some(0)), ("Far", Some(39))];
    let down = vec![b"j".as_slice(); 88];
    let before = listing_pages(40, &entries, true, &down, None, arriving);
    let before = top(before.last().unwrap()).expect("a page at the top");
    assert!(before.starts_with("p2 "), "{before}");
    let typed: Vec<&[u8]> = down
        .into_iter()
        .chain([b"t".as_slice(), b"G", b"\x1b"])
        .collect();
    let seen = listing_pages(40, &entries, true, &typed, None, arriving);
    let last = top(seen.last().unwrap());
    assert_eq!(last.as_deref(), Some(before.as_str()), "{:?}", tops(&seen));
}

#[test]
fn the_preview_shows_the_page_of_the_selected_entry_and_escape_comes_back() {
    let seen = listed(true, &[b"t", b"j", b"\x1b", b""]);
    assert_eq!(tops(&seen), ["p1 r0", "p2 r0", "p1 r0"]);
}

/// The entries marked as the one the reader is in, once while it stays, as
/// `typed` is typed with two entries of page 2 in the bar.
fn marks(preview: bool, typed: &[&[u8]]) -> Vec<String> {
    let entries = [
        ("One", Some(0)),
        ("Two", Some(1)),
        ("Also", Some(1)),
        ("Three", Some(2)),
    ];
    let names = entries.map(|(name, _)| name);
    let seen = listing(&entries, preview, typed);
    let mut marks: Vec<String> = seen.iter().flat_map(|seen| marked(seen, &names)).collect();
    marks.dedup();
    marks
}

#[test]
fn enter_marks_the_entry_it_goes_to_and_not_the_last_one_of_the_page() {
    assert_eq!(marks(false, &[b"t", b"j", b"\r"]), ["One", "Two"]);
}

#[test]
fn the_preview_marks_the_entry_it_shows_and_not_the_last_one_of_the_page() {
    assert_eq!(marks(true, &[b"t", b"j", b""]), ["One", "Two"]);
    assert_eq!(
        marks(true, &[b"t", b"j", b"\x1b", b""]),
        ["One", "Two", "One"]
    );
}

#[test]
fn an_entry_gone_to_stays_marked_through_new_layouts_until_the_view_moves() {
    // A zoom out and in again lays the pages out anew and is no move.
    let zoomed = marks(false, &[b"t", b"j", b"\r", b"-", b"+", b""]);
    assert_eq!(zoomed, ["One", "Two"]);
    let scrolled = marks(false, &[b"t", b"j", b"\r", b"j", b""]);
    assert_eq!(scrolled, ["One", "Two", "Also"]);
}

#[test]
fn a_jump_to_another_page_ends_the_mark_of_the_entry_gone_to() {
    let there: [&[u8]; 3] = [b"t", b"j", b"\r"];
    let then = |key: &'static [u8]| marks(false, &[&there[..], &[key, b""]].concat());
    assert_eq!(then(b":3\r"), ["One", "Two", "Three"]);
    assert_eq!(then(b"G"), ["One", "Two", "Three"]);
    assert_eq!(then(b"\x7f"), ["One", "Two", "One"]);
    // The jump to the page the reader is at the top of.
    assert_eq!(then(b":2\r"), ["One", "Two", "Also"]);
}

#[test]
fn the_mark_is_on_the_last_entry_of_the_page_that_the_status_line_numbers() {
    // Not in the order of the pages.
    let entries = [
        ("Late", Some(2)),
        ("Two", Some(1)),
        ("Also", Some(1)),
        ("One", Some(0)),
    ];
    let names = entries.map(|(name, _)| name);
    let down: &[u8] = b"\x04";
    let seen = listing(&entries, false, &[down; 12]);
    let mut met: Vec<(String, String)> = (seen.iter())
        .filter_map(|seen| Some((number(seen)?, marked(seen, &names).join(" "))))
        .collect();
    met.dedup();
    let page = |number: &str, name: &str| (number.to_owned(), name.to_owned());
    let expected = [page("1/3", "One"), page("2/3", "Also"), page("3/3", "Late")];
    assert_eq!(met, expected);
}

#[test]
fn a_page_number_typed_in_the_bar_gives_the_focus_to_the_document() {
    for preview in [false, true] {
        let seen = listed(preview, &[b"t", b":2\r", b"j", b""]);
        assert_eq!(tops(&seen), ["p1 r0", "p2 r0", "p2 r1"], "{preview}");
    }
}

#[test]
fn a_page_number_typed_in_the_bar_is_not_undone_by_escape_and_backspace_goes_back() {
    for preview in [false, true] {
        let seen = listed(preview, &[b"t", b"j", b":3\r", b"\x1b", b""]);
        let there = match preview {
            true => &["p1 r0", "p2 r0", "p3 r0"][..],
            false => &["p1 r0", "p3 r0"][..],
        };
        assert_eq!(tops(&seen), there, "{preview}");
        let back = listed(preview, &[b"t", b"j", b":3\r", b"\x7f", b""]);
        assert_eq!(
            tops(&back).last().map(String::as_str),
            Some("p1 r0"),
            "{preview}"
        );
    }
}

/// Has each page come with page 1's one link, to page 3.
fn linked(terminal: &mut Fake, asked: &Expecting) {
    arriving_with(terminal, asked, |number| match number {
        1 => vec![PageLink {
            pieces: vec![Piece {
                left: 75.0,
                top: 30.0,
                right: 150.0,
                bottom: 48.0,
            }],
            target: LinkTarget::Page(3),
            spot: 0,
            frame: None,
        }],
        _ => Vec::new(),
    });
}

#[test]
fn a_followed_link_brings_the_current_entry_back_into_view_in_a_scrolled_bar() {
    let names: Vec<String> = (0..40).map(|n| format!("E{n:02}")).collect();
    let entries: Vec<(&str, Option<usize>)> = (names.iter().enumerate())
        .map(|(n, name)| (name.as_str(), [Some(0), Some(2)].get(n).copied().flatten()))
        .collect();
    let wheel: &[u8] = b"\x1b[<65;5;4M";
    let typed = [wheel, wheel, wheel, wheel, wheel, wheel, b"\t", b"\r", b""];
    let seen = listing_on(&entries, false, &typed, None, linked);
    let last = seen.last().unwrap();
    assert_eq!(tops(&seen).last().map(String::as_str), Some("p3 r0"));
    // The entry of page 3 has the mark of the current one on its row.
    let marked = (last.rows.iter()).any(|row| {
        let row = row.text();
        row.starts_with('▌') && row.contains("E01")
    });
    assert!(marked, "{}", last.text());
}

#[test]
fn escape_after_a_reload_does_not_bring_back_the_selected_link() {
    let entries = [("One", Some(0))];
    // The bar stays after the reload: the new version has the bookmark too.
    let mut reloaded = pages_tall(3, A4_HEIGHT);
    reloaded.outline = Some(Bookmarks {
        entries: vec![Given {
            level: 1,
            text: "One".to_owned(),
            page: Some(0),
            folded: false,
        }],
        more: false,
    });
    let mut then = Then::new([Reloaded::Document(reloaded)]);
    let typed: [&[u8]; 4] = [b"\t", b"t", b"r", b"\x1b"];
    let files = Some(&mut then as &mut dyn SourceFiles);
    let seen = listing_on(&entries, true, &typed, files, linked);
    assert_eq!(then.asked, 1);
    let status = status_of(seen.last().unwrap());
    assert!(!status.contains("page 3"), "{status}");
}

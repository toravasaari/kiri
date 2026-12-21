//! `v` on a PDF: each page is as tall as the window shows, `z` leaves that
//! for the zoom as it was, and a page turn lands on the top of a page.

use super::pdf_ahead::{A4_HEIGHT, CELL, drive_window};
use super::*;
use crate::typeset::model::{Block, PdfPage};

/// The rows of the window, its status line among them.
const ROWS: u16 = 24;

/// A portrait page: at its natural size 800 pixels wide and taller than the
/// window.
const PORTRAIT: (f32, f32) = (600.0, A4_HEIGHT);

/// A landscape page.
const LANDSCAPE: (f32, f32) = (A4_HEIGHT, 600.0);

/// What the status line of the frame `text` says of the zoom, when it says
/// something.
fn said(text: &str) -> Option<String> {
    let rest = &text[text.find("zoom: ")?..];
    match rest.starts_with("zoom: fit page") {
        true => Some("zoom: fit page".to_owned()),
        false => Some(rest[..=rest.find('%')?].to_owned()),
    }
}

/// The page and its row on the first row of the frame `seen`, as `p2 r0`.
fn top(seen: &Seen) -> Option<String> {
    let row = seen.row(1);
    let marker = &row[row.find("⟦p")? + '⟦'.len_utf8()..];
    let mut words = marker.split([' ', '⟧']);
    Some(format!("{} {}", words.next()?, words.next()?))
}

/// What a run came to: each once in order, what the status line said of the
/// zoom and the page at the top of the window.
struct Fitted {
    said: Vec<String>,
    tops: Vec<String>,
}

/// Runs the pager on `document` in a window of `columns` columns and
/// [`ROWS`] rows, typing `keys` after a frame each and then `q`.
fn run(document: &Document, columns: u16, keys: &[&[u8]]) -> Fitted {
    let inputs = Inputs::new(Capabilities {
        cell_pixels: Some(CELL),
        ..Capabilities::kitty(columns)
    });
    let mut typed = vec![b"x".as_slice()];
    typed.extend_from_slice(keys);
    typed.push(b"q");
    let window = (inputs, (columns, ROWS));
    let (seen, _) = drive_window(document, window, &typed, None, |_, _| {}, || {});
    let mut said: Vec<String> = seen.iter().filter_map(|seen| said(&seen.text())).collect();
    said.dedup();
    let mut tops: Vec<String> = seen.iter().filter_map(top).collect();
    tops.dedup();
    Fitted { said, tops }
}

/// A PDF of `count` pages of `points`.
fn pdf(count: usize, (wide, tall): (f32, f32)) -> Document {
    let page = |number| Block::PdfPage(PdfPage::new(number, wide, tall));
    Document::new((1..=count).map(page).collect())
}

#[test]
fn v_fits_the_pages_and_says_so_and_a_second_v_goes_back() {
    let ran = run(&pdf(3, PORTRAIT), 120, &[b"v", b"v"]);
    assert_eq!(ran.said, ["zoom: fit page", "zoom: 100 %"]);
}

#[test]
fn z_leaves_the_fit_and_steps_from_the_zoom_as_it_was() {
    let ran = run(&pdf(3, PORTRAIT), 120, &[b"z", b"v", b"z"]);
    assert_eq!(ran.said, ["zoom: 110 %", "zoom: fit page", "zoom: 125 %"]);
}

#[test]
fn in_the_fit_a_page_turn_goes_to_the_top_of_a_page() {
    // A portrait page as tall as the window, and two that the window's
    // width keeps shorter than it.
    for (name, columns, points) in [
        ("portrait", 120, PORTRAIT),
        ("landscape", 40, LANDSCAPE),
        ("narrow", 30, PORTRAIT),
    ] {
        let ran = run(&pdf(6, points), columns, &[b"v", b" ", b" ", b"b"]);
        assert_eq!(ran.tops, ["p1 r0", "p2 r0", "p3 r0", "p2 r0"], "{name}");
    }
}

#[test]
fn in_the_fit_a_page_turn_from_inside_a_page_takes_that_page_or_the_next() {
    let keys: [&[u8]; 6] = [b"v", b"j", b"j", b"b", b"j", b" "];
    let ran = run(&pdf(6, PORTRAIT), 120, &keys);
    assert_eq!(
        ran.tops,
        ["p1 r0", "p1 r1", "p1 r2", "p1 r0", "p1 r1", "p2 r0"]
    );
}

#[test]
fn in_the_fit_a_page_down_on_the_last_page_stays_on_its_top() {
    let ran = run(&pdf(3, PORTRAIT), 120, &[b"v", b" ", b" ", b" "]);
    assert_eq!(ran.tops, ["p1 r0", "p2 r0", "p3 r0"]);
}

#[test]
fn v_does_nothing_on_markdown_and_under_the_help() {
    let markdown = crate::typeset::parse::parse("# Title\n\nWords.\n");
    let ran = run(&markdown, 80, &[b"v"]);
    assert_eq!(ran.said, Vec::<String>::new());
    let ran = run(&pdf(3, PORTRAIT), 120, &[b"?", b"v", b"q"]);
    assert_eq!(ran.said, Vec::<String>::new());
}

/// Where two page downs leave a window at 100 %, whose pages are 57 rows.
const DEEP: [&str; 3] = ["p1 r0", "p1 r23", "p1 r46"];

#[test]
fn v_from_deep_in_a_page_stays_on_it_at_the_same_place_in_proportion() {
    // The fit's page is 23 rows: row 19 of them.
    let ran = run(&pdf(6, PORTRAIT), 120, &[b" ", b" ", b"v"]);
    assert_eq!(ran.tops, [&DEEP[..], &["p1 r19"]].concat());
    // A second `v` goes back to 47 of 57, the nearest row there is.
    let ran = run(&pdf(6, PORTRAIT), 120, &[b" ", b" ", b"v", b"v"]);
    assert_eq!(ran.tops, [&DEEP[..], &["p1 r19", "p1 r47"]].concat());
}

#[test]
fn z_from_deep_in_a_page_stays_on_it_at_the_same_place_in_proportion() {
    // 90 % is 51 rows and 80 % is 46.
    let ran = run(&pdf(6, PORTRAIT), 120, &[b" ", b" ", b"Z", b"Z"]);
    assert_eq!(ran.tops, [&DEEP[..], &["p1 r41", "p1 r37"]].concat());
}

/// Runs the pager on six portrait pages in a window of 120 columns and
/// [`ROWS`] rows, types `keys`, and then makes the window one of `columns`
/// and `rows`. The pages at the top of the window, as [`Fitted::tops`], and
/// row `bottom` of the last frame.
fn resized(keys: &[&[u8]], (columns, rows): (u16, u16), bottom: u16) -> (Vec<String>, String) {
    let inputs = Inputs::new(Capabilities {
        cell_pixels: Some(CELL),
        ..Capabilities::kitty(120)
    });
    let mut typed = vec![b"x".as_slice()];
    typed.extend_from_slice(keys);
    let before = typed.len();
    typed.extend([b"x".as_slice(), b"x", b"x", b"q"]);
    let reads = typed.len();
    let (seen, _) = drive_window(
        &pdf(6, PORTRAIT),
        (inputs, (120, ROWS)),
        &typed,
        None,
        |terminal, _| {
            terminal.sizes = (0..reads)
                .map(|read| match read < before {
                    true => super::window(120, ROWS),
                    false => super::window(columns, rows),
                })
                .collect();
        },
        || {},
    );
    let mut tops: Vec<String> = seen.iter().filter_map(top).collect();
    tops.dedup();
    (tops, seen.last().unwrap().row(bottom))
}

#[test]
fn a_window_that_grows_in_the_fit_makes_the_pages_taller_and_keeps_the_place() {
    // At the top of a page the top stays, and the page is 39 rows.
    let (tops, last) = resized(&[b"v", b" "], (120, 40), 39);
    assert_eq!(tops, ["p1 r0", "p2 r0"]);
    assert!(last.contains("⟦p2 r38"), "{last}");
    // From row 5 of 23 it goes to row 8 of 39.
    let keys: [&[u8]; 7] = [b"v", b" ", b"j", b"j", b"j", b"j", b"j"];
    let (tops, _) = resized(&keys, (120, 40), 39);
    assert_eq!(
        tops,
        [
            "p1 r0", "p2 r0", "p2 r1", "p2 r2", "p2 r3", "p2 r4", "p2 r5", "p2 r8"
        ]
    );
}

#[test]
fn a_window_that_narrows_a_page_keeps_the_place_in_proportion() {
    // 40 columns hold the page to 400 pixels, 29 rows: row 46 of 57 is row 23.
    let (tops, _) = resized(&[b" ", b" "], (40, ROWS), 1);
    assert_eq!(tops, [&DEEP[..], &["p1 r23"]].concat());
}

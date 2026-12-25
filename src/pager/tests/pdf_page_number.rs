//! The number of the page in the status line of a PDF, `7/10` in the place of
//! the percent: the page with the largest share of itself in view, the upper
//! one on a tie. `v` takes the same page.

use super::pdf_ahead::{ROWS, drive_window, number as page_number_of};
use super::pdf_place::{PORTRAIT, SHORT, TINY, number, pages_of, run};
use super::pdf_zoom::{TEN, text};
use super::reading::reading_on;
use super::*;
use crate::images::Source;

/// A document of `count` pages of `points`, their width and height.
fn pages_sized(count: usize, points: (f32, f32)) -> Document {
    pages_of(&vec![points; count])
}

#[test]
fn a_pdf_counts_its_pages_as_the_reader_turns() {
    let ran = run(&pages_sized(3, SHORT), 120, &[b" ", b"G"]);
    assert_eq!(ran.numbers, ["1/3", "2/3", "3/3"]);
}

#[test]
fn a_small_whole_page_beats_a_large_page_with_more_rows_partly_in_view() {
    // The tall page's last 15 rows are in view, the tiny page is whole, and
    // the next page has its first few rows: the tiny page has the largest
    // share of itself, in the number and after `v`.
    let document = pages_of(&[PORTRAIT, TINY, SHORT]);
    let mut keys: Vec<&[u8]> = vec![b"j"; 42];
    keys.push(b"v");
    let ran = run(&document, 120, &keys);
    assert_eq!(ran.numbers.last().map(String::as_str), Some("2/3"));
    assert_eq!(ran.tops.last().map(String::as_str), Some("p2 r0"));
}

#[test]
fn a_tall_page_keeps_its_number_while_the_window_moves_down_in_it() {
    let keys: Vec<&[u8]> = vec![b"j"; 30];
    let ran = run(&pages_sized(3, PORTRAIT), 120, &keys);
    assert_eq!(ran.numbers, ["1/3"]);
}

#[test]
fn g_gives_the_last_number_also_with_a_short_last_page() {
    let ran = run(&pages_of(&[SHORT, SHORT, TINY]), 120, &[b"G"]);
    assert_eq!(ran.numbers.last().map(String::as_str), Some("3/3"));
}

#[test]
fn a_row_of_one_page_above_and_the_rest_the_next_gives_the_next_number() {
    // Line 113 is the last row of page 2, and page 3 fills the rest.
    let keys: Vec<&[u8]> = vec![b"j"; 113];
    let ran = run(&pages_sized(3, PORTRAIT), 120, &keys);
    assert_eq!(ran.tops.last().map(String::as_str), Some("p2 r56"));
    assert_eq!(ran.numbers.last().map(String::as_str), Some("3/3"));
}

#[test]
fn a_tie_between_two_whole_pages_gives_the_upper_number() {
    // A part of page 1 is above pages 2 and 3, which are both whole.
    let keys: Vec<&[u8]> = vec![b"j"; 7];
    let ran = run(&pages_sized(4, TEN), 120, &keys);
    assert_eq!(ran.numbers.last().map(String::as_str), Some("2/4"));
}

#[test]
fn a_narrow_window_still_shows_the_number() {
    let ran = run(&pages_sized(3, SHORT), 40, &[b" "]);
    assert_eq!(ran.numbers, ["1/3", "2/3"]);
}

#[test]
fn space_onto_a_failed_page_gives_its_number() {
    // Page 2 fails: its rows are the error lines laid for it.
    let document = pages_sized(3, SHORT);
    let window = (text(120), (120, ROWS));
    let (seen, _) = drive_window(
        &document,
        window,
        &[b"x", b" ", b" ", b"q"],
        None,
        |terminal, asked| {
            let asked = asked.clone();
            terminal.hook = Some(Box::new(move |_| {
                for (key, arrival) in asked.0.borrow_mut().drain(..) {
                    if arrival.stopped() {
                        continue;
                    }
                    if page_number_of(&key) == 2 {
                        arrival.come(Err(ImageError::PageLimit("failed".into())));
                    } else {
                        arrival.come(Ok(Source::Raster(image::RgbaImage::new(8, 8).into())));
                    }
                }
            }));
        },
        || {},
    );
    let mut numbers: Vec<String> = seen.iter().filter_map(number).collect();
    numbers.dedup();
    assert!(numbers.contains(&"2/3".to_owned()), "{numbers:?}");
}

#[test]
fn a_failed_page_at_the_edge_of_a_growing_layout_gives_its_number() {
    // In reading mode the layout grows as the view goes on, and the first
    // one ends a page past 256 lines below the window of 23 rows. Page 1 is
    // 277 rows, so page 2, which is drawn ahead and fails, is its last line.
    let document = pages_of(&[(600.0, 4139.0), PORTRAIT, PORTRAIT, PORTRAIT]);
    let caps = Capabilities {
        height: Some(ROWS),
        ..Capabilities::kitty_with_cells(80)
    };
    let (seen, _) = drive_window(
        &document,
        (reading_on(caps), (80, ROWS)),
        &[b"x", b"G", b"q"],
        None,
        |terminal, asked| {
            let asked = asked.clone();
            terminal.hook = Some(Box::new(move |_| {
                for (key, arrival) in asked.0.borrow_mut().drain(..) {
                    if arrival.stopped() {
                        continue;
                    }
                    if page_number_of(&key) == 2 {
                        arrival.come(Err(ImageError::PageLimit("failed".into())));
                    } else {
                        arrival.come(Ok(Source::Raster(image::RgbaImage::new(8, 8).into())));
                    }
                }
            }));
        },
        || {},
    );
    // `G` shows the end of what is laid out, before the rest of the layout:
    // the last rows of page 1 and the failed page, which is all in view.
    let last = seen.last().expect("a frame");
    let rows: Vec<String> = last.rows[..usize::from(ROWS) - 1]
        .iter()
        .map(|row| row.text())
        .collect();
    let bottom = rows.iter().rfind(|row| !row.is_empty());
    assert_eq!(
        bottom.map(String::as_str),
        Some("✗ page 2: failed"),
        "no page is laid out below page 2: {rows:?}"
    );
    assert_eq!(number(last).as_deref(), Some("2/4"));
}

#[test]
fn a_markdown_document_still_shows_the_percent() {
    let words: Vec<String> = (0..40).map(|at| format!("Line {at}.")).collect();
    let document = crate::typeset::parse::parse(&words.join("\n\n"));
    let window = (text(120), (120, ROWS));
    let (seen, _) = drive_window(
        &document,
        window,
        &[b"x", b" ", b"q"],
        None,
        |_, _| {},
        || {},
    );
    let last = seen.last().expect("a frame");
    assert!(last.rows.last().expect("a row").text().contains('%'));
    assert_eq!(number(last), None);
}

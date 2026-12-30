//! `z` and `Z` on a PDF: the pages are their natural size at the zoom and no
//! wider than the window, and the status line says the zoom in effect, with a
//! star where the window holds it back.

use std::cell::RefCell;
use std::rc::Rc;

use super::pdf_ahead::{A4_HEIGHT, CELL, ROWS, drive_window, pages_sized};
use super::pdf_place::{
    LANDSCAPE, PORTRAIT, SHEET, TINY, arriving, driven_on, pages_of, run as paged,
};
use super::*;

/// A page of 10 rows at 100 %: 198 pixels of picture and the strip under it.
pub(super) const TEN: (f32, f32) = (600.0, 148.5);

/// What the status line of the frame `text` says of the zoom, when it says
/// something: the percent with its star and its word on reading mode.
pub(super) fn said(text: &str) -> Option<String> {
    let rest = &text[text.find("zoom: ")?..];
    let mut said = rest[..=rest.find('%')?].to_owned();
    for extra in ["*", " (reading mode)"] {
        if rest[said.len()..].starts_with(extra) {
            said.push_str(extra);
        }
    }
    Some(said)
}

/// What a run of a PDF came to: what the status line said of the zoom, each
/// once in order, and the widths page `of` was asked at, in order.
struct Zoomed {
    said: Vec<String>,
    widths: Vec<u32>,
}

/// Runs the pager on the pages of `widths` points, each as tall as
/// [`A4_HEIGHT`], on `inputs` in a window of `columns` columns and [`ROWS`]
/// rows, typing `keys` after a frame each and then `q`, with no page ever
/// drawn.
fn run(inputs: Inputs, columns: u16, widths: &[f32], keys: &[&[u8]]) -> Zoomed {
    let pages: Vec<(f32, f32)> = widths.iter().map(|&width| (width, A4_HEIGHT)).collect();
    let document = pages_of(&pages);
    let asked: Rc<RefCell<Vec<u32>>> = Rc::default();
    let record = asked.clone();
    let mut typed = vec![b"x".as_slice()];
    typed.extend_from_slice(keys);
    typed.push(b"q");
    let (seen, _) = drive_window(
        &document,
        (inputs, (columns, ROWS)),
        &typed,
        None,
        |terminal, runner| {
            let noted = runner.clone();
            terminal.hook = Some(Box::new(move |_| {
                for (key, _) in noted.0.borrow_mut().drain(..) {
                    if let ImageKey::Page {
                        number: 1, width, ..
                    } = key
                    {
                        record.borrow_mut().push(width);
                    }
                }
            }));
        },
        || {},
    );
    let mut said: Vec<String> = seen.iter().filter_map(|seen| said(&seen.text())).collect();
    said.dedup();
    let widths = asked.borrow().clone();
    Zoomed { said, widths }
}

/// Kitty in a window of `columns` columns, in the text layout.
pub(super) fn text(columns: u16) -> Inputs {
    Inputs::new(Capabilities {
        cell_pixels: Some(CELL),
        ..Capabilities::kitty(columns)
    })
}

/// A page 800 pixels wide at its natural size.
const PAGE: &[f32] = &[600.0];

#[test]
fn z_and_capital_z_zoom_a_page_and_say_so_in_both_layouts() {
    for reading in [false, true] {
        let mut inputs = text(120);
        inputs.reading = reading.then(super::reading::reading);
        let zoomed = run(inputs, 120, PAGE, &[b"z", b"Z"]);
        assert_eq!(
            zoomed.said,
            ["zoom: 110 %", "zoom: 100 %"],
            "reading {reading}"
        );
        assert_eq!(zoomed.widths, [800, 880, 800], "reading {reading}");
    }
}

#[test]
fn a_zoom_the_window_holds_back_has_a_star_and_no_press_goes_unseen() {
    // 100 columns are 1000 pixels: 125 % fills the window, 150 % is held.
    let keys: [&[u8]; 5] = [b"z", b"z", b"z", b"z", b"Z"];
    let zoomed = run(text(100), 100, PAGE, &keys);
    assert_eq!(
        zoomed.said,
        ["zoom: 110 %", "zoom: 125 %", "zoom: 125 %*", "zoom: 110 %"]
    );
    assert_eq!(zoomed.widths, [800, 880, 1000, 880]);
}

#[test]
fn z_in_a_window_narrower_than_the_page_says_how_large_the_page_is() {
    // 40 columns are 400 pixels, half the page: no step makes it larger, and
    // none smaller than 50 % would.
    let zoomed = run(text(40), 40, PAGE, &[b"z", b"Z"]);
    assert_eq!(zoomed.said, ["zoom: 50 %*"]);
    assert_eq!(zoomed.widths, [400]);
}

#[test]
fn the_star_goes_by_the_page_at_the_top_of_the_view() {
    // The first page is 400 pixels wide at its natural size, the second 800,
    // in a window of 400 pixels.
    let pages = [300.0, 600.0];
    // The window is in the middle of the first page when `z` is pressed.
    let keys: [&[u8]; 6] = [b"j", b"j", b"z", b"G", b"x", b"z"];
    let zoomed = run(text(40), 40, &pages, &keys);
    assert_eq!(zoomed.said, ["zoom: 100 %*", "zoom: 50 %*"]);
}

#[test]
fn ctrl_with_the_wheel_zooms_a_pdf_in_the_text_layout() {
    let keys = [ctrl_wheel_up(1, 1), ctrl_wheel_down(1, 1)];
    let zoomed = run(text(120), 120, PAGE, &[&keys[0], &keys[1]]);
    assert_eq!(zoomed.said, ["zoom: 110 %", "zoom: 100 %"]);
}

#[test]
fn z_zooms_the_pages_drawn_as_colour_cells() {
    let inputs = Inputs::new(Capabilities {
        cell_pixels: Some(CELL),
        ..Capabilities::blocks(120)
    });
    let zoomed = run(inputs, 120, PAGE, &[b"z"]);
    assert_eq!(zoomed.said, ["zoom: 110 %"]);
}

#[test]
fn v_zooms_once_so_that_a_page_fills_the_window_and_says_how_much() {
    let ran = paged(&pages_sized(3, PORTRAIT), 120, &[b"v", b" "]);
    assert_eq!(ran.said, ["zoom: 40 %"]);
    assert_eq!(ran.tops, ["p1 r0", "p2 r0"]);
    let typed = [b"x".as_slice(), b"v", b"q"];
    let document = pages_sized(3, PORTRAIT);
    let (_, last) = driven_on(&document, (120, ROWS), &typed, &[], arriving);
    // The page's last row is the one the loading mark lies over: no blank
    // line lies below the page to take it.
    let row = last.row(23);
    assert!(row.contains("⟦loading⟧"), "{row}");
    let above = last.row(22);
    assert!(above.contains("⟦p1 r21"), "{above}");
    // A window of 40 columns stops a landscape page at its width first.
    let ran = paged(&pages_sized(3, LANDSCAPE), 40, &[b"v"]);
    assert_eq!(ran.said, ["zoom: 35 %"]);
}

#[test]
fn v_remembers_nothing() {
    // A second `v` does not go back.
    let ran = paged(&pages_sized(3, PORTRAIT), 120, &[b"v", b"v"]);
    assert_eq!(ran.said, ["zoom: 40 %"]);
    assert_eq!(ran.tops, ["p1 r0"]);
    // From inside the page it is the same page's top again.
    let ran = paged(&pages_sized(3, PORTRAIT), 120, &[b"v", b"j", b"v"]);
    assert_eq!(ran.tops, ["p1 r0", "p1 r1", "p1 r0"]);
    // A window that grows does not refit: the page stays 23 rows.
    let typed = [b"x".as_slice(), b"v", b"x", b"x", b"x", b"q"];
    let sizes = [[(120, ROWS); 2].as_slice(), &[(120, 40); 4]].concat();
    let document = pages_sized(3, PORTRAIT);
    let (_, last) = driven_on(&document, (120, ROWS), &typed, &sizes, arriving);
    // The page's last row, under the loading mark, and then the next page's
    // top at once: no blank line lies between them.
    let (page_end, next) = (last.row(23), last.row(24));
    assert!(page_end.contains("⟦loading⟧"), "{page_end}");
    assert!(next.contains("⟦p2 r0"), "{next}");
}

#[test]
fn v_takes_a_whole_page_over_a_larger_one_partly_in_view() {
    // All of the first page, 4 rows, is in view, and of the second only a
    // part, though that part has more rows.
    let ran = paged(&pages_of(&[TINY, PORTRAIT]), 120, &[b"v"]);
    assert_eq!(ran.said, ["zoom: 150 %"]);
    assert_eq!(ran.tops, ["p1 r0"]);
}

#[test]
#[ignore = "slow"]
fn between_pages_of_one_height_v_takes_the_one_with_more_rows_in_view() {
    // From row 40 of the first page 17 of its 57 rows are in view and 6 of
    // the next, of a window of 23; from row 45 there are 12 and 11, and from
    // row 46 11 and 12.
    for (row, top) in [(40, "p1 r0"), (45, "p1 r0"), (46, "p2 r0"), (50, "p2 r0")] {
        let mut keys = vec![b"j".as_slice(); row];
        keys.push(b"v");
        let ran = paged(&pages_sized(6, PORTRAIT), 120, &keys);
        assert_eq!(ran.tops.last().unwrap(), top, "{row}");
    }
}

#[test]
fn v_takes_the_upper_one_of_two_pages_with_the_same_share() {
    // Pages of 10 rows at 100 %. From row 7 of the first page the window shows
    // 3 of its rows, then all of the second and the third: they tie, and the
    // upper one, the second, is taken.
    for row in [7, 8] {
        let mut keys = vec![b"j".as_slice(); row];
        keys.push(b"v");
        let ran = paged(&pages_sized(4, TEN), 120, &keys);
        assert_eq!(ran.tops.last().unwrap(), "p2 r0", "{row}");
    }
}

#[test]
fn v_says_the_percent_of_the_page_it_takes() {
    // The view's top is in the first page, and the second has the larger share
    // in it: it fills the window at 100 %, the first at 40 %.
    let mut keys = vec![b"j".as_slice(); 50];
    keys.push(b"v");
    let ran = paged(&pages_of(&[PORTRAIT, SHEET]), 120, &keys);
    assert_eq!(ran.said, ["zoom: 100 %"]);
    assert_eq!(ran.tops.last().unwrap(), "p2 r0");
}

#[test]
fn v_at_the_end_puts_the_top_of_its_page_at_the_top() {
    let ran = paged(&pages_sized(2, PORTRAIT), 120, &[b"G", b"v", b"z"]);
    assert_eq!(ran.tops, ["p1 r0", "p2 r36", "p2 r0"]);
}

#[test]
fn z_and_capital_z_go_on_from_a_zoom_past_the_ends_of_the_steps() {
    // A page of 72 by 36 points fills the window at 954 %, its picture 916
    // pixels wide and 458 tall with the strip's 2 under it: `z` stays there
    // and `Z` goes to 200 %.
    let ran = paged(&pages_sized(3, (72.0, 36.0)), 120, &[b"v", b"z", b"Z"]);
    assert_eq!(ran.said, ["zoom: 954 %", "zoom: 200 %"]);
    // At 40 % `Z` stays and `z` goes to 50 %.
    let ran = paged(&pages_sized(3, PORTRAIT), 120, &[b"v", b"Z", b"z"]);
    assert_eq!(ran.said, ["zoom: 40 %", "zoom: 50 %"]);
}

#[test]
fn capital_v_goes_back_to_100_percent_and_keeps_the_place() {
    let keys: [&[u8]; 3] = [PAGE_DOWN, b"z", b"V"];
    let ran = paged(&pages_sized(3, PORTRAIT), 120, &keys);
    assert_eq!(ran.said, ["zoom: 110 %", "zoom: 100 %"]);
    assert_eq!(ran.tops, ["p1 r0", "p1 r23", "p1 r25", "p1 r23"]);
    let ran = paged(&pages_sized(3, PORTRAIT), 120, &[b"v", b" ", b"V"]);
    assert_eq!(ran.said, ["zoom: 40 %", "zoom: 100 %"]);
    assert_eq!(ran.tops, ["p1 r0", "p2 r0"]);
}

#[test]
fn v_does_nothing_on_markdown_and_under_the_help() {
    let markdown = crate::typeset::parse::parse("# Title\n\nWords.\n");
    let ran = paged(&markdown, 80, &[b"v"]);
    assert_eq!(ran.said, Vec::<String>::new());
    let ran = paged(&pages_sized(3, PORTRAIT), 120, &[b"?", b"v", b"q"]);
    assert_eq!(ran.said, Vec::<String>::new());
}

#[test]
fn v_does_nothing_in_a_window_whose_height_is_not_known() {
    // A terminal that reports no rows: there is no window to fill.
    let typed = [b"x".as_slice(), b"j", b"v", b"q"];
    let document = pages_sized(3, PORTRAIT);
    let (tops, last) = driven_on(&document, (120, 0), &typed, &[], arriving);
    assert_eq!(said(&last.text()), None);
    assert_eq!(tops, ["p1 r0", "p1 r1"]);
}

#[test]
fn v_in_reading_mode_on_a_page_that_is_far_too_tall_for_the_window_draws_it() {
    // `tests/fixtures/pdf/tall.pdf` in 24 rows, and an A4 page in 3.
    for (page, rows) in [((100.0, 20000.0), 24), ((600.0, A4_HEIGHT), 3)] {
        let mut inputs = text(80);
        inputs.reading = Some(super::reading::reading());
        let (seen, _) = drive_window(
            &pages_of(&[page]),
            (inputs, (80, rows)),
            &[b"x", b"v", b"q"],
            None,
            arriving,
            || {},
        );
        let zoom = seen
            .iter()
            .filter_map(|seen| said(&seen.text()))
            .next_back();
        assert!(zoom.is_some(), "{page:?} in {rows} rows");
    }
}

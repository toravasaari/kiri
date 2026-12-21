//! `z` and `Z` on a PDF: the pages are their natural size at the zoom and no
//! wider than the window, and the status line says the zoom in effect, with a
//! star where the window holds it back.

use std::cell::RefCell;
use std::rc::Rc;

use super::pdf_ahead::{A4_HEIGHT, CELL, drive_window};
use super::*;
use crate::typeset::model::{Block, PdfPage};

/// What the status line of the frame `text` says of the zoom, when it says
/// something: the fit, or the percent with its star and its word on reading
/// mode.
pub(super) fn said(text: &str) -> Option<String> {
    let rest = &text[text.find("zoom: ")?..];
    if rest.starts_with("zoom: fit page") {
        return Some("zoom: fit page".to_owned());
    }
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
/// [`A4_HEIGHT`], on `inputs` in a window of `columns` columns and 24 rows,
/// typing `keys` after a frame each and then `q`, with no page ever drawn.
fn run(inputs: Inputs, columns: u16, widths: &[f32], keys: &[&[u8]]) -> Zoomed {
    let pages = (widths.iter().enumerate())
        .map(|(at, &width)| Block::PdfPage(PdfPage::new(at + 1, width, A4_HEIGHT)));
    let document = Document::new(pages.collect());
    let asked: Rc<RefCell<Vec<u32>>> = Rc::default();
    let record = asked.clone();
    let mut typed = vec![b"x".as_slice()];
    typed.extend_from_slice(keys);
    typed.push(b"q");
    let (seen, _) = drive_window(
        &document,
        (inputs, (columns, 24)),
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

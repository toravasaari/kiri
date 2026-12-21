//! A window resize on a PDF: what stands in for the pages at the widths a
//! drag passes, and when the worker is asked for them. The worker's handle
//! is left out; a page's job is only noted when it starts, and comes as the
//! test says.

use super::pdf_ahead::{CELL, COLUMNS, ROWS, drive_inputs, number, pages};
use super::*;
use crate::images::Source;
use crate::typeset::images::size::PageRoom;

/// The key of page `number` at `width` pixels, in the first document.
fn page_key(number: usize, width: u32) -> ImageKey {
    ImageKey::Page {
        document: 0,
        number,
        width,
    }
}

/// The width of a page in a window of `columns` columns.
const fn wide(columns: u16) -> u32 {
    columns as u32 * CELL.0 as u32
}

#[test]
fn a_drag_leaves_no_stand_in_for_a_width_it_passed() {
    // Page 1 comes at the width the window opens with; no other page comes.
    // The window then narrows a column at a time, 30 times, and each width is
    // a new key whose load never comes.
    let first = wide(COLUMNS);
    let keys: Vec<&[u8]> = vec![b"x"; 31];
    let columns = |read: usize| COLUMNS - read as u16;
    let (_, inputs) = drive_inputs(
        &pages(3),
        &keys,
        None,
        |terminal, runner| {
            terminal.sizes = (0..keys.len())
                .map(|read| window(columns(read), ROWS))
                .collect();
            let noted = runner.clone();
            terminal.hook = Some(Box::new(move |_| {
                for (key, arrival) in noted.0.borrow_mut().drain(..) {
                    let ImageKey::Page { width, .. } = key else {
                        continue;
                    };
                    if number(&key) == 1 && width == first {
                        let picture = Source::Raster((image::RgbaImage::new(width, 400)).into());
                        arrival.come(Ok(picture));
                    }
                }
            }));
        },
        || {},
    );
    let room = PageRoom::of(&Capabilities {
        cell_pixels: Some(CELL),
        ..Capabilities::kitty(columns(30))
    });
    let last = wide(room.columns);
    let held: Vec<u32> = (1..=30)
        .map(|read| wide(columns(read)))
        .filter(|width| inputs.images.placeholder(&page_key(1, *width)).is_some())
        .collect();
    assert_eq!(held, [last], "the widths of page 1 with a stand-in");
}

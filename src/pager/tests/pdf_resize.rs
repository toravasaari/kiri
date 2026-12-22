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

#[test]
fn a_change_of_the_room_that_gives_no_page_a_stand_in_moves_the_end_of_the_hold() {
    // Page 1 comes at the first width. The window narrows at the second read
    // and widens to the first width again at the fourth, when page 1 has its
    // picture and pages 2 and 3 are loading at that width: no page starts
    // loading with something to stand in for it, but the room changed.
    let first = wide(COLUMNS);
    let sizes = [
        COLUMNS,
        COLUMNS - 20,
        COLUMNS - 20,
        COLUMNS,
        COLUMNS,
        COLUMNS,
    ];
    let keys: Vec<&[u8]> = vec![b"x"; sizes.len()];
    let runner = crate::load::testing::Expecting::default();
    let mut terminal = Fake::new(COLUMNS, ROWS, &keys);
    terminal.sizes = sizes.iter().map(|columns| window(*columns, ROWS)).collect();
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
    let mut inputs = Inputs::new(super::pdf_ahead::caps());
    let options = Options {
        planner: Some(super::pdf_ahead::planner()),
        ..Options::new(SearchCase::Smart)
    };
    let mut loads = crate::images::Loads::with(Box::new(runner));
    let session = session_for(&options);
    let document = pages(3);
    let mut driver = Driver::new(
        Content::Document(&document),
        None,
        session,
        &mut inputs,
        options,
        &mut loads,
        &mut terminal,
    );
    let mut held = None;
    while driver.round().unwrap() {
        held = held.or(driver.state.settling);
    }
    let end = driver.state.settling;
    // The hold the first change began, and the end it has at the quit, which
    // the second change moved on.
    let held = held.expect("the narrowing held the pages");
    assert!(
        end.is_some(),
        "the hold ended at the end the first change gave it"
    );
    assert!(end > Some(held), "the end was not moved on");
}

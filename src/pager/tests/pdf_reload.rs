//! A PDF read again while its pages wait at a new width: what stands in for
//! a page of the new version, and what stays when the reread waits for its
//! answer or fails. The worker's handle is left out; a page's job is only
//! noted when it starts, and page 1 comes at the width the window opens with.

use super::pdf_ahead::{CELL, COLUMNS, ROWS, number, pages, planner};
use super::*;
use crate::images::{Loads, Source};
use crate::load::testing::Expecting;
use crate::typeset::images::Placeholder;

/// The window narrows at the second read, to 60 columns; `r` is the third.
const READS: [&[u8]; 3] = [b"x", b"x", b"r"];

/// How the pictures page 1 has stand in for it at the end of a run in which
/// the window narrowed and the PDF was read again as `then` says, `empty`
/// reads after the `r`: one entry for each of its keys that is loading,
/// by the width of the key, `true` when the picture of the old version
/// stands in for it.
fn old_pictures_after(then: &mut Then, empty: usize) -> Vec<(u32, bool)> {
    let first = u32::from(COLUMNS) * u32::from(CELL.0);
    let mut reads = READS.to_vec();
    reads.extend(std::iter::repeat_n(b"".as_slice(), empty));
    let runner = Expecting::default();
    let mut terminal = Fake::new(COLUMNS, ROWS, &reads);
    terminal.sizes = (0..reads.len())
        .map(|read| window(if read < 1 { COLUMNS } else { COLUMNS - 20 }, ROWS))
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
    let mut inputs = Inputs::new(pdf_caps());
    let options = Options {
        planner: Some(planner()),
        files: Some(then),
        ..Options::new(SearchCase::Smart)
    };
    let mut loads = Loads::with(Box::new(runner));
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
    while driver.round().unwrap() {}
    drop(driver);
    loads.halt();
    let mut found: Vec<(u32, bool)> = (inputs.images.stand_ins())
        .filter_map(|key| match key {
            ImageKey::Page {
                number: 1, width, ..
            } => {
                let old = matches!(inputs.images.placeholder(key), Some(Placeholder::Old(_)));
                Some((*width, old))
            }
            _ => None,
        })
        .collect();
    found.sort_unstable();
    found
}

fn pdf_caps() -> Capabilities {
    super::pdf_ahead::caps()
}

#[test]
fn a_page_of_a_pdf_read_again_in_the_hold_has_no_old_picture_to_stand_in() {
    let mut then =
        Then::new([Reloaded::Pending]).answering_later([(1, Reloaded::Document(pages(3)))]);
    let held = old_pictures_after(&mut then, 6);
    assert_eq!(then.answers, 1);
    assert!(!held.is_empty(), "page 1 loads at the new width");
    assert!(held.iter().all(|(_, old)| !old), "{held:?}");
}

#[test]
fn a_pdf_whose_reread_still_waits_keeps_the_stand_ins_of_its_pages() {
    // The answer is polls away: the document shown is the old one, whose
    // page 1 at the new width keeps the old picture standing in for it.
    let mut then =
        Then::new([Reloaded::Pending]).answering_later([(1000, Reloaded::Document(pages(3)))]);
    let held = old_pictures_after(&mut then, 6);
    assert_eq!(then.answers, 0);
    assert!(!held.is_empty(), "page 1 loads at the new width");
    assert!(held.iter().all(|(_, old)| *old), "{held:?}");
}

#[test]
fn a_pdf_whose_reread_fails_keeps_the_stand_ins_of_its_pages() {
    let why = Reloaded::Failed("three-pages.pdf: damaged".to_owned());
    let mut then = Then::new([Reloaded::Pending]).answering_later([(1, why)]);
    let held = old_pictures_after(&mut then, 6);
    assert_eq!(then.answers, 1);
    assert!(!held.is_empty(), "page 1 loads at the new width");
    assert!(held.iter().all(|(_, old)| *old), "{held:?}");
}

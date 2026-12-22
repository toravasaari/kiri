//! A PDF read again while its pages wait at a new width: what stands in for
//! a page of the new version, and what stays when the reread waits for its
//! answer or fails. The worker's handle is left out; a page's job is only
//! noted when it starts, and page 1 comes at the width the window opens with.

use super::pdf_ahead::{A4_HEIGHT, COLUMNS, ROWS, caps, pages, pages_of, planner};
use super::pdf_place::arriving;
use super::pdf_resize::{first_page_comes_at, wide};
use super::*;
use crate::images::Loads;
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
    let mut reads = READS.to_vec();
    reads.extend(std::iter::repeat_n(b"".as_slice(), empty));
    let runner = Expecting::default();
    let mut terminal = Fake::new(COLUMNS, ROWS, &reads);
    terminal.sizes = (0..reads.len())
        .map(|read| window(if read < 1 { COLUMNS } else { COLUMNS - 20 }, ROWS))
        .collect();
    terminal.hook = Some(first_page_comes_at(wide(COLUMNS), &runner));
    let mut inputs = Inputs::new(caps());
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

/// The row at the top once `keys`, each followed by a rest, were typed on the
/// PDF `document`, which `r` reads again as `reread`.
fn top_after_a_reread(keys: &[&[u8]], document: &Document, reread: Document) -> String {
    let mut reads = vec![b"x".as_slice()];
    for &key in keys {
        reads.push(key);
        reads.extend([b"".as_slice(); 8]);
    }
    reads.push(b"q");
    let mut then = Then::new([Reloaded::Document(reread)]);
    let mut terminal = Fake::new(COLUMNS, ROWS, &reads);
    let runner = Expecting::default();
    arriving(&mut terminal, &runner);
    let mut inputs = Inputs::new(caps());
    let options = Options {
        planner: Some(planner()),
        files: Some(&mut then),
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
    let seen = terminal.seen().last().expect("a frame");
    seen.row(1)
}

#[test]
fn a_reader_at_the_end_is_at_the_new_end_after_a_reread_that_adds_pages() {
    // Row 36 of 57 is the end; the last page was the third and is the fifth.
    for keys in [[b"G".as_slice()].as_slice(), &[b"G", b"r"]] {
        let portrait = |count| pages_of(count, A4_HEIGHT);
        let top = top_after_a_reread(keys, &portrait(3), portrait(5));
        let page = if keys.len() == 1 { "p3" } else { "p5" };
        assert!(top.contains(&format!("⟦{page} r36")), "{keys:?}: {top}");
    }
}

#[test]
fn a_reread_is_no_move_for_a_reader_whom_a_zoom_left_at_the_end() {
    // Row 33 of 57 is below the end of three pages at 80 %, which holds the
    // view; the reader's place is still row 33, at 100 % too.
    let keys: [&[u8]; 9] = [b"G", b"k", b"k", b"k", b"Z", b"Z", b"r", b"z", b"z"];
    let portrait = pages_of(3, A4_HEIGHT);
    let top = top_after_a_reread(&keys, &portrait, portrait.clone());
    assert!(top.contains("⟦p3 r33"), "{top}");
}

#[test]
fn a_reread_is_no_move_between_two_vs() {
    // A second page of 4 rows, paged to in the fit: out of the fit the page
    // below it has more rows in the window.
    let tiny = (600.0, 60.0);
    let portrait = (600.0, A4_HEIGHT);
    let document = super::pdf_place::pages_of(&[portrait, tiny, portrait, portrait]);
    let keys: [&[u8]; 5] = [b"v", b" ", b"v", b"r", b"v"];
    let top = top_after_a_reread(&keys, &document, document.clone());
    assert!(top.contains("⟦p2 r0"), "{top}");
}

#[test]
fn a_reread_that_adds_pages_leaves_a_reader_at_a_pages_top_there() {
    // Space, Space end at the third page's top, the last stop: the place is
    // that page. `G` is going to the end.
    let sheets = |count| pages_of(count, 345.0);
    for (keys, page) in [
        ([b" ".as_slice(), b" ", b"r"].as_slice(), "p3 r0"),
        (&[b"G", b"r"], "p5 r0"),
    ] {
        let top = top_after_a_reread(keys, &sheets(3), sheets(5));
        assert!(top.contains(&format!("⟦{page}")), "{keys:?}: {top}");
    }
}

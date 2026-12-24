//! A PDF read again while its pages wait at a new width: what stands in for
//! a page of the new version, and what stays when the reread waits for its
//! answer or fails. The worker's handle is left out; a page's job is only
//! noted when it starts, and page 1 comes at the width the window opens with.

use super::pdf_ahead::{A4_HEIGHT, COLUMNS, ROWS, caps, pages, pages_tall, planner};
use super::pdf_place::arriving;
use super::pdf_resize::{first_page_comes_at, wide};
use super::*;
use crate::images::Loads;
use crate::load::testing::Expecting;
use crate::session::look::Look;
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
    let then = Then::new([Reloaded::Document(reread)]);
    top_after((settings::Follow::Off, then), keys, document)
}

/// [`top_after_a_reread`] while following as `follow` says, the file read
/// again as `then` says.
fn top_after(
    (follow, mut then): (settings::Follow, Then),
    keys: &[&[u8]],
    document: &Document,
) -> String {
    let mut reads = vec![b"x".as_slice()];
    for &key in keys {
        reads.push(key);
        reads.extend([b"".as_slice(); 8]);
    }
    reads.extend([b"".as_slice(); 8]);
    reads.push(b"q");
    let mut terminal = Fake::new(COLUMNS, ROWS, &reads);
    let runner = Expecting::default();
    arriving(&mut terminal, &runner);
    let mut inputs = Inputs::new(caps());
    let options = Options {
        planner: Some(planner()),
        files: Some(&mut then),
        pager: PagerSettings {
            follow,
            ..PagerSettings::new(SearchCase::Smart)
        },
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
        let portrait = |count| pages_tall(count, A4_HEIGHT);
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
    let portrait = pages_tall(3, A4_HEIGHT);
    let top = top_after_a_reread(&keys, &portrait, portrait.clone());
    assert!(top.contains("⟦p3 r33"), "{top}");
}

#[test]
fn a_reread_that_adds_pages_leaves_a_reader_at_a_pages_top_there() {
    // Space, Space end at the third page's top, the last stop: the place is
    // that page. `G` is going to the end.
    let sheets = |count| pages_tall(count, 342.0);
    for (keys, page) in [
        ([b" ".as_slice(), b" ", b"r"].as_slice(), "p3 r0"),
        (&[b"G", b"r"], "p5 r0"),
    ] {
        let top = top_after_a_reread(keys, &sheets(3), sheets(5));
        assert!(top.contains(&format!("⟦{page}")), "{keys:?}: {top}");
    }
}

#[test]
fn a_pdf_that_grows_keeps_the_readers_place_while_following_on_auto() {
    // The added page is what changed; the view is at the second page's top
    // and stays there, when the change is seen and when `r` reads it.
    let sheets = |count| pages_tall(count, 342.0);
    let change = || {
        Change::Changed(Look {
            modified: None,
            length: 1,
        })
    };
    for follow in [settings::Follow::On, settings::Follow::Auto] {
        let watched = Then::changing([Reloaded::Document(sheets(9))], [change(), change()]);
        let read = Then::new([Reloaded::Document(sheets(9))]);
        for (keys, then) in [
            ([b" ".as_slice()].as_slice(), watched),
            (&[b" ", b"r"], read),
        ] {
            let top = top_after((follow, then), keys, &sheets(3));
            assert!(top.contains("⟦p2 r0"), "{follow:?} {keys:?}: {top}");
        }
    }
}

/// How many loads of pages had started at each read of a run in which the
/// PDF is read again as `then` says, at the second read, and the reader then
/// zooms in and goes to its end.
fn started_at_each_read(then: &mut Then) -> Vec<usize> {
    let mut reads: Vec<&[u8]> = vec![b"x", b"r", b"z", b"", b"G"];
    reads.extend(std::iter::repeat_n(b"".as_slice(), 15));
    let runner = Expecting::default();
    let counts = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut terminal = Fake::new(COLUMNS, ROWS, &reads);
    let (noted, counting) = (runner.clone(), std::rc::Rc::clone(&counts));
    terminal.hook = Some(Box::new(move |_| {
        counting.borrow_mut().push(noted.0.borrow().len());
    }));
    let mut inputs = Inputs::new(caps());
    let options = Options {
        planner: Some(planner()),
        files: Some(then),
        ..Options::new(SearchCase::Smart)
    };
    let mut loads = Loads::with(Box::new(runner));
    run_document_in(&pages(8), &mut inputs, options, &mut loads, &mut terminal);
    loads.halt();
    counts.take()
}

#[test]
fn no_page_is_asked_for_while_a_reread_waits_and_those_in_view_are_once_it_fails() {
    // The worker opens the new version at some time before the pager takes the
    // answer in: a page asked for meanwhile could be of either.
    let mut never =
        Then::new([Reloaded::Pending]).answering_later([(1000, Reloaded::Document(pages(8)))]);
    let started = started_at_each_read(&mut never);
    assert_eq!((never.asked, never.answers), (1, 0));
    assert!(started[1] > 0, "{started:?}");
    let since: Vec<usize> = started[1..].iter().map(|n| n - started[1]).collect();
    assert!(since.iter().all(|n| *n == 0), "asked since `r`: {since:?}");
    let failed = Reloaded::Failed("the PDF is damaged".to_owned());
    let mut fails = Then::new([Reloaded::Pending]).answering_later([(8, failed)]);
    let started = started_at_each_read(&mut fails);
    assert_eq!((fails.asked, fails.answers), (1, 1));
    assert!(started.last().unwrap() > &started[1], "{started:?}");
}

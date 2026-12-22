//! The reader's place in a PDF, and the end of one: a zoom, a window of
//! another size, a reread and pages that come to the layout late are not
//! moves. What the pager's other PDF tests drive the pager with is here too.

use super::pdf_ahead::{drive_window, pages_sized};
use super::pdf_zoom::{said, text};
use super::*;
use crate::images::{Loads, Source};
use crate::load::testing::Expecting;
use crate::present::seen::Seen;
use crate::typeset::model::{Block, PdfPage};

/// The rows of the window, its status line among them.
pub(super) const ROWS: u16 = 24;

/// The page and its row on the first row of the frame `seen`, as `p2 r0`.
pub(super) fn top(seen: &Seen) -> Option<String> {
    let row = seen.row(1);
    let marker = &row[row.find("⟦p")? + '⟦'.len_utf8()..];
    let mut words = marker.split([' ', '⟧']);
    Some(format!("{} {}", words.next()?, words.next()?))
}

/// Has each picture that is asked for come at the next read: a page with a
/// picture is what the hold on new page widths is for.
pub(super) fn arriving(terminal: &mut Fake, asked: &Expecting) {
    let asked = asked.clone();
    terminal.hook = Some(Box::new(move |_| {
        for (_, arrival) in asked.0.borrow_mut().drain(..) {
            if !arrival.stopped() {
                let picture = image::RgbaImage::new(8, 8);
                arrival.come(Ok(Source::Raster(picture.into())));
            }
        }
    }));
}

/// What a run came to: each once in order, what the status line said of the
/// zoom and the page at the top of the window.
pub(super) struct Ran {
    pub(super) said: Vec<String>,
    pub(super) tops: Vec<String>,
}

/// Runs the pager on `document` in a window of `columns` columns and
/// [`ROWS`] rows, typing `keys` after a frame each and then `q`.
pub(super) fn run(document: &Document, columns: u16, keys: &[&[u8]]) -> Ran {
    let mut typed = vec![b"x".as_slice()];
    typed.extend_from_slice(keys);
    typed.push(b"q");
    let window = (text(columns), (columns, ROWS));
    let (seen, _) = drive_window(document, window, &typed, None, arriving, || {});
    let mut said: Vec<String> = seen.iter().filter_map(|seen| said(&seen.text())).collect();
    said.dedup();
    let mut tops: Vec<String> = seen.iter().filter_map(top).collect();
    tops.dedup();
    Ran { said, tops }
}

/// A PDF of a page of each of `pages`, their width and height in points.
pub(super) fn pages_of(pages: &[(f32, f32)]) -> Document {
    let page = |(at, &(wide, tall)): (usize, &(f32, f32))| {
        Block::PdfPage(PdfPage::new(at + 1, wide, tall))
    };
    Document::new(pages.iter().enumerate().map(page).collect())
}

/// `keys`, each followed by a rest: reads without a key for longer than the
/// pager's rest time, in which the hold on new page widths ends.
pub(super) fn rested<'a>(keys: &[&'a [u8]]) -> Vec<&'a [u8]> {
    let rest = [b"".as_slice(); 8];
    (keys.iter())
        .flat_map(|&key| [key].into_iter().chain(rest))
        .collect()
}

/// Runs the pager on `document` in a window of `start`, its columns and rows,
/// typing `typed`, with `sizes` the size of the window after each read. The
/// pages at the top of the window, as [`Ran::tops`], and the last frame.
pub(super) fn driven_on(
    document: &Document,
    start: (u16, u16),
    typed: &[&[u8]],
    sizes: &[(u16, u16)],
    pictures: fn(&mut Fake, &Expecting),
) -> (Vec<String>, Seen) {
    let (mut seen, _) = drive_window(
        document,
        (text(start.0), start),
        typed,
        None,
        |terminal, asked| {
            pictures(terminal, asked);
            terminal.sizes = (sizes.iter())
                .map(|&(columns, rows)| super::window(columns, rows))
                .collect();
        },
        || {},
    );
    let mut tops: Vec<String> = seen.iter().filter_map(top).collect();
    tops.dedup();
    (tops, seen.pop().unwrap())
}

/// A page of 23 rows at 100 %, as many as the window has for the document,
/// and of 26 at 110 %.
pub(super) const SHEET: (f32, f32) = (600.0, 345.0);

#[test]
fn zooming_at_the_top_of_a_last_page_that_fits_stays_there() {
    // The third page's top is the last stop, and the place is that page: at
    // 110 % it is taller than the window and its top is still at the top.
    let ran = run(
        &pages_sized(3, SHEET),
        120,
        &rested(&[b" ", b" ", b"z", b"z"]),
    );
    assert_eq!(ran.tops, ["p1 r0", "p2 r0", "p3 r0"]);
}

#[test]
fn a_reader_who_went_to_the_end_stays_there_through_a_zoom() {
    // At 110 % the last page is 26 rows, and the end leaves two empty rows
    // of 23 under it: the top is its row 5. At 125 % it is 29 rows.
    let ran = run(&pages_sized(3, SHEET), 120, &rested(&[b"G", b"z", b"z"]));
    assert_eq!(ran.tops, ["p1 r0", "p3 r0", "p3 r5", "p3 r8"]);
    // And through a window that becomes shorter than the page: 19 rows for
    // the document, so the top is row 6 of 23.
    let typed: [&[u8]; 8] = [b"x", b"G", b"x", b"x", b"x", b"x", b"x", b"q"];
    let sizes = [[(120, ROWS); 2].as_slice(), &[(120, 20); 6]].concat();
    let (tops, _) = driven_on(
        &pages_sized(3, SHEET),
        (120, ROWS),
        &typed,
        &sizes,
        arriving,
    );
    assert_eq!(tops.last().unwrap(), "p3 r6", "{tops:?}");
}

/// The frames of the pager on `document` in reading mode in [`ROWS`] rows as
/// `typed` comes, with no worker for its pages, so that no page waits with a
/// band over it: with such bands the pager lays all of so short a document
/// out before a key.
fn unplanned(document: &Document, typed: &[&[u8]]) -> Vec<Seen> {
    let mut terminal = Fake::new(120, ROWS, typed);
    let mut inputs = text(120);
    inputs.reading = Some(super::reading::reading());
    let options = Options::new(SearchCase::Smart);
    let mut loads = Loads::with(Box::new(Expecting::default()));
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
    terminal.seen().to_vec()
}

#[test]
fn g_on_a_layout_that_has_not_reached_the_last_page_is_still_going_to_the_end() {
    // Three pages of 114 rows fill what the pager lays out at first, so `G`
    // waits for the fourth: the end that the lines come to is the end the
    // reader went to, and `z` stays at it.
    let tall = (600.0, 1700.0);
    let mut typed = vec![b"x".as_slice(), b"G"];
    typed.extend([b"".as_slice(); 8]);
    // A key that moves nothing, once the page has come.
    typed.extend([b"x".as_slice(), b"z", b"", b"", b"", b"q"]);
    let seen = unplanned(&pages_of(&[tall, tall, tall, SHEET]), &typed);
    let mut tops: Vec<String> = seen.iter().filter_map(top).collect();
    tops.dedup();
    // The frame after `G` shows the end of what is laid, on page 3; then the
    // fourth page comes, and `z` is pressed.
    assert_eq!(tops, ["p1 r0", "p3 r93", "p4 r0", "p4 r5"]);
}

#[test]
fn a_move_up_from_the_end_and_back_is_no_longer_going_to_the_end() {
    // `k` and `j` leave the view at the last page's top, where the place is
    // that page.
    let ran = run(&pages_sized(3, SHEET), 120, &[b"G", b"k", b"j", b"z"]);
    assert_eq!(ran.tops.last().unwrap(), "p3 r0", "{:?}", ran.tops);
}

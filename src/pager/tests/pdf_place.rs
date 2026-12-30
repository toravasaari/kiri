//! The reader's place in a PDF, and the end of one: a zoom, a window of
//! another size, a reread and pages that come to the layout late are not
//! moves. What the pager's other PDF tests drive the pager with is here too.

use super::pdf_ahead::{A4_HEIGHT, ROWS, drive_window, pages_sized};
use super::pdf_zoom::{said, text};
use super::sidebar::status_of;
use super::*;
use crate::images::{Loads, Source};
use crate::load::jobs::Loaded;
use crate::load::testing::Expecting;
use crate::present::seen::Seen;
use crate::typeset::images::page_links::PageLink;
use crate::typeset::model::{Block, PdfPage};

/// The page and its row on the first row of the frame `seen`, as `p2 r0`.
pub(super) fn top(seen: &Seen) -> Option<String> {
    let row = seen.row(1);
    let marker = &row[row.find("⟦p")? + '⟦'.len_utf8()..];
    let mut words = marker.split([' ', '⟧']);
    Some(format!("{} {}", words.next()?, words.next()?))
}

/// The page number of the status line of `seen`, as `7/10`: the word with a
/// slash between two numbers, the last one that the row has.
pub(super) fn number(seen: &Seen) -> Option<String> {
    let row = status_of(seen);
    row.split_whitespace()
        .rev()
        .find(|word| {
            word.split_once('/').is_some_and(|(page, count)| {
                let digits =
                    |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit());
                digits(page) && digits(count)
            })
        })
        .map(str::to_owned)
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

/// Has each page that is asked for come at the next read, as [`arriving`]
/// does, with the links that `links` gives for its number.
pub(super) fn arriving_with(
    terminal: &mut Fake,
    asked: &Expecting,
    mut links: impl FnMut(usize) -> Vec<PageLink> + 'static,
) {
    let asked = asked.clone();
    terminal.hook = Some(Box::new(move |_| {
        for (key, arrival) in asked.0.borrow_mut().drain(..) {
            if !arrival.stopped() {
                let links = links(super::pdf_ahead::number(&key));
                let picture = Source::Raster(image::RgbaImage::new(8, 8).into());
                arrival.come_as(Ok(Loaded::Page { picture, links }));
            }
        }
    }));
}

/// The pages at the top of the window in turn, as `p1 r0`, each once while
/// it stays.
pub(super) fn tops(seen: &[Seen]) -> Vec<String> {
    let mut tops: Vec<String> = seen.iter().filter_map(top).collect();
    tops.dedup();
    tops
}

/// What a run came to: each once in order, what the status line said of the
/// zoom and the page at the top of the window.
#[derive(Debug)]
pub(super) struct Ran {
    pub(super) said: Vec<String>,
    pub(super) tops: Vec<String>,
    pub(super) numbers: Vec<String>,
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
    let mut numbers: Vec<String> = seen.iter().filter_map(number).collect();
    numbers.dedup();
    Ran {
        said,
        tops,
        numbers,
    }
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

// The shapes of pages the pager's PDF tests share, in points.

/// A page as tall as an A4: at 100 % it is 800 pixels wide, 57 rows, and
/// taller than a window of [`ROWS`].
pub(super) const PORTRAIT: (f32, f32) = (600.0, A4_HEIGHT);

/// An A4 lying down.
pub(super) const LANDSCAPE: (f32, f32) = (A4_HEIGHT, 600.0);

/// A page much wider than tall: 14 rows at 100 %.
pub(super) const SHORT: (f32, f32) = (600.0, 200.0);

/// A page of a few rows.
pub(super) const TINY: (f32, f32) = (600.0, 60.0);

/// A page of 23 rows at 100 %, as many as the window has for the document,
/// and of 26 at 110 %.
pub(super) const SHEET: (f32, f32) = (600.0, 342.0);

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
pub(super) fn unplanned(document: &Document, typed: &[&[u8]]) -> Vec<Seen> {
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
fn v_while_g_still_waits_ends_the_wait_and_shows_its_own_page() {
    // `G` waits for pages that the pager has not laid out. `v` is a move: the
    // view stays at the top of its page, the third, whose end `G` had come
    // to, however many pages come afterwards. At 20 % a page is 23 rows, as
    // many as the window has.
    let tall = (600.0, 1700.0);
    let mut typed = vec![b"x".as_slice(), b"G", b"v"];
    typed.extend([b"".as_slice(); 100]);
    typed.push(b"q");
    let seen = unplanned(&pages_of(&[tall; 100]), &typed);
    let mut tops: Vec<String> = seen.iter().filter_map(top).collect();
    tops.dedup();
    assert_eq!(tops, ["p1 r0", "p3 r93", "p3 r0"]);
}

#[test]
fn a_move_up_from_the_end_and_back_is_no_longer_going_to_the_end() {
    // `k` and `j` leave the view at the last page's top, where the place is
    // that page.
    let ran = run(&pages_sized(3, SHEET), 120, &[b"G", b"k", b"j", b"z"]);
    assert_eq!(ran.tops.last().unwrap(), "p3 r0", "{:?}", ran.tops);
}

/// Where two page turns leave a window at 100 %, whose pages are 57 rows.
const DEEP: [&str; 3] = ["p1 r0", "p1 r23", "p1 r46"];

#[test]
fn a_reader_at_the_end_stays_there_through_zooms_and_rests() {
    // Row 36 of 57 is the end of two pages in 24 rows.
    let keys: [&[u8]; 7] = [b"G", b"Z", b"Z", b"Z", b"z", b"z", b"z"];
    let ran = run(&pages_sized(2, PORTRAIT), 120, &rested(&keys));
    assert_eq!(ran.tops.last().unwrap(), "p2 r36", "{:?}", ran.tops);
}

#[test]
fn a_reader_at_the_end_stays_there_through_a_narrower_window_that_rested() {
    let narrowed = [[(40, ROWS); 9], [(80, ROWS); 9]].concat();
    let mut typed = vec![b"x".as_slice(), b"G"];
    typed.extend(vec![b"".as_slice(); narrowed.len()]);
    typed.push(b"q");
    let sizes = [vec![(80, ROWS); 2], narrowed].concat();
    let document = pages_sized(2, PORTRAIT);
    let (tops, _) = driven_on(&document, (80, ROWS), &typed, &sizes, arriving);
    assert_eq!(tops.last().unwrap(), "p2 r36", "{tops:?}");
}

#[test]
#[ignore = "slow"]
fn g_on_a_view_that_a_zoom_left_at_the_end_is_going_to_the_end() {
    // Row 33 of 57 is below the end of the pages at 80 %, which holds the
    // view; `G` moves nothing there and takes the reader to the end.
    let keys: [&[u8]; 9] = [b"G", b"k", b"k", b"k", b"Z", b"Z", b"G", b"z", b"z"];
    let ran = run(&pages_sized(2, PORTRAIT), 120, &rested(&keys));
    assert_eq!(ran.tops.last().unwrap(), "p2 r36", "{:?}", ran.tops);
    // Without it the reader is where they were.
    let keys: [&[u8]; 8] = [b"G", b"k", b"k", b"k", b"Z", b"Z", b"z", b"z"];
    let ran = run(&pages_sized(2, PORTRAIT), 120, &rested(&keys));
    assert_eq!(ran.tops.last().unwrap(), "p2 r33", "{:?}", ran.tops);
}

#[test]
#[ignore = "slow"]
fn g_and_home_are_going_to_the_start_also_from_a_view_that_is_there() {
    // In 60 rows a page of 57 fits, so that neither `G` nor `g` moves the
    // view, until a zoom makes the page taller.
    for start in [b"g".as_slice(), b"\x1b[H"] {
        let keys = rested(&[b"G", start, b"z", b"z", b"z"]);
        let typed = [&[b"x".as_slice()], &keys[..], &[b"q"]].concat();
        let document = pages_sized(1, PORTRAIT);
        let (tops, _) = driven_on(&document, (120, 60), &typed, &[], arriving);
        assert_eq!(tops.last().unwrap(), "p1 r0", "{start:?}: {tops:?}");
    }
}

#[test]
fn z_from_deep_in_a_page_stays_on_it_at_the_same_place_in_proportion() {
    // 90 % is 52 rows, the picture's 51 and the strip's, and 80 % is 46. The
    // place, row 46 of 57, is row 42 of 52 and then row 37 of 46.
    let ran = run(&pages_sized(6, PORTRAIT), 120, &[b" ", b" ", b"Z", b"Z"]);
    assert_eq!(ran.tops, [&DEEP[..], &["p1 r42", "p1 r37"]].concat());
}

/// [`driven_on`] six portrait pages, none of whose pictures ever comes.
fn driven(start: (u16, u16), typed: &[&[u8]], sizes: &[(u16, u16)]) -> (Vec<String>, Seen) {
    let document = pages_sized(6, PORTRAIT);
    driven_on(&document, start, typed, sizes, |_, _| {})
}

/// [`driven`] with `keys` typed in a window of `start`, and then each of the
/// sizes in `then`, one a read.
fn resized(keys: &[&[u8]], start: (u16, u16), then: &[(u16, u16)]) -> (Vec<String>, Seen) {
    let mut typed = vec![b"x".as_slice()];
    typed.extend_from_slice(keys);
    let before = typed.len();
    typed.extend(then.iter().map(|_| b"x".as_slice()));
    typed.push(b"q");
    let sizes: Vec<(u16, u16)> = std::iter::repeat_n(start, before)
        .chain(then.iter().copied())
        .chain(then.last().copied())
        .collect();
    driven(start, &typed, &sizes)
}

#[test]
fn a_window_that_narrows_a_page_keeps_the_place_in_proportion() {
    // 40 columns hold the page to 400 pixels, 29 rows: row 46 of 57 is row 23.
    let (tops, _) = resized(&[b" ", b" "], (120, ROWS), &[(40, ROWS); 3]);
    assert_eq!(tops, [&DEEP[..], &["p1 r23"]].concat());
}

/// The sizes of a window dragged by its edge from `from` to `to`, one of its
/// columns and rows at a time, without `from`.
fn drag(from: (u16, u16), to: (u16, u16)) -> Vec<(u16, u16)> {
    let step = |at: u16, to: u16| match at.cmp(&to) {
        std::cmp::Ordering::Less => at + 1,
        std::cmp::Ordering::Equal => at,
        std::cmp::Ordering::Greater => at - 1,
    };
    let mut at = from;
    std::iter::from_fn(|| {
        (at != to).then(|| {
            at = (step(at.0, to.0), step(at.1, to.1));
            at
        })
    })
    .collect()
}

/// The page and row at the top once the window of `start` was dragged to `to`
/// and back, after `keys`.
fn there_and_back(keys: &[&[u8]], start: (u16, u16), to: (u16, u16)) -> String {
    let path = [drag(start, to), drag(to, start)].concat();
    let (tops, _) = resized(keys, start, &path);
    tops.last().unwrap().clone()
}

#[test]
#[ignore = "slow"]
fn a_window_dragged_there_and_back_leaves_the_reader_where_they_were() {
    // 80 columns hold a page of 57 rows, and 40 columns one of 29.
    for row in [10, 20, 30] {
        let keys = vec![b"j".as_slice(); row];
        let top = there_and_back(&keys, (80, ROWS), (40, ROWS));
        assert_eq!(top, format!("p1 r{row}"));
    }
}

#[test]
fn a_move_after_a_window_was_dragged_is_the_place_from_then_on() {
    // Row 20 of 57 is row 10 of 29; a line down, row 11, is row 22 of 57.
    let mut typed = vec![b"x".as_slice()];
    typed.extend(vec![b"j".as_slice(); 20]);
    let narrow = drag((80, ROWS), (40, ROWS));
    let wide = drag((40, ROWS), (80, ROWS));
    let sizes: Vec<(u16, u16)> = std::iter::repeat_n((80, ROWS), typed.len())
        .chain(narrow.iter().copied())
        .chain([(40, ROWS)])
        .chain(wide.iter().copied())
        .chain([(80, ROWS)])
        .collect();
    typed.extend(narrow.iter().map(|_| b"x".as_slice()));
    typed.push(b"j");
    typed.extend(wide.iter().map(|_| b"x".as_slice()));
    typed.push(b"q");
    let (tops, _) = driven((80, ROWS), &typed, &sizes);
    assert_eq!(tops.last().unwrap(), "p1 r22");
}

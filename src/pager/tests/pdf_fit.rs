//! `v` on a PDF: each page is as tall as the window shows, `z` leaves that
//! for the zoom as it was, and a page turn lands on the top of a page.

use super::pdf_ahead::{A4_HEIGHT, drive_window, pages_sized};
use super::pdf_zoom::{said, text};
use super::*;
use crate::images::Source;
use crate::load::testing::Expecting;
use crate::typeset::model::{Block, PdfPage};

/// The rows of the window, its status line among them.
const ROWS: u16 = 24;

/// A portrait page: at its natural size 800 pixels wide and taller than the
/// window.
const PORTRAIT: (f32, f32) = (600.0, A4_HEIGHT);

/// A landscape page.
const LANDSCAPE: (f32, f32) = (A4_HEIGHT, 600.0);

/// Pages much wider than tall: at 100 % of 15 rows and of 4.
const SHORT: (f32, f32) = (600.0, 200.0);
const TINY: (f32, f32) = (600.0, 60.0);

/// The page and its row on the first row of the frame `seen`, as `p2 r0`.
fn top(seen: &Seen) -> Option<String> {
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
struct Fitted {
    said: Vec<String>,
    tops: Vec<String>,
}

/// Runs the pager on `document` in a window of `columns` columns and
/// [`ROWS`] rows, typing `keys` after a frame each and then `q`.
fn run(document: &Document, columns: u16, keys: &[&[u8]]) -> Fitted {
    let mut typed = vec![b"x".as_slice()];
    typed.extend_from_slice(keys);
    typed.push(b"q");
    let window = (text(columns), (columns, ROWS));
    let (seen, _) = drive_window(document, window, &typed, None, arriving, || {});
    let mut said: Vec<String> = seen.iter().filter_map(|seen| said(&seen.text())).collect();
    said.dedup();
    let mut tops: Vec<String> = seen.iter().filter_map(top).collect();
    tops.dedup();
    Fitted { said, tops }
}

#[test]
fn v_fits_the_pages_and_says_so_and_a_second_v_goes_back() {
    let ran = run(&pages_sized(3, PORTRAIT), 120, &[b"v", b"v"]);
    assert_eq!(ran.said, ["zoom: fit page", "zoom: 100 %"]);
}

#[test]
fn z_leaves_the_fit_and_steps_from_the_zoom_as_it_was() {
    let ran = run(&pages_sized(3, PORTRAIT), 120, &[b"z", b"v", b"z"]);
    assert_eq!(ran.said, ["zoom: 110 %", "zoom: fit page", "zoom: 125 %"]);
}

#[test]
fn in_the_fit_a_page_turn_goes_to_the_top_of_a_page() {
    // A portrait page as tall as the window, and two that the window's
    // width keeps shorter than it.
    for (name, columns, points) in [
        ("portrait", 120, PORTRAIT),
        ("landscape", 40, LANDSCAPE),
        ("narrow", 30, PORTRAIT),
    ] {
        let ran = run(&pages_sized(6, points), columns, &[b"v", b" ", b" ", b"b"]);
        assert_eq!(ran.tops, ["p1 r0", "p2 r0", "p3 r0", "p2 r0"], "{name}");
    }
}

#[test]
fn in_the_fit_a_page_turn_from_inside_a_page_takes_that_page_or_the_next() {
    let keys: [&[u8]; 6] = [b"v", b"j", b"j", b"b", b"j", b" "];
    let ran = run(&pages_sized(6, PORTRAIT), 120, &keys);
    assert_eq!(
        ran.tops,
        ["p1 r0", "p1 r1", "p1 r2", "p1 r0", "p1 r1", "p2 r0"]
    );
}

#[test]
fn in_the_fit_a_page_down_on_the_last_page_stays_on_its_top() {
    let ran = run(&pages_sized(3, PORTRAIT), 120, &[b"v", b" ", b" ", b" "]);
    assert_eq!(ran.tops, ["p1 r0", "p2 r0", "p3 r0"]);
}

#[test]
fn v_does_nothing_on_markdown_and_under_the_help() {
    let markdown = crate::typeset::parse::parse("# Title\n\nWords.\n");
    let ran = run(&markdown, 80, &[b"v"]);
    assert_eq!(ran.said, Vec::<String>::new());
    let ran = run(&pages_sized(3, PORTRAIT), 120, &[b"?", b"v", b"q"]);
    assert_eq!(ran.said, Vec::<String>::new());
}

/// Where two page downs leave a window at 100 %, whose pages are 57 rows.
const DEEP: [&str; 3] = ["p1 r0", "p1 r23", "p1 r46"];

#[test]
fn v_puts_the_top_of_the_page_at_the_top_and_a_second_v_stays_there() {
    let ran = run(&pages_sized(6, PORTRAIT), 120, &[b" ", b" ", b"v", b"v"]);
    assert_eq!(ran.tops, [&DEEP[..], &["p1 r0"]].concat());
    // From inside a later page it is that page's top.
    let ran = run(&pages_sized(6, PORTRAIT), 120, &[b" ", b" ", b" ", b"v"]);
    assert_eq!(ran.tops, [&DEEP[..], &["p2 r11", "p2 r0"]].concat());
}

/// A PDF of a page of each of `pages`, their width and height in points.
pub(super) fn pages_of(pages: &[(f32, f32)]) -> Document {
    let page = |(at, &(wide, tall)): (usize, &(f32, f32))| {
        Block::PdfPage(PdfPage::new(at + 1, wide, tall))
    };
    Document::new(pages.iter().enumerate().map(page).collect())
}

/// The page and row at the top after each change, once `keys` are typed on
/// `pages` in 120 columns.
fn tops_after(pages: &[(f32, f32)], keys: &[&[u8]]) -> Vec<String> {
    run(&pages_of(pages), 120, keys).tops
}

/// Two page downs and 22 lines: the last row of the second portrait page at
/// the top, and below it the third page.
fn one_row_of_page_two() -> Vec<&'static [u8]> {
    let mut keys = vec![b" ".as_slice(); 4];
    keys.extend([b"j".as_slice(); 22]);
    keys
}

#[test]
fn v_takes_the_page_with_the_most_rows_in_the_window() {
    let mut keys = one_row_of_page_two();
    let tops = tops_after(&[PORTRAIT; 6], &keys);
    assert_eq!(tops.last().unwrap(), "p2 r56", "{tops:?}");
    keys.push(b"v");
    let tops = tops_after(&[PORTRAIT; 6], &keys);
    assert_eq!(tops.last().unwrap(), "p3 r0", "{tops:?}");
}

#[test]
fn on_a_tie_v_takes_the_upper_page() {
    // After two page downs each of the first two pages has 11 rows in the
    // window; a line down, the first has 10 and the second 12.
    for (keys, top) in [
        ([b" ".as_slice(), b" ", b"v"].as_slice(), "p1 r0"),
        (&[b" ", b" ", b"j", b"v"], "p2 r0"),
    ] {
        let tops = tops_after(&[PORTRAIT; 6], keys);
        assert_eq!(tops.last().unwrap(), top, "{tops:?}");
    }
}

#[test]
fn v_takes_a_page_taller_than_the_window_while_it_is_most_of_what_shows() {
    // A first page of 200 rows: at row 184 it is most of the window, and at
    // row 198 the page below it is.
    let pages = [(600.0, 3000.0), PORTRAIT];
    let mut keys = vec![b" ".as_slice(); 8];
    keys.push(b"v");
    let tops = tops_after(&pages, &keys);
    assert_eq!(tops.last().unwrap(), "p1 r0", "{tops:?}");
    let mut keys = vec![b" ".as_slice(); 8];
    keys.extend([b"j".as_slice(); 14]);
    keys.push(b"v");
    let tops = tops_after(&pages, &keys);
    assert_eq!(tops.last().unwrap(), "p2 r0", "{tops:?}");
}

#[test]
fn v_again_and_again_stays_on_the_page_it_took() {
    let mut keys = one_row_of_page_two();
    keys.extend([b"v".as_slice(), b"v", b"v"]);
    let tops = tops_after(&[PORTRAIT; 6], &keys);
    assert_eq!(tops.last().unwrap(), "p3 r0", "{tops:?}");
    // A short page paged to in the fit: out of the fit the page below it has
    // more rows in the window, and `v` goes back to the short one.
    let pages = [PORTRAIT, TINY, PORTRAIT, PORTRAIT];
    let keys: [&[u8]; 4] = [b"v", b" ", b"v", b"v"];
    let tops = tops_after(&pages, &keys);
    assert_eq!(tops.last().unwrap(), "p2 r0", "{tops:?}");
}

#[test]
fn v_keeps_the_readers_page_where_the_end_holds_the_view_above_it() {
    // Out of the fit the pages end so soon after the second that the view
    // stops in the first, which has the most rows there.
    let keys: [&[u8]; 4] = [b"v", b" ", b"v", b"v"];
    let tops = tops_after(&[PORTRAIT, TINY, TINY], &keys);
    assert_eq!(tops.last().unwrap(), "p2 r0", "{tops:?}");
    // The same after a zoom out, from the top of the second page to half its
    // size: the third page has the most rows where the view stops.
    let mut keys = vec![b" ".as_slice(); 2];
    keys.extend([b"j".as_slice(); 12]);
    let zoomed = [&keys[..], &[b"Z".as_slice(); 4]].concat();
    let pages = [PORTRAIT, TINY, SHORT, TINY];
    let tops = tops_after(&pages, &zoomed);
    assert!(tops.last().unwrap().starts_with("p1 "), "{tops:?}");
    for fits in [1, 3] {
        let fitted = [&zoomed[..], &[b"v".as_slice(); 3][..fits]].concat();
        let tops = tops_after(&pages, &fitted);
        assert_eq!(tops.last().unwrap(), "p2 r0", "{fits}: {tops:?}");
    }
}

/// `keys`, each followed by a rest: reads without a key for longer than the
/// pager's rest time, in which the hold on new page widths ends.
fn rested<'a>(keys: &[&'a [u8]]) -> Vec<&'a [u8]> {
    let rest = [b"".as_slice(); 8];
    (keys.iter())
        .flat_map(|&key| [key].into_iter().chain(rest))
        .collect()
}

#[test]
fn in_the_fit_the_last_pages_top_is_the_last_stop() {
    // A full page: `G` and `End` do not cut its top, and a page down and a
    // line down end there.
    for keys in [
        [b"v".as_slice(), b"G"].as_slice(),
        &[b"v", b"\x1b[F"],
        &[b"G", b"v"],
        &[b"v", b" ", b" ", b" ", b"j"],
    ] {
        let ran = run(&pages_sized(3, PORTRAIT), 120, keys);
        assert_eq!(ran.tops.last().unwrap(), "p3 r0", "{keys:?}");
    }
    // A last page much shorter than the window stands at the top all the
    // same, with nothing below it.
    for keys in [[b"v".as_slice(), b"G"], [b"G", b"v"]] {
        let ran = run(&pages_sized(3, LANDSCAPE), 40, &keys);
        assert_eq!(ran.tops.last().unwrap(), "p3 r0", "{keys:?}");
    }
}

#[test]
fn a_reader_at_the_end_stays_there_through_v_zooms_and_rests() {
    // Row 36 of 57 is the end of two pages in 24 rows.
    let end = "p2 r36";
    for keys in [
        [b"G".as_slice(), b"v", b"v"].as_slice(),
        &[b"G", b"Z", b"Z", b"Z", b"z", b"z", b"z"],
        &[b"\x1b[F", b"v", b"v"],
    ] {
        let ran = run(&pages_sized(2, PORTRAIT), 120, &rested(keys));
        assert_eq!(ran.tops.last().unwrap(), end, "{keys:?}");
    }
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
fn g_and_home_are_going_to_the_start_also_from_a_view_that_is_there() {
    // A page in the fit is 23 rows and fits the window, so neither `G` nor
    // `g` moves the view; out of the fit the reader is at the start.
    let ran = run(&pages_sized(1, PORTRAIT), 120, &[b"v", b"G", b"g", b"v"]);
    assert_eq!(ran.tops.last().unwrap(), "p1 r0", "{:?}", ran.tops);
    // In 60 rows the page of 57 fits too, until a zoom makes it taller.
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
    // 90 % is 51 rows and 80 % is 46.
    let ran = run(&pages_sized(6, PORTRAIT), 120, &[b" ", b" ", b"Z", b"Z"]);
    assert_eq!(ran.tops, [&DEEP[..], &["p1 r41", "p1 r37"]].concat());
}

/// [`driven_on`] six portrait pages, none of whose pictures ever comes.
fn driven(start: (u16, u16), typed: &[&[u8]], sizes: &[(u16, u16)]) -> (Vec<String>, Seen) {
    let document = pages_sized(6, PORTRAIT);
    driven_on(&document, start, typed, sizes, |_, _| {})
}

/// Runs the pager on `document` in a window of `start`, its columns and rows,
/// typing `typed`, with `sizes` the size of the window after each read. The
/// pages at the top of the window, as [`Fitted::tops`], and the last frame.
fn driven_on(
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
fn a_window_that_grows_in_the_fit_makes_the_pages_taller_and_keeps_the_place() {
    // At the top of a page the top stays, and the page is 39 rows.
    let grown = [(120, 40); 3];
    let (tops, last) = resized(&[b"v", b" "], (120, ROWS), &grown);
    let last = last.row(39);
    assert_eq!(tops, ["p1 r0", "p2 r0"]);
    assert!(last.contains("⟦p2 r38"), "{last}");
    // From row 5 of 23 it goes to row 8 of 39.
    let keys: [&[u8]; 7] = [b"v", b" ", b"j", b"j", b"j", b"j", b"j"];
    let (tops, _) = resized(&keys, (120, ROWS), &grown);
    assert_eq!(
        tops,
        [
            "p1 r0", "p2 r0", "p2 r1", "p2 r2", "p2 r3", "p2 r4", "p2 r5", "p2 r8"
        ]
    );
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
fn a_window_dragged_there_and_back_leaves_the_reader_where_they_were() {
    // 80 columns hold a page of 57 rows, and 40 columns one of 29.
    for row in [10, 20, 30] {
        let keys = vec![b"j".as_slice(); row];
        let top = there_and_back(&keys, (80, ROWS), (40, ROWS));
        assert_eq!(top, format!("p1 r{row}"));
    }
}

#[test]
fn in_the_fit_a_window_dragged_there_and_back_leaves_the_reader_where_they_were() {
    // 24 rows hold a page of 23, and 40 rows one of 39.
    let mut keys = vec![b"v".as_slice()];
    keys.extend(vec![b"j".as_slice(); 10]);
    // At the far end of the drag, where one jump of the window would be.
    let (tops, _) = resized(&keys, (120, ROWS), &drag((120, ROWS), (120, 40)));
    assert_eq!(tops.last().unwrap(), "p1 r17");
    let top = there_and_back(&keys, (120, ROWS), (120, 40));
    assert_eq!(top, "p1 r10");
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

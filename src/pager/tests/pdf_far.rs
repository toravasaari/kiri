//! The far pages of a PDF are stand-in lines, and the pages near the view are
//! their rows wherever the view goes: after a wheel, a page down, `End`,
//! `Home` and a jump, no frame shows a stand-in, and the top of the view
//! stays where the move put it across the layouts the view's coming near one
//! makes.

use std::cell::RefCell;
use std::rc::Rc;

use super::pdf_ahead::{
    A4_HEIGHT, COLUMNS, PAGE_LINES, ROWS, caps, drive, number, pages_tall, picture,
};
use super::*;
use crate::present::seen::Seen;

/// The frames' screens of `count` pages of 600 by 849 points, 57 rows each
/// in a window of 80 × 24, as the pager draws them for `keys`.
fn screens(count: usize, keys: &[&[u8]]) -> Vec<Seen> {
    screens_resized(count, keys, None)
}

/// [`screens`], with the window one row taller at read `resize`.
fn screens_resized(count: usize, keys: &[&[u8]], resize: Option<usize>) -> Vec<Seen> {
    screens_of(pages_tall(count, A4_HEIGHT), keys, resize)
}

/// [`screens_resized`] for `document`.
fn screens_of(document: Document, keys: &[&[u8]], resize: Option<usize>) -> Vec<Seen> {
    drive(
        &document,
        keys,
        None,
        |terminal, _| {
            terminal.sizes = (0..keys.len())
                .map(|read| window(COLUMNS, ROWS + u16::from(Some(read) == resize)))
                .collect();
        },
        || {},
    )
}

/// The rows of the document in `seen`, without the status line.
fn document_rows(seen: &Seen) -> Vec<String> {
    let rows = seen.rows.iter().map(|row| row.text());
    rows.take(seen.rows.len() - 1).collect()
}

/// The place of the first row that shows a page's row, as the rows from the
/// start of the document, a page being 57 rows and a blank line: `None` when
/// no row shows one.
fn top_of(seen: &Seen) -> Option<usize> {
    document_rows(seen)
        .iter()
        .enumerate()
        .find_map(|(at, row)| {
            let marker = row.strip_prefix("\u{27e6}p")?;
            let (page, rest) = marker.split_once(" r")?;
            let (row, _) = rest.split_once(' ').unwrap_or((rest, ""));
            let (page, row): (usize, usize) = (page.parse().ok()?, row.parse().ok()?);
            ((page - 1) * PAGE_LINES + row).checked_sub(at)
        })
}

/// Fails when `seen` shows a stand-in, which is a run of blank rows among
/// the page's rows: a page is one row after another, and only a blank line
/// between two pages, or the end of the document, is blank.
pub(super) fn no_stand_in(seen: &Seen, frame: usize) {
    let rows = document_rows(seen);
    let shown = rows
        .iter()
        .rposition(|row| !row.is_empty())
        .map_or(0, |at| at + 1);
    let blanks = rows[..shown]
        .windows(2)
        .any(|pair| pair[0].is_empty() && pair[1].is_empty());
    assert!(
        !blanks && !rows[0].is_empty(),
        "frame {frame} shows a stand-in: {rows:?}"
    );
}

#[test]
#[ignore = "slow"]
fn a_wheel_burst_up_from_the_end_never_shows_a_stand_in_and_moves_three_rows_a_notch() {
    let wheel = wheel_up(5, 3);
    let mut keys: Vec<&[u8]> = vec![b"\x1b[F"];
    keys.extend(std::iter::repeat_n(wheel.as_slice(), 400));
    keys.push(b"q");
    let seen = screens(100, &keys);
    seen.iter()
        .enumerate()
        .for_each(|(frame, seen)| no_stand_in(seen, frame));
    let tops: Vec<usize> = seen
        .iter()
        .map(|seen| top_of(seen).expect("a page row"))
        .collect();
    // A notch is three rows, over 400 notches, which is 21 pages: the pages
    // near the view change many times on the way.
    let steps: Vec<usize> = tops
        .windows(2)
        .skip(1)
        .map(|pair| pair[0] - pair[1])
        .collect();
    assert!(steps.iter().all(|&step| step == 3), "{steps:?}");
}

#[test]
fn a_page_down_run_never_shows_a_stand_in_and_moves_alike_each_time() {
    let mut keys: Vec<&[u8]> = vec![PAGE_DOWN; 120];
    keys.push(b"q");
    let seen = screens(100, &keys);
    seen.iter()
        .enumerate()
        .for_each(|(frame, seen)| no_stand_in(seen, frame));
    let tops: Vec<usize> = seen
        .iter()
        .map(|seen| top_of(seen).expect("a page row"))
        .collect();
    let steps: Vec<usize> = tops
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .filter(|&step| step > 0)
        .collect();
    // 120 windows of 23 rows are 2760 rows, in 48 pages: a page down moves a
    // window each, whatever layout it was made in.
    assert!(steps.len() >= 100, "{tops:?}");
    assert!(steps.iter().all(|&step| step == steps[0]), "{steps:?}");
}

#[test]
fn the_end_the_start_and_a_jump_to_a_far_page_show_the_pages_there() {
    // The end, the start, a half page down thirty times (a far page), the
    // end again, and the start.
    let half: &[u8] = b"d";
    let mut keys: Vec<&[u8]> = vec![b"\x1b[F", b"\x1b[H"];
    keys.extend(std::iter::repeat_n(half, 30));
    keys.extend([b"\x1b[F".as_slice(), b"\x1b[H", b"q"]);
    let seen = screens(100, &keys);
    seen.iter()
        .enumerate()
        .for_each(|(frame, seen)| no_stand_in(seen, frame));
    let tops: Vec<usize> = seen
        .iter()
        .map(|seen| top_of(seen).expect("a page row"))
        .collect();
    // 5700 rows (100 pages of 57, with no blank line between them) less the
    // 21 rows the window shows at the end. The first frame is the document's
    // start, before a key.
    let last = tops[1];
    assert_eq!(last, 5700 - 21, "{last}");
    assert_eq!(tops[2], 0, "the start");
    assert!(tops[32] > 300, "a far page: {}", tops[32]);
    assert_eq!(tops[33], last, "the end again");
    assert_eq!(tops[34], 0, "the start again");
}

#[test]
fn a_large_pdf_has_far_fewer_lines_than_it_has_rows() {
    // 1000 pages of 57 rows and a blank line are 58 000 lines laid as their
    // rows; the pages near the view are, and the others are three lines
    // each.
    // A resize makes a layout again, which ends the round the lines were
    // laid in.
    screens_resized(1000, &[b"", b"", b"q"], Some(1));
    let lines = crate::typeset::driver::lines_last();
    assert!(lines > 100 && lines < 5000, "{lines} lines");
}

#[test]
#[ignore = "slow"]
fn pages_of_different_sizes_never_show_a_stand_in_and_do_not_make_a_layout_for_each_move() {
    use crate::typeset::model::{Block, PdfPage};
    // Pages of 57 rows among pages of 100 rows (a short one of 10, a tall
    // of 297): the pages the window covers differ in number from place to
    // place.
    let sizes = [A4_HEIGHT, 420.0, 4500.0, A4_HEIGHT, 180.0];
    let page = |number: usize| {
        let height = sizes[number % sizes.len()];
        Block::PdfPage(PdfPage::new(number, 600.0, height))
    };
    let document = Document::new((1..=120).map(page).collect());
    let wheel = wheel_up(5, 3);
    let mut keys: Vec<&[u8]> = vec![b"\x1b[F"];
    keys.extend(std::iter::repeat_n(wheel.as_slice(), 600));
    keys.extend(std::iter::repeat_n(b" ".as_slice(), 150));
    keys.push(b"q");
    let before = crate::typeset::driver::layouts_begun();
    let seen = screens_of(document, &keys, None);
    seen.iter()
        .enumerate()
        .for_each(|(frame, seen)| no_stand_in(seen, frame));
    // 600 notches of three rows and 150 windows are many pages; a layout
    // for each of them would be hundreds.
    let layouts = crate::typeset::driver::layouts_begun() - before;
    assert!(layouts < 40, "{layouts} layouts");
}

#[test]
fn a_layout_made_for_an_anchor_at_a_far_page_has_that_pages_rows_at_the_top() {
    use crate::session::far_pages::near_of;
    use crate::session::view::{Anchor, View};
    use crate::typeset::driver::{Stream, content};
    use crate::typeset::locate::Map;
    use crate::typeset::position::Pos;
    // The anchor is the place the view was at, the 30th row of page 50, as
    // after a reread that made the layout again: the first layout the view
    // is put in has the page as its rows, before the check ever runs.
    let document = pages_tall(100, A4_HEIGHT);
    let mut inputs = Inputs::new(caps());
    let anchor = Anchor::At {
        pos: Pos::block(0, &[49]),
        lines: 30,
    };
    let rows = 23;
    inputs.near_pages = near_of(
        Content::Document(&document),
        (Some(&anchor), None),
        (&inputs, 0),
        rows,
    );
    assert!(inputs.near_pages.is_some(), "a PDF has a near range");
    let Stream { lines, blocks } = content(Content::Document(&document), &inputs);
    let map = Map::new(&lines, &blocks);
    let heights: Vec<usize> = lines.iter().map(|line| usize::from(line.rows())).collect();
    let mut view = View::new(heights, rows);
    view.restore(&anchor, &map, true);
    let at = map.line_of(&Pos::block(0, &[49])).expect("page 50 is laid");
    assert_eq!(view.top(), at + 30, "the top is 30 rows into page 50");
    let shown = view.visible();
    assert!(!shown.is_empty(), "the window shows lines");
    let stand_ins: Vec<usize> = shown.filter(|&line| lines[line].stand_in > 0).collect();
    assert!(
        stand_ins.is_empty(),
        "stand-ins in the window: {stand_ins:?}"
    );
    let page = map.first_on(view.top()).map(|pos| pos.path[0]);
    assert_eq!(page, Some(49), "the top line is a row of page 50");
}

#[test]
fn a_resize_in_a_far_part_of_a_pdf_keeps_the_page_row_at_the_top() {
    // 200 notches are 600 rows, which is the middle of page 11: the pages
    // there were stand-ins when the layout was made, and a resize makes a
    // layout again, which is put by the anchor and not by the check.
    let wheel = wheel_down(5, 3);
    let mut keys: Vec<&[u8]> = vec![wheel.as_slice(); 200];
    keys.extend([b"".as_slice(), b"", b"q"]);
    let seen = screens_resized(100, &keys, Some(200));
    seen.iter()
        .enumerate()
        .for_each(|(frame, seen)| no_stand_in(seen, frame));
    let tops: Vec<usize> = seen
        .iter()
        .map(|seen| top_of(seen).expect("a page row"))
        .collect();
    // The window is a row taller at one read, and then as it was.
    let taller = seen.iter().position(|seen| seen.rows.len() == 25);
    assert!(taller.is_some(), "a frame of the taller window");
    assert_eq!(tops[200], 600, "{tops:?}");
    // Every frame from the resize on shows the same page row at the top.
    assert!(
        tops[200..].iter().all(|&top| top == 600),
        "{:?}",
        &tops[198..]
    );
}

#[test]
fn a_first_frame_at_a_far_page_builds_the_tails_of_the_map_a_few_times() {
    use crate::pager::extend::first_frame;
    use crate::session::far_pages::near_of;
    use crate::session::view::Anchor;
    use crate::typeset::laid::Laid;
    use crate::typeset::locate::tails_builds;
    use crate::typeset::position::Pos;
    // Each page the layout adds empties the tails of the map, and asking
    // for the place after each page builds them again over the whole map.
    let document = pages_tall(2000, A4_HEIGHT);
    let content = Content::Document(&document);
    let mut inputs = Inputs::new(caps());
    let anchor = Anchor::At {
        pos: Pos::block(0, &[1500]),
        lines: 0,
    };
    inputs.near_pages = near_of(content, (Some(&anchor), None), (&inputs, 0), 23);
    assert!(inputs.near_pages.is_some());
    let mut laid = Laid::begin(content, 0, &inputs);
    laid.map();
    let before = tails_builds();
    first_frame(&mut laid, (content, &inputs), (0, 23), Some(&anchor));
    let builds = tails_builds() - before;
    assert!(builds <= 5, "{builds} builds of the tails");
}

/// Runs the pager on 100 A4 pages of which `failed` cannot be drawn, typing
/// `keys` and then staying idle for `idle` reads: the pages asked for, the
/// layouts begun and the frames shown.
fn with_failed(
    failed: std::ops::RangeInclusive<usize>,
    keys: &[&[u8]],
    idle: usize,
) -> (Vec<usize>, usize, Vec<Seen>) {
    let asked: Rc<RefCell<Vec<usize>>> = Rc::default();
    let record = asked.clone();
    let mut typed = vec![b"x".as_slice()];
    typed.extend_from_slice(keys);
    typed.extend(std::iter::repeat_n(b"".as_slice(), idle));
    typed.push(b"q");
    let before = crate::typeset::driver::layouts_begun();
    let seen = drive(
        &pages_tall(100, A4_HEIGHT),
        &typed,
        None,
        |terminal, runner| {
            let runner = runner.clone();
            terminal.hook = Some(Box::new(move |_| {
                for (key, arrival) in runner.0.borrow_mut().drain(..) {
                    let page = number(&key);
                    record.borrow_mut().push(page);
                    if arrival.stopped() {
                        continue;
                    }
                    arrival.come(match failed.contains(&page) {
                        true => Err(ImageError::PageLimit("too slow".into())),
                        false => picture(page),
                    });
                }
            }));
        },
        || {},
    );
    let layouts = crate::typeset::driver::layouts_begun() - before;
    let asked = asked.borrow().clone();
    (asked, layouts, seen)
}

/// Fails when page `wanted` was not asked for after `keys` on pages of which
/// `failed` cannot be drawn, or when an idle pager makes layouts.
fn pages_after_failures_are_drawn(
    failed: std::ops::RangeInclusive<usize>,
    keys: &[&[u8]],
    wanted: usize,
) {
    let (asked, short, _) = with_failed(failed.clone(), keys, 20);
    assert!(
        asked.contains(&wanted),
        "page {wanted} of {failed:?}: {asked:?}"
    );
    let (_, long, _) = with_failed(failed.clone(), keys, 80);
    assert_eq!(long, short, "layouts while idle, {failed:?}");
}

#[test]
fn the_pages_after_a_run_of_failed_ones_at_the_start_are_drawn() {
    pages_after_failures_are_drawn(1..=4, &[], 5);
    // A run that is longer than the window is tall.
    pages_after_failures_are_drawn(1..=10, &[], 11);
}

#[test]
#[ignore = "slow"]
fn the_pages_after_a_run_of_failed_ones_in_the_middle_are_drawn() {
    // 27 page downs are some ten pages of 57 rows, into the failed ones, and
    // each of the 21 may take one more, as the view stays on the reason of a
    // page that fails under it.
    pages_after_failures_are_drawn(10..=30, &[PAGE_DOWN; 48], 31);
}

#[test]
fn the_pages_before_a_run_of_failed_ones_at_the_end_are_drawn() {
    // Ten failed pages are less than the window, so the page before them is
    // in view at the end.
    pages_after_failures_are_drawn(91..=100, &[b"\x1b[F"], 90);
}

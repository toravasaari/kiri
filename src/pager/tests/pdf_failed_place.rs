//! A place inside a page of a PDF that turns out to have failed is that
//! page's error line, or the blank line after it when only the page's last row
//! showed and the next page is drawn, and the view moves only when the reader
//! moves: paging down to the pages after failed ones shows every row of
//! theirs, a page down never moves the view up, nor a page up down, whenever
//! the failures come.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::RangeInclusive;
use std::rc::Rc;

use proptest::prelude::*;

use super::pdf_ahead::{
    A4_HEIGHT, COLUMNS, ROWS, caps, drive_window, number, pages_tall, picture, planner,
};
use super::*;
use crate::images::Loads;
use crate::load::testing::Arrival;
use crate::load::testing::Expecting;
use crate::load::watch::SourceFiles;
use crate::present::seen::Seen;
use crate::session::look::Look;
use crate::session::sources::Reread;
use crate::testing::props_config;
use crate::typeset::images::Images;

/// The reads after a key in which all that it asks for comes, however late.
const SETTLE: usize = 40;

/// The rows of a page of A4's shape in a window of [`COLUMNS`].
const PAGE_ROWS: usize = super::pdf_ahead::PAGE_ROWS;

/// What a run of the pager is made of.
#[derive(Clone, Debug)]
struct Case {
    pages: usize,
    failed: RangeInclusive<usize>,
    /// The rows of the window.
    window: u16,
    /// For page `n`, how many reads after its load starts it fails, of
    /// `late[n % late.len()]`.
    late: Vec<usize>,
    /// Each key, and the reads it is followed by.
    keys: Vec<(&'static [u8], usize)>,
}

/// What a run shows: every frame, and the one after each key, the start's
/// first.
struct Shown {
    every: Vec<Seen>,
    after: Vec<Seen>,
}

/// Runs the pager through `case`.
fn frames(case: &Case) -> Shown {
    let (mut typed, mut ends) = (vec![b"".to_vec()], Vec::new());
    for &(key, reads) in [(b"x".as_slice(), SETTLE)].iter().chain(&case.keys) {
        typed.push(key.to_vec());
        typed.resize(typed.len() + reads - 1, Vec::new());
        ends.push(typed.len());
    }
    typed.push(b"q".to_vec());
    let typed: Vec<&[u8]> = typed.iter().map(Vec::as_slice).collect();
    let reads: Rc<RefCell<Vec<usize>>> = Rc::default();
    let noted = reads.clone();
    let mut inputs = Inputs::new(caps());
    inputs.caps.height = Some(case.window);
    // Cells a fraction of the usual size: the pictures of the pages are then
    // small, and a case is drawn in much less time.
    inputs.caps.cell_pixels = Some((2, 4));
    let (failed, late) = (case.failed.clone(), case.late.clone());
    let (seen, _) = drive_window(
        &pages_tall(case.pages, A4_HEIGHT),
        (inputs, (COLUMNS, case.window)),
        &typed,
        None,
        |terminal, runner| {
            let asked = runner.clone();
            let mut waiting: Vec<(usize, ImageKey, Arrival)> = Vec::new();
            terminal.hook = Some(Box::new(move |read| {
                for (key, arrival) in asked.0.borrow_mut().drain(..) {
                    let page = number(&key);
                    let wait = match failed.contains(&page) {
                        true => late[page % late.len()],
                        false => 0,
                    };
                    waiting.push((read + wait, key, arrival));
                }
                let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut waiting)
                    .into_iter()
                    .partition(|&(at, ..)| at <= read);
                waiting = later;
                for (_, key, arrival) in due {
                    let page = number(&key);
                    if !arrival.stopped() {
                        arrival.come(match failed.contains(&page) {
                            true => Err(ImageError::PageLimit("too slow".into())),
                            false => picture(page),
                        });
                    }
                }
            }));
            terminal.reads = Some(noted);
        },
        || {},
    );
    let reads = reads.borrow();
    let after = |end: usize| {
        let last = reads.iter().rposition(|&at| at <= end);
        seen[last.expect("the first frame")].clone()
    };
    let after = ends.into_iter().map(after).collect();
    Shown { every: seen, after }
}

/// The rows of the document in `seen`, without the status line.
fn document_rows(seen: &Seen) -> Vec<String> {
    let rows = seen.rows.iter().map(|row| row.text());
    rows.take(seen.rows.len() - 1).collect()
}

/// The page and row that `text` shows, when it is a row of a drawn page.
fn marker(text: &str) -> Option<(usize, usize)> {
    let from = text.find("\u{27e6}p")?;
    let mut words = text[from + "\u{27e6}p".len()..].split([' ', '\u{27e7}']);
    let page = words.next()?.parse().ok()?;
    let row = words.next()?.strip_prefix('r')?.parse().ok()?;
    Some((page, row))
}

/// The page whose failure `text` is the first line of.
fn failure(text: &str) -> Option<usize> {
    let (_, from) = text.split_once("page ")?;
    let (page, _) = from.split_once(": too")?;
    page.parse().ok()
}

/// The page and row at the top of `seen`, a failed page being at row 0
/// whatever row of it was there; `None` where the rows do not tell it, as in
/// the box of a page that is yet to come or fail.
fn top(seen: &Seen, failed: &RangeInclusive<usize>) -> Option<(usize, usize)> {
    let rows = document_rows(seen);
    let at = rows.iter().position(|row| !row.is_empty())?;
    let place = match (marker(&rows[at]), failure(&rows[at])) {
        (Some((page, row)), _) => (page, row.checked_sub(at)?),
        // A blank line may set a failed page apart.
        (None, Some(page)) if at <= 1 => (page, 0),
        _ => return None,
    };
    Some(match failed.contains(&place.0) {
        true => (place.0, 0),
        false => place,
    })
}

/// The drawn rows that no frame of `seen` shows, of those from the first top
/// after a key to the last. The last row of a page is left out: the band of a
/// page that waits stands on it.
fn missed(seen: &Shown, failed: &RangeInclusive<usize>) -> Vec<(usize, usize)> {
    let shown: HashSet<(usize, usize)> = (seen.every.iter())
        .flat_map(document_rows)
        .filter_map(|row| marker(&row))
        .collect();
    let tops: Vec<(usize, usize)> = (seen.after.iter())
        .filter_map(|seen| top(seen, failed))
        .collect();
    let (Some(&low), Some(&high)) = (tops.iter().min(), tops.iter().max()) else {
        return Vec::new();
    };
    (low.0..=high.0)
        .filter(|page| !failed.contains(page))
        .flat_map(|page| (0..PAGE_ROWS - 1).map(move |row| (page, row)))
        .filter(|&place| place >= low && place <= high && !shown.contains(&place))
        .collect()
}

/// The tops of `frames` that moved against the keys: up for page downs, or
/// with `up` down for page ups.
fn backward(frames: &[Seen], failed: &RangeInclusive<usize>, up: bool) -> Vec<[(usize, usize); 2]> {
    let tops: Vec<(usize, usize)> = frames.iter().filter_map(|seen| top(seen, failed)).collect();
    (tops.windows(2))
        .filter(|pair| {
            if up {
                pair[1] > pair[0]
            } else {
                pair[1] < pair[0]
            }
        })
        .map(|pair| [pair[0], pair[1]])
        .collect()
}

#[test]
fn paging_down_over_failed_pages_shows_every_row_of_the_page_after_them() {
    // Two idle reads after each key: the pages fail one by one while the
    // reader pages on.
    let mut keys = vec![(PAGE_DOWN, 3); 45];
    keys.push((b"", SETTLE));
    let case = Case {
        pages: 100,
        failed: 5..=40,
        window: 24,
        late: vec![1],
        keys,
    };
    let seen = frames(&case);
    let (last, _) = top(seen.after.last().unwrap(), &case.failed).expect("a top");
    assert!(last > 40, "past the failed pages: {last}");
    assert_eq!(missed(&seen, &case.failed), Vec::<(usize, usize)>::new());
}

#[test]
fn a_page_up_never_moves_down_through_pages_that_fail() {
    let mut keys: Vec<(&[u8], usize)> = vec![(b"\x1b[F", SETTLE)];
    keys.extend([(PAGE_UP, 3); 20]);
    keys.push((b"", SETTLE));
    let case = Case {
        pages: 100,
        failed: 70..=100,
        window: 24,
        late: vec![1],
        keys,
    };
    let seen = frames(&case);
    let back = backward(&seen.after[1..], &case.failed, true);
    assert_eq!(back, Vec::<[(usize, usize); 2]>::new());
    let (last, _) = top(seen.after.last().unwrap(), &case.failed).expect("a top");
    assert!(last < 90, "up through the failed pages: {last}");
}

/// Reads the PDF of ten pages again as the frontend does: the new version's
/// pages are drawn anew, whatever the old ones came to.
struct Again;

impl SourceFiles for Again {
    fn look(&mut self, _: &Path) -> Result<Look, String> {
        Err("not watched".to_owned())
    }

    fn reread(
        &mut self,
        job: &Reread,
        _: Option<&Document>,
        images: &mut Images,
        loads: &mut Loads,
        _: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        crate::images::reload_pages(job.document, images, loads);
        (None, Reloaded::Document(pages_tall(10, A4_HEIGHT)))
    }

    fn open(
        &mut self,
        _: &Path,
        _: Input,
        _: usize,
        _: &mut Images,
        _: &mut Loads,
        _: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        unreachable!("a PDF is opened once")
    }

    fn images(&self, _: usize) -> Vec<(PathBuf, Option<Look>)> {
        Vec::new()
    }

    fn forget(&mut self, _: usize) {}
}

/// The rows at the top of the window after each of `keys`, each followed by
/// all it asks for, in a window of `columns` on ten pages of which the third
/// fails the first time it is drawn and after that comes; that first failure
/// waits until `held` of the keys were typed. The file is read again for `r`.
/// The last key of a read that is `None` makes the window a row taller
/// instead, which lays the pages out again.
fn tops_of_a_page_that_fails_once(
    columns: u16,
    held: usize,
    keys: &[Option<&[u8]>],
) -> Vec<String> {
    let mut typed = vec![b"x".as_slice()];
    typed.extend(std::iter::repeat_n(b"".as_slice(), SETTLE));
    let mut ends = Vec::new();
    let mut sizes = vec![window(columns, ROWS); typed.len()];
    let mut rows = ROWS;
    for &key in keys {
        rows += u16::from(key.is_none());
        typed.push(key.unwrap_or_default());
        typed.extend(std::iter::repeat_n(b"".as_slice(), SETTLE));
        sizes.resize(typed.len(), window(columns, rows));
        ends.push(typed.len());
    }
    typed.push(b"q");
    // The read at which the failure held comes.
    let release = held.checked_sub(1).map_or(0, |at| ends[at]);
    let reads: Rc<RefCell<Vec<usize>>> = Rc::default();
    let runner = Expecting::default();
    let mut terminal = Fake::new(columns, ROWS, &typed);
    terminal.sizes = sizes.into();
    terminal.reads = Some(reads.clone());
    let asked = runner.clone();
    let mut failed = false;
    let mut waiting: Vec<(ImageKey, Arrival)> = Vec::new();
    terminal.hook = Some(Box::new(move |read| {
        waiting.append(&mut asked.0.borrow_mut());
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut waiting)
            .into_iter()
            .partition(|(key, _)| failed || number(key) != 3 || read >= release);
        waiting = later;
        for (key, arrival) in due {
            let page = number(&key);
            if !arrival.stopped() {
                let fails = page == 3 && !std::mem::replace(&mut failed, true);
                arrival.come(match fails {
                    true => Err(ImageError::PageLimit("too slow".into())),
                    false => picture(page),
                });
            }
        }
    }));
    let document = pages_tall(10, A4_HEIGHT);
    let mut files = Again;
    let mut inputs = Inputs::new(Capabilities {
        width: columns,
        ..caps()
    });
    let options = Options {
        planner: Some(planner()),
        files: Some(&mut files),
        ..Options::new(SearchCase::Smart)
    };
    let mut loads = Loads::with(Box::new(runner));
    let session = session_for(&options);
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
    let (seen, reads) = (terminal.seen(), reads.borrow());
    let after = |end: &usize| {
        let last = reads.iter().rposition(|at| at <= end);
        let frame = &seen[last.expect("the first frame")];
        let rows = document_rows(frame);
        rows.into_iter()
            .find(|row| !row.is_empty())
            .unwrap_or_default()
    };
    ends.iter().map(after).collect()
}

#[test]
fn a_page_that_r_draws_after_all_has_the_reader_at_its_top() {
    // Six page turns are the top of page 3, and `j` five rows into it, while
    // it is yet to come. It fails then, and `r` draws it.
    let (turn, down): (&[u8], &[u8]) = (b" ", b"j");
    let mut keys = vec![Some(turn); 6];
    keys.extend([Some(down); 5]);
    keys.extend([None, Some(b"r".as_slice())]);
    let tops = tops_of_a_page_that_fails_once(COLUMNS, 11, &keys);
    assert!(tops[11].contains("page 3: too slow"), "{tops:?}");
    assert!(tops[12].starts_with("\u{27e6}p3 r0\u{27e7}"), "{tops:?}");

    // With only the last row of the page at the top when it fails, the reader
    // is on the blank line after the reason, and `r` puts that row back.
    let mut keys = vec![Some(turn); 6];
    keys.extend(std::iter::repeat_n(Some(down), PAGE_ROWS - 1));
    let held = keys.len();
    keys.extend([Some(b"".as_slice()), Some(b"r".as_slice())]);
    let tops = tops_of_a_page_that_fails_once(COLUMNS, held, &keys);
    let last = format!("\u{27e6}p3 r{}\u{27e7}", PAGE_ROWS - 1);
    // The first row with text after the failure is the next page's: the line
    // at the top is blank.
    assert!(tops[held].starts_with("\u{27e6}p4 r0\u{27e7}"), "{tops:?}");
    assert!(tops[held + 1].starts_with(&last), "{tops:?}");
}

#[test]
fn a_page_that_fails_after_a_zoom_out_left_its_last_row_alone_pushes_no_row_out() {
    // The second to last row of page 3 is at the top when the page is made
    // smaller, which leaves its last row alone in the window.
    let mut keys = vec![Some(b" ".as_slice()); 6];
    keys.extend(std::iter::repeat_n(Some(b"j".as_slice()), PAGE_ROWS - 2));
    keys.extend([Some(b"Z".as_slice()); 3]);
    let held = keys.len();
    keys.push(Some(b""));
    let tops = tops_of_a_page_that_fails_once(COLUMNS, held, &keys);
    // The smaller page is in the middle of the window.
    assert!(tops[held].contains("\u{27e6}p4 r0\u{27e7}"), "{tops:?}");
}

#[test]
fn a_reason_that_wraps_keeps_the_line_the_reader_is_on() {
    // In 14 columns the reason of page 3 takes two lines: the reader comes to
    // the first, and `j` takes them to the second, where a window a row
    // taller leaves them.
    let keys: [Option<&[u8]>; 5] = [Some(b" "), Some(b" "), None, Some(b"j"), None];
    let tops = tops_of_a_page_that_fails_once(14, 0, &keys);
    assert!(tops[2].contains("page 3"), "{tops:?}");
    assert!(!tops[3].contains("page 3"), "{tops:?}");
    assert_eq!(tops[4], tops[3], "{tops:?}");
}

/// The cases a random run found: the failure is taken in with the page up that
/// comes to the last row of the page, before that row is drawn. The failure
/// is also taken in a read before and after that, on the same keys.
#[test]
fn a_page_that_fails_at_its_last_row_pushes_no_row_out_of_the_window() {
    let cases = [
        (34..=35, 33, vec![1, 1, 1, 1, 1, 1, 5, 1], 3..=5),
        (
            33..=34,
            24,
            vec![1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 5, 2, 1],
            5..=7,
        ),
    ];
    for (failed, window, gaps, lates) in cases {
        let mut keys: Vec<(&[u8], usize)> = vec![(b"\x1b[F", SETTLE)];
        keys.extend(gaps.iter().map(|&gap| (PAGE_UP, gap)));
        keys.push((b"", SETTLE));
        for late in lates {
            let case = Case {
                pages: 40,
                failed: failed.clone(),
                window,
                late: vec![late],
                keys: keys.clone(),
            };
            let seen = frames(&case);
            // The page after the failed ones, from its first row on, below
            // the line above it.
            let rows = document_rows(seen.after.last().unwrap());
            let page = failed.end() + 1;
            let last = rows.last().and_then(|row| marker(row));
            assert_eq!(last, Some((page, rows.len() - 2)), "late {late}: {rows:?}");
        }
    }
}

fn case(up: bool) -> impl Strategy<Value = Case> {
    let key = if up { PAGE_UP } else { PAGE_DOWN };
    let late = prop::collection::vec(0usize..=12, 1..=3);
    // Gaps both shorter and longer than a failure takes.
    let keys = prop::collection::vec(prop_oneof![1 => 1usize..=8, 2 => Just(SETTLE)], 1..=30);
    (1usize..=12, 1usize..=20, 8u16..=40, late, keys).prop_map(
        move |(from, long, window, late, gaps)| {
            // Forty pages; the failed ones begin among the first twelve, or
            // for paging up end among the last twelve.
            let pages = 40;
            let (from, to) = match up {
                true => (pages + 1 - from - long, pages + 1 - from),
                false => (from, from + long - 1),
            };
            let mut keys: Vec<(&[u8], usize)> = gaps.into_iter().map(|gap| (key, gap)).collect();
            keys.push((b"", SETTLE));
            if up {
                keys.insert(0, (b"\x1b[F", SETTLE));
            }
            Case {
                pages,
                failed: from..=to,
                window,
                late,
                keys,
            }
        },
    )
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    #[ignore = "make props runs it, which CI does once a month"]
    fn paging_down_through_failing_pages_skips_no_row_and_goes_no_way_back__monthly(case in case(false)) {
        let seen = frames(&case);
        prop_assert_eq!(missed(&seen, &case.failed), Vec::<(usize, usize)>::new());
        let back = backward(&seen.after, &case.failed, false);
        prop_assert_eq!(back, Vec::<[(usize, usize); 2]>::new());
    }

    #[test]
    #[ignore = "make props runs it, which CI does once a month"]
    fn paging_up_through_failing_pages_skips_no_row_and_goes_no_way_back__monthly(case in case(true)) {
        let mut seen = frames(&case);
        // From the end on: the way there is no page up.
        seen.after.remove(0);
        prop_assert_eq!(missed(&seen, &case.failed), Vec::<(usize, usize)>::new());
        let back = backward(&seen.after, &case.failed, true);
        prop_assert_eq!(back, Vec::<[(usize, usize); 2]>::new());
    }
}

//! The pages of a PDF are drawn as far as the view needs them: those in
//! view, the one below and the one above, as many as the picture budget
//! holds beside the shown ones, and none ahead once a page has ended in a
//! limit. The worker's handle is left out: a page's job is only noted when
//! it starts, and comes as the test says.

use std::cell::RefCell;
use std::rc::Rc;

use super::*;
use crate::images::{Job, Loads, Source};
use crate::load::testing::{Arrival, Expecting};
use crate::present::seen::Seen;
use crate::session::sidebar::Visibility;
use crate::typeset::images::{Images, Placeholder};
use crate::typeset::model::{Block, PdfPage};

/// The window of the PDF tests, in columns and rows, and its cells in pixels.
pub(super) const COLUMNS: u16 = 80;
pub(super) const ROWS: u16 = 24;
pub(super) const CELL: (u16, u16) = (10, 20);

/// The height in points of a page of 600 points wide, as A4's shape: in the
/// window above it is [`PAGE_ROWS`] rows, and a page takes as many lines of
/// the layout, no blank line lying between two pages ([`PAGE_LINES`]).
pub(super) const A4_HEIGHT: f32 = 849.0;
pub(super) const PAGE_ROWS: usize = 57;
pub(super) const PAGE_LINES: usize = PAGE_ROWS;

/// The capabilities of the window above: kitty, with cells of [`CELL`].
pub(super) fn caps() -> Capabilities {
    Capabilities {
        cell_pixels: Some(CELL),
        ..Capabilities::kitty(COLUMNS)
    }
}

/// `count` pages of 600 by 300 points: in a window of 80 columns they are
/// 800 by 400 pixels, as at their natural size, 20 rows of cells of 10 by 20, 1.28 MB each.
pub(super) fn pages(count: usize) -> Document {
    pages_tall(count, 300.0)
}

/// `count` pages of 600 points wide, 800 pixels at their natural size in
/// cells of [`CELL`], and `height` points high.
pub(super) fn pages_tall(count: usize, height: f32) -> Document {
    pages_sized(count, (600.0, height))
}

/// `count` pages of `points`, their width and height.
pub(super) fn pages_sized(count: usize, (wide, tall): (f32, f32)) -> Document {
    let page = |number| Block::PdfPage(PdfPage::new(number, wide, tall));
    Document::new((1..=count).map(page).collect())
}

/// The jobs of the pages of the document, as the frontend's planner makes
/// them, with no worker.
pub(super) fn planner<'a>() -> Planner<'a> {
    Box::new(|planned, _, _, room| {
        let documents: Vec<&Document> = match planned.content {
            Content::Document(document) => vec![document],
            Content::Files(files) => files.iter().map(|file| &*file.document).collect(),
        };
        (documents.iter().enumerate())
            .flat_map(|(file, document)| {
                document.blocks.iter().filter_map(move |block| match block {
                    Block::PdfPage(page) => Some((planned.first + file, page)),
                    _ => None,
                })
            })
            .map(|(document, page)| {
                let key = ImageKey::page(page, room);
                let ImageKey::Page { width, .. } = key else {
                    unreachable!("a page's key is a page's");
                };
                Job {
                    key: key.in_document(document),
                    ..Job::page(page.number, width, None)
                }
            })
            .collect()
    })
}

/// What a run of the pages did: the numbers of the pages whose loads
/// started, in the order they started.
struct Run {
    started: Vec<usize>,
}

/// The number of the page `key` is.
pub(super) fn number(key: &ImageKey) -> usize {
    match key {
        ImageKey::Page { number, .. } => *number,
        key => panic!("{key:?}"),
    }
}

/// Runs the pager on `count` pages in the window above, typing `keys`
/// after a frame each, and bringing each page that starts as `brings` says:
/// a picture of its size, or why not. With `budget` bytes of pictures to
/// keep, when it is given.
fn run(
    count: usize,
    keys: &[&[u8]],
    budget: Option<usize>,
    brings: impl Fn(usize) -> Result<Source, ImageError> + 'static,
) -> Run {
    run_of(pages(count), keys, budget, brings)
}

/// [`run`] on `document`.
fn run_of(
    document: Document,
    keys: &[&[u8]],
    budget: Option<usize>,
    brings: impl Fn(usize) -> Result<Source, ImageError> + 'static,
) -> Run {
    let started: Rc<RefCell<Vec<usize>>> = Rc::default();
    let running: Rc<RefCell<Vec<(usize, Arrival)>>> = Rc::default();
    let (record, bring) = (started.clone(), running.clone());
    drive(
        &document,
        keys,
        Some(budget.unwrap_or(256_000_000)),
        |terminal, runner| {
            let noted = runner.clone();
            terminal.hook = Some(Box::new(move |_| {
                for (key, arrival) in noted.0.borrow_mut().drain(..) {
                    record.borrow_mut().push(number(&key));
                    bring.borrow_mut().push((number(&key), arrival));
                }
                for (page, arrival) in bring.borrow_mut().drain(..) {
                    if !arrival.stopped() {
                        arrival.come(brings(page));
                    }
                }
            }));
        },
        || {},
    );
    let started = started.borrow().clone();
    Run { started }
}

/// The rig of the PDF tests: the pager on `document` in the window above,
/// reading `keys`, with the worker left out (`runner` notes the jobs that
/// start). `setup` readies the terminal, as with a hook or window sizes;
/// `budget` is the bytes of pictures to keep, the default when `None`;
/// `start` runs just before the first round, after the rig is built.
/// Gives what the frames showed.
pub(super) fn drive(
    document: &Document,
    keys: &[&[u8]],
    budget: Option<usize>,
    setup: impl FnOnce(&mut Fake, &Expecting),
    start: impl FnOnce(),
) -> Vec<Seen> {
    drive_inputs(document, keys, budget, setup, start).0
}

/// [`drive`], and the inputs the run ended with, which hold the images.
pub(super) fn drive_inputs(
    document: &Document,
    keys: &[&[u8]],
    budget: Option<usize>,
    setup: impl FnOnce(&mut Fake, &Expecting),
    start: impl FnOnce(),
) -> (Vec<Seen>, Inputs) {
    let window = (Inputs::new(caps()), (COLUMNS, ROWS));
    drive_window(document, window, keys, budget, setup, start)
}

/// [`drive_inputs`] on `inputs` in a window of `columns` and `rows`, which
/// their capabilities are of.
pub(super) fn drive_window(
    document: &Document,
    window: (Inputs, (u16, u16)),
    keys: &[&[u8]],
    budget: Option<usize>,
    setup: impl FnOnce(&mut Fake, &Expecting),
    start: impl FnOnce(),
) -> (Vec<Seen>, Inputs) {
    drive_files(document, None, window, keys, budget, setup, start)
}

/// [`drive_window`] with `files` that answer a reload.
pub(super) fn drive_files(
    document: &Document,
    files: Option<&mut dyn SourceFiles>,
    (inputs, (columns, rows)): (Inputs, (u16, u16)),
    keys: &[&[u8]],
    budget: Option<usize>,
    setup: impl FnOnce(&mut Fake, &Expecting),
    start: impl FnOnce(),
) -> (Vec<Seen>, Inputs) {
    let window = (inputs, (columns, rows));
    let (terminal, inputs) = drive_terminal(document, files, window, keys, budget, setup, start);
    (terminal.seen().to_vec(), inputs)
}

/// [`drive_files`], giving the terminal, with what was written to it.
pub(super) fn drive_terminal(
    document: &Document,
    files: Option<&mut dyn SourceFiles>,
    window: (Inputs, (u16, u16)),
    keys: &[&[u8]],
    budget: Option<usize>,
    setup: impl FnOnce(&mut Fake, &Expecting),
    start: impl FnOnce(),
) -> (Fake, Inputs) {
    let content = (Content::Document(document), None, Visibility::Auto);
    drive_content(content, files, window, keys, budget, setup, start)
}

/// [`drive_terminal`] on `content`, which the session of `named` shows, or
/// that of [`session_for`] when it is `None`, with the contents bar as
/// `bar` has it at the start.
pub(super) fn drive_content(
    content: (Content, Option<Session>, Visibility),
    files: Option<&mut dyn SourceFiles>,
    window: (Inputs, (u16, u16)),
    keys: &[&[u8]],
    budget: Option<usize>,
    setup: impl FnOnce(&mut Fake, &Expecting),
    start: impl FnOnce(),
) -> (Fake, Inputs) {
    drive_tuned(content, files, window, keys, budget, setup, start, |_| {})
}

/// [`drive_content`] with the pager's settings as `tune` leaves them.
#[expect(clippy::too_many_arguments)]
pub(super) fn drive_tuned(
    (content, named, bar): (Content, Option<Session>, Visibility),
    files: Option<&mut dyn SourceFiles>,
    (mut inputs, (columns, rows)): (Inputs, (u16, u16)),
    keys: &[&[u8]],
    budget: Option<usize>,
    setup: impl FnOnce(&mut Fake, &Expecting),
    start: impl FnOnce(),
    tune: impl FnOnce(&mut PagerSettings),
) -> (Fake, Inputs) {
    let runner = Expecting::default();
    let mut terminal = Fake::new(columns, rows, keys);
    setup(&mut terminal, &runner);
    let mut options = Options {
        planner: Some(planner()),
        files,
        ..Options::new(SearchCase::Smart)
    };
    options.pager.sidebar = bar;
    tune(&mut options.pager);
    if let Some(budget) = budget {
        options.image_budget = budget;
    }
    let mut loads = Loads::with(Box::new(runner));
    let session = named.unwrap_or_else(|| session_for(&options));
    let mut driver = Driver::new(
        content,
        None,
        session,
        &mut inputs,
        options,
        &mut loads,
        &mut terminal,
    );
    start();
    while driver.round().unwrap() {}
    drop(driver);
    loads.halt();
    (terminal, inputs)
}

/// A picture of a page of 800 by 400 pixels.
pub(super) fn picture(_: usize) -> Result<Source, ImageError> {
    Ok(Source::Raster((image::RgbaImage::new(800, 400)).into()))
}

#[test]
fn at_the_top_the_pages_in_view_and_the_next_are_drawn() {
    let run = run(10, &[b"q"], None, picture);
    // Pages 1 and 2 are in the window, and page 3 is the one below.
    let mut started = run.started.clone();
    started.sort_unstable();
    assert_eq!(started, [1, 2, 3], "{:?}", run.started);
}

#[test]
fn scrolling_a_page_at_a_time_draws_one_more_below_and_no_more() {
    // A page down twice, then quit: pages 3 and 4 are in view, 5 below.
    let run = run(10, &[b" ", b" ", b"q"], None, picture);
    let mut started = run.started.clone();
    started.sort_unstable();
    assert_eq!(started, [1, 2, 3, 4, 5], "{:?}", run.started);
}

#[test]
fn no_page_is_drawn_ahead_that_the_budget_cannot_hold_beside_the_shown() {
    // Two pages in view take 2.56 MB of 3 MB: a third does not fit.
    let run = run(10, &[b"q"], Some(3_000_000), picture);
    let mut started = run.started.clone();
    started.sort_unstable();
    assert_eq!(started, [1, 2], "{:?}", run.started);
}

#[test]
fn a_page_that_ends_in_a_limit_turns_the_drawing_ahead_off() {
    let limit = |page| match page {
        2 => Err(ImageError::PageLimit("too slow (CPU limit)".into())),
        _ => picture(page),
    };
    // Page 2 fails with the first look at the window, and a key that does
    // nothing gives the pager a round to take that in. A page down, pages
    // 3 and 4 are in view: 4 is drawn as it is in view, and 5, the page below,
    // is no longer drawn ahead.
    let run = run(10, &[b"x", PAGE_DOWN, b"q"], None, limit);
    let mut started = run.started.clone();
    started.sort_unstable();
    assert_eq!(started, [1, 2, 3, 4], "{:?}", run.started);
}

#[test]
fn scrolling_through_pages_taller_than_the_window_draws_the_next_ones() {
    // Pages of 800 by 1200 pixels in a window of 800 by 480 (24 rows less
    // the status line): a page takes more than two windows.
    let tall = |_| Ok(Source::Raster((image::RgbaImage::new(800, 1200)).into()));
    let keys: Vec<&[u8]> = vec![b" ", b" ", b" ", b" ", b" ", b" ", b"q"];
    let run = run_of(pages_tall(10, 900.0), &keys, None, tall);
    // Six page downs of 480 pixels end in page 3 (2400 to 3600 pixels), so
    // 4 is the one below; each starts once and none is drawn further ahead.
    let mut started = run.started.clone();
    started.sort_unstable();
    assert_eq!(started, [1, 2, 3, 4], "{:?}", run.started);
}

#[test]
#[ignore = "slow"]
fn the_budget_lets_go_of_old_widths_before_any_picture_of_the_new_one() {
    // Ten pages at 800 pixels fill most of 13 MB; `Z` and `End` then draw
    // the pages near the view at 720, far from the old ones, which no load
    // of the new width replaces.
    let mut keys: Vec<&[u8]> = vec![b"x"];
    for _ in 0..3 {
        keys.extend([PAGE_DOWN; 12]);
        keys.extend([PAGE_UP; 12]);
    }
    for key in [b"Z".as_slice(), b"\x1b[F", b"\x1b[H", b"\x1b[F"] {
        keys.push(key);
        keys.extend([b"".as_slice(); 10]);
    }
    keys.push(b"q");
    let (_, inputs) = drive_inputs(
        &pages(20),
        &keys,
        Some(13_000_000),
        |terminal, runner| {
            let noted = runner.clone();
            terminal.hook = Some(Box::new(move |_| {
                for (key, arrival) in noted.0.borrow_mut().drain(..) {
                    let ImageKey::Page { width, .. } = key else {
                        continue;
                    };
                    if !arrival.stopped() {
                        let picture = image::RgbaImage::new(width, width / 2);
                        arrival.come(Ok(Source::Raster(picture.into())));
                    }
                }
            }));
        },
        || {},
    );
    let held = |wanted: u32| {
        (inputs.images.iter())
            .filter(|(key, image)| {
                matches!(key, ImageKey::Page { width, .. } if *width == wanted) && image.is_ok()
            })
            .count()
    };
    let let_go = (1..=20)
        .map(|number| ImageKey::Page {
            document: 0,
            number,
            width: 720,
        })
        .filter(|key| inputs.images.is_evicted(key))
        .count();
    assert!(
        let_go == 0 || held(800) == 0,
        "{let_go} pictures at 720 pixels were let go of with {} at 800 held",
        held(800)
    );
    assert!(inputs.images.held_bytes() <= 13_000_000);
}

/// The stand-ins of pages in `images` that hold pixels the store does not,
/// which the budget does not count.
pub(super) fn uncounted_stand_ins(images: &Images) -> Vec<ImageKey> {
    let held: Vec<_> = (images.iter())
        .filter_map(|(_, image)| match image {
            Ok(Source::Raster(pixels)) => Some(pixels),
            _ => None,
        })
        .collect();
    (images.stand_ins())
        .filter(|key| match images.placeholder(key) {
            Some(Placeholder::Old(Source::Raster(old))) => !held
                .iter()
                .any(|pixels| std::sync::Arc::ptr_eq(pixels, old)),
            _ => false,
        })
        .cloned()
        .collect()
}

#[test]
fn an_old_width_that_the_budget_lets_go_of_is_held_by_no_stand_in() {
    // Twenty page downs draw pages at 800 pixels; `Z` gives each a stand-in
    // at 720 that holds the picture, and `End` and the page ups then draw
    // pages far from them until the budget lets the old ones go.
    let mut keys: Vec<&[u8]> = vec![b"x"];
    keys.extend([PAGE_DOWN; 20]);
    keys.extend([b"Z".as_slice(), b"\x1b[F"]);
    keys.extend([b"".as_slice(); 10]);
    keys.extend([PAGE_UP; 20]);
    keys.extend([b"".as_slice(); 10]);
    keys.push(b"q");
    let (_, inputs) = drive_inputs(
        &pages(100),
        &keys,
        Some(13_000_000),
        |terminal, runner| {
            let noted = runner.clone();
            terminal.hook = Some(Box::new(move |_| {
                for (key, arrival) in noted.0.borrow_mut().drain(..) {
                    let ImageKey::Page { width, .. } = key else {
                        continue;
                    };
                    if !arrival.stopped() {
                        let picture = image::RgbaImage::new(width, width / 2);
                        arrival.come(Ok(Source::Raster(picture.into())));
                    }
                }
            }));
        },
        || {},
    );
    let uncounted = uncounted_stand_ins(&inputs.images);
    assert!(
        uncounted.is_empty(),
        "{} stand-ins hold pixels the store does not: {uncounted:?}",
        uncounted.len()
    );
}

#[test]
fn a_page_in_view_keeps_its_stand_in_over_the_budget() {
    // The budget holds less than one page. After `Z`, page 2 comes at its new
    // width, which starts a round that lets go of what it can, and page 1,
    // in view above it, waits on: its old picture stays to stand in.
    let mut keys: Vec<&[u8]> = vec![b"x", b"Z"];
    keys.extend([b"".as_slice(); 12]);
    keys.push(b"q");
    let (_, inputs) = drive_inputs(
        &pages(10),
        &keys,
        Some(1_000_000),
        |terminal, runner| {
            let noted = runner.clone();
            terminal.hook = Some(Box::new(move |_| {
                for (key, arrival) in noted.0.borrow_mut().drain(..) {
                    let ImageKey::Page { number, width, .. } = key else {
                        continue;
                    };
                    if !arrival.stopped() && (width == 800 || number == 2) {
                        let picture = image::RgbaImage::new(width, width / 2);
                        arrival.come(Ok(Source::Raster(picture.into())));
                    }
                }
            }));
        },
        || {},
    );
    let first = ImageKey::Page {
        document: 0,
        number: 1,
        width: 720,
    };
    let stand = inputs.images.placeholder(&first);
    assert!(matches!(stand, Some(Placeholder::Old(_))), "{stand:?}");
    let second = ImageKey::Page {
        document: 0,
        number: 2,
        width: 720,
    };
    assert!(inputs.images.get(&second).is_some(), "page 2 came");
    assert!(inputs.images.held_bytes() > 1_000_000, "over the budget");
}

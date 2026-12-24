//! A PDF shown in the pager: its pages are blocks of a document, drawn by a
//! worker. The simulated worker opens the fixture of three pages
//! (`Sim::worker` says otherwise), so these tests stand on the fixture of
//! that size and on what the pager makes of it; the pages come as the
//! script says, and `tests/it/` draws them with the built program.

use std::time::Duration;

use super::{on_kitty, paged};
use crate::frontend::sim::Sim;
use crate::images::Source;
use crate::session::settings::InitialLoad;
use crate::typeset::caps::Capabilities;
use crate::typeset::images::ImageKey;
use crate::typeset::images::size::{PageRoom, page_fit};
use crate::typeset::model::PdfPage;
use crate::typeset::reading::DEFAULT_ZOOM;

/// The fixture of three pages: A4 portrait, A4 landscape and a tall one.
pub(super) const THREE_PAGES: &[u8] = include_bytes!("../../../tests/fixtures/pdf/three-pages.pdf");

/// The sizes of the fixture's pages, in points.
pub(super) const SIZES: [(f32, f32); 3] = [(595.0, 842.0), (842.0, 595.0), (300.0, 1200.0)];

/// A picture of a page of `points` as the worker draws it for a window of
/// `columns` columns of kitty: the size of the page's box, so that nothing
/// scales it.
pub(super) fn picture_in(points: (f32, f32), columns: u16) -> Source {
    let page = PdfPage::new(1, points.0, points.1);
    let size = page_fit(page.points(), PageRoom::of(&Capabilities::kitty(columns)))
        .unwrap()
        .size;
    let pixel = image::Rgba([0, 0, 255, 255]);
    Source::Raster((image::RgbaImage::from_pixel(size.width, size.height, pixel)).into())
}

/// [`picture_in`] for a window of 40 columns.
pub(super) fn picture(points: (f32, f32)) -> Source {
    picture_in(points, 40)
}

/// The width a page of `points` is drawn at in a window of `columns` columns
/// of kitty.
pub(super) fn drawn_width_in(points: (f32, f32), columns: u16) -> u32 {
    drawn_width_at(points, columns, DEFAULT_ZOOM)
}

/// [`drawn_width_in`] at `zoom` percent.
pub(super) fn drawn_width_at(points: (f32, f32), columns: u16, zoom: u16) -> u32 {
    let page = PdfPage::new(1, points.0, points.1);
    let room = PageRoom {
        zoom,
        ..PageRoom::of(&Capabilities::kitty(columns))
    };
    match ImageKey::page(&page, room) {
        ImageKey::Page { width, .. } => width,
        key => unreachable!("{key:?}"),
    }
}

/// The width a page of `points` is drawn at in a window of kitty 40 columns
/// wide.
pub(super) fn drawn_width(points: (f32, f32)) -> u32 {
    drawn_width_in(points, 40)
}

/// A window of 40 columns of kitty on the PDF, with no page drawn yet.
pub(super) fn opened() -> Sim {
    paged(on_kitty(40), InitialLoad::Wait).file_of("three-pages.pdf", THREE_PAGES)
}

/// `sim`, with each of the three pages coming as the picture of its box, when
/// it is asked for at the width of a window of `columns`: page `n` after
/// `after[n - 1]`. One more load of each, for a page asked for again.
pub(super) fn drawn_in(mut sim: Sim, columns: u16, after: [Duration; 3]) -> Sim {
    for (at, size) in SIZES.into_iter().enumerate() {
        let width = drawn_width_in(size, columns);
        sim = sim.loads_page(at + 1, width, after[at], Ok(picture_in(size, columns)));
    }
    sim
}

/// A window of 40 columns of kitty on the PDF, whose three pages come as
/// pictures as wide as they are asked at, after `after`.
pub(super) fn showing(after: Duration) -> Sim {
    drawn_in(opened(), 40, [after; 3])
}

#[test]
fn a_lone_pdf_is_laid_out_as_its_three_pages_and_each_is_drawn_when_it_comes() {
    let ran = showing(Duration::from_millis(100))
        .keys(1000, "q")
        .kiri(&["three-pages.pdf"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert_eq!(ran.err, "");
    // The portrait and the landscape page are in the window, the tall one
    // is below it; the pages in view are sent, the third is not.
    let sent = ran.out.matches("\x1b_Ga=T,").count();
    assert!(sent >= 2, "{sent} pictures sent");
}

#[test]
fn a_pdf_on_a_terminal_is_paged_on_auto_as_its_pages_are_taller_than_the_window() {
    let ran = showing(Duration::from_millis(100))
        .settings(|settings| settings.paging = crate::session::settings::Paging::Auto)
        .keys(1000, "q")
        .kiri(&["three-pages.pdf"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert_eq!(ran.err, "");
    assert!(ran.out.contains("\x1b_Ga=T,"), "{:?}", ran.out);
}

/// How many handles of workers the run of `sim` on the fixture started.
fn started_by(sim: crate::frontend::sim::Sim, args: &[&str]) -> usize {
    super::super::pdf::STARTED.with(crate::testing::Counter::reset);
    let _ = sim.kiri(args);
    super::super::pdf::STARTED.with(crate::testing::Counter::get)
}

#[test]
fn the_handle_of_a_worker_starts_only_for_a_pdf_that_is_shown() {
    let shown = showing(Duration::from_millis(100)).keys(1000, "q");
    assert_eq!(started_by(shown, &["three-pages.pdf"]), 1);
    let images_off = paged(on_kitty(40), InitialLoad::Wait)
        .settings(|settings| settings.images = crate::session::settings::ImageMode::Off)
        .file_of("three-pages.pdf", THREE_PAGES);
    assert_eq!(started_by(images_off, &["three-pages.pdf"]), 0);
    let piped = Sim::new(40, 5)
        .file_of("three-pages.pdf", THREE_PAGES)
        .file("a.md", "alpha\n")
        .piped();
    assert_eq!(started_by(piped, &["three-pages.pdf", "a.md"]), 0);
}

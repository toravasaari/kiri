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
use crate::typeset::images::size::PageRoom;
use crate::typeset::model::PdfPage;

/// The fixture of three pages: A4 portrait, A4 landscape and a tall one.
const THREE_PAGES: &[u8] = include_bytes!("../../../tests/fixtures/pdf/three-pages.pdf");

/// The width a page of `points` is drawn at in a window of kitty 40 columns
/// wide.
pub(super) fn drawn_width(points: (f32, f32)) -> u32 {
    let page = PdfPage::new(1, points.0, points.1);
    match ImageKey::page(&page, PageRoom::of(&Capabilities::kitty(40))) {
        ImageKey::Page { width, .. } => width,
        key => unreachable!("{key:?}"),
    }
}

/// A window of 40 columns of kitty on the PDF, whose three pages come as
/// pictures as wide as they are asked at, after `after`.
fn showing(after: Duration) -> crate::frontend::sim::Sim {
    let sizes = [(595.0, 842.0), (842.0, 595.0), (300.0, 1200.0)];
    let mut sim = paged(on_kitty(40), InitialLoad::Wait).file_of("three-pages.pdf", THREE_PAGES);
    for (at, size) in sizes.into_iter().enumerate() {
        let width = drawn_width(size);
        let pixel = image::Rgba([0, 0, 255, 255]);
        let picture = Source::Raster(image::RgbaImage::from_pixel(width, 8, pixel));
        sim = sim.loads_page(at + 1, width, after, Ok(picture));
    }
    sim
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
fn a_pdf_with_images_off_is_told_as_before_and_nothing_is_drawn() {
    let ran = paged(on_kitty(40), InitialLoad::Wait)
        .settings(|settings| settings.images = crate::session::settings::ImageMode::Off)
        .file_of("three-pages.pdf", THREE_PAGES)
        .kiri(&["three-pages.pdf"]);
    assert!(
        matches!(ran.result, Some(Err(crate::frontend::Failure::Told))),
        "{:?}",
        ran.result
    );
    assert_eq!(
        ran.err,
        "kiri: three-pages.pdf: PDF pages are not shown yet\n"
    );
    assert!(!ran.out.contains("\x1b_G"), "{:?}", ran.out);
}

#[test]
fn a_pdf_printed_and_not_paged_tells_that_its_pages_are_not_shown() {
    let ran = on_kitty(40)
        .settings(|settings| settings.paging = crate::session::settings::Paging::Never)
        .file_of("three-pages.pdf", THREE_PAGES)
        .kiri(&["three-pages.pdf"]);
    assert!(
        matches!(ran.result, Some(Err(crate::frontend::Failure::Told))),
        "{:?}",
        ran.result
    );
    assert_eq!(
        ran.err,
        "kiri: three-pages.pdf: PDF pages are not shown yet\n"
    );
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
    super::super::pdf::STARTED.with(|started| started.set(0));
    let _ = sim.kiri(args);
    super::super::pdf::STARTED.with(std::cell::Cell::get)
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

#[test]
fn a_document_of_pages_that_is_printed_is_told_and_the_run_goes_on() {
    use crate::typeset::model::{Block, Document, PdfPage};
    // As a short PDF would be under `paging = auto`: pages reach the print.
    let pages = Document::new(vec![Block::PdfPage(PdfPage::new(1, 595.0, 842.0))]);
    let ran = on_kitty(40)
        .settings(|settings| settings.paging = crate::session::settings::Paging::Never)
        .report_document(pages);
    assert!(
        matches!(ran.result, Some(Err(crate::frontend::Failure::Told))),
        "{:?}",
        ran.result
    );
    assert_eq!(
        ran.err,
        "kiri: kiri --report: PDF pages are not shown yet\n"
    );
    assert_eq!(ran.out, "");
}

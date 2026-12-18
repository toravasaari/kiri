//! A PDF read again: `r` ends the handle's worker and opens the file once
//! more through the handle, the pager goes on with the document it has until
//! the open answers, and then shows the pages of the new version. The fake
//! worker answers its first open as three pages and each later one as its
//! script says.

use std::time::Duration;

use super::pdf::drawn_width;
use super::{on_kitty, paged};
use crate::frontend::sim::{Sim, pages_answer};
use crate::images::{ImageError, Source};
use crate::session::settings::InitialLoad;
use crate::testing::Scratch;

const THREE_PAGES: &[u8] = include_bytes!("../../../tests/fixtures/pdf/three-pages.pdf");

/// The sizes of the first open: the pages of the fixture.
const FIRST: [(f32, f32); 3] = [(595.0, 842.0), (842.0, 595.0), (300.0, 1200.0)];

/// A fake worker whose first open answers `FIRST` and each later open
/// does `later`, a shell command that answers.
fn reopening(dir: &Scratch, later: &str) -> String {
    let counter = format!("{}/opens", dir.display());
    format!(
        "n=$(cat '{counter}' 2>/dev/null || echo 0); echo $((n + 1)) > '{counter}'; \
         if [ $n = 0 ]; then {first}; else {later}; fi; cat > /dev/null",
        first = pages_answer(&FIRST),
    )
}

/// The PDF on a window of 40 columns, which the first open's three pages
/// are drawn in, and which `r` reads again after the file was written.
fn shown_twice(worker: &str) -> Sim {
    let mut sim = paged(on_kitty(40), InitialLoad::Wait)
        .file_of("three-pages.pdf", THREE_PAGES)
        .worker(worker)
        .write(50, "three-pages.pdf", "%PDF-1.4 written again");
    for (at, size) in FIRST.into_iter().enumerate() {
        let width = drawn_width(size);
        let pixel = image::Rgba([0, 0, 255, 255]);
        let picture = Source::Raster(image::RgbaImage::from_pixel(width, 8, pixel));
        sim = sim.loads_page(at + 1, width, Duration::ZERO, Ok(picture));
    }
    sim
}

#[test]
fn a_pdf_read_again_shows_the_pages_of_the_new_version() {
    let dir = Scratch::new("pdf-reload");
    // The new version has one page, which fails to draw, so that the page's
    // place tells that it was asked for again and not kept from the old one.
    let worker = reopening(&dir, &pages_answer(&[(200.0, 20.0)]));
    let width = drawn_width((200.0, 20.0));
    let error = ImageError::Page("new version".into());
    let ran = shown_twice(&worker)
        .loads_page(1, width, Duration::ZERO, Err(error))
        .keys(100, "r")
        .keys(1000, "q")
        .kiri(&["three-pages.pdf"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    // The page that failed is told once the pager closes.
    assert_eq!(ran.err, "kiri: page 1: new version\n");
    let screens: Vec<String> = ran.shown().iter().map(|seen| seen.text()).collect();
    let last = screens.last().expect("a frame");
    assert!(last.contains("page 1: new version"), "{screens:?}");
    assert!(last.contains("reloaded"), "{screens:?}");
    // Only one page: the second of the old version is gone.
    assert!(!last.contains("page 2"), "{screens:?}");
}

#[test]
fn a_pdf_that_cannot_be_opened_when_read_again_keeps_the_pages_and_says_why() {
    let dir = Scratch::new("pdf-reload-failed");
    let later = "printf 'ERROR 18\\nthe PDF is damaged'";
    let ran = shown_twice(&reopening(&dir, later))
        .keys(100, "r")
        .keys(1000, "q")
        .kiri(&["three-pages.pdf"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let screens: Vec<String> = ran.shown().iter().map(|seen| seen.text()).collect();
    let last = screens.last().expect("a frame");
    assert!(last.contains("the PDF is damaged"), "{screens:?}");
    // The pictures of the old version are still there: three were sent, and
    // no page was asked for again.
    assert_eq!(ran.out.matches("\x1b_Ga=T,").count(), 2, "{:?}", ran.out);
}

#[test]
fn a_pdf_from_standard_input_has_nothing_to_reload() {
    let ran = paged(on_kitty(40), InitialLoad::Wait)
        .stdin_bytes(THREE_PAGES)
        .keys(100, "r")
        .keys(1000, "q")
        .kiri(&["-"])
        .quiet();
    let last = ran
        .shown()
        .last()
        .map(|seen| seen.text())
        .unwrap_or_default();
    assert!(last.contains("nothing to reload"), "{last}");
}

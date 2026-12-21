//! The open of a PDF: the frontend asks the worker for the document's pages
//! and waits for the answer before the pager opens, and tells why a PDF
//! cannot be opened or shown. The workers are fake (`Sim::worker`): the real
//! one is run by `tests/it/`.

use super::{on_kitty, paged};
use crate::frontend::Failure;
use crate::frontend::sim::Sim;
use crate::session::settings::InitialLoad;

/// The fixture of three pages, which the fake workers stand in for.
const THREE_PAGES: &[u8] = include_bytes!("../../../tests/fixtures/pdf/three-pages.pdf");

/// A script of a fake worker that answers any open with the error `line`.
fn refuses(line: &str) -> String {
    format!("printf 'ERROR {}\\n{line}'; cat > /dev/null", line.len())
}

/// The PDF on a kitty window of 40 columns, opened by `worker`.
fn opened_by(worker: &str) -> Sim {
    paged(on_kitty(40), InitialLoad::Wait)
        .file_of("three-pages.pdf", THREE_PAGES)
        .worker(worker)
}

#[test]
fn an_encrypted_pdf_is_told_and_nothing_is_drawn() {
    let ran = opened_by(&refuses("the PDF is encrypted")).kiri(&["three-pages.pdf"]);
    assert_eq!(ran.err, "kiri: three-pages.pdf: the PDF is encrypted\n");
    assert!(
        matches!(ran.result, Some(Err(Failure::Told))),
        "{:?}",
        ran.result
    );
    assert!(!ran.out.contains("\x1b_G"), "{:?}", ran.out);
}

#[test]
fn a_damaged_pdf_is_told_in_the_workers_words() {
    let ran = opened_by(&refuses("the PDF is damaged")).kiri(&["three-pages.pdf"]);
    assert_eq!(ran.err, "kiri: three-pages.pdf: the PDF is damaged\n");
    assert!(matches!(ran.result, Some(Err(Failure::Told))));
}

#[test]
fn a_pdf_with_no_pages_is_told() {
    let ran = opened_by("printf 'PAGES 0 0\\n'; cat > /dev/null").kiri(&["three-pages.pdf"]);
    assert_eq!(ran.err, "kiri: three-pages.pdf: the PDF has no pages\n");
    assert!(matches!(ran.result, Some(Err(Failure::Told))));
}

#[test]
fn a_pdf_of_many_pages_shows_them_all_and_warns_of_nothing() {
    let pages = 20_000;
    let worker = format!(
        "printf 'PAGES {} {pages}\\n'; yes '200 20' | head -n {pages}; cat > /dev/null",
        pages * "200 20\n".len(),
    );
    let ran = opened_by(&worker)
        .keys(1000, "G")
        .keys(2000, "q")
        .kiri(&["three-pages.pdf"]);
    let result = format!("{:?} {}", ran.result, ran.err);
    assert!(matches!(ran.result, Some(Ok(()))), "{result}");
    let last = ran.shown().last().map(|seen| seen.text());
    let last = last.unwrap_or_default();
    assert!(!last.contains('⚠'), "{last}");
    // `G` goes to the end: the last of the 20 000 pages is there.
    assert!(last.contains("p20000 r0"), "{last}");
    assert!(!last.contains("p20001"), "{last}");
}

#[test]
fn a_worker_claiming_more_pages_than_the_ceiling_is_told() {
    let ran =
        opened_by("printf 'PAGES 0 1000000000\\n'; cat > /dev/null").kiri(&["three-pages.pdf"]);
    assert_eq!(
        ran.err,
        "kiri: three-pages.pdf: the worker broke the protocol: \
         an open claiming 1000000000 pages, more than 100000\n"
    );
    assert!(matches!(ran.result, Some(Err(Failure::Told))));
}

#[test]
fn a_worker_that_ends_without_answering_is_told() {
    let ran = opened_by("exit 3").kiri(&["three-pages.pdf"]);
    assert_eq!(
        ran.err,
        "kiri: three-pages.pdf: the worker ended with status 3\n"
    );
}

#[test]
fn an_open_that_passes_its_time_is_told_as_too_slow() {
    let ran = opened_by("sleep 20")
        .opens_within(std::time::Duration::from_millis(300))
        .kiri(&["three-pages.pdf"]);
    assert_eq!(
        ran.err,
        "kiri: three-pages.pdf: the PDF is too slow to open\n"
    );
}

#[test]
fn a_slow_open_tells_that_it_waits_and_a_quick_one_says_nothing() {
    let pictured = |worker: String| {
        let sim = opened_by(&worker).stderr_terminal();
        let sim = (0..3).fold(sim, |sim, at| {
            let width =
                super::pdf::drawn_width([(595.0, 842.0), (842.0, 595.0), (300.0, 1200.0)][at]);
            let pixel = image::Rgba([0, 0, 255, 255]);
            let picture = crate::images::Source::Raster(
                (image::RgbaImage::from_pixel(width, 8, pixel)).into(),
            );
            sim.loads_page(at + 1, width, std::time::Duration::ZERO, Ok(picture))
        });
        sim.keys(1000, "q").kiri(&["three-pages.pdf"])
    };
    let slow = pictured(format!("sleep 1; {}", crate::frontend::sim::three_pages()));
    assert!(matches!(slow.result, Some(Ok(()))), "{:?}", slow.result);
    assert!(
        slow.err.contains("kiri: opening the PDF…"),
        "{:?}",
        slow.err
    );
    assert!(slow.err.ends_with("\r\x1b[2K"), "wiped: {:?}", slow.err);
    let quick = pictured(crate::frontend::sim::three_pages());
    assert_eq!(quick.err, "");
}

#[test]
fn the_pages_are_those_the_worker_opened_and_not_a_fixed_three() {
    // Five pages as wide as the window and a few rows tall, which all fit in
    // it: the fixture has three, and its first is as tall as the window.
    let sizes = [(200.0, 20.0); 5];
    let mut sim = opened_by(&crate::frontend::sim::opening(&sizes));
    for at in 1..=5 {
        let width = super::pdf::drawn_width(sizes[0]);
        let pixel = image::Rgba([0, 0, 255, 255]);
        let picture =
            crate::images::Source::Raster((image::RgbaImage::from_pixel(width, 8, pixel)).into());
        sim = sim.loads_page(
            at,
            width,
            std::time::Duration::from_millis(100),
            Ok(picture),
        );
    }
    let ran = sim.keys(1000, "q").kiri(&["three-pages.pdf"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert_eq!(ran.err, "");
    assert_eq!(ran.out.matches("\x1b_Ga=T,").count(), 5, "{:?}", ran.out);
}

/// Run on its own by [`ctrl_c_while_the_open_waits_ends_kiri`]: SIGINT
/// arrives once the wait for the open has caught the signals, while the
/// worker has not answered.
#[test]
#[ignore = "run in a process of its own"]
fn sigint_while_the_open_waits() {
    use crate::frontend::sim::Raise;
    let started = std::time::Instant::now();
    let ran = (opened_by("sleep 20").raising(signal_hook::consts::SIGINT, Raise::Caught))
        .kiri(&["three-pages.pdf"]);
    assert!(
        matches!(ran.result, Some(Err(Failure::Signal(2)))),
        "{:?}",
        ran.result
    );
    // It did not wait for the worker, and the pager never opened.
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    assert!(!ran.out.contains("\x1b[?2026h"), "{:?}", ran.out);
}

#[test]
fn ctrl_c_while_the_open_waits_ends_kiri() {
    super::wait::passes_alone_in("pdf_open", "sigint_while_the_open_waits");
}

#[test]
fn a_page_that_fails_shows_why_in_its_place() {
    use crate::images::ImageError;
    use crate::load::worker::failure::Failure as Why;
    // One page of each reason, each a few rows tall so that all show.
    let reasons = [
        Why::Cpu,
        Why::Heap,
        Why::Changed,
        Why::Undrawn("no box".into()),
    ];
    let sizes = [(200.0, 20.0); 4];
    let mut sim = opened_by(&crate::frontend::sim::opening(&sizes));
    for (at, why) in reasons.iter().enumerate() {
        let width = super::pdf::drawn_width(sizes[0]);
        let error = ImageError::Page(why.to_string());
        sim = sim.loads_page(at + 1, width, std::time::Duration::ZERO, Err(error));
    }
    let ran = sim.keys(1000, "q").kiri(&["three-pages.pdf"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let seen = ran.texts().join("\n");
    for told in [
        "page 1: too slow (CPU limit)",
        "page 2: too big (memory limit)",
        "page 3: the file changed, reload",
        "page 4: could not be drawn: no box",
    ] {
        assert!(seen.contains(told), "{told:?} in {seen}");
    }
}

/// Asserts that kiri told that the PDF is not shown, with `why`, and failed,
/// and drew no page.
#[track_caller]
fn told_not_shown(ran: &crate::frontend::sim::Ran, why: &str) {
    assert_eq!(ran.err, format!("kiri: three-pages.pdf: {why}\n"));
    assert!(
        matches!(ran.result, Some(Err(Failure::Told))),
        "{:?}",
        ran.result
    );
    assert!(!ran.out.contains("\x1b_G"), "{:?}", ran.out);
}

#[test]
fn a_pdf_piped_to_a_program_is_told_to_need_a_terminal() {
    let ran = Sim::new(40, 5)
        .file_of("three-pages.pdf", THREE_PAGES)
        .piped()
        .kiri(&["three-pages.pdf"]);
    told_not_shown(&ran, "PDF pages can be shown only on a terminal");
}

#[test]
fn a_pdf_on_a_terminal_that_draws_no_pictures_is_told_so() {
    let ran = Sim::new(40, 10)
        .settings(|settings| settings.paging = crate::session::settings::Paging::Always)
        .file_of("three-pages.pdf", THREE_PAGES)
        .kiri(&["three-pages.pdf"]);
    told_not_shown(&ran, "PDF pages need a terminal that draws pictures");
}

#[test]
fn a_pdf_with_images_off_is_told_so() {
    let ran = paged(on_kitty(40), InitialLoad::Wait)
        .settings(|settings| settings.images = crate::session::settings::ImageMode::Off)
        .file_of("three-pages.pdf", THREE_PAGES)
        .kiri(&["three-pages.pdf"]);
    told_not_shown(&ran, "PDF pages are pictures, and images are off");
}

#[test]
fn a_pdf_with_paging_off_is_told_to_need_the_pager() {
    let ran = on_kitty(40)
        .settings(|settings| settings.paging = crate::session::settings::Paging::Never)
        .file_of("three-pages.pdf", THREE_PAGES)
        .kiri(&["three-pages.pdf"]);
    told_not_shown(&ran, "PDF pages need the pager, and paging is off");
}

#[test]
fn a_pdf_among_several_files_is_told_in_its_place_and_the_others_are_shown() {
    let ran = paged(on_kitty(20), InitialLoad::Wait)
        .file_of("three-pages.pdf", THREE_PAGES)
        .file("a.md", "alpha\n")
        .keys(1000, "q")
        .kiri(&["three-pages.pdf", "a.md"]);
    assert_eq!(
        ran.err,
        "kiri: three-pages.pdf: a PDF is shown on its own, not among other files\n"
    );
    assert!(
        matches!(ran.result, Some(Err(Failure::Told))),
        "{:?}",
        ran.result
    );
    assert!(
        ran.texts().iter().any(|text| text.contains("alpha")),
        "{:?}",
        ran.texts()
    );
    assert!(!ran.out.contains("\x1b_G"), "{:?}", ran.out);
}

#[test]
fn a_pdf_that_is_printed_after_all_is_told_to_need_the_pager() {
    use crate::typeset::model::{Block, Document, PdfPage};
    // As a short PDF would be under `paging = auto`: its pages reach the
    // print, which draws no page.
    let pages = Document::new(vec![Block::PdfPage(PdfPage::new(1, 595.0, 842.0))]);
    let ran = on_kitty(40)
        .settings(|settings| settings.paging = crate::session::settings::Paging::Never)
        .report_document(pages);
    assert_eq!(
        ran.err,
        "kiri: kiri --report: PDF pages need the pager, which does not open for a document that fits the window: use --paging always\n"
    );
    assert!(
        matches!(ran.result, Some(Err(Failure::Told))),
        "{:?}",
        ran.result
    );
    assert_eq!(ran.out, "");
}

#[test]
fn an_open_whose_worker_broke_the_protocol_says_so() {
    use crate::frontend::pdf::open_failure;
    use crate::load::worker::failure::Failure as WorkerFailure;
    assert_eq!(
        open_failure(&WorkerFailure::Protocol(
            "a page 2 pixels wide, asked 1".into()
        )),
        "the worker broke the protocol: a page 2 pixels wide, asked 1"
    );
}

#[test]
fn an_open_whose_worker_was_killed_is_told_in_the_bare_words() {
    use crate::frontend::pdf::open_failure;
    use crate::load::worker::failure::Failure as WorkerFailure;
    assert_eq!(
        open_failure(&WorkerFailure::Killed(9)),
        "the worker ended by signal 9"
    );
}

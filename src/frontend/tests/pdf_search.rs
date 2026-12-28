//! The search of a PDF in the pager: the texts of the pages come from the
//! worker while the reader reads, and the search goes on as they come. The fake
//! worker gives one page to a request.

use super::paged;
use crate::frontend::sim::{NO_OUTLINE, Ran, Sim, pages_answer, requests_and_texts, text_by_page};
use crate::session::settings::InitialLoad;
use crate::testing::Scratch;
use crate::typeset::caps::Capabilities;
use crate::typeset::images::page_text::PageText;
use crate::typeset::images::page_text::testing::page_of;

const THREE_PAGES: &[u8] = include_bytes!("../../../tests/fixtures/pdf/three-pages.pdf");

const SIZES: [(f32, f32); 3] = [(595.0, 842.0), (595.0, 842.0), (595.0, 842.0)];

/// The PDF in the pager, with `texts` for the texts of its pages.
fn shown(texts: &[Option<PageText>]) -> Sim {
    let requests = requests_and_texts(NO_OUTLINE, ":", &text_by_page(texts));
    let sim = Sim::new(80, 20).caps(Capabilities::kitty(80));
    paged(sim, InitialLoad::Background)
        .file_of("three-pages.pdf", THREE_PAGES)
        .worker(&format!("{}; {requests}", pages_answer(&SIZES)))
}

fn run(sim: Sim) -> Ran {
    let ran = sim.kiri(&["three-pages.pdf"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    ran
}

/// The status line of the last frame.
fn status(ran: &Ran) -> String {
    let text = ran.shown().last().unwrap().text();
    text.lines()
        .last()
        .unwrap_or_default()
        .trim_end()
        .to_owned()
}

/// A page with nothing to find, and two with one match each.
fn needles() -> Vec<Option<PageText>> {
    vec![
        Some(page_of(&[("the first page", 30)])),
        Some(page_of(&[("a needle", 300)])),
        Some(page_of(&[("text", 30), ("needles", 500)])),
    ]
}

#[test]
fn a_search_goes_to_the_first_match_and_n_to_the_next() {
    let ran = run(shown(&needles()).keys(300, "/needle\r").keys(2000, "q"));
    let line = status(&ran);
    assert!(
        line.contains("/needle 1/2 ") && line.contains("2/3"),
        "{line}"
    );
    let ran = run(shown(&needles())
        .keys(300, "/needle\r")
        .keys(1500, "n")
        .keys(2000, "q"));
    let line = status(&ran);
    assert!(
        line.contains("/needle 2/2 ") && line.contains("3/3"),
        "{line}"
    );
}

#[test]
fn a_page_whose_text_cannot_be_read_is_told_and_the_others_are_searched() {
    let mut texts = needles();
    texts[1] = None;
    let ran = run(shown(&texts).keys(300, "/needle\r").keys(1500, "q"));
    let line = status(&ran);
    assert!(line.contains("some pages could not be read"), "{line}");
    let ran = run(shown(&texts)
        .keys(300, "/needle\r")
        .keys(1500, "n")
        .keys(2000, "q"));
    let line = status(&ran);
    assert!(line.contains("/needle 1/1 "), "{line}");
}

#[test]
fn a_worker_that_gives_no_texts_ends_the_search_with_why() {
    let requests = requests_and_texts(NO_OUTLINE, ":", "printf 'ERROR 6\\nbroken'");
    let sim = Sim::new(80, 20).caps(Capabilities::kitty(80));
    let sim = paged(sim, InitialLoad::Background)
        .file_of("three-pages.pdf", THREE_PAGES)
        .worker(&format!("{}; {requests}", pages_answer(&SIZES)));
    let ran = run(sim.keys(300, "/needle\r").keys(3000, "q"));
    let line = status(&ran);
    assert!(line.contains("some pages could not be read: "), "{line}");
}

#[test]
fn a_pdf_read_again_is_searched_anew_and_the_view_stays() {
    let dir = Scratch::new("pdf-search");
    let again = dir.join("again");
    let new = [
        Some(page_of(&[("needle needle", 30)])),
        Some(page_of(&[("no more", 30)])),
        Some(page_of(&[("needles", 500)])),
    ];
    // The worker of the first open notes that it was there.
    let texts =
        |texts: &[Option<PageText>]| requests_and_texts(NO_OUTLINE, ":", &text_by_page(texts));
    let worker = format!(
        "{}; if [ -e {again} ]; then {}; else touch {again}; {}; fi",
        pages_answer(&SIZES),
        texts(&new),
        texts(&needles()),
        again = again.display(),
    );
    let sim = || {
        let sim = Sim::new(80, 20).caps(Capabilities::kitty(80));
        paged(sim, InitialLoad::Background)
            .file_of("three-pages.pdf", THREE_PAGES)
            .worker(&worker)
            .keys(300, "/needle\r")
            .keys(2000, "r")
    };
    // A line down takes away the message that covers the count.
    let line = status(&run(sim().keys(6000, "j").keys(7000, "q")));
    assert!(
        line.contains("/needle –/3 ") && line.contains("2/3"),
        "{line}"
    );
    std::fs::remove_file(&again).unwrap();
    // The texts are those of the new version.
    let line = status(&run(sim().keys(6000, "n").keys(7000, "q")));
    assert!(
        line.contains("/needle 3/3 ") && line.contains("3/3"),
        "{line}"
    );
}

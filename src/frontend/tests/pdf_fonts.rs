//! The warning line of a PDF whose pages lack a font: the fake worker notes
//! the regions before each page, and the pager tells each once, also after
//! the document is read again.

use super::pdf::THREE_PAGES;
use super::{last_frame, paged};
use crate::frontend::pdf::missing_fonts;
use crate::frontend::sim::{Sim, by_page, drawing};
use crate::load::jobs::Job;
use crate::load::worker::handle::Rules;
use crate::load::worker::limits::Limits;
use crate::load::worker::protocol::Source;
use crate::load::worker::share::Share;
use crate::load::worker::workers::PdfWorkers;
use crate::session::settings::InitialLoad;
use crate::testing::Scratch;
use crate::typeset::caps::Capabilities;
use crate::typeset::diagnostic::Diagnostic;
use crate::typeset::fonts::Region;

/// Three pages small enough that all are drawn at once.
const SIZES: [(f32, f32); 3] = [(600.0, 60.0); 3];

const JAPANESE: &str = "Japanese text is left out: no Japanese font is installed";

/// A fake worker that draws each page after the line `notes` gives it, the
/// first time, and after those of `again` when it is started anew.
fn noting(dir: &Scratch, notes: [&str; 3], again: [&str; 3]) -> String {
    let counter = format!("{}/runs", dir.display());
    let note = format!(
        "if [ $n = 0 ]; then {}; else {}; fi",
        by_page(notes),
        by_page(again)
    );
    format!(
        "n=$(cat '{counter}' 2>/dev/null || echo 0); echo $((n + 1)) > '{counter}'\n{}",
        drawing(&SIZES, &note)
    )
}

/// The PDF in the pager, in a window of 100 columns, its pages from `worker`.
fn shown(worker: &str) -> Sim {
    let sim = Sim::new(100, 20).caps(Capabilities::kitty(100));
    paged(sim, InitialLoad::Wait)
        .file_of("three-pages.pdf", THREE_PAGES)
        .worker(worker)
        .pages_from_the_worker()
}

/// The text of the last frame of `sim` once it has run.
fn last_screen(sim: Sim) -> String {
    last_frame(sim, "three-pages.pdf").0
}

#[test]
fn a_page_that_lacks_a_font_is_told_on_the_warning_line() {
    let dir = Scratch::new("pdf-fonts");
    let japan = r"NOTE 0 Japan1\n";
    let worker = noting(&dir, [japan, japan, ""], ["", "", ""]);
    let screen = last_screen(shown(&worker).keys(100, "q"));
    assert!(screen.contains(JAPANESE), "{screen}");
    // Once, though two pages lack it.
    assert!(!screen.contains("more warning"), "{screen}");
}

#[test]
fn two_regions_are_two_warnings() {
    let dir = Scratch::new("pdf-fonts-two");
    let worker = noting(
        &dir,
        [r"NOTE 0 Japan1\n", r"NOTE 0 Korea1\n", ""],
        ["", "", ""],
    );
    let screen = last_screen(shown(&worker).keys(100, "q"));
    assert!(screen.contains("and 1 more warning"), "{screen}");
}

#[test]
fn a_pdf_that_lacks_no_font_has_no_warning() {
    let dir = Scratch::new("pdf-fonts-none");
    let worker = noting(&dir, ["", "", ""], ["", "", ""]);
    let screen = last_screen(shown(&worker).keys(100, "q"));
    assert!(!screen.contains('\u{26a0}'), "{screen}");
}

#[test]
fn a_reread_tells_the_region_again_if_it_is_still_lacking() {
    let dir = Scratch::new("pdf-fonts-again");
    let japan = [r"NOTE 0 Japan1\n", "", ""];
    let sim = shown(&noting(&dir, japan, japan))
        .write(50, "three-pages.pdf", "%PDF-1.4 written again")
        .keys(100, "r")
        .keys(1000, "q");
    let screen = last_screen(sim);
    assert!(screen.contains("reloaded"), "{screen}");
    assert!(screen.contains(JAPANESE), "{screen}");
}

#[test]
fn a_reread_to_a_file_that_lacks_no_font_takes_the_warning_away() {
    let dir = Scratch::new("pdf-fonts-gone");
    let sim = shown(&noting(&dir, [r"NOTE 0 Japan1\n", "", ""], ["", "", ""]))
        .write(50, "three-pages.pdf", "%PDF-1.4 written again")
        .keys(100, "r")
        .keys(1000, "q");
    let screen = last_screen(sim);
    assert!(screen.contains("reloaded"), "{screen}");
    assert!(!screen.contains('\u{26a0}'), "{screen}");
}

#[test]
fn among_several_files_the_warning_names_the_pdf() {
    let rules = Rules::of(Limits {
        cpu: 1,
        heap: 1 << 30,
    });
    let script = drawing(&SIZES, r"printf 'NOTE 0 Japan1\n'");
    let worker = Share::fake(Source::Path("b.pdf".into()), &script, rules).expect("a handle");
    let job = Job::page(1, 8, Some(worker.clone()));
    assert!(job.drawn_by_its_worker().is_ok());
    let workers = PdfWorkers::one(2, worker);
    let name_of = |number| (number == 2).then(|| "b.pdf".to_owned());
    let warning = Diagnostic::missing_font(Region::Japan);
    assert_eq!(
        missing_fonts(&workers, name_of),
        [warning.clone().in_file("b.pdf")]
    );
    assert_eq!(missing_fonts(&workers, |_| None), [warning]);
}

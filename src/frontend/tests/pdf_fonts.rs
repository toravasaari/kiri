//! The warning line of a PDF whose pages lack a font: the fake worker notes
//! the regions before each page, and the pager tells each once, also after
//! the document is read again.

use super::paged;
use crate::frontend::sim::{Sim, pages_answer};
use crate::session::settings::InitialLoad;
use crate::testing::Scratch;
use crate::typeset::caps::Capabilities;

const THREE_PAGES: &[u8] = include_bytes!("../../../tests/fixtures/pdf/three-pages.pdf");

/// Three pages small enough that all are drawn at once.
const SIZES: [(f32, f32); 3] = [(600.0, 60.0); 3];

const JAPANESE: &str = "Japanese text is left out: no Japanese font is installed";

/// A fake worker that draws each page after the line `notes` gives it, the
/// first time, and after those of `again` when it is started anew.
fn noting(dir: &Scratch, notes: [&str; 3], again: [&str; 3]) -> String {
    let counter = format!("{}/runs", dir.display());
    let cases = |[first, second, third]: [&str; 3]| {
        format!(
            "case $number in 1) printf '{first}';; 2) printf '{second}';; 3) printf '{third}';; esac"
        )
    };
    format!(
        r#"n=$(cat '{counter}' 2>/dev/null || echo 0); echo $((n + 1)) > '{counter}'
           {open}
           while read -r request number width; do
             case $request in
               open) dd bs=1 count=$width of=/dev/null 2>/dev/null ;;
               page)
                 if [ $n = 0 ]; then {first}; else {later}; fi
                 bytes=$((4*width))
                 printf 'RGBA %d %d 1\n' $bytes $width
                 head -c $bytes /dev/zero ;;
             esac
           done"#,
        open = pages_answer(&SIZES),
        first = cases(notes),
        later = cases(again),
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
fn last_frame(sim: Sim) -> String {
    let ran = sim.kiri(&["three-pages.pdf"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    ran.shown().last().expect("a frame").text()
}

#[test]
fn a_page_that_lacks_a_font_is_told_on_the_warning_line() {
    let dir = Scratch::new("pdf-fonts");
    let japan = r"NOTE 0 Japan1\n";
    let worker = noting(&dir, [japan, japan, ""], ["", "", ""]);
    let screen = last_frame(shown(&worker).keys(100, "q"));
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
    let screen = last_frame(shown(&worker).keys(100, "q"));
    assert!(screen.contains("and 1 more warning"), "{screen}");
}

#[test]
fn a_pdf_that_lacks_no_font_has_no_warning() {
    let dir = Scratch::new("pdf-fonts-none");
    let worker = noting(&dir, ["", "", ""], ["", "", ""]);
    let screen = last_frame(shown(&worker).keys(100, "q"));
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
    let screen = last_frame(sim);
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
    let screen = last_frame(sim);
    assert!(screen.contains("reloaded"), "{screen}");
    assert!(!screen.contains('\u{26a0}'), "{screen}");
}

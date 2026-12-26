//! The outline of a PDF in the contents bar: the first slice of it is read
//! before the first view, and with the pages when the PDF is read again. The
//! fake worker answers as its script says, on the clock of the machine.

use super::{on_kitty, paged};
use crate::frontend::sim::{Ran, Sim, opening, outline_answer, pages_answer, requests};
use crate::present::seen::Seen;
use crate::session::settings::{InitialLoad, Paging};
use crate::testing::Scratch;
use crate::typeset::caps::Capabilities;

const THREE_PAGES: &[u8] = include_bytes!("../../../tests/fixtures/pdf/three-pages.pdf");

const SIZES: [(f32, f32); 3] = [(595.0, 842.0), (842.0, 595.0), (300.0, 1200.0)];

/// An outline of two groups, the second one closed.
const ENTRIES: [&str; 5] = [
    "1 open 1 Alpha",
    "2 open 2 Beta",
    "1 folded 3 Gamma",
    "2 open 3 Delta",
    "1 open - Epsilon",
];

/// A worker of three pages that does `outline` for a slice, and notes in
/// the file `log` of `dir` what it is asked for.
fn worker(dir: &Scratch, outline: &str) -> String {
    let log = dir.join("log");
    let noted =
        |what: &str, does: &str| format!("echo {what} $number >> {}; {does}", log.display());
    // A page is one black row, which its rows are filled with.
    let page =
        r"bytes=$((4*width)); printf 'RGBA %d %d 1\n' $bytes $width; head -c $bytes /dev/zero";
    let requests = requests(&noted("outline", outline), &noted("page", page));
    format!("{}; {requests}", pages_answer(&SIZES))
}

/// The PDF in the pager in a window of `columns`, its workers doing `worker`.
fn shown(columns: u16, worker: &str) -> Sim {
    let sim = Sim::new(columns, 20).caps(Capabilities::kitty(columns));
    paged(sim, InitialLoad::Background)
        .file_of("three-pages.pdf", THREE_PAGES)
        .worker(worker)
}

fn run(sim: Sim) -> Ran {
    let ran = sim.kiri(&["three-pages.pdf"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    ran
}

/// The rows of the bar of `seen` that hold something, without the edge
/// cell; none when there is no bar.
fn bar(seen: &Seen) -> Vec<String> {
    let rows = seen.rows.iter().take(19);
    rows.map(|row| {
        row.cells
            .iter()
            .take(29)
            .skip(1)
            .map(|cell| cell.text.as_str())
            .collect()
    })
    .map(|row: String| row.trim_end().to_owned())
    .filter(|row| !row.trim().is_empty())
    .collect()
}

const FOLDED: [&str; 4] = ["▾ Alpha", "    Beta", "▸ Gamma", "  Epsilon"];

#[test]
fn the_first_view_has_the_outline_in_the_bar_with_a_closed_group_folded() {
    let dir = Scratch::new("pdf-outline");
    let ran = run(shown(120, &worker(&dir, &outline_answer(&ENTRIES, "whole"))).keys(300, "q"));
    for seen in ran.shown() {
        assert_eq!(bar(seen), FOLDED);
    }
    assert!(
        std::fs::read_to_string(dir.join("log"))
            .unwrap()
            .starts_with("outline 0\n")
    );
}

#[test]
fn a_window_too_narrow_for_the_bar_shows_none_until_t() {
    let dir = Scratch::new("pdf-outline");
    let worker = worker(&dir, &outline_answer(&ENTRIES, "whole"));
    let ran = run(shown(90, &worker).keys(300, "t").keys(600, "q"));
    let shown = ran.shown();
    assert!(!shown[0].text().contains("Alpha"), "{}", shown[0].text());
    assert_eq!(bar(shown.last().unwrap()), FOLDED);
}

#[test]
fn a_pdf_without_an_outline_has_no_bar_and_t_says_so() {
    let ran = run(shown(120, &opening(&SIZES)).keys(300, "t").keys(600, "q"));
    let last = ran.shown().last().unwrap().text();
    assert!(last.contains("no headings to list"), "{last}");
}

#[test]
fn an_outline_that_comes_late_does_not_open_the_bar() {
    let dir = Scratch::new("pdf-outline");
    let late = format!("sleep 0.6; {}", outline_answer(&ENTRIES, "whole"));
    let ran = run(shown(120, &worker(&dir, &late)).keys(1500, "q"));
    for seen in ran.shown() {
        assert!(!seen.text().contains("Alpha"), "{}", seen.text());
    }
}

#[test]
fn printed_pages_and_a_pipe_ask_for_no_outline() {
    for (paging, rows) in [(Paging::Never, 20), (Paging::Auto, 400)] {
        let dir = Scratch::new("pdf-outline");
        let sim = on_kitty(rows)
            .settings(move |settings| settings.paging = paging)
            .file_of("three-pages.pdf", THREE_PAGES)
            .worker(&worker(&dir, &outline_answer(&ENTRIES, "whole")))
            .pages_from_the_worker();
        run(sim);
        let log = std::fs::read_to_string(dir.join("log")).unwrap();
        assert!(!log.contains("outline"), "{log}");
    }
    // A pipe opens no PDF at all.
    let dir = Scratch::new("pdf-outline");
    let worker = worker(&dir, &outline_answer(&ENTRIES, "whole"));
    let sim = on_kitty(20).file_of("three-pages.pdf", THREE_PAGES);
    let _ = sim.worker(&worker).piped().kiri(&["three-pages.pdf"]);
    assert!(!dir.join("log").exists());
}

#[test]
fn a_pdf_read_again_brings_its_new_outline_and_the_bar_and_folds_stay() {
    let dir = Scratch::new("pdf-outline");
    let again = dir.join("again");
    let mut later = ENTRIES;
    later[4] = "1 open 1 Zeta";
    let outline = format!(
        "if [ -e {path} ]; then sleep 0.4; {}; else touch {path}; {}; fi",
        outline_answer(&later, "whole"),
        outline_answer(&ENTRIES, "whole"),
        path = again.display(),
    );
    // Alpha is folded and Gamma opened before the PDF is read again.
    let ran = run(shown(120, &worker(&dir, &outline))
        .keys(200, "t")
        .keys(300, "\x1b[D")
        .keys(400, "j")
        .keys(500, "\x1b[C")
        .keys(600, "0")
        .write(700, "three-pages.pdf", "%PDF-1.4 written again")
        .keys(800, "r")
        .keys(5000, "q"));
    let bars: Vec<Vec<String>> = ran.shown().iter().map(bar).collect();
    let shown = |bar: &Vec<String>| bar.iter().any(|row| row.contains("Alpha"));
    assert!(bars.iter().all(shown), "{bars:?}");
    let last = ["▸ Alpha", "▾ Gamma", "    Delta", "  Zeta"];
    assert_eq!(bars.last().unwrap(), &last);
}

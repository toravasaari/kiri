//! The outline of a PDF in the contents bar: the first slice of it is read
//! before the first view, and with the pages when the PDF is read again. The
//! fake worker answers as its script says. Whether the first slice comes in
//! time is not left to the clock of the machine ([`Sim::first_slice_late`]),
//! but in the test of the wait itself, whose slice never comes. A later slice
//! comes as late on the virtual clock as [`Sim::slices_take`] says.

use std::time::Duration;

use super::pdf_files::refuses;
use super::{on_kitty, paged};
use crate::frontend::pdf::{OUTLINE_WAIT, first_outline};
use crate::frontend::sim::{NO_OUTLINE, Ran, Sim, opening, outline_answer, pages_answer, requests};
use crate::load::worker::handle::Rules;
use crate::load::worker::limits::Limits;
use crate::load::worker::protocol::Source;
use crate::load::worker::share::Share;
use crate::present::seen::Seen;
use crate::session::settings::{InitialLoad, Paging, Toc};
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
    let sim = shown(120, &worker(&dir, &outline_answer(&ENTRIES, "whole")));
    let ran = run(sim.first_slice_late().keys(1500, "q"));
    for seen in ran.shown() {
        assert!(!seen.text().contains("Alpha"), "{}", seen.text());
    }
}

#[test]
fn the_wait_of_the_first_view_for_an_outline_ends_before_its_worker_is_given_up() {
    let script = format!("{}; {}", pages_answer(&SIZES), requests("sleep 100", ":"));
    let source = Source::Path("three-pages.pdf".into());
    let rules = Rules::of(Limits {
        cpu: 1,
        heap: 1 << 30,
    });
    let worker = Share::fake(source, &script, rules).unwrap();
    // It never comes, so the real wait runs out on any machine. An outline
    // whose worker was given up would be an empty one that has no more.
    let read = first_outline(&worker, 0, Some(OUTLINE_WAIT));
    assert!(read.entries.is_empty());
    assert!(read.more);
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

/// Answers the slice from entry `$number` with two of [`ENTRIES`], or with
/// the last one, which the whole outline ends in.
fn by_twos() -> String {
    format!(
        "case $number in 0) {} ;; 2) {} ;; *) {} ;; esac",
        outline_answer(&ENTRIES[..2], "more"),
        outline_answer(&ENTRIES[2..4], "more"),
        outline_answer(&ENTRIES[4..], "whole"),
    )
}

/// What the workers of `dir` were asked of the outline, in order.
fn slices(dir: &Scratch) -> Vec<String> {
    let log = std::fs::read_to_string(dir.join("log")).unwrap_or_default();
    let outline = log.lines().filter(|line| line.starts_with("outline"));
    outline.map(str::to_owned).collect()
}

/// The bars of the frames of `ran`, once while each stays.
fn bars(ran: &Ran) -> Vec<Vec<String>> {
    let mut bars: Vec<Vec<String>> = ran.shown().iter().map(bar).collect();
    bars.dedup();
    bars
}

#[test]
fn the_outline_is_read_on_a_slice_at_a_time_while_the_bar_shows_it() {
    let dir = Scratch::new("pdf-outline");
    let ran = run(shown(120, &worker(&dir, &by_twos())).keys(3000, "q"));
    let bars = bars(&ran);
    assert_eq!(bars[0], ["▾ Alpha", "    Beta", "  …"]);
    assert!(
        bars.contains(&vec![
            "▾ Alpha".into(),
            "    Beta".into(),
            "▸ Gamma".into(),
            "  …".into()
        ]),
        "{bars:?}"
    );
    assert_eq!(bars.last().unwrap(), &FOLDED);
    assert_eq!(slices(&dir), ["outline 0", "outline 2", "outline 4"]);
}

#[test]
fn without_the_bar_only_the_first_slice_is_read_and_t_reads_on() {
    let dir = Scratch::new("pdf-outline");
    run(shown(90, &worker(&dir, &by_twos())).keys(3000, "q"));
    assert_eq!(slices(&dir), ["outline 0"]);
    let dir = Scratch::new("pdf-outline");
    let ran = run(shown(90, &worker(&dir, &by_twos()))
        .keys(1000, "t")
        .keys(3000, "q"));
    assert_eq!(bars(&ran).last().unwrap(), &FOLDED);
    assert_eq!(slices(&dir).len(), 3);
}

/// How long a slice after the first is under way in the tests that do
/// something meanwhile.
const UNDER_WAY: Duration = Duration::from_millis(1000);

/// [`shown`] with an outline that comes [`by_twos`], the slices after the
/// first [`UNDER_WAY`] each: the second from about 0 to 1000 ms.
fn slowly(dir: &Scratch) -> Sim {
    shown(120, &worker(dir, &by_twos())).slices_take(UNDER_WAY)
}

#[test]
fn the_pager_answers_keys_while_a_slice_is_under_way() {
    let dir = Scratch::new("pdf-outline");
    let ran = run(slowly(&dir).keys(500, "G").keys(600, "q"));
    let last = ran.shown().last().unwrap();
    assert!(last.text().contains("3/3"), "{}", last.text());
    assert_eq!(bar(last), ["▾ Alpha", "    Beta", "  …"]);
    assert_eq!(slices(&dir), ["outline 0", "outline 2"]);
}

#[test]
fn a_bar_closed_while_a_slice_is_under_way_reads_no_more_after_it() {
    let dir = Scratch::new("pdf-outline");
    run(slowly(&dir).keys(500, "T").keys(9000, "q"));
    assert_eq!(slices(&dir), ["outline 0", "outline 2"]);
}

#[test]
fn a_bar_opened_again_while_a_slice_is_under_way_does_not_ask_for_it_twice() {
    let dir = Scratch::new("pdf-outline");
    let ran = run(slowly(&dir).keys(400, "T").keys(600, "T").keys(9000, "q"));
    assert_eq!(bars(&ran).last().unwrap(), &FOLDED);
    assert_eq!(slices(&dir), ["outline 0", "outline 2", "outline 4"]);
}

#[test]
fn a_bar_opened_again_after_the_slice_came_goes_on_from_its_end() {
    let dir = Scratch::new("pdf-outline");
    let ran = run(slowly(&dir).keys(500, "T").keys(5000, "T").keys(9000, "q"));
    assert_eq!(bars(&ran).last().unwrap(), &FOLDED);
    assert_eq!(slices(&dir), ["outline 0", "outline 2", "outline 4"]);
}

#[test]
fn a_pdf_read_again_while_a_slice_is_under_way_has_its_outline_read_from_the_start() {
    let dir = Scratch::new("pdf-outline");
    let ran = run(slowly(&dir)
        .write(400, "three-pages.pdf", "%PDF-1.4 written again")
        .keys(500, "r")
        .keys(9000, "q"));
    assert_eq!(bars(&ran).last().unwrap(), &FOLDED);
    let asked = [
        "outline 0",
        "outline 2",
        "outline 0",
        "outline 2",
        "outline 4",
    ];
    assert_eq!(slices(&dir), asked);
}

#[test]
fn t_reads_an_outline_that_came_late_and_opens_the_bar_then() {
    let dir = Scratch::new("pdf-outline");
    let ran = run(shown(120, &worker(&dir, &by_twos()))
        .first_slice_late()
        .keys(2000, "t")
        .keys(6000, "q"));
    let said = |seen: &Seen| seen.text().contains("reading the contents");
    assert!(ran.shown().iter().any(said));
    assert_eq!(bars(&ran).last().unwrap(), &FOLDED);
}

#[test]
fn a_second_t_lets_go_of_a_bar_that_waits_for_the_outline() {
    let dir = Scratch::new("pdf-outline");
    let waiting = |keys: &[(u64, &str)]| {
        let sim = shown(120, &worker(&dir, &by_twos()))
            .first_slice_late()
            .slices_take(UNDER_WAY);
        let sim = keys.iter().fold(sim, |sim, (at, key)| sim.keys(*at, key));
        run(sim.keys(9000, "q"))
    };
    let ran = waiting(&[(2000, "T"), (2300, "T")]);
    let last = ran.shown().last().unwrap().text();
    assert!(!last.contains("Alpha"), "{last}");
    assert!(!last.contains("reading the contents"), "{last}");
    // And a third one opens it again.
    let ran = waiting(&[(2000, "T"), (2300, "T"), (2600, "T")]);
    assert_eq!(bars(&ran).last().unwrap(), &FOLDED);
}

#[test]
fn a_late_outline_opens_a_bar_that_is_set_to_show() {
    let dir = Scratch::new("pdf-outline");
    let sim = shown(120, &worker(&dir, &by_twos()))
        .first_slice_late()
        .settings(|settings| settings.toc = Toc::On);
    let ran = run(sim.keys(9000, "q"));
    assert!(!ran.shown()[0].text().contains("Alpha"));
    assert_eq!(bars(&ran).last().unwrap(), &FOLDED);
}

#[test]
fn an_outline_that_is_none_after_all_is_told_when_it_is_read() {
    let dir = Scratch::new("pdf-outline");
    let ran = run(shown(120, &worker(&dir, NO_OUTLINE))
        .first_slice_late()
        .keys(2000, "t")
        .keys(6000, "q"));
    let last = ran.shown().last().unwrap().text();
    let told = |what: &str| ran.shown().iter().any(|seen| seen.text().contains(what));
    assert!(told("reading the contents"), "{last}");
    assert!(told("no headings to list"), "{last}");
    assert!(!last.contains("…"), "{last}");
}

#[test]
fn a_slice_that_ends_its_worker_leaves_the_outline_as_far_as_it_came() {
    let dir = Scratch::new("pdf-outline");
    let outline = format!("if [ $number = 2 ]; then exit 1; fi; {}", by_twos());
    let sim = shown(120, &worker(&dir, &outline)).pages_from_the_worker();
    let ran = run(sim.keys(3000, "G").keys(6000, "q"));
    assert_eq!(bars(&ran), [["▾ Alpha", "    Beta", "  …"]]);
    assert_eq!(slices(&dir), ["outline 0", "outline 2"]);
    let last = ran.shown().last().unwrap().text();
    assert!(last.contains("⟦p3 "), "{last}");
}

#[test]
fn a_fold_past_the_first_slice_stays_when_the_pdf_is_read_again() {
    let dir = Scratch::new("pdf-outline");
    // Gamma, of the second slice, is opened, and Alpha of the first folded.
    let ran = run(shown(120, &worker(&dir, &by_twos()))
        .keys(3000, "t")
        .keys(3100, "\x1b[D")
        .keys(3200, "j")
        .keys(3300, "\x1b[C")
        .write(3400, "three-pages.pdf", "%PDF-1.4 written again")
        .keys(3500, "r")
        .keys(9000, "q"));
    let last = ["▸ Alpha", "▾ Gamma", "    Delta", "  Epsilon"];
    assert_eq!(bars(&ran).last().unwrap(), &last);
    assert_eq!(slices(&dir).len(), 6);
}

#[test]
fn a_first_slice_that_ends_its_worker_is_not_asked_again() {
    for toc in [Toc::On, Toc::Auto] {
        let dir = Scratch::new("pdf-outline");
        let sim = shown(120, &worker(&dir, "exit 1"))
            .settings(move |settings| settings.toc = toc)
            .keys(1000, "t")
            .keys(2000, "t")
            .keys(6000, "q");
        let ran = run(sim);
        assert_eq!(slices(&dir), ["outline 0"], "{toc:?}");
        let last = ran.shown().last().unwrap().text();
        assert!(last.contains("no headings to list"), "{last}");
    }
}

#[test]
fn a_pdf_read_again_asks_once_for_an_outline_that_ends_its_worker() {
    let dir = Scratch::new("pdf-outline");
    let sim = shown(120, &worker(&dir, "exit 1"))
        .settings(|settings| settings.toc = Toc::On)
        .write(900, "three-pages.pdf", "%PDF-1.4 written again")
        .keys(1000, "r")
        .keys(6000, "q");
    run(sim);
    assert_eq!(slices(&dir), ["outline 0", "outline 0"]);
}

/// A worker of three pages whose outline is `entry`, which notes in the file
/// `log` of `dir` each slice it is asked for, after `name`.
fn worker_named(dir: &Scratch, name: &str, entry: &str) -> String {
    let log = dir.join("log");
    let noted = format!(
        "echo outline {name} $number >> {}; {}",
        log.display(),
        outline_answer(&[entry], "whole")
    );
    format!("{}; {}", pages_answer(&SIZES), requests(&noted, ":"))
}

/// `a.md` and the PDFs `one.pdf` and `two.pdf`, each with an entry of its
/// own, in a window of `columns`.
fn among(dir: &Scratch, columns: u16) -> Sim {
    let sim = Sim::new(columns, 20).caps(Capabilities::kitty(columns));
    paged(sim, InitialLoad::Wait)
        .file("a.md", "# Start\n")
        .file_of("one.pdf", THREE_PAGES)
        .file_of("two.pdf", THREE_PAGES)
        .worker_of("one.pdf", &worker_named(dir, "one", "1 open 1 First"))
        .worker_of("two.pdf", &worker_named(dir, "two", "1 open 2 Second"))
}

const AMONG: [&str; 3] = ["a.md", "one.pdf", "two.pdf"];

fn run_among(sim: Sim) -> Ran {
    let ran = sim.kiri(&AMONG);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    ran
}

/// The rows of the last bar, without the `▾` and the indent.
fn listed_last(ran: &Ran) -> Vec<String> {
    let last = bar(ran.shown().last().unwrap());
    last.iter()
        .map(|row| row.trim_start_matches(['▾', ' ']).to_owned())
        .collect()
}

#[test]
fn each_pdf_among_files_has_its_bookmarks_under_its_file() {
    let dir = Scratch::new("pdf-outline");
    let ran = run_among(among(&dir, 120).keys(3000, "q"));
    let listed = ["a.md", "Start", "one.pdf", "First", "two.pdf", "Second"];
    assert_eq!(listed_last(&ran), listed);
    assert_eq!(slices(&dir), ["outline one 0", "outline two 0"]);
}

#[test]
fn a_bar_that_is_not_shown_reads_no_outline_of_a_pdf_among_files() {
    let dir = Scratch::new("pdf-outline");
    run_among(among(&dir, 90).keys(3000, "q"));
    assert!(slices(&dir).is_empty(), "{:?}", slices(&dir));
}

#[test]
fn the_pdf_at_the_top_of_the_view_is_read_first() {
    let dir = Scratch::new("pdf-outline");
    let ran = run_among(
        among(&dir, 90)
            .keys(200, ":n")
            .keys(300, ":n")
            .keys(600, "t")
            .keys(3000, "q"),
    );
    assert_eq!(slices(&dir), ["outline two 0", "outline one 0"]);
    assert!(listed_last(&ran).contains(&"Second".to_owned()));
}

#[test]
fn a_pdf_that_comes_later_has_its_bookmarks_and_a_broken_one_has_none() {
    let dir = Scratch::new("pdf-outline");
    let sim = among(&dir, 120)
        .file_of("bad.pdf", THREE_PAGES)
        .worker_of("bad.pdf", &refuses("broken"))
        .opens_at(2, Some(1000))
        .keys(3000, "q");
    let ran = sim.kiri(&["a.md", "one.pdf", "two.pdf", "bad.pdf"]);
    let listed = [
        "a.md", "Start", "one.pdf", "First", "two.pdf", "Second", "bad.pdf",
    ];
    assert_eq!(listed_last(&ran), listed);
}

#[test]
fn a_pdf_that_comes_later_leaves_the_bookmarks_read_of_the_others() {
    let dir = Scratch::new("pdf-outline");
    let ran = run_among(
        among(&dir, 120)
            .opens_at(2, Some(1000))
            .keys(500, "tjjjj")
            .keys(3000, "q"),
    );
    assert_eq!(slices(&dir), ["outline one 0", "outline two 0"]);
    let listed = ["a.md", "Start", "one.pdf", "First", "two.pdf", "Second"];
    assert_eq!(listed_last(&ran), listed);
}

#[test]
fn an_outline_that_failed_is_not_asked_again_when_a_pdf_comes_later() {
    let dir = Scratch::new("pdf-outline");
    let log = dir.join("log");
    let noted = format!("echo outline one $number >> {}; exit 1", log.display());
    let failing = format!("{}; {}", pages_answer(&SIZES), requests(&noted, ":"));
    let sim = among(&dir, 120).worker_of("one.pdf", &failing);
    run_among(sim.opens_at(2, Some(1000)).keys(3000, "q"));
    assert_eq!(slices(&dir), ["outline one 0", "outline two 0"]);
}

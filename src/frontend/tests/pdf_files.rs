//! A PDF among several files: in the pager's stream and printed, each under
//! its header. The workers are fake shell scripts, which draw the pages when
//! asked (`Sim::pages_from_the_worker`).

use std::path::Path;

use super::pdf::{SIZES, THREE_PAGES};
use super::{on_kitty, paged};
use crate::frontend::Failure;
use crate::frontend::sim::{Ran, Sim, drawing, opening, plain};
use crate::session::settings::{InitialLoad, Paging};
use crate::testing::Scratch;

/// A PNG of one small square.
fn png() -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let pixel = image::Rgba([255, 0, 0, 255]);
    image::RgbaImage::from_pixel(20, 20, pixel)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

/// A script of a fake worker that answers any open with the error `line`.
pub(super) fn refuses(line: &str) -> String {
    format!("printf 'ERROR {}\\n{line}'; cat > /dev/null", line.len())
}

/// A script of a fake worker of the file `name` that notes in `log` when it
/// is started and each page it draws.
fn noted(log: &Path, name: &str) -> String {
    let log = log.display();
    let page = format!("echo \"page {name} $number\" >> '{log}'");
    format!("echo 'open {name}' >> '{log}'; {}", drawing(&SIZES, &page))
}

/// A window of 40 columns on the files `a.md`, `one.pdf` and `b.png`.
fn mixed(sim: Sim) -> Sim {
    sim.file("a.md", "alpha\n")
        .file_of("one.pdf", THREE_PAGES)
        .file_of("b.png", &png())
}

/// The pictures that `out` sent.
pub(super) fn pictures(out: &str) -> usize {
    out.matches("\x1b_Ga=T,").count()
}

fn printed_sim() -> Sim {
    on_kitty(10)
        .settings(|settings| settings.paging = Paging::Never)
        .pages_from_the_worker()
}

#[track_caller]
pub(super) fn fine(ran: &Ran) {
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert_eq!(ran.err, "");
}

#[test]
fn markdown_a_pdf_and_an_image_are_printed_each_under_its_header() {
    let ran = mixed(printed_sim())
        .worker(&drawing(&SIZES, ":"))
        .kiri(&["a.md", "one.pdf", "b.png"]);
    fine(&ran);
    let text = plain(&ran.out);
    let at = |needle: &str| {
        text.find(needle)
            .unwrap_or_else(|| panic!("{needle}: {text:?}"))
    };
    assert!(at("a.md") < at("alpha"), "{text:?}");
    assert!(at("alpha") < at("one.pdf"), "{text:?}");
    assert!(at("one.pdf") < at("b.png"), "{text:?}");
    // Three pages and the image.
    assert_eq!(pictures(&ran.out), 4, "{:?}", ran.out);
}

#[test]
fn a_pdf_among_files_is_shown_in_the_pager_under_its_header() {
    let ran = mixed(paged(on_kitty(40), InitialLoad::Wait))
        .worker(&drawing(&SIZES, ":"))
        .pages_from_the_worker()
        .keys(1000, "q")
        .kiri(&["a.md", "one.pdf", "b.png"]);
    fine(&ran);
    let texts = ran.texts().join("\n");
    assert!(texts.contains("one.pdf"), "{texts}");
    assert!(texts.contains("alpha"), "{texts}");
    assert!(pictures(&ran.out) >= 1, "{:?}", ran.out);
}

#[test]
fn a_broken_pdf_between_two_files_leaves_them_shown_and_fails() {
    let sim = |sim: Sim| {
        sim.file("a.md", "alpha\n")
            .file_of("bad.pdf", THREE_PAGES)
            .file("c.md", "gamma\n")
            .worker(&refuses("the PDF is damaged"))
    };
    for paged_run in [false, true] {
        let ran = match paged_run {
            false => sim(printed_sim()),
            true => sim(paged(on_kitty(40), InitialLoad::Wait)).keys(1000, "q"),
        }
        .kiri(&["a.md", "bad.pdf", "c.md"]);
        assert_eq!(ran.err, "kiri: bad.pdf: the PDF is damaged\n");
        assert!(
            matches!(ran.result, Some(Err(Failure::Told))),
            "{:?}",
            ran.result
        );
        let text = match paged_run {
            false => plain(&ran.out),
            true => ran.texts().join("\n"),
        };
        assert!(text.contains("alpha") && text.contains("gamma"), "{text:?}");
        assert_eq!(pictures(&ran.out), 0, "{:?}", ran.out);
        if paged_run {
            assert!(text.contains("the PDF is damaged"), "{text:?}");
        }
    }
}

/// A fake worker that records its process in `dir`, notes how many of those
/// recorded live, and answers only once four have started: the opens are
/// asked side by side.
fn counted(dir: &Path) -> String {
    let dir = dir.display();
    format!(
        r#"echo $$ > '{dir}'/pid.$$
           n=0; for f in '{dir}'/pid.*; do kill -0 "$(cat "$f")" 2>/dev/null && n=$((n+1)); done
           echo $n >> '{dir}'/alive
           i=0; while [ "$(ls '{dir}' | grep -c pid)" -lt 4 ] && [ $i -lt 400 ]; do sleep 0.02; i=$((i+1)); done; [ $i -lt 400 ] || exit 1
           {}"#,
        drawing(&SIZES, ":")
    )
}

#[test]
fn ten_pdfs_are_opened_with_four_workers_at_once() {
    let dir = Scratch::new("pdf-files");
    let names: Vec<String> = (0..10).map(|at| format!("p{at}.pdf")).collect();
    let sim = (names.iter()).fold(paged(on_kitty(40), InitialLoad::Wait), |sim, name| {
        sim.file_of(name, THREE_PAGES)
    });
    let files: Vec<&str> = names.iter().map(String::as_str).collect();
    let ran = sim
        .worker(&counted(&dir))
        .pages_from_the_worker()
        .keys(1000, "q")
        .kiri(&files);
    fine(&ran);
    let alive = std::fs::read_to_string(dir.join("alive")).unwrap();
    let alive: Vec<u32> = alive
        .lines()
        .map(|line| line.trim().parse().unwrap())
        .collect();
    assert!(alive.len() >= 10, "{alive:?}");
    assert_eq!(alive.iter().max(), Some(&4), "{alive:?}");
}

/// Two PDFs printed by workers that note in the log.
fn two_printed(dir: &Path) -> Sim {
    let log = dir.join("log");
    printed_sim()
        .file_of("x.pdf", THREE_PAGES)
        .file_of("y.pdf", THREE_PAGES)
        .worker_of("x.pdf", &noted(&log, "x"))
        .worker_of("y.pdf", &noted(&log, "y"))
}

#[test]
fn printed_the_second_pdf_is_opened_after_the_firsts_last_page() {
    let dir = Scratch::new("pdf-files");
    let ran = two_printed(&dir).kiri(&["x.pdf", "y.pdf"]);
    fine(&ran);
    let log = std::fs::read_to_string(dir.join("log")).unwrap();
    let want = "open x\npage x 1\npage x 2\npage x 3\nopen y\npage y 1\npage y 2\npage y 3\n";
    assert_eq!(log, want);
    assert_eq!(pictures(&ran.out), 6, "{:?}", ran.out);
}

#[test]
fn a_page_that_fails_among_files_is_told_with_its_file() {
    use crate::images::ImageError;
    let width = super::pdf::drawn_width(SIZES[1]);
    let ran = on_kitty(10)
        .settings(|settings| settings.paging = Paging::Never)
        .file("a.md", "alpha\n")
        .file_of("x.pdf", THREE_PAGES)
        .worker(&opening(&SIZES[1..2]))
        .loads_page_of(
            1,
            (1, width),
            std::time::Duration::ZERO,
            Err(ImageError::Page("could not be drawn: no box".into())),
        )
        .kiri(&["a.md", "x.pdf"]);
    assert_eq!(ran.err, "kiri: x.pdf: page 1: could not be drawn: no box\n");
}

/// A script of a fake worker that notes its process in `dir`, as the name of
/// an empty file, and answers nothing. It may be killed at any moment, and a
/// file is made with its name or not at all.
pub(super) fn never_answers(dir: &Path) -> String {
    format!(": > '{}'/$$; sleep 100", dir.display())
}

/// Waits until a worker has noted its process in `dir`.
#[track_caller]
pub(super) fn wait_for_a_worker(dir: &Path) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::fs::read_dir(dir).unwrap().next().is_none() {
        assert!(std::time::Instant::now() < end, "no worker started");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Asserts that every worker that noted its process in `dir` has ended, and
/// gives how many there were.
#[track_caller]
pub(super) fn none_lives(dir: &Path) -> usize {
    let mut count = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let pid = entry.unwrap().file_name().into_string().unwrap();
        assert!(!Path::new("/proc").join(&pid).exists(), "{pid} lives");
        count += 1;
    }
    count
}

/// Run on its own by [`ctrl_c_during_the_opens_ends_kiri`].
#[test]
#[ignore = "run in a process of its own"]
fn sigint_while_the_opens_wait() {
    use crate::frontend::sim::Raise;
    let dir = Scratch::new("pdf-files");
    let started = std::time::Instant::now();
    let worker = never_answers(&dir);
    let ran = paged(on_kitty(40), InitialLoad::Wait)
        .file_of("x.pdf", THREE_PAGES)
        .file_of("y.pdf", THREE_PAGES)
        .file("a.md", "alpha\n")
        .worker(&worker)
        .raising(signal_hook::consts::SIGINT, Raise::Caught)
        .kiri(&["x.pdf", "a.md", "y.pdf"]);
    assert!(
        matches!(ran.result, Some(Err(Failure::Signal(2)))),
        "{:?}",
        ran.result
    );
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    assert!(!ran.out.contains("\x1b[?2026h"), "{:?}", ran.out);
    none_lives(&dir);
}

#[test]
fn ctrl_c_during_the_opens_ends_kiri() {
    super::wait::passes_alone_in("pdf_files", "sigint_while_the_opens_wait");
}

/// Run on its own by [`ctrl_c_between_printed_pages_opens_no_more_pdfs`]:
/// SIGINT arrives as the last page of the first PDF is written.
#[test]
#[ignore = "run in a process of its own"]
fn sigint_between_the_printed_pdfs() {
    use crate::frontend::sim::Raise;
    let dir = Scratch::new("pdf-files");
    let ran = two_printed(&dir)
        .raising(signal_hook::consts::SIGINT, Raise::Picture(3))
        .kiri(&["x.pdf", "y.pdf"]);
    assert!(
        matches!(ran.result, Some(Err(Failure::Signal(2)))),
        "{:?}",
        ran.result
    );
    assert_eq!(pictures(&ran.out), 3, "{:?}", ran.out);
    let log = std::fs::read_to_string(dir.join("log")).unwrap();
    assert!(!log.contains("open y"), "{log}");
}

#[test]
fn ctrl_c_between_printed_pages_opens_no_more_pdfs() {
    super::wait::passes_alone_in("pdf_files", "sigint_between_the_printed_pdfs");
}

#[test]
fn a_printed_pdf_has_a_blank_line_under_its_header_as_other_files_do() {
    let ran = mixed(printed_sim())
        .worker(&drawing(&SIZES, ":"))
        .kiri(&["a.md", "one.pdf"]);
    fine(&ran);
    let text = plain(&ran.out);
    let after: Vec<&str> = (text.lines())
        .skip_while(|line| !line.contains("one.pdf"))
        .skip(2)
        .take(2)
        .map(str::trim)
        .collect();
    assert_eq!(after[0], "", "{text:?}");
    assert_ne!(after[1], "", "{text:?}");
}

#[test]
fn without_keys_to_read_the_files_are_printed_with_the_pdfs_pages() {
    let ran = mixed(paged(on_kitty(40), InitialLoad::Wait))
        .worker(&drawing(&SIZES, ":"))
        .pages_from_the_worker()
        .no_keys()
        .kiri(&["a.md", "one.pdf", "b.png"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert_eq!(pictures(&ran.out), 4, "{:?}", ran.out);
    assert!(plain(&ran.out).contains("one.pdf"), "{:?}", ran.out);
}

#[test]
fn a_broken_pdf_alone_that_is_printed_tells_only_why() {
    let ran = Sim::new(40, 10)
        .caps(crate::typeset::caps::Capabilities::blocks(40))
        .settings(|settings| settings.paging = Paging::Never)
        .asks_reading()
        .file_of("x.pdf", THREE_PAGES)
        .worker(&refuses("the PDF is damaged"))
        .kiri(&["x.pdf"]);
    assert_eq!(ran.err, "kiri: x.pdf: the PDF is damaged\n");
    assert!(
        matches!(ran.result, Some(Err(Failure::Told))),
        "{:?}",
        ran.result
    );
    assert_eq!(ran.out, "");
}

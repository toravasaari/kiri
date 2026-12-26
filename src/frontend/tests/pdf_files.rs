//! A PDF among several files: in the pager's stream and printed, each under
//! its header. The workers are fake shell scripts, which draw the pages when
//! asked (`Sim::pages_from_the_worker`).

use std::path::Path;

use super::pdf::{SIZES, THREE_PAGES};
use super::{on_kitty, paged};
use crate::frontend::Failure;
use crate::frontend::sim::{Ran, Sim, drawing, plain};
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
fn refuses(line: &str) -> String {
    format!("printf 'ERROR {}\\n{line}'; cat > /dev/null", line.len())
}

/// A window of 40 columns on the files `a.md`, `one.pdf` and `b.png`.
fn mixed(sim: Sim) -> Sim {
    sim.file("a.md", "alpha\n")
        .file_of("one.pdf", THREE_PAGES)
        .file_of("b.png", &png())
}

/// The pictures that `out` sent.
fn pictures(out: &str) -> usize {
    out.matches("\x1b_Ga=T,").count()
}

fn printed_sim() -> Sim {
    on_kitty(10)
        .settings(|settings| settings.paging = Paging::Never)
        .pages_from_the_worker()
}

#[track_caller]
fn fine(ran: &Ran) {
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

/// Run on its own by [`ctrl_c_during_the_opens_ends_kiri`].
#[test]
#[ignore = "run in a process of its own"]
fn sigint_while_the_opens_wait() {
    use crate::frontend::sim::Raise;
    let dir = Scratch::new("pdf-files");
    let started = std::time::Instant::now();
    let pids = dir.display().to_string();
    let worker = format!("echo $$ > '{pids}'/pid.$$; sleep 20");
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
    for entry in std::fs::read_dir(&*dir).unwrap() {
        let pid = std::fs::read_to_string(entry.unwrap().path()).unwrap();
        assert!(
            !Path::new(&format!("/proc/{}", pid.trim())).exists(),
            "{pid} lives"
        );
    }
}

#[test]
fn ctrl_c_during_the_opens_ends_kiri() {
    super::wait::passes_alone_in("pdf_files", "sigint_while_the_opens_wait");
}

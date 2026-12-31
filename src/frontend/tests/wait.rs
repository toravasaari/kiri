//! The wait for the images before the pager opens, in the simulated
//! frontend: the progress line and its hint, Space and Enter that open
//! the pager before the images have come, and what the wait does without a
//! standard error or a terminal for keys. The wait measures a picture that
//! the pager may let go of and does not decode it, so its slow part here is
//! the measure. The pty tests of `tests/it/cli_pager.rs` stay for Ctrl-C and
//! for a program that runs.

use std::time::Duration;

use super::loads::counted;
use super::pdf_late::{DIAGRAM, diagram};
use super::{long, mermaid_draws, missing, on_kitty, paged, pictured, red};
use crate::frontend::Failure;
use crate::frontend::sim::{Raise, Ran, Sim};
use crate::images::Source;
use crate::session::settings::{InitialLoad, Paging};
use crate::term::progress::HINT;

/// The picture `a.png` comes after a second: the reader has time to type.
const AFTER: u64 = 1000;

/// `sim` with `a.png` that comes after a second, as does its measure: the
/// wait takes that long.
fn slow(sim: Sim) -> Sim {
    red(sim, "a.png", AFTER).measures("a.png", Duration::from_millis(AFTER))
}

/// When the first frame was drawn, on the virtual clock.
fn opened_at(ran: &Ran) -> Duration {
    ran.time_of(ran.out.find("\x1b[?2026h").expect("a frame"))
}

fn sent(frame: &str) -> bool {
    frame.contains("\x1b_Ga=T,")
}

/// Asserts that the pager opened at once, with the picture still measured,
/// and the picture came later, rendering once its size had come.
#[track_caller]
fn opened_before_the_picture(ran: &Ran) {
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let (frames, texts) = (ran.frames(), ran.texts());
    assert!(opened_at(ran) < Duration::from_millis(AFTER), "{texts:?}");
    assert!(texts[0].contains("Above"), "{texts:?}");
    assert!(!texts[0].contains("[rendering"), "{texts:?}");
    assert!(!sent(frames[0]), "{frames:?}");
    let rendering = texts.iter().any(|text| text.contains("[rendering: 0/1]"));
    assert!(rendering, "{texts:?}");
    assert!(frames.iter().any(|frame| sent(frame)), "{frames:?}");
}

#[test]
fn the_wait_ends_when_the_sizes_have_come_without_decoding_the_pictures() {
    // The measure takes 300 ms, the decode a second: the wait goes on
    // while the measure runs, and ends when it has come; the pager then
    // decodes the picture, which comes a second later.
    let sim = paged(on_kitty(12), InitialLoad::Wait).stderr_terminal();
    let sim = red(sim.file("doc.md", &pictured("a.png")), "a.png", AFTER);
    let ran = (sim.measures("a.png", Duration::from_millis(300)))
        .keys(3000, "q")
        .kiri(&["doc.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let opened = opened_at(&ran);
    assert!(opened >= Duration::from_millis(300), "{opened:?}");
    assert!(opened < Duration::from_millis(AFTER), "{opened:?}");
    let (frames, texts) = (ran.frames(), ran.texts());
    // A box of the picture's size, not its alt text, while it renders.
    assert!(!sent(frames[0]), "{frames:?}");
    assert!(!texts[0].contains("[image: a]"), "{texts:?}");
    assert!(texts[0].contains("[rendering: 0/1]"), "{texts:?}");
    let drawn = frames.iter().position(|frame| sent(frame));
    let drawn = drawn.expect("the picture is drawn");
    assert!(!texts[drawn].contains("[rendering"), "{texts:?}");
    // Its file was read twice, to measure it and to decode it.
    assert_eq!(ran.fetched.len(), 2, "{:?}", ran.fetched);
}

#[test]
fn space_or_enter_opens_the_pager_before_the_slow_image_comes() {
    for key in [" ", "\r"] {
        let sim = paged(on_kitty(12), InitialLoad::Wait).stderr_terminal();
        let sim = slow(sim.file("doc.md", &pictured("a.png")));
        let ran = sim.keys(200, key).keys(3000, "q").kiri(&["doc.md"]);
        opened_before_the_picture(&ran);
        assert!(ran.err.contains(HINT), "{key:?}: {:?}", ran.err);
        // The line is wiped, and the pager opened before the picture came.
        assert!(ran.err.ends_with("\r\x1b[2K"), "{key:?}: {:?}", ran.err);
    }
}

#[test]
fn space_opens_the_pager_for_several_files_before_the_slow_image_comes() {
    let sim = paged(on_kitty(12), InitialLoad::Wait).stderr_terminal();
    let sim = sim.file("a.md", &pictured("a.png")).file("b.md", "Other\n");
    let ran = slow(sim)
        .keys(200, " ")
        .keys(3000, "q")
        .kiri(&["a.md", "b.md"]);
    opened_before_the_picture(&ran);
    assert!(ran.err.contains(HINT), "{:?}", ran.err);
}

// Twin of the part a_failed_diagram_is_told_with_its_name_after_a_skipped_wait
// of the_diagram_program_is_wired_in_for_real in tests/it/cli_pager.rs
#[test]
fn an_image_that_fails_after_a_skipped_wait_is_told_after_the_pager() {
    for (files, told) in [
        (&["a.md"][..], "kiri: a.png: file not found\n"),
        (&["a.md", "b.md"], "kiri: a.md: a.png: file not found\n"),
    ] {
        let sim = paged(on_kitty(12), InitialLoad::Wait).stderr_terminal();
        let sim = sim.file("a.md", &pictured("a.png")).file("b.md", "Other\n");
        // The measure finds the file missing, after a second.
        let ran = missing(sim, "a.png", AFTER)
            .measures("a.png", Duration::from_millis(AFTER))
            .keys(200, " ")
            .keys(3000, "q")
            .kiri(files);
        assert!(matches!(ran.result, Some(Ok(()))), "{files:?}");
        assert!(opened_at(&ran) < Duration::from_millis(AFTER), "{files:?}");
        assert!(ran.err.contains(HINT), "{files:?}: {:?}", ran.err);
        // Not while the pager shows, but once it has left its screen.
        assert!(!ran.told_before_the_pager_left().contains("file not found"));
        assert_eq!(ran.told_after_the_pager_left(), told, "{files:?}");
    }
}

#[test]
fn an_image_that_fails_during_a_completed_wait_is_told_before_the_pager_leaves() {
    for screen_fails in [false, true] {
        let sim = paged(on_kitty(12), InitialLoad::Wait).stderr_terminal();
        let sim = sim.file("a.md", &pictured("a.png")).file("b.md", "Other\n");
        // The measure finds the file missing, and the reader waits for it.
        let sim = missing(sim, "a.png", 300).measures("a.png", Duration::from_millis(300));
        let sim = if screen_fails {
            sim.screen_fails()
        } else {
            sim.keys(3000, "q")
        };
        let ran = sim.kiri(&["a.md", "b.md"]);
        assert_eq!(ran.frames().is_empty(), screen_fails, "{:?}", ran.out);
        let told = ran.told_before_the_pager_left();
        assert_eq!(
            told.matches("kiri: a.md: a.png: file not found\n").count(),
            1,
            "screen fails: {screen_fails}: {:?}",
            ran.err
        );
    }
}

#[test]
fn space_during_the_wait_opens_the_pager_though_the_picture_counts_for_the_length() {
    // 13 rows in a window of 12 only with the picture counted at three, as
    // it still is once the wait is skipped.
    let sim = on_kitty(12).stderr_terminal();
    let sim = slow(sim.file("doc.md", &counted(3, "a.png")));
    let ran = sim.keys(200, " ").keys(3000, "q").kiri(&["doc.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(!ran.frames().is_empty(), "printed: {:?}", ran.out);
    assert!(opened_at(&ran) < Duration::from_millis(AFTER));
}

#[test]
fn a_skipped_wait_then_a_screen_that_fails_prints_the_picture_after_all() {
    let sim = paged(on_kitty(12), InitialLoad::Wait).stderr_terminal();
    let sim = slow(sim.file("doc.md", &pictured("a.png")));
    let ran = sim.keys(200, " ").screen_fails().kiri(&["doc.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "no pager: {:?}", ran.out);
    // Printed after all, the picture the skipped wait still held is sent
    // once, between the two lines around it.
    let sent: Vec<usize> = (ran.out.match_indices("\x1b_Ga=T,"))
        .map(|(at, _)| at)
        .collect();
    assert_eq!(sent.len(), 1, "{:?}", ran.out);
    let above = ran.out.find("Above").expect("the line above");
    let below = ran.out.find("Below").expect("the line below");
    assert!(above < sent[0] && sent[0] < below, "{:?}", ran.out);
    // The picture came after its second, so the skip did not load it early.
    assert!(
        ran.elapsed >= Duration::from_millis(AFTER),
        "{:?}",
        ran.elapsed
    );
}

#[test]
fn without_standard_error_on_a_terminal_space_does_not_skip_the_wait() {
    // Space while the picture loads, which nothing then shows.
    let sim = paged(on_kitty(12), InitialLoad::Wait).keys(200, " ");
    let ran = red(sim.file("doc.md", &pictured("a.png")), "a.png", AFTER)
        .keys(3000, "q")
        .kiri(&["doc.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let frames = ran.frames();
    // Waited for the picture.
    assert!(sent(frames[0]), "{frames:?}");
    assert!(!ran.texts()[0].contains("[rendering"), "{:?}", ran.texts());
}

#[test]
fn another_key_does_nothing_while_the_images_load_and_is_not_kept() {
    // To the end, were it kept for the pager.
    let sim = paged(on_kitty(12), InitialLoad::Wait).stderr_terminal();
    let document = format!("![a](a.png)\n\n{}", long());
    let ran = slow(sim.file("doc.md", &document))
        .keys(200, "G")
        .keys(3000, "q")
        .kiri(&["doc.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.err.contains(HINT), "no hint: {:?}", ran.err);
    // Waited for the picture's size, at the top.
    let opened = opened_at(&ran);
    assert!(opened >= Duration::from_millis(AFTER), "{opened:?}");
    let first = &ran.texts()[0];
    assert!(first.contains("Line 2"), "{first}");
    assert!(!first.contains("Line 10"), "{first}");
}

#[test]
fn the_hint_shows_only_where_the_pager_surely_opens() {
    // The document, whether it fits a window of 12 rows, and the paging.
    let short = pictured("a.png");
    let longer = format!("![a](a.png)\n\n{}", long());
    for (document, paging, hint) in [
        (&short, Paging::Always, true),
        (&longer, Paging::Auto, true),
        (&short, Paging::Auto, false),
        (&longer, Paging::Never, false),
    ] {
        let sim = on_kitty(12).file("doc.md", document).stderr_terminal();
        let sim = sim.settings(move |settings| settings.paging = paging);
        let ran = red(sim, "a.png", 600).keys(3000, "q").kiri(&["doc.md"]);
        assert!(matches!(ran.result, Some(Ok(()))), "{paging:?}");
        assert_eq!(ran.err.contains(HINT), hint, "{paging:?}: {:?}", ran.err);
        // Where it does not, the images load first, and that line counts
        // only diagrams, which no picture is: nothing shows.
        assert_eq!(ran.err.contains("loading images"), hint, "{paging:?}");
    }
}

/// Diagrams that load before kiri prints, as they do without keys to read,
/// whose line counts only them.
#[test]
fn diagrams_drawn_before_the_line_is_due_show_none() {
    let printed = |progress_after| {
        let pixel = image::Rgba([255, 0, 0, 255]);
        let square = Source::Raster((image::RgbaImage::from_pixel(20, 20, pixel)).into());
        on_kitty(12)
            .file("a.mmd", DIAGRAM)
            .loads_key(diagram(), Duration::from_millis(100), Ok(square))
            .settings(mermaid_draws)
            .progress_after(progress_after)
            .no_keys()
            .stderr_terminal()
            .kiri(&["a.mmd"])
    };
    // Due at once, the line shows and is wiped.
    let line = crate::term::progress::line(0, 1);
    let due = printed(Duration::ZERO);
    assert_eq!(due.err, format!("\r\x1b[2K{line}\r\x1b[2K"));
    // Due after 10 s, which the load does not take.
    let ran = printed(Duration::from_secs(10));
    assert_eq!(ran.err, "");
    assert!(sent(&ran.out), "{:?}", ran.out);
}

/// SIGHUP, caught for real, arriving at the moment `when` says while the
/// reader skips the wait for the picture with Space and quits the pager.
fn sighup(when: Raise) -> Ran {
    let sim = paged(on_kitty(12), InitialLoad::Wait).stderr_terminal();
    let sim = slow(sim.file("doc.md", &pictured("a.png")));
    (sim.raising(signal_hook::consts::SIGHUP, when))
        .keys(200, " ")
        .keys(3000, "q")
        .kiri(&["doc.md"])
}

/// Runs the ignored test `name` of this module in a process of its own,
/// as the signals reach the whole test binary, and asserts that it passed.
#[track_caller]
fn passes_alone(name: &str) {
    passes_alone_in("wait", name);
}

/// [`passes_alone`] for the ignored test `name` of the module `module` of
/// `frontend::tests`.
#[track_caller]
pub(super) fn passes_alone_in(module: &str, name: &str) {
    crate::testing::passes_alone(
        &std::env::current_exe().unwrap(),
        &format!("frontend::tests::{module}::{name}"),
    );
}

/// Run on its own by [`a_signal_in_the_read_that_skips_the_wait_is_the_failure`]:
/// SIGHUP arrives in the very read of keys in which the reader presses
/// Space.
#[test]
#[ignore = "run in a process of its own"]
fn sighup_as_the_wait_is_skipped__child() {
    let ran = sighup(Raise::Skip);
    assert!(
        matches!(ran.result, Some(Err(Failure::Signal(1)))),
        "{:?}",
        ran.result
    );
}

#[test]
fn a_signal_in_the_read_that_skips_the_wait_is_the_failure() {
    passes_alone("sighup_as_the_wait_is_skipped__child");
}

/// Run on its own by [`a_signal_as_the_wait_opens_its_reader_is_the_failure`]:
/// SIGHUP arrives as the wait opens its reader of keys, which a real
/// terminal sets to read keys without echo.
#[test]
#[ignore = "run in a process of its own"]
fn sighup_as_the_wait_opens_its_reader__child() {
    let ran = sighup(Raise::Open);
    assert!(
        matches!(ran.result, Some(Err(Failure::Signal(1)))),
        "{:?}",
        ran.result
    );
}

/// Run on its own by [`ctrl_c_while_the_wait_measures_a_picture_ends_kiri`]:
/// Ctrl-C, a SIGINT while the wait reads Space and Enter, arrives as the
/// wait opens its reader, while the picture's measure runs.
#[test]
#[ignore = "run in a process of its own"]
fn sigint_while_the_wait_measures__child() {
    let sim = paged(on_kitty(12), InitialLoad::Wait).stderr_terminal();
    let sim = slow(sim.file("doc.md", &pictured("a.png")));
    let ran = (sim.raising(signal_hook::consts::SIGINT, Raise::Open))
        .keys(3000, "q")
        .kiri(&["doc.md"]);
    assert!(
        matches!(ran.result, Some(Err(Failure::Signal(2)))),
        "{:?}",
        ran.result
    );
    // The pager never opened, and the picture's file was read once.
    assert!(!ran.out.contains("\x1b[?2026h"), "{:?}", ran.out);
    assert_eq!(ran.fetched.len(), 1, "{:?}", ran.fetched);
}

#[test]
fn ctrl_c_while_the_wait_measures_a_picture_ends_kiri() {
    passes_alone("sigint_while_the_wait_measures__child");
}

// B19: the signals were caught only after the reader opened, so a signal
// in between ended kiri with the terminal left without echo.
#[test]
fn a_signal_as_the_wait_opens_its_reader_is_the_failure() {
    passes_alone("sighup_as_the_wait_opens_its_reader__child");
}

/// Run on its own by [`a_signal_before_the_screen_catches_ends_the_pager`]:
/// SIGHUP arrives after the reader skipped the wait, before the pager's
/// screen catches the signals.
#[test]
#[ignore = "run in a process of its own"]
fn sighup_before_the_screen_catches__child() {
    let ran = sighup(Raise::Screen);
    let Some(Err(Failure::Error(error))) = &ran.result else {
        panic!("{:?}", ran.result);
    };
    assert!(error.contains("signal"), "{error}");
}

// B19: the guard noted the signal and was dropped with it, so the pager
// opened and kiri ended with status 0 after `q`.
#[test]
fn a_signal_before_the_screen_catches_ends_the_pager() {
    passes_alone("sighup_before_the_screen_catches__child");
}

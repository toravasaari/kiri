//! The route, `show_files`, run in the simulated frontend as `kiri
//! <files>` runs it: the files from the simulated disk, paged on its
//! terminal or printed to its standard output, with what it tells on its
//! standard error. The assertions look at the bytes, as the pager's
//! simulated tests do.

use super::{fresh, long};
use crate::frontend::Failure;
use crate::frontend::sim::{Ran, Sim, plain};
use crate::session::settings::Paging;
use crate::typeset::caps::Capabilities;

/// A window of 40 × 5 with `long.md` on its disk.
fn on_long() -> Sim {
    Sim::new(40, 5).file("long.md", &long())
}

#[test]
fn a_lone_file_longer_than_the_window_is_paged_and_g_goes_to_its_end() {
    let ran = on_long().keys(10, "G").kiri(&["long.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts = ran.texts();
    assert_eq!(texts.len(), 2, "a frame at the start and one for G");
    assert!(texts[0].contains("Line 1") && !texts[0].contains("Line 10"));
    assert!(texts[1].contains("Line 10") && texts[1].contains("100%"));
    // The status line names the file, with no place among files.
    assert!(texts[0].contains("long.md") && texts[0].contains("21%"));
    assert_eq!(ran.err, "");
}

#[test]
fn a_file_that_fits_the_window_is_printed_with_paging_on_auto() {
    let ran = Sim::new(40, 20)
        .file("short.md", "Just this\n")
        .kiri(&["short.md"]);
    assert!(ran.frames().is_empty(), "nothing is paged");
    assert_eq!(plain(&ran.out).trim(), "Just this");
}

#[test]
fn a_pipe_gets_the_whole_file_printed_and_no_pager() {
    let ran = on_long().piped().kiri(&["long.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "no frame of the pager");
    let printed = plain(&ran.out);
    for n in 1..=10 {
        assert!(
            printed.contains(&format!("Line {n}")),
            "Line {n}: {printed}"
        );
    }
    // A file alone has no header.
    assert!(!printed.contains("long.md"));
    assert_eq!(ran.err, "");
}

#[test]
fn several_files_are_printed_each_under_a_header_that_names_it() {
    let ran = Sim::new(40, 5)
        .file("a.md", "# A\n\nalpha\n")
        .file("b.md", "# B\n\nbeta\n")
        .piped()
        .kiri(&["a.md", "b.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let printed = plain(&ran.out);
    let at = |text: &str| {
        printed
            .find(text)
            .unwrap_or_else(|| panic!("{text}: {printed}"))
    };
    assert!(at("a.md") < at("alpha") && at("alpha") < at("b.md") && at("b.md") < at("beta"));
    assert_eq!(ran.err, "");
}

#[test]
fn a_missing_file_among_two_is_told_the_other_is_printed_and_kiri_fails() {
    let ran = Sim::new(40, 5)
        .file("a.md", "# A\n\nalpha\n")
        .piped()
        .kiri(&["missing.md", "a.md"]);
    assert!(
        matches!(ran.result, Some(Err(Failure::Told))),
        "{:?}",
        ran.result
    );
    assert_eq!(
        ran.err,
        "kiri: missing.md: No such file or directory (os error 2)\n"
    );
    let printed = plain(&ran.out);
    assert!(
        printed.contains("alpha"),
        "the other file is shown: {printed}"
    );
}

#[test]
fn a_lone_file_that_cannot_be_opened_fails_before_anything_is_told() {
    let ran = Sim::new(40, 5).piped().kiri(&["missing.md"]);
    let Some(Err(Failure::Error(error))) = &ran.result else {
        panic!("not told by the caller: {:?}", ran.result);
    };
    assert_eq!(error, "missing.md: No such file or directory (os error 2)");
    assert_eq!((ran.out.as_str(), ran.err.as_str()), ("", ""));
}

#[test]
fn standard_input_is_paged_with_paging_always_as_a_file_named_stdin() {
    let ran = Sim::new(40, 5)
        .stdin(&long())
        .settings(|settings| settings.paging = Paging::Always)
        .kiri(&["-"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts = ran.texts();
    assert!(texts[0].contains("Line 1") && !texts[0].contains("Line 10"));
    assert!(texts[0].contains("<stdin>"), "{}", texts[0]);
}

#[test]
fn standard_input_is_printed_with_paging_on_auto() {
    let ran = Sim::new(40, 5).stdin(&long()).kiri(&["-"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "not paged");
    assert!(plain(&ran.out).contains("Line 10"));
}

#[test]
fn r_reads_the_file_again_from_the_disk_through_the_platform() {
    let ran = on_long()
        .write(50, "long.md", &fresh())
        .keys(100, "r")
        .kiri(&["long.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts = ran.texts();
    assert!(texts[0].contains("Line 1"));
    let last = texts.last().expect("a frame");
    assert!(
        last.contains("Fresh 1") && !last.contains("Line 1"),
        "{last}"
    );
}

#[test]
fn paging_always_without_keys_prints_and_tells_why() {
    let ran = on_long()
        .settings(|settings| settings.paging = Paging::Always)
        .no_keys()
        .kiri(&["long.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert_eq!(
        ran.err,
        "kiri: no terminal to read keys from, so the document is printed\n"
    );
    assert!(ran.frames().is_empty());
    assert!(plain(&ran.out).contains("Line 10"));
}

#[test]
fn paging_on_auto_without_keys_prints_and_tells_nothing() {
    let ran = on_long().no_keys().kiri(&["long.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert_eq!(ran.err, "");
    assert!(plain(&ran.out).contains("Line 10"));
}

#[test]
#[should_panic(expected = ".show and .reading are for Sim::run")]
fn kiri_refuses_show() {
    Sim::new(40, 5).show("long.md").kiri(&["long.md"]);
}

#[test]
#[should_panic(expected = ".show and .reading are for Sim::run")]
fn kiri_refuses_reading() {
    Sim::new(40, 5).reading().kiri(&["long.md"]);
}

/// `a.md` and `b.md` on a disk that holds `middle` between them in the
/// arguments, on a terminal that shows all three at once, so that they are
/// printed: the stream a terminal shows, standard output and standard
/// error as they came.
fn among_two(sim: Sim, middle: &str) -> Ran {
    sim.stderr_terminal()
        .file("a.md", "Alpha text.\n")
        .file("b.md", "Beta text.\n")
        .kiri(&["a.md", middle, "b.md"])
}

#[test]
fn a_file_that_cannot_be_shown_is_told_at_its_place_when_the_files_fit() {
    let ran = among_two(Sim::new(40, 24), "missing.md");
    assert!(
        matches!(ran.result, Some(Err(Failure::Told))),
        "{:?}",
        ran.result
    );
    assert!(ran.frames().is_empty(), "no pager: {:?}", ran.out);
    // As printed: told once, between the files around it, and not shown.
    let seen = ran.stream();
    let mut rest = seen.as_str();
    for part in ["Alpha text.", "kiri: missing.md: ", "b.md", "Beta text."] {
        let at = rest
            .find(part)
            .unwrap_or_else(|| panic!("{part}: {seen:?}"));
        rest = &rest[at + part.len()..];
    }
    assert_eq!(seen.matches("missing.md").count(), 1, "{seen:?}");
    assert!(!seen.contains('✗'), "{seen:?}");
}

#[test]
fn a_front_matter_warning_is_told_at_its_place_when_the_files_fit() {
    let invalid = include_str!("../../../tests/fixtures/front-matter-invalid.md");
    let ran = among_two(Sim::new(40, 40).file("c.md", invalid), "c.md");
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "no pager: {:?}", ran.out);
    // As printed: the warning comes after the file before it and before
    // its own file's header.
    let seen = ran.stream();
    let mut rest = seen.as_str();
    for part in ["Alpha text.", "kiri: c.md: front matter", "c.md", "b.md"] {
        let at = rest
            .find(part)
            .unwrap_or_else(|| panic!("{part}: {seen:?}"));
        rest = &rest[at + part.len()..];
    }
}

#[test]
fn a_screen_that_catches_the_signals_and_fails_tells_each_file_once_up_front() {
    let invalid = include_str!("../../../tests/fixtures/front-matter-invalid.md");
    let ran = Sim::new(40, 24)
        .stderr_terminal()
        .file("a.md", "Alpha text.\n")
        .file("b.md", "Beta text.\n")
        .file("c.md", invalid)
        .settings(|settings| settings.paging = Paging::Always)
        .screen_fails()
        .kiri(&["a.md", "missing.md", "c.md", "b.md"]);
    assert!(
        matches!(ran.result, Some(Err(Failure::Told))),
        "{:?}",
        ran.result
    );
    // The missing file and the warning are told up front, before anything
    // is printed, each once, in the order of the files.
    let stream = ran.stream();
    let printed = stream.find("Alpha text.").expect("the first file");
    for told in ["missing.md: ", "front matter"] {
        let at = stream.find(told).expect("told");
        assert!(at < printed, "{told}: {stream:?}");
    }
    assert_eq!(ran.err.matches("missing.md").count(), 1, "{:?}", ran.err);
    assert_eq!(ran.err.matches("front matter").count(), 1, "{:?}", ran.err);
    let missing = ran.err.find("missing.md");
    let warning = ran.err.find("front matter");
    assert!(missing < warning, "{:?}", ran.err);
}

#[test]
fn one_image_left_by_a_broken_configuration_is_printed_with_no_header_when_printed_after_all() {
    let icon = include_bytes!("../../../tests/fixtures/images/icon.png");
    let ran = Sim::new(40, 5)
        .caps(Capabilities::kitty(40))
        .file("a.md", "Alpha\n")
        .file_of("pic.png", icon)
        .settings_fail("config.toml: expected a value")
        .settings(|settings| settings.paging = Paging::Always)
        .no_keys()
        .kiri(&["a.md", "pic.png"]);
    assert!(
        matches!(ran.result, Some(Err(Failure::Told))),
        "{:?}",
        ran.result
    );
    assert!(ran.frames().is_empty(), "printed: {:?}", ran.out);
    assert_eq!(ran.out.matches("\x1b_Ga=T,").count(), 1, "{:?}", ran.out);
    // The one image left among the files has no header, so its name is not
    // in the output.
    assert_eq!(ran.err.matches("config.toml").count(), 1, "{:?}", ran.err);
    assert!(!plain(&ran.out).contains("pic.png"), "{:?}", ran.out);
}

#[test]
fn one_image_left_by_a_broken_configuration_is_paged_as_a_file_alone() {
    let icon = include_bytes!("../../../tests/fixtures/images/icon.png");
    let ran = Sim::new(40, 5)
        .caps(Capabilities::kitty(40))
        .file("a.md", "Alpha\n")
        .file_of("pic.png", icon)
        .settings_fail("config.toml: expected a value")
        .settings(|settings| settings.paging = Paging::Always)
        .keys(10, "q")
        .kiri(&["a.md", "pic.png"]);
    assert!(
        matches!(ran.result, Some(Err(Failure::Told))),
        "{:?}",
        ran.result
    );
    assert!(ran.err.contains("config.toml"), "{:?}", ran.err);
    // As a document on its own: named by the status line, without its place
    // among files.
    let first = &ran.texts()[0];
    assert!(first.contains(" pic.png "), "{first:?}");
    assert!(!first.contains("1/1"), "{first:?}");
}

/// The hand-written PDF of `tests/fixtures/pdf`, one page of text.
const ONE_PAGE_PDF: &[u8] = include_bytes!("../../../tests/fixtures/pdf/one-page.pdf");

#[test]
fn a_lone_pdf_that_is_piped_is_told_as_an_image_file_is() {
    let ran = Sim::new(40, 5)
        .file_of("one-page.pdf", ONE_PAGE_PDF)
        .piped()
        .kiri(&["one-page.pdf"]);
    assert!(
        matches!(ran.result, Some(Err(Failure::Told))),
        "{:?}",
        ran.result
    );
    assert_eq!(
        ran.err,
        "kiri: one-page.pdf: the terminal cannot show images\n"
    );
    assert_eq!(ran.out, "");
}

#[test]
fn a_pdf_among_two_files_that_is_piped_is_told_and_the_other_is_printed() {
    let ran = Sim::new(40, 5)
        .file("a.md", "# A\n\nalpha\n")
        .file_of("one-page.pdf", ONE_PAGE_PDF)
        .piped()
        .kiri(&["one-page.pdf", "a.md"]);
    assert!(
        matches!(ran.result, Some(Err(Failure::Told))),
        "{:?}",
        ran.result
    );
    assert_eq!(
        ran.err,
        "kiri: one-page.pdf: the terminal cannot show images\n"
    );
    assert!(plain(&ran.out).contains("alpha"), "{:?}", ran.out);
}

#[test]
fn standard_input_that_is_a_pdf_is_told_too() {
    let ran = Sim::new(40, 5)
        .stdin("%PDF-1.4\n%ascii header\n")
        .piped()
        .kiri(&["-"]);
    assert!(
        matches!(ran.result, Some(Err(Failure::Told))),
        "{:?}",
        ran.result
    );
    assert_eq!(ran.err, "kiri: <stdin>: the terminal cannot show images\n");
}

#[test]
fn a_binary_pdf_on_standard_input_is_told_as_a_pdf() {
    let pdf = b"%PDF-1.4\n\xe2\xe3\xcf\xd3\n1 0 obj\n<< >>\nendobj\n%%EOF\n";
    let ran = Sim::new(40, 5).stdin_bytes(pdf).piped().kiri(&["-"]);
    assert!(
        matches!(ran.result, Some(Err(Failure::Told))),
        "{:?}",
        ran.result
    );
    assert_eq!(ran.err, "kiri: <stdin>: the terminal cannot show images\n");
}

//! The route's paging and printing decisions in the simulated frontend:
//! whether a run pages or prints, what the pager shows of several files
//! and of one that cannot be shown, and what standard error gets. The
//! keys come at their times on the virtual clock.

use super::pdf_late::{DIAGRAM, diagram};
use super::{ended_showing, long, on_kitty, paragraphs, red};
use crate::frontend::Failure;
use crate::frontend::sim::{Sim, plain};
use crate::images::{ImageError, Source};
use crate::session::settings::Paging;
use crate::typeset::caps::Capabilities;
use crate::typeset::input::Input;
use std::time::Duration;

/// `front-matter-invalid.md`, whose front matter kiri warns about.
const INVALID: &str = include_str!("../../../tests/fixtures/front-matter-invalid.md");

#[test]
fn a_long_file_shown_as_text_is_paged_too() {
    let ran = Sim::new(40, 5)
        .file("long.md", &long())
        .format(Input::Text)
        .keys(10, "q")
        .kiri(&["long.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(!ran.frames().is_empty(), "paged: {:?}", ran.out);
    assert!(ran.texts()[0].contains("Line 1"), "{:?}", ran.texts());
    assert_eq!(ran.err, "");
}

#[test]
fn a_short_document_is_printed() {
    let ran = Sim::new(40, 24)
        .file("document.md", &paragraphs(3))
        .kiri(&["document.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "not paged: {:?}", ran.out);
    assert!(plain(&ran.out).contains("Line 3"), "{:?}", ran.out);
    assert_eq!(ran.err, "");
}

#[test]
fn p_pages_a_short_document() {
    let ran = Sim::new(40, 24)
        .file("document.md", &paragraphs(3))
        .settings(|settings| settings.paging = Paging::Always)
        .keys(10, "q")
        .kiri(&["document.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(!ran.frames().is_empty(), "paged: {:?}", ran.out);
}

#[test]
fn a_pipe_gets_the_document_printed_even_with_p() {
    let ran = Sim::new(40, 5)
        .file("long.md", &long())
        .piped()
        .settings(|settings| settings.paging = Paging::Always)
        .kiri(&["long.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(
        ran.frames().is_empty(),
        "no frame of the pager: {:?}",
        ran.out
    );
    assert!(plain(&ran.out).contains("Line 10"), "{:?}", ran.out);
    assert_eq!(ran.err, "");
}

#[test]
fn without_a_terminal_for_keys_p_prints_with_a_warning() {
    let ran = Sim::new(40, 5)
        .file("long.md", &long())
        .no_keys()
        .settings(|settings| settings.paging = Paging::Always)
        .kiri(&["long.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "{:?}", ran.out);
    assert!(plain(&ran.out).contains("Line 10"), "{:?}", ran.out);
    assert_eq!(
        ran.err,
        "kiri: no terminal to read keys from, so the document is printed\n"
    );
}

#[test]
fn several_files_are_paged_as_one_stream_under_their_names() {
    let ran = Sim::new(40, 8)
        .file("document.md", &paragraphs(3))
        .file("long.md", &long())
        .keys(10, "G")
        .keys(20, "g")
        .keys(30, "/")
        .keys(40, "Line 10\r")
        .keys(50, "q")
        .kiri(&["document.md", "long.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts = ran.texts();
    assert!(texts[0].contains("document.md"), "{texts:?}");
    assert!(!texts[0].contains("long.md"), "{texts:?}");
    // The end of the stream is the end of the last file.
    assert!(texts[1].contains("Line 10"), "{texts:?}");
    // Search goes on from the first file into the second.
    let last = texts.last().expect("a frame");
    assert!(last.contains("Line 10"), "{last}");
    assert!(last.contains("/Line 10 1/1"), "{last}");
    assert_eq!(ran.err, "");
}

#[test]
fn colon_n_moves_to_the_next_file_and_the_status_line_names_it() {
    let ran = Sim::new(40, 8)
        .file("document.md", &paragraphs(3))
        .file("long.md", &long())
        .keys(10, ":n")
        .keys(20, "q")
        .kiri(&["document.md", "long.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts = ran.texts();
    assert_eq!(texts.len(), 2, "{texts:?}");
    assert!(!texts[0].contains("long.md"), "{texts:?}");
    assert!(texts[1].contains("long.md"), "{texts:?}");
    assert!(!texts[1].contains("document.md"), "{texts:?}");
}

#[test]
fn a_file_that_cannot_be_shown_is_in_the_stream_under_its_header() {
    let ran = Sim::new(40, 8)
        .file("document.md", &paragraphs(3))
        .file("long.md", &long())
        .keys(10, ":n")
        .keys(20, "q")
        .kiri(&["document.md", "missing.md", "long.md"]);
    assert!(
        matches!(ran.result, Some(Err(Failure::Told))),
        "{:?}",
        ran.result
    );
    assert!(ran.err.starts_with("kiri: missing.md: "), "{:?}", ran.err);
    assert_eq!(ran.err.lines().count(), 1, "{:?}", ran.err);
    let texts = ran.texts();
    assert_eq!(texts.len(), 2, "{texts:?}");
    // :n goes to missing.md, its header and why it is not shown.
    assert!(texts[1].contains("missing.md"), "{texts:?}");
    assert!(texts[1].contains("No such file"), "{texts:?}");
    assert!(texts[1].contains(" missing.md [2/3] "), "{texts:?}");
}

#[test]
fn when_no_file_can_be_shown_the_pager_does_not_open() {
    let ran = Sim::new(40, 8)
        .settings(|settings| settings.paging = Paging::Always)
        .keys(10, "q")
        .kiri(&["nope1.md", "nope2.md"]);
    assert!(
        matches!(ran.result, Some(Err(Failure::Told))),
        "{:?}",
        ran.result
    );
    // An empty pager would wait for q.
    assert!(ran.frames().is_empty(), "{:?}", ran.out);
    assert!(ran.err.contains("nope1.md"), "{:?}", ran.err);
    assert!(ran.err.contains("nope2.md"), "{:?}", ran.err);
}

#[test]
fn a_front_matter_warning_is_on_stderr_and_in_the_pager_from_the_start() {
    let ran = Sim::new(40, 8)
        .file("invalid.md", INVALID)
        .settings(|settings| settings.paging = Paging::Always)
        .keys(10, "q")
        .kiri(&["invalid.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(
        ran.err.contains("kiri: front matter, line 4:"),
        "{:?}",
        ran.err
    );
    // The line is cut for a window of 40 columns, but starts as it does.
    let first = &ran.texts()[0];
    assert!(first.contains("\u{26a0} [:4] front matter: "), "{first}");
    assert!(first.contains("\u{26a0} 1"), "{first}");
}

#[test]
fn a_front_matter_warning_is_in_the_pager_for_a_file_alone_but_not_among_several() {
    let ran = Sim::new(40, 8)
        .file("invalid.md", INVALID)
        .settings(|settings| settings.paging = Paging::Always)
        .keys(10, "q")
        .kiri(&["invalid.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(
        ran.err.starts_with("kiri: front matter, line 4:"),
        "{:?}",
        ran.err
    );
    assert!(
        ran.texts()[0].contains("\u{26a0} [:4] front matter"),
        "{:?}",
        ran.texts()
    );

    let ran = Sim::new(40, 8)
        .file("invalid.md", INVALID)
        .file("document.md", &paragraphs(3))
        .settings(|settings| settings.paging = Paging::Always)
        .keys(10, "q")
        .kiri(&["invalid.md", "document.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(
        ran.err
            .starts_with("kiri: invalid.md: front matter, line 4:"),
        "{:?}",
        ran.err
    );
    assert!(!plain(&ran.out).contains('\u{26a0}'), "{:?}", ran.out);
}

/// An SVG image file `width` by `height` pixels, which kiri shows as an
/// image on its own.
pub(super) fn svg(width: u32, height: u32) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\">\
         <rect width=\"{width}\" height=\"{height}\" fill=\"red\"/></svg>"
    )
}

/// A window of `rows` rows on kitty, which draws images, with the image
/// files `a.svg`, `b.svg` and `c.svg` of `height` pixels each.
fn images(rows: u16, height: u32) -> Sim {
    let sim = super::on_kitty(rows);
    ["a.svg", "b.svg", "c.svg"]
        .iter()
        .fold(sim, |sim, name| sim.file(name, &svg(64, height)))
}

#[test]
fn image_files_together_longer_than_the_window_are_paged() {
    let ran = images(12, 64)
        .keys(10, "q")
        .kiri(&["a.svg", "b.svg", "c.svg"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(!ran.frames().is_empty(), "paged: {:?}", plain(&ran.out));
    assert!(ran.texts()[0].contains("a.svg"), "{:?}", ran.texts());
}

#[test]
fn image_files_that_fit_the_window_together_are_printed() {
    let ran = images(40, 16).kiri(&["a.svg", "b.svg", "c.svg"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "not paged: {:?}", plain(&ran.out));
    assert!(plain(&ran.out).contains("c.svg"), "{:?}", ran.out);
    // Each file's image is sent and placed.
    assert_eq!(ran.out.matches("\x1b_Ga=T,").count(), 3, "{:?}", ran.out);
}

#[test]
fn image_files_are_not_paged_with_paging_never() {
    let ran = images(12, 64)
        .settings(|settings| settings.paging = Paging::Never)
        .kiri(&["a.svg", "b.svg", "c.svg"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "not paged: {:?}", plain(&ran.out));
}

#[test]
fn an_image_and_a_code_file_are_paged_by_their_rows_together() {
    let code = "fn main() {}\n".repeat(6);
    let both = |window| {
        images(window, 32)
            .file("code.rs", &code)
            .keys(10, "q")
            .kiri(&["a.svg", "code.rs"])
            .quiet()
    };
    // Neither alone is longer than the window of 14 rows, together they
    // are.
    assert!(!both(14).frames().is_empty(), "paged");
    assert!(both(40).frames().is_empty(), "printed");
}

#[test]
fn an_image_alone_is_scaled_to_the_window_so_it_is_printed() {
    let ran = images(12, 4000).kiri(&["a.svg"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "not paged: {:?}", plain(&ran.out));
}

#[test]
fn an_image_from_standard_input_is_paged_only_when_paging_is_always() {
    let ran = super::on_kitty(12).stdin(&svg(64, 64)).kiri(&["-"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "not paged: {:?}", plain(&ran.out));
}

#[test]
fn an_image_that_is_printed_after_the_pager_did_not_open_looks_as_with_paging_never() {
    let print = |paging| {
        let ran = images(12, 64)
            .settings(move |settings| settings.paging = paging)
            .kiri(&["a.svg"])
            .quiet();
        assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
        ran.out
    };
    assert_eq!(print(Paging::Auto), print(Paging::Never));
}

#[test]
fn an_image_alone_printed_after_the_pager_did_not_open_has_no_page_of_a_paper_theme() {
    // A theme that paints its page, as the dark and light themes do.
    let print = |paging| {
        let ran = images(12, 64)
            .settings(move |settings| {
                settings.paging = paging;
                settings.theme.background = Some(crate::typeset::color::Color::Rgb(10, 20, 30));
            })
            .kiri(&["a.svg"])
            .quiet();
        assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
        ran.out
    };
    assert_eq!(print(Paging::Auto), print(Paging::Never));
}

/// A PNG image file `width` by `height` pixels.
pub(super) fn png(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbaImage::new(width, height);
    let mut bytes = std::io::Cursor::new(Vec::new());
    (image.write_to(&mut bytes, image::ImageFormat::Png)).expect("a PNG encodes");
    bytes.into_inner()
}

/// The making of an image file of a width and a height in pixels.
type Make = fn(u32, u32) -> Vec<u8>;

/// Whether the image files of `heights` pixels, each 64 pixels wide, made
/// by `make` and named with the extension `kind`, are paged in a window
/// of `rows` rows.
fn pages(kind: &str, make: Make, heights: &[u32], rows: u16) -> bool {
    let names: Vec<String> = (0..heights.len())
        .map(|at| format!("{at}.{kind}"))
        .collect();
    let sim = super::on_kitty(rows).keys(10, "q");
    let sim = names.iter().zip(heights).fold(sim, |sim, (name, height)| {
        sim.file_of(name, &make(64, *height))
    });
    let files: Vec<&str> = names.iter().map(String::as_str).collect();
    let ran = sim.kiri(&files).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    !ran.frames().is_empty()
}

#[test]
fn image_files_are_paged_exactly_when_their_rows_together_are_longer_than_the_window() {
    // For each set of image heights, the fewest rows of a window that
    // prints them: the pager opens when the window is one row less. The
    // rows of an SVG and a raster image of the same size are the same.
    let sets: [(&[u32], u16); 4] = [
        (&[16, 16], 11),
        (&[64, 64, 64], 26),
        (&[1, 1], 11),
        (&[32, 16, 8], 18),
    ];
    let kinds: [(&str, Make); 2] = [("svg", |w, h| svg(w, h).into_bytes()), ("png", png)];
    for (kind, make) in kinds {
        for (heights, rows) in sets {
            assert!(
                !pages(kind, make, heights, rows),
                "{kind} {heights:?} in {rows} rows"
            );
            assert!(
                pages(kind, make, heights, rows - 1),
                "{kind} {heights:?} in {} rows",
                rows - 1
            );
        }
    }
}

#[test]
fn image_files_are_read_one_at_a_time_when_they_are_printed() {
    let ran = images(40, 16).kiri(&["a.svg", "b.svg", "c.svg"]).quiet();
    assert!(ran.frames().is_empty(), "printed: {:?}", plain(&ran.out));
    // The last time each file is opened is to show it: only after the
    // image before it was written, so that no more than one is held.
    let last = |name: &str| ran.opened.iter().rfind(|(path, _)| path == name).unwrap().1;
    assert_eq!(last("a.svg"), 0, "{:?}", ran.opened);
    assert!(last("b.svg") > last("a.svg"), "{:?}", ran.opened);
    assert!(last("c.svg") > last("b.svg"), "{:?}", ran.opened);
}

#[test]
fn the_pager_shows_the_image_files_once_the_loads_have_read_them() {
    let ran = images(12, 64)
        .keys(10, "q")
        .kiri(&["a.svg", "b.svg", "c.svg"])
        .quiet();
    assert!(!ran.frames().is_empty(), "paged");
    // The image on the first screen is sent to the terminal, so it was read.
    // It comes after the pager has opened, so it is sent to be placed in a
    // second step, not transmitted and shown at once.
    assert!(ran.out.contains("\x1b_Ga=t,"), "{:?}", ran.frames().len());
}

#[test]
fn image_files_that_were_to_be_paged_but_cannot_are_printed_as_with_paging_never() {
    let print = |paging, keys: bool| {
        let sim = match keys {
            true => images(12, 64),
            false => images(12, 64).no_keys(),
        };
        let ran = sim
            .settings(move |settings| settings.paging = paging)
            .kiri(&["a.svg", "b.svg", "c.svg"])
            .quiet();
        assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
        ran.out
    };
    // Auto with no terminal to read keys from: the rows say to page, and
    // the files are printed as they are with paging never. That the images
    // are read one at a time is checked by the test of the files' reads.
    assert_eq!(print(Paging::Auto, false), print(Paging::Never, true));
}

/// A PNG image file `width` by `height` pixels whose end is missing: its
/// header can be read, but it cannot be decoded.
fn broken(width: u32, height: u32) -> Vec<u8> {
    let bytes = png(width, height);
    bytes[..bytes.len() - 20].to_vec()
}

#[test]
fn image_files_are_read_one_at_a_time_when_there_is_no_terminal_to_page_in() {
    let ran = images(12, 64)
        .no_keys()
        .kiri(&["a.svg", "b.svg", "c.svg"])
        .quiet();
    assert!(ran.frames().is_empty(), "printed: {:?}", plain(&ran.out));
    let last = |name: &str| ran.opened.iter().rfind(|(path, _)| path == name).unwrap().1;
    assert_eq!(last("a.svg"), 0, "{:?}", ran.opened);
    assert!(last("b.svg") > last("a.svg"), "{:?}", ran.opened);
    assert!(last("c.svg") > last("b.svg"), "{:?}", ran.opened);
}

#[test]
fn a_broken_image_file_is_told_once_when_the_files_are_printed_after_all() {
    let ran = super::on_kitty(12)
        .no_keys()
        .file_of("a.png", &broken(640, 640))
        .file_of("b.png", &broken(640, 640))
        .kiri(&["a.png", "b.png"]);
    assert!(
        matches!(ran.result, Some(Err(Failure::Told))),
        "{:?}",
        ran.result
    );
    assert!(ran.frames().is_empty(), "printed: {:?}", plain(&ran.out));
    assert_eq!(ran.err.matches("a.png").count(), 1, "{:?}", ran.err);
    assert_eq!(ran.err.matches("b.png").count(), 1, "{:?}", ran.err);
}

#[test]
fn an_image_file_that_cannot_be_decoded_is_an_error_in_the_pager_and_told_once() {
    // The header of a broken file can be read, so the pager does not know
    // that it is broken until the view gets near the file; it then shows the
    // reason as the file's error, and the reason is told once, after the
    // pager has quit, with a failure.
    let shown = |paging| {
        let ran = super::on_kitty(12)
            .settings(move |settings| settings.paging = paging)
            .keys(300, "q")
            .file("a.svg", &svg(64, 64))
            .file_of("b.png", &broken(640, 640))
            .kiri(&["b.png", "a.svg"]);
        // A file that failed ends kiri with a failure.
        assert!(matches!(ran.result, Some(Err(_))), "{:?}", ran.result);
        assert!(!ran.frames().is_empty(), "paged");
        assert_eq!(ran.err, "kiri: b.png: the image data is cut short\n");
        ran
    };
    let auto = shown(Paging::Auto);
    let always = shown(Paging::Always);
    assert!(
        auto.texts()
            .iter()
            .any(|text| text.contains("\u{2717} the image data is cut short")),
        "{:?}",
        auto.texts().len()
    );
    assert_eq!(auto.texts(), always.texts());
    // It is the error that is shown, not the placeholder of an image.
    let texts = auto.texts().join("\n");
    assert!(!texts.contains("[image: b.png]"), "{texts:?}");
}

#[test]
fn a_broken_image_file_far_from_the_view_fails_kiri_only_when_the_budget_has_no_room() {
    // 20 large photos before a broken one, and a view that stays at the top:
    // under a tight budget the broken file is not read and kiri does not
    // fail; with room for all of them, the loads read it in the background
    // and kiri fails, as the docs of the budget say.
    let names: Vec<String> = (0..20).map(|at| format!("f{at:02}.png")).collect();
    let run = |budget: u64| {
        let sim = names.iter().fold(super::on_kitty(12), |sim, name| {
            sim.file_of(name, &png(1000, 1000))
        });
        let mut files: Vec<&str> = names.iter().map(String::as_str).collect();
        files.push("z.png");
        sim.file_of("z.png", &broken(640, 640))
            .settings(move |settings| settings.image_budget = crate::config::ImageMemory(budget))
            .keys(600, "q")
            .kiri(&files)
    };
    let tight = run(1);
    assert!(matches!(tight.result, Some(Ok(()))), "{:?}", tight.result);
    assert!(tight.err.is_empty(), "{:?}", tight.err);
    let roomy = run(1000);
    assert!(matches!(roomy.result, Some(Err(_))), "{:?}", roomy.result);
    assert!(roomy.err.contains("z.png"), "{:?}", roomy.err);
}

#[test]
fn the_image_files_are_measured_before_anything_catches_ctrl_c() {
    // Ctrl-C ends kiri at once while it measures the files, so a signal
    // handler that is set before then, as a flag that is read only when the
    // pager asks for keys, leaves kiri deaf to it for as long as the files
    // take. Each file is opened twice before that: its head, then to
    // measure it.
    let ran = images(12, 64)
        .keys(300, "q")
        .kiri(&["a.svg", "b.svg", "c.svg"])
        .quiet();
    let names: Vec<&str> = ran.opened.iter().map(|(path, _)| path.as_str()).collect();
    let first = *ran.caught.first().expect("something catches the signals");
    let before = &names[..first];
    for name in ["a.svg", "b.svg", "c.svg"] {
        let count = before.iter().filter(|opened| **opened == name).count();
        assert_eq!(count, 2, "{name} before the first catch: {names:?}");
    }
}

/// The animated GIF of the fixtures.
const GIF: &[u8] = include_bytes!("../../../tests/fixtures/images/animated.gif");

#[test]
fn animated_image_files_that_are_printed_after_the_pager_did_not_open_show_one_frame() {
    // The pager measured the files and decided not to open: they are
    // printed, each as its first frame alone. The output is the same
    // whether the files were decoded with all their frames or not; that
    // they are not is only a saving, which no output tells.
    let ran = super::on_kitty(60)
        .file_of("a.gif", GIF)
        .file_of("b.gif", GIF)
        .kiri(&["a.gif", "b.gif"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "printed");
    assert_eq!(ran.out.matches("\x1b_Ga=T,").count(), 2, "{:?}", ran.out);
    assert!(!ran.out.contains("\x1b_Ga=f,"), "{:?}", ran.out);
    assert!(!ran.out.contains("\x1b_Ga=a,"), "{:?}", ran.out);
}

#[test]
fn what_is_told_of_the_files_comes_in_the_order_of_the_files() {
    // The warning of the first file is told when the pager opens, and then,
    // once the pager has quit, why the second, an image file that is broken
    // beyond its header, could not be shown: it is found when the view gets
    // near it.
    let told = |paging| {
        let ran = super::on_kitty(12)
            .settings(move |settings| settings.paging = paging)
            .keys(300, "q")
            .file("front.md", INVALID)
            .file_of("b.png", &broken(640, 640))
            .kiri(&["front.md", "b.png"]);
        assert!(!ran.frames().is_empty(), "paged");
        ran.err
    };
    let err = told(Paging::Auto);
    let (warning, error) = (err.find("front.md"), err.find("b.png"));
    assert!(warning.is_some() && warning < error, "{err:?}");
    assert_eq!(err.matches("b.png").count(), 1, "{err:?}");
    assert_eq!(err, told(Paging::Always));
}

#[test]
fn within_a_printed_file_the_front_matter_warning_comes_before_its_image_error() {
    let text = format!("{INVALID}\n\n![a](bad.png)\n");
    let sim = red(on_kitty(12).no_keys().file("doc.md", &text), "bad.png", 300);
    let error = ImageError::Corrupt("the body is broken".to_owned());
    let ran = sim
        .fails_to_decode("bad.png", error)
        .file("other.md", "Other\n")
        .kiri(&["doc.md", "other.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "printed: {:?}", ran.out);
    let warning = ran.err.find("front matter");
    let broken = ran.err.find("the body is broken");
    assert!(warning.is_some() && warning < broken, "{:?}", ran.err);
    assert_eq!(
        ran.err.matches("the body is broken").count(),
        1,
        "{:?}",
        ran.err
    );
}

#[test]
fn printed_after_all_the_stream_of_warnings_missing_files_and_images_with_no_keys() {
    let sim = on_kitty(12)
        .no_keys()
        .file("front.md", INVALID)
        .file_of("good.png", &png(16, 16))
        .file_of("broken.png", &broken(640, 640));
    let ran = sim.kiri(&["front.md", "missing.md", "good.png", "broken.png"]);
    assert!(
        matches!(ran.result, Some(Err(Failure::Told))),
        "{:?}",
        ran.result
    );
    insta::assert_snapshot!(ran.stream());
}

#[test]
fn printed_after_all_the_stream_when_the_pager_screen_fails() {
    let sim = on_kitty(12)
        .settings(|settings| settings.paging = Paging::Always)
        .screen_fails()
        .file("front.md", INVALID)
        .file_of("good.png", &png(16, 16))
        .file_of("broken.png", &broken(640, 640));
    let ran = sim.kiri(&["front.md", "missing.md", "good.png", "broken.png"]);
    assert!(
        matches!(ran.result, Some(Err(Failure::Told))),
        "{:?}",
        ran.result
    );
    insta::assert_snapshot!(ran.stream());
}

#[test]
fn a_drawn_diagram_alone_printed_with_paging_auto_is_snapshotted() {
    let picture = image::RgbaImage::from_pixel(20, 20, image::Rgba([255, 0, 0, 255]));
    let ran = on_kitty(40)
        .file("doc.md", &format!("```mermaid\n{DIAGRAM}```\n"))
        .settings(|settings| {
            let command = ["draw", "{input}", "{output}"].map(str::to_owned);
            (settings.diagram_commands).insert("mermaid".to_owned(), command.to_vec());
            settings.paging = Paging::Auto;
        })
        .loads_key(
            diagram(),
            Duration::ZERO,
            Ok(Source::Raster(picture.into())),
        )
        .kiri(&["doc.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    insta::assert_snapshot!(ran.stream());
}

#[test]
fn a_link_to_another_of_several_files_jumps_to_it_and_does_not_copy() {
    // The files get their paths in `session_of` (`pager.rs`); without them
    // the link would be copied, as one to a file that is not shown is.
    let filler: String = (1..=10).map(|n| format!("Filler {n}.\n\n")).collect();
    let ran = Sim::new(40, 8)
        .caps(crate::typeset::caps::Capabilities {
            cell_pixels: Some((10, 20)),
            ..crate::typeset::caps::Capabilities::kitty(40)
        })
        .file("a.md", "[b](b.md#second)\n\nAlpha.\n")
        .file(
            "b.md",
            &format!("Bravo.\n\n{filler}# Second\n\nUnder it.\n\n{filler}"),
        )
        .keys(10, "\t")
        .keys(20, "\r")
        .keys(30, "q")
        .kiri(&["a.md", "b.md"])
        .quiet();
    ended_showing(&ran, " b.md [2/2] ");
    let texts = ran.texts();
    assert!(
        !texts.iter().any(|text| text.contains("link copied")),
        "{texts:?}"
    );
    assert!(!ran.out.contains("\x1b]52;"), "{:?}", ran.out);
}

/// `icon.png`, a small picture that fits any window.
const ICON: &[u8] = include_bytes!("../../../tests/fixtures/images/icon.png");

/// The mouse wheel turned up one notch, as the terminal reports it with
/// SGR encoding: the pager scrolls three lines.
const WHEEL_UP: &str = "\x1b[<65;1;1M";

#[test]
fn the_wheel_scrolls_three_lines_in_the_pager() {
    let ran = (Sim::new(40, 5).file("long.md", &long()))
        .keys(10, WHEEL_UP)
        .keys(20, "q")
        .kiri(&["long.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts = ran.texts();
    assert_eq!(texts.len(), 2, "{texts:?}");
    // Three lines down: Line 1, the blank line after it and Line 2.
    assert!(!texts[0].contains("Line 4"), "{texts:?}");
    assert!(texts[1].contains("Line 4"), "{texts:?}");
    assert!(!texts[1].contains("Line 2"), "{texts:?}");
}

#[test]
fn a_pipe_gets_an_image_file_printed_even_with_p() {
    let caps = Capabilities::kitty(40);
    let piped = |paging| {
        (Sim::new(40, 5).caps(caps.clone()))
            .file_of("icon.png", ICON)
            .piped()
            .settings(move |settings| settings.paging = paging)
            .kiri(&["icon.png"])
    };
    let with_p = piped(Paging::Always);
    assert!(matches!(with_p.result, Some(Ok(()))), "{:?}", with_p.result);
    assert!(with_p.frames().is_empty(), "paged: {:?}", with_p.out);
    assert_eq!(
        with_p.out.matches("\x1b_Ga=T,").count(),
        1,
        "{:?}",
        with_p.out
    );
    let without = piped(Paging::Auto);
    assert_eq!(with_p.out, without.out);
}

#[test]
fn without_a_terminal_for_keys_p_prints_an_image_file_as_without_it() {
    // Larger than the window, so that the window decides its size: the
    // cells are 10 by 20 pixels, as the window of 40 by 5 cells is 400 by
    // 100 pixels.
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(40)
    };
    let big = png(800, 400);
    let on_its_own = |paging| {
        (Sim::new(40, 5).caps(caps.clone()))
            .file_of("a.png", &big)
            .no_keys()
            .settings(move |settings| settings.paging = paging)
            .kiri(&["a.png"])
    };
    let with_p = on_its_own(Paging::Always);
    assert!(matches!(with_p.result, Some(Ok(()))), "{:?}", with_p.result);
    assert!(with_p.frames().is_empty(), "paged: {:?}", with_p.out);
    assert_eq!(
        with_p.out.matches("\x1b_Ga=T,").count(),
        1,
        "{:?}",
        with_p.out
    );
    assert_eq!(
        with_p.err,
        "kiri: no terminal to read keys from, so the document is printed\n"
    );
    let auto = on_its_own(Paging::Auto);
    assert_eq!(with_p.out, auto.out);
}

#[test]
fn photos_are_paged_by_the_size_their_headers_tell() {
    // Two photos whose EXIF orientation turns them: the pager opens, or
    // not, by the size they have once turned, which their headers tell, so
    // they need not be decoded to decide.
    let six = include_bytes!("../../../tests/fixtures/images/exif-6.jpg");
    let eight = include_bytes!("../../../tests/fixtures/images/exif-8.jpg");
    let photos = |rows| (on_kitty(rows).file_of("exif-6.jpg", six)).file_of("exif-8.jpg", eight);
    let names = ["exif-6.jpg", "exif-8.jpg"];
    let printed = photos(60).kiri(&names);
    assert!(
        matches!(printed.result, Some(Ok(()))),
        "{:?}",
        printed.result
    );
    assert!(printed.frames().is_empty(), "paged: {:?}", printed.out);
    assert_eq!(
        printed.out.matches("\x1b_Ga=T,").count(),
        2,
        "{:?}",
        printed.out
    );
    let paged = photos(5).keys(10, "q").kiri(&names);
    assert!(matches!(paged.result, Some(Ok(()))), "{:?}", paged.result);
    assert!(!paged.frames().is_empty(), "printed: {:?}", paged.out);
}

#[test]
fn p_pages_image_files_that_fit_the_window_and_big_p_prints_long_ones() {
    let files = |rows| (on_kitty(rows).file_of("a.png", ICON)).file_of("b.png", ICON);
    let names = ["a.png", "b.png"];
    let paged = files(60)
        .settings(|s| s.paging = Paging::Always)
        .keys(10, "q")
        .kiri(&names);
    assert!(matches!(paged.result, Some(Ok(()))), "{:?}", paged.result);
    assert!(!paged.frames().is_empty(), "printed: {:?}", paged.out);
    let printed = files(5).settings(|s| s.paging = Paging::Never).kiri(&names);
    assert!(
        matches!(printed.result, Some(Ok(()))),
        "{:?}",
        printed.result
    );
    assert!(printed.frames().is_empty(), "paged: {:?}", printed.out);
    assert_eq!(
        printed.out.matches("\x1b_Ga=T,").count(),
        2,
        "{:?}",
        printed.out
    );
}

#[test]
fn image_files_with_a_document_are_paged_when_they_are_long() {
    let ran = (on_kitty(5).file_of("a.png", ICON))
        .file("document.md", &paragraphs(3))
        .file_of("b.png", ICON)
        .keys(10, "q")
        .kiri(&["a.png", "document.md", "b.png"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(!ran.frames().is_empty(), "printed: {:?}", ran.out);
}

#[test]
fn p_pages_an_image_from_standard_input() {
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\"/>\n";
    let format = || Input::Image(crate::typeset::images::Format::Svg);
    let printed = (on_kitty(5).stdin(svg)).format(format()).kiri(&["-"]);
    assert!(
        matches!(printed.result, Some(Ok(()))),
        "{:?}",
        printed.result
    );
    assert!(printed.frames().is_empty(), "paged: {:?}", printed.out);
    let paged = (on_kitty(5).stdin(svg))
        .format(format())
        .settings(|s| s.paging = Paging::Always)
        .keys(10, "q")
        .kiri(&["-"]);
    assert!(matches!(paged.result, Some(Ok(()))), "{:?}", paged.result);
    assert!(!paged.frames().is_empty(), "printed: {:?}", paged.out);
    assert!(
        paged.texts()[0].contains(" <stdin> "),
        "{:?}",
        paged.texts()
    );
}

#[test]
fn an_image_file_on_its_own_is_scaled_to_the_window_and_paged_only_with_p() {
    let alone = (on_kitty(5).file_of("a.png", ICON)).kiri(&["a.png"]);
    assert!(matches!(alone.result, Some(Ok(()))), "{:?}", alone.result);
    assert!(alone.frames().is_empty(), "paged: {:?}", alone.out);
    assert_eq!(
        alone.out.matches("\x1b_Ga=T,").count(),
        1,
        "{:?}",
        alone.out
    );
    let paged = (on_kitty(5).file_of("a.png", ICON))
        .settings(|settings| settings.paging = Paging::Always)
        .keys(10, "r")
        .keys(20, "q")
        .kiri(&["a.png"]);
    assert!(matches!(paged.result, Some(Ok(()))), "{:?}", paged.result);
    assert!(!paged.frames().is_empty(), "printed: {:?}", paged.out);
    assert_eq!(
        paged.out.matches("\x1b_Ga=T,").count(),
        1,
        "{:?}",
        paged.out
    );
    // The status line of a file on its own, without its place among files.
    let texts = paged.texts();
    assert!(texts[0].contains(" a.png "), "{texts:?}");
    assert!(!texts[0].contains("1/1"), "{texts:?}");
    assert!(
        texts.iter().any(|text| text.contains("nothing to reload")),
        "{texts:?}"
    );
}

#[test]
fn with_paging_always_image_files_among_several_are_read_once_the_pager_has_opened() {
    // As for the files that the paging decides: only their headers are read
    // before the pager opens, so files whose bodies are broken do not stop
    // it from opening. (This inverts the pin that `-p` read them all first.)
    let ran = super::on_kitty(12)
        .settings(|settings| settings.paging = Paging::Always)
        .keys(300, "q")
        .file_of("a.png", &broken(640, 640))
        .file_of("b.png", &broken(640, 640))
        .kiri(&["a.png", "b.png"]);
    assert!(!ran.frames().is_empty(), "the pager opened");
    assert!(matches!(ran.result, Some(Err(_))), "{:?}", ran.result);
    // Each file's reason is told once.
    assert_eq!(ran.err.matches("a.png").count(), 1, "{:?}", ran.err);
    assert_eq!(ran.err.matches("b.png").count(), 1, "{:?}", ran.err);
}

#[test]
fn image_files_named_on_the_command_line_are_shown_with_images_off() {
    // `images = off` is about the pictures inside documents.
    let ran = images(12, 64)
        .settings(|settings| settings.images = crate::session::settings::ImageMode::Off)
        .keys(10, "q")
        .kiri(&["a.svg", "b.svg", "c.svg"])
        .quiet();
    assert!(!ran.frames().is_empty(), "paged");
    assert!(ran.out.contains("\x1b_Ga=t,"), "{:?}", ran.frames().len());
}

#[test]
fn many_image_files_are_read_near_the_view_and_within_the_budget() {
    // 24 files of 4 MB decoded each, under a budget of 1 MB: they are all
    // measured, and the ones near the view are decoded, no more of them
    // than the view protects. The pager opens before any is read.
    let names: Vec<String> = (0..24).map(|at| format!("f{at:02}.png")).collect();
    let sim = names.iter().fold(super::on_kitty(24), |sim, name| {
        sim.file_of(name, &png(1000, 1000))
    });
    let files: Vec<&str> = names.iter().map(String::as_str).collect();
    let ran = sim
        .settings(|settings| settings.image_budget = crate::config::ImageMemory(1))
        .keys(300, "q")
        .kiri(&files)
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    // The header of each is read before the pager opens, which is all the
    // pager needs to lay them out.
    let headers: std::collections::BTreeSet<_> = (ran.opened.iter())
        .filter(|(_, written)| *written == 0)
        .map(|(path, _)| path)
        .collect();
    assert_eq!(headers.len(), 24, "{:?}", ran.opened);
    // Only the pictures near the view are decoded.
    let decoded: Vec<_> = ran.fetched.iter().map(|(path, _)| path).collect();
    assert!(!decoded.is_empty(), "the first file is decoded");
    assert!(
        decoded.len() <= 4,
        "only the files near the view: {decoded:?}"
    );
    let frames = ran.frames();
    assert!(!frames.is_empty(), "paged");
    // The first frame tells that a picture is still being read.
    assert!(
        plain(frames[0]).contains("[rendering"),
        "{:?}",
        ran.texts().len()
    );
    assert!(ran.out.contains("\x1b_Ga=t,"), "the first file is shown");
}

#[cfg(feature = "full")]
#[test]
fn image_files_of_a_format_forced_without_a_signature_are_shown_as_that_format() {
    // A TGA has no signature, so a job that decodes by the bytes cannot tell
    // it, and a name that does not say it does not either: such files are
    // read with the forced format, as `--format tga` says.
    let tga = {
        let image = image::RgbaImage::new(64, 64);
        let mut bytes = std::io::Cursor::new(Vec::new());
        (image.write_to(&mut bytes, image::ImageFormat::Tga)).expect("a TGA encodes");
        bytes.into_inner()
    };
    let ran = super::on_kitty(12)
        .format(Input::Image(crate::typeset::images::Format::Raster(
            image::ImageFormat::Tga,
        )))
        .keys(300, "q")
        .file_of("a.img", &tga)
        .file_of("b.img", &tga)
        .kiri(&["a.img", "b.img"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
}

#[test]
fn what_is_told_of_documents_and_image_files_comes_in_the_order_of_the_files() {
    // An image file with a cut-short body first, then a document whose
    // picture is missing: both are found after the pager has opened, and
    // told once it has quit, the file's reason first.
    let ran = super::on_kitty(12)
        .settings(|settings| {
            settings.initial_load = crate::session::settings::InitialLoad::Background
        })
        .keys(300, "q")
        .file_of("a.png", &broken(640, 640))
        .file("notes.md", "![gone](gone.png)\n")
        .loads(
            "gone.png",
            std::time::Duration::ZERO,
            Err(crate::images::ImageError::Remote),
        )
        .kiri(&["a.png", "notes.md"]);
    let err = ran.err;
    let (file, document) = (err.find("a.png"), err.find("notes.md"));
    assert!(file.is_some() && document.is_some(), "{err:?}");
    assert!(file < document, "{err:?}");
}

#[test]
fn the_copy_icon_is_in_the_pager_alone_and_only_with_the_mouse() {
    let code = "```sh\nmake build\n```\n";
    for (mouse, paging, shown) in [
        (true, Paging::Always, true),
        (false, Paging::Always, false),
        (true, Paging::Never, false),
        (false, Paging::Never, false),
        // The document fits in the window, so it is printed.
        (true, Paging::Auto, false),
    ] {
        let ran = Sim::new(40, 8)
            .file("document.md", code)
            .settings(move |settings| {
                settings.paging = paging;
                settings.mouse = mouse;
            })
            .keys(10, "q")
            .kiri(&["document.md"]);
        assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
        let text = match ran.frames().is_empty() {
            true => plain(&ran.out),
            false => ran.texts().concat(),
        };
        assert!(text.contains("make build"), "{text:?}");
        assert_eq!(text.contains('⧉'), shown, "{mouse} {paging:?}: {text:?}");
    }
}

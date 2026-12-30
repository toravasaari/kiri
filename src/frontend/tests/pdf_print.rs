//! A PDF printed without the pager: under `paging = never`, or under
//! `paging = auto` when the pager does not open. Its pages are drawn one at a
//! time by the worker and printed in order, a blank line apart. The workers
//! and the pictures are fake (`Sim::worker`, `Sim::loads_page`).

use std::cell::Cell;
use std::time::Duration;

use super::on_kitty;
use super::pdf::{SIZES, drawn_width, picture};
use crate::config::Zoom;
use crate::frontend::Failure;
use crate::frontend::loads::Guard;
use crate::frontend::print::{Held, print_pdf_pages};
use crate::frontend::route::Show;
use crate::frontend::sim::{Ran, Sim, by_page, drawing, opening, plain};
use crate::images::{ImageError, Source};
use crate::load::worker::handle::Rules;
use crate::load::worker::limits::Limits;
use crate::load::worker::protocol::Source as PdfSource;
use crate::load::worker::share::Share;
use crate::load::worker::workers::PdfWorkers;
use crate::present::adapter::Sending;
use crate::session::settings::Paging;
use crate::typeset::caps::Capabilities;
use crate::typeset::images::page_links::LinkMarks;
use crate::typeset::images::size::{PageRoom, page_rows};
use crate::typeset::inputs::Inputs;
use crate::typeset::model::{Block, Document, PdfPage};

/// The fixture of three pages, which the fake workers stand in for.
const THREE_PAGES: &[u8] = include_bytes!("../../../tests/fixtures/pdf/three-pages.pdf");

/// The rows a page of `points` takes in a window of kitty 40 columns wide,
/// which its picture is placed on: each page of [`SIZES`] takes a number of
/// its own, which tells which page a picture is.
fn rows_of(points: (f32, f32)) -> usize {
    let points = (f64::from(points.0), f64::from(points.1));
    page_rows(points, PageRoom::of(&Capabilities::kitty(40)))
}

/// The PDF on a kitty window of 40 columns and `rows` rows, printed with
/// `paging`, whose pages of `sizes` come as [`picture`]s.
fn printed(rows: u16, paging: Paging, sizes: &[(f32, f32)]) -> Sim {
    let mut sim = on_kitty(rows)
        .settings(move |settings| settings.paging = paging)
        .file_of("three-pages.pdf", THREE_PAGES)
        .worker(&opening(sizes));
    for (at, &size) in sizes.iter().enumerate() {
        let after = Duration::from_millis(10);
        sim = sim.loads_page(at + 1, drawn_width(size), after, Ok(picture(size)));
    }
    sim
}

/// The pages whose pictures are sent in `out`, in order, by number among
/// `sizes`, each told by the rows it is placed on ([`rows_of`]).
fn pages_sent(out: &str, sizes: &[(f32, f32)]) -> Vec<usize> {
    (out.split("\x1b_G").skip(1))
        .filter(|command| command.starts_with("a=T,"))
        .filter_map(|command| {
            let keys = command.split(';').next()?;
            let rows = keys.split(',').find_map(|key| key.strip_prefix("r="))?;
            let rows = rows.parse::<usize>().ok()?;
            let at = sizes.iter().position(|&size| rows_of(size) == rows)?;
            Some(at + 1)
        })
        .collect()
}

/// The piece numbers, the `p=` of each `a=p` placement, in `out`, in order.
fn pieces_numbered(out: &str) -> Vec<u32> {
    (out.split("\x1b_G").skip(1))
        .filter(|command| command.starts_with("a=p,"))
        .filter_map(|command| {
            let keys = command.split(';').next()?;
            keys.split(',')
                .find_map(|key| key.strip_prefix("p=")?.parse().ok())
        })
        .collect()
}

/// Asserts that the run ended well and told nothing.
#[track_caller]
fn fine(ran: &Ran) {
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert_eq!(ran.err, "");
}

#[test]
fn with_paging_never_every_page_is_printed_in_order() {
    let ran = printed(10, Paging::Never, &SIZES).kiri(&["three-pages.pdf"]);
    fine(&ran);
    assert_eq!(pages_sent(&ran.out, &SIZES), [1, 2, 3], "{:?}", ran.out);
    assert!(ran.frames().is_empty(), "not paged");
}

#[test]
fn the_pages_pieces_are_numbered_apart() {
    use crate::typeset::caps::{Graphics, Playback};
    // Where pictures are placed, as pieces that each take a number.
    let placed = Capabilities {
        graphics: Graphics::kitty_placed(),
        playback: Playback::None,
        scroll: false,
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(40)
    };
    let ran = printed(10, Paging::Never, &SIZES)
        .caps(placed)
        .kiri(&["three-pages.pdf"]);
    fine(&ran);
    let numbers = pieces_numbered(&ran.out);
    let mut apart = numbers.clone();
    apart.sort_unstable();
    apart.dedup();
    assert!(numbers.len() >= 3, "{numbers:?} in {:?}", ran.out);
    assert_eq!(apart.len(), numbers.len(), "{numbers:?}");
}

#[test]
fn printed_pages_follow_one_another_with_no_blank_line() {
    // Two drawn pages: the second starts on the row after the first ends,
    // as in the pager, so the text is as many rows as the two pages take.
    let sizes = &SIZES[..2];
    let ran = printed(10, Paging::Never, sizes).kiri(&["three-pages.pdf"]);
    fine(&ran);
    let text = plain(&ran.out);
    let lines: Vec<&str> = text.lines().collect();
    let first = rows_of(sizes[0]);
    assert_eq!(lines.len(), first + rows_of(sizes[1]), "{text:?}");
    assert_ne!(lines[first - 1].trim(), "", "{text:?}");
    assert_ne!(lines[first].trim(), "", "{text:?}");
}

#[test]
fn with_paging_auto_a_landscape_page_in_a_tall_window_is_printed() {
    let landscape = [(842.0, 595.0)];
    let ran = printed(60, Paging::Auto, &landscape).kiri(&["three-pages.pdf"]);
    fine(&ran);
    assert!(ran.frames().is_empty(), "the pager did not open");
    assert_eq!(pages_sent(&ran.out, &landscape), [1], "{:?}", ran.out);
}

#[test]
fn a_page_the_worker_fails_prints_why_and_the_next_page_prints() {
    use crate::load::worker::failure::Failure as Why;
    let sizes = &SIZES[..2];
    let error = ImageError::Page(Why::Undrawn("no box".into()).to_string());
    let (first, second) = (drawn_width(sizes[0]), drawn_width(sizes[1]));
    let ran = on_kitty(10)
        .settings(|settings| settings.paging = Paging::Never)
        .file_of("three-pages.pdf", THREE_PAGES)
        .worker(&opening(sizes))
        .loads_page(1, first, Duration::ZERO, Err(error))
        .loads_page(2, second, Duration::ZERO, Ok(picture(sizes[1])))
        .kiri(&["three-pages.pdf"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let text = plain(&ran.out);
    let told = "page 1: could not be drawn: no box";
    assert!(text.contains(told), "{text:?}");
    assert_eq!(pages_sent(&ran.out, sizes), [2], "{:?}", ran.out);
}

#[test]
fn a_page_the_worker_fails_is_told_on_stderr_once() {
    use crate::load::worker::failure::Failure as Why;
    let error = ImageError::Page(Why::Undrawn("no box".into()).to_string());
    let width = |at: usize| drawn_width(SIZES[at]);
    let ran = on_kitty(10)
        .settings(|settings| settings.paging = Paging::Never)
        .file_of("three-pages.pdf", THREE_PAGES)
        .worker(&opening(&SIZES))
        .loads_page(1, width(0), Duration::ZERO, Ok(picture(SIZES[0])))
        .loads_page(2, width(1), Duration::ZERO, Err(error))
        .loads_page(3, width(2), Duration::ZERO, Ok(picture(SIZES[2])))
        .kiri(&["three-pages.pdf"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert_eq!(ran.err.matches("no box").count(), 1, "{:?}", ran.err);
    assert!(ran.err.contains("page 2"), "{:?}", ran.err);
    assert_eq!(ran.err.lines().count(), 1, "{:?}", ran.err);
    assert_eq!(pages_sent(&ran.out, &SIZES), [1, 3], "{:?}", ran.out);
}

/// Run on its own by [`ctrl_c_while_a_page_waits_ends_the_print`]: SIGINT
/// arrives as the wait for the second page begins.
#[test]
#[ignore = "run in a process of its own"]
fn sigint_while_the_second_page_waits__child() {
    use crate::frontend::sim::Raise;
    let ran = printed(10, Paging::Never, &SIZES)
        .raising(signal_hook::consts::SIGINT, Raise::Wait(2))
        .kiri(&["three-pages.pdf"]);
    assert!(
        matches!(ran.result, Some(Err(Failure::Signal(2)))),
        "{:?}",
        ran.result
    );
    assert_eq!(pages_sent(&ran.out, &SIZES), [1], "{:?}", ran.out);
}

/// Run on its own by [`ctrl_c_while_a_page_is_written_stops_after_it`]:
/// SIGINT arrives as the second page's picture is written.
#[test]
#[ignore = "run in a process of its own"]
fn sigint_while_the_second_page_is_written__child() {
    use crate::frontend::sim::Raise;
    let ran = printed(10, Paging::Never, &SIZES)
        .raising(signal_hook::consts::SIGINT, Raise::Picture(2))
        .kiri(&["three-pages.pdf"]);
    assert!(
        matches!(ran.result, Some(Err(Failure::Signal(2)))),
        "{:?}",
        ran.result
    );
    // The page being written is finished, and no page follows it.
    assert_eq!(pages_sent(&ran.out, &SIZES), [1, 2], "{:?}", ran.out);
}

/// As above, as the last page is written: the signal is not lost.
#[test]
#[ignore = "run in a process of its own"]
fn sigint_while_the_last_page_is_written__child() {
    use crate::frontend::sim::Raise;
    let ran = printed(10, Paging::Never, &SIZES)
        .raising(signal_hook::consts::SIGINT, Raise::Picture(3))
        .kiri(&["three-pages.pdf"]);
    assert!(
        matches!(ran.result, Some(Err(Failure::Signal(2)))),
        "{:?}",
        ran.result
    );
    assert_eq!(pages_sent(&ran.out, &SIZES), [1, 2, 3], "{:?}", ran.out);
}

#[test]
fn ctrl_c_while_a_page_is_written_stops_after_it() {
    super::wait::passes_alone_in(
        "pdf_print",
        "sigint_while_the_second_page_is_written__child",
    );
}

#[test]
fn ctrl_c_while_the_last_page_is_written_is_not_lost() {
    super::wait::passes_alone_in("pdf_print", "sigint_while_the_last_page_is_written__child");
}

#[test]
fn ctrl_c_while_a_page_waits_ends_the_print() {
    super::wait::passes_alone_in("pdf_print", "sigint_while_the_second_page_waits__child");
}

#[test]
fn printed_pages_are_their_size_at_the_zoom_in_the_middle_of_the_window() {
    // At 50 % A4 is 397 pixels wide, the landscape page fills the window's
    // 400, and the tall page is 200, in the middle of the 40 columns.
    let widths = [397, 400, 200];
    let mut sim = on_kitty(10)
        .settings(|settings| {
            settings.paging = Paging::Never;
            settings.zoom = Zoom(50);
        })
        .file_of("three-pages.pdf", THREE_PAGES)
        .worker(&opening(&SIZES));
    for (at, width) in widths.into_iter().enumerate() {
        let picture = image::RgbaImage::new(width, 100);
        let picture = Source::Raster(picture.into());
        sim = sim.loads_page(at + 1, width, Duration::from_millis(10), Ok(picture));
    }
    let ran = sim.kiri(&["three-pages.pdf"]);
    fine(&ran);
    let text = plain(&ran.out);
    assert!(
        text.lines().any(|line| line.starts_with("          ")),
        "{text:?}"
    );
}

/// Prints a PDF whose worker draws its three pages, each after the line
/// `notes` gives it.
fn printed_by_the_worker(notes: [&str; 3]) -> Ran {
    let script = drawing(&SIZES, &by_page(notes));
    on_kitty(10)
        .settings(|settings| settings.paging = Paging::Never)
        .file_of("three-pages.pdf", THREE_PAGES)
        .worker(&script)
        .pages_from_the_worker()
        .kiri(&["three-pages.pdf"])
}

#[test]
fn a_region_with_no_font_is_told_once_after_the_last_page() {
    let ran = printed_by_the_worker([
        r"NOTE 0 Korea1\n",
        r"NOTE 0 Japan1 Korea1\n",
        r"NOTE 0 GB1 CNS1\n",
    ]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let told: Vec<&str> = ran.err.lines().collect();
    let said = |language: &str| {
        format!("kiri: {language} text is left out: no {language} font is installed")
    };
    let languages = [
        "Japanese",
        "Simplified Chinese",
        "Traditional Chinese",
        "Korean",
    ];
    assert_eq!(told, languages.map(said), "{:?}", ran.err);
    // Nothing is written after them, so they follow the last page.
    assert!(ran.stream().ends_with(&ran.err), "told before a page");
}

#[test]
fn pages_that_lack_no_font_tell_nothing() {
    let ran = printed_by_the_worker(["", "", ""]);
    fine(&ran);
}

/// The error of a page the worker cannot draw, as the worker reports it.
fn undrawn() -> ImageError {
    use crate::load::worker::failure::Failure as Why;
    ImageError::Page(Why::Undrawn("no box".into()).to_string())
}

/// The three pages of [`SIZES`] on a kitty window, paged never: page `n` is
/// drawn when `drawn[n - 1]` is set, and fails otherwise.
fn printed_drawn(drawn: [bool; 3]) -> Ran {
    let mut sim = on_kitty(10)
        .settings(|settings| settings.paging = Paging::Never)
        .file_of("three-pages.pdf", THREE_PAGES)
        .worker(&opening(&SIZES));
    for (at, &ok) in drawn.iter().enumerate() {
        let width = drawn_width(SIZES[at]);
        let result = if ok {
            Ok(picture(SIZES[at]))
        } else {
            Err(undrawn())
        };
        sim = sim.loads_page(at + 1, width, Duration::ZERO, result);
    }
    sim.kiri(&["three-pages.pdf"])
}

/// Whether a line of `text` is the one that tells page `number` failed.
fn told(lines: &[&str], number: usize) -> Option<usize> {
    let told = format!("page {number}: could not be drawn");
    lines.iter().position(|line| line.contains(&told))
}

#[test]
fn a_failed_first_page_stands_apart_from_the_drawn_page_after_it() {
    let ran = printed_drawn([false, true, true]);
    ended_well(&ran);
    let text = plain(&ran.out);
    let lines: Vec<&str> = text.lines().collect();
    let (second, third) = (rows_of(SIZES[1]), rows_of(SIZES[2]));
    assert_eq!(told(&lines, 1), Some(0), "{text:?}");
    assert_eq!(lines.len(), 2 + second + third, "{text:?}");
    assert_eq!(
        lines[1].trim(),
        "",
        "a blank line after the failed page: {text:?}"
    );
    assert_ne!(lines[2].trim(), "", "{text:?}");
    assert_ne!(
        lines[1 + second].trim(),
        "",
        "two drawn pages touch: {text:?}"
    );
    assert_ne!(lines[2 + second].trim(), "", "{text:?}");
}

#[test]
fn a_failed_page_in_the_middle_stands_apart_on_both_sides() {
    let ran = printed_drawn([true, false, true]);
    ended_well(&ran);
    let text = plain(&ran.out);
    let lines: Vec<&str> = text.lines().collect();
    let (first, third) = (rows_of(SIZES[0]), rows_of(SIZES[2]));
    assert_eq!(told(&lines, 2), Some(first + 1), "{text:?}");
    assert_eq!(lines.len(), first + 3 + third, "{text:?}");
    assert_eq!(lines[first].trim(), "", "{text:?}");
    assert_eq!(lines[first + 2].trim(), "", "{text:?}");
    assert_ne!(lines[first - 1].trim(), "", "{text:?}");
}

#[test]
fn two_failed_pages_in_a_row_each_stand_apart() {
    let ran = printed_drawn([false, false, true]);
    ended_well(&ran);
    let text = plain(&ran.out);
    let lines: Vec<&str> = text.lines().collect();
    let third = rows_of(SIZES[2]);
    assert_eq!(told(&lines, 1), Some(0), "{text:?}");
    assert_eq!(told(&lines, 2), Some(2), "{text:?}");
    assert_eq!(lines.len(), 4 + third, "{text:?}");
    assert_eq!(lines[1].trim(), "", "{text:?}");
    assert_eq!(lines[3].trim(), "", "{text:?}");
}

/// Asserts that the run ended well; what it told on stderr is not checked.
#[track_caller]
fn ended_well(ran: &Ran) {
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
}

#[test]
fn printed_pages_have_the_frames_of_the_setting() {
    // One link, with a frame of the PDF's own and without one.
    let printed = |marks: LinkMarks, line: &str| {
        let script = drawing(&SIZES, &by_page([line, "", ""]));
        let ran = on_kitty(10)
            .settings(move |settings| {
                settings.paging = Paging::Never;
                settings.pdf_links = marks;
            })
            .file_of("three-pages.pdf", THREE_PAGES)
            .worker(&script)
            .pages_from_the_worker()
            .kiri(&["three-pages.pdf"]);
        fine(&ran);
        ran.out
    };
    let framed = r"LINKS 32 1\n3:ff0000 1 10 10 90 30 page 2 0\n";
    let bare = r"LINKS 25 1\n- 1 10 10 90 30 page 2 0\n";
    let off = printed(LinkMarks::Off, framed);
    assert_eq!(off, printed(LinkMarks::Off, bare));
    assert_eq!(off, printed(LinkMarks::Document, bare));
    assert_ne!(off, printed(LinkMarks::Document, framed));
    assert_ne!(off, printed(LinkMarks::All, framed));
    assert_ne!(off, printed(LinkMarks::All, bare));
}

#[test]
fn the_pages_of_document_2_are_drawn_by_its_worker_and_printed() {
    let sim = Sim::new(40, 10)
        .caps(Capabilities::kitty(40))
        .pages_from_the_worker();
    sim.with_files(|files, caps| {
        let rules = Rules::of(Limits {
            cpu: 1,
            heap: 1 << 30,
        });
        let source = PdfSource::Path("b.pdf".into());
        let worker = Share::fake(source, &drawing(&SIZES, ":"), rules).expect("a handle");
        let document = Document::new(vec![Block::PdfPage(PdfPage::new(1, 595.0, 842.0))]);
        let (sending, failed) = (Sending::default(), Cell::new(false));
        let show = Show {
            context: files.context,
            sending: &sending,
            settings: files.settings,
            adjusted: files.adjusted,
            lone: false,
            failed: &failed,
        };
        let mut inputs = Inputs::new(caps.clone());
        let held = Held::new(files.context.platform, sending);
        let (mut next, mut out) = (0, Vec::new());
        let workers = PdfWorkers::one(2, worker);
        let pages = (&document, 2, "b.pdf", &workers);
        let counter = (&held, &mut next);
        let mut guard = Guard::default();
        let printed = print_pdf_pages(&show, pages, &mut inputs, counter, &mut guard, &mut out);
        assert!(printed.is_ok_and(|written| written.is_ok()));
        let out = String::from_utf8_lossy(&out);
        assert!(out.contains("\x1b_G"), "no picture: {out:?}");
    });
}

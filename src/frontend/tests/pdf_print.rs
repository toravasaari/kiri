//! A PDF printed without the pager: under `paging = never`, or under
//! `paging = auto` when the pager does not open. Its pages are drawn one at a
//! time by the worker and printed in order, a blank line apart. The workers
//! and the pictures are fake (`Sim::worker`, `Sim::loads_page`).

use std::time::Duration;

use super::on_kitty;
use super::pdf::{SIZES, drawn_width, picture};
use crate::config::Zoom;
use crate::frontend::Failure;
use crate::frontend::sim::{Ran, Sim, opening, pages_answer, plain};
use crate::images::{ImageError, Source};
use crate::session::settings::Paging;
use crate::typeset::caps::Capabilities;
use crate::typeset::images::size::{PageRoom, page_rows};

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
fn printed_pages_are_a_blank_line_apart() {
    let sizes = &SIZES[..2];
    let ran = printed(10, Paging::Never, sizes).kiri(&["three-pages.pdf"]);
    fine(&ran);
    let text = plain(&ran.out);
    let lines: Vec<&str> = text.lines().collect();
    let first = rows_of(sizes[0]);
    assert_eq!(lines.len(), first + 1 + rows_of(sizes[1]), "{text:?}");
    assert_eq!(lines[first].trim(), "", "{text:?}");
    assert_ne!(lines[first - 1].trim(), "", "{text:?}");
    assert_ne!(lines[first + 1].trim(), "", "{text:?}");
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
fn sigint_while_the_second_page_waits() {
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
fn sigint_while_the_second_page_is_written() {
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
fn sigint_while_the_last_page_is_written() {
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
    super::wait::passes_alone_in("pdf_print", "sigint_while_the_second_page_is_written");
}

#[test]
fn ctrl_c_while_the_last_page_is_written_is_not_lost() {
    super::wait::passes_alone_in("pdf_print", "sigint_while_the_last_page_is_written");
}

#[test]
fn ctrl_c_while_a_page_waits_ends_the_print() {
    super::wait::passes_alone_in("pdf_print", "sigint_while_the_second_page_waits");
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

/// Prints a PDF whose worker draws its pages, each `pages` of them after
/// the line `notes` gives it.
fn printed_by_the_worker(notes: [&str; 3]) -> Ran {
    let [first, second, third] = notes;
    let script = format!(
        r#"{}
           while read -r request number width; do
             case $request in
               open) dd bs=1 count=$width of=/dev/null 2>/dev/null ;;
               page)
                 case $number in
                   1) printf '{first}' ;;
                   2) printf '{second}' ;;
                   3) printf '{third}' ;;
                 esac
                 bytes=$((4*width))
                 printf 'RGBA %d %d 1\n' $bytes $width
                 head -c $bytes /dev/zero ;;
             esac
           done"#,
        pages_answer(&SIZES)
    );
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

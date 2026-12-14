//! Whether Markdown is paged, in both layout engines: reading mode, the
//! default on kitty, and the pager's cell layout. The pager decides it from
//! the rows the document takes, before its screen opens, so these tests
//! hold the decision where it is: a window of `h` rows, the fewest that
//! prints the document, prints it, and one row less pages it.

use super::on_kitty;
use crate::frontend::sim::Sim;
use crate::session::settings::Paging;

/// The layout engine that lays the document out.
#[derive(Clone, Copy, Debug)]
enum Engine {
    /// Reading mode, with the text as images.
    Reading,
    /// The text of cells, with `--no-reading`.
    Cells,
}

const ENGINES: [Engine; 2] = [Engine::Reading, Engine::Cells];

/// A window of 40 columns and `rows` rows on kitty, laying out with `engine`.
fn sim(engine: Engine, rows: u16) -> Sim {
    match engine {
        Engine::Reading => on_kitty(rows).reading_by_default(),
        Engine::Cells => on_kitty(rows).asks_no_reading(),
    }
}

/// Whether kiri pages `files`, given to `sim`, which has `q` for the pager.
fn paged(sim: Sim, files: &[&str]) -> bool {
    let ran = sim.keys(10, "q").kiri(files).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    !ran.frames().is_empty()
}

/// Asserts that a window of `rows` rows prints `markdown` and one row less
/// pages it, in both engines.
#[track_caller]
fn fewest_rows_that_print(markdown: &str, rows: [u16; 2]) {
    for (engine, rows) in ENGINES.into_iter().zip(rows) {
        let in_window = |rows| paged(sim(engine, rows).file("d.md", markdown), &["d.md"]);
        assert!(!in_window(rows), "{engine:?} prints in {rows} rows");
        assert!(in_window(rows - 1), "{engine:?} pages in {} rows", rows - 1);
    }
}

use super::paging::svg;
use super::paragraphs;

#[test]
fn paragraphs_are_paged_exactly_when_their_rows_are_longer_than_the_window() {
    fewest_rows_that_print(&paragraphs(10), [20, 19]);
}

#[test]
fn a_paragraph_that_is_the_whole_document_is_paged_by_its_rows() {
    fewest_rows_that_print(&"word ".repeat(60), [10, 9]);
}

#[test]
fn a_first_block_taller_than_the_window_pages_the_document() {
    let code = "fn main() {}\n".repeat(30);
    let document = format!("```rust\n{code}```\n\n{}", paragraphs(3));
    fewest_rows_that_print(&document, [38, 38]);
    for engine in ENGINES {
        // The first block alone has more rows than the window has.
        let in_window = sim(engine, 12).file("d.md", &document);
        assert!(paged(in_window, &["d.md"]), "{engine:?}");
    }
}

#[test]
fn a_table_is_paged_exactly_when_its_rows_are_longer_than_the_window() {
    let rows = "| 1 | 2 |\n".repeat(20);
    fewest_rows_that_print(&format!("| a | b |\n|---|---|\n{rows}"), [38, 24]);
}

#[test]
fn a_long_table_is_paged() {
    let rows = "| 1 | 2 |\n".repeat(300);
    let document = format!("| a | b |\n|---|---|\n{rows}");
    for engine in ENGINES {
        let in_window = sim(engine, 24).file("d.md", &document);
        assert!(paged(in_window, &["d.md"]), "{engine:?}");
    }
}

#[test]
fn markdown_and_an_image_file_are_paged_by_their_rows_together() {
    for (engine, rows) in ENGINES.into_iter().zip([19, 18]) {
        let both = |rows| {
            let sim = sim(engine, rows).file("d.md", &paragraphs(3));
            paged(sim.file("a.svg", &svg(64, 64)), &["d.md", "a.svg"])
        };
        assert!(!both(rows), "{engine:?} prints in {rows} rows");
        assert!(both(rows - 1), "{engine:?} pages in {} rows", rows - 1);
    }
}

#[test]
fn always_pages_a_short_document_and_shows_its_start() {
    for engine in ENGINES {
        let ran = sim(engine, 24)
            .file("d.md", &paragraphs(3))
            .settings(|settings| settings.paging = Paging::Always)
            .keys(10, "q")
            .kiri(&["d.md"])
            .quiet();
        assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
        assert_eq!(ran.frames().len(), 1, "{engine:?}");
    }
}

#[test]
fn always_pages_a_long_document() {
    for engine in ENGINES {
        let ran = sim(engine, 8)
            .file("d.md", &paragraphs(200))
            .settings(|settings| settings.paging = Paging::Always)
            .keys(10, "q")
            .kiri(&["d.md"])
            .quiet();
        assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
        assert!(!ran.frames().is_empty(), "{engine:?}");
    }
}

#[test]
fn a_window_that_tells_no_height_gets_a_long_document_printed_and_never_paged_by_auto() {
    for engine in ENGINES {
        let ran = sim(engine, 0).file("d.md", &paragraphs(30)).kiri(&["d.md"]);
        assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
        assert!(ran.frames().is_empty(), "{engine:?} printed");
    }
}

#[test]
fn a_window_that_tells_no_height_still_gets_the_pager_with_always() {
    for engine in ENGINES {
        let ran = sim(engine, 0)
            .file("d.md", &paragraphs(30))
            .settings(|settings| settings.paging = Paging::Always)
            .keys(10, "q")
            .kiri(&["d.md"]);
        assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
        assert!(!ran.frames().is_empty(), "{engine:?} paged");
    }
}

//! The frontends' tests: the route run in the simulated frontend
//! (`src/frontend/sim/`), through the same `Platform` the binary
//! implements for the process. One file for each topic: `route.rs` (one
//! file, several, standard input, a missing file), `paging.rs` (paging
//! and printing; `paging_markdown.rs` for Markdown in both engines), `adjusted.rs` (what the route adjusts for its files),
//! `settings.rs`, `config_watch.rs` (the configuration file, watched), `theme_watch.rs` (the theme file, watched), `stdin.rs`, `follow.rs`, `images_followed.rs`, `reload.rs`, and
//! `close.rs` (how the pager ends), `open.rs` (what a file is shown as),
//! `loads.rs` (the images that load in the
//! background or before the pager opens) and `wait.rs` (the wait for them,
//! which the reader can skip).

mod adjusted;
mod animations;
mod close;
mod config_watch;
mod edit;
mod first_layout;
mod follow;
mod images_followed;
mod loads;
mod open;
mod paging;
mod paging_markdown;
mod pdf;
mod pdf_files;
mod pdf_fonts;
mod pdf_late;
mod pdf_open;
mod pdf_outline;
mod pdf_print;
mod pdf_reload;
mod pdf_resize;
mod pdf_resize_props;
mod pdf_search;
mod reading;
mod reload;
mod route;
mod settings;
mod stdin;
mod theme_watch;
mod wait;

use std::time::Duration;

use crate::config::Settings;
use crate::frontend::sim::{Ran, Sim};
use crate::images::{ImageError, Source};
use crate::session::settings::{InitialLoad, Paging};
use crate::typeset::caps::Capabilities;

/// A window of 40 columns and `rows` rows on kitty, which draws images.
fn on_kitty(rows: u16) -> Sim {
    Sim::new(40, rows).caps(Capabilities::kitty(40))
}

/// Draws mermaid diagrams with a command that reads `{input}` and writes
/// `{output}`, the way a diagram program is set up in a test.
fn mermaid_draws(settings: &mut Settings) {
    let command = ["draw", "{input}", "{output}"].map(str::to_owned);
    (settings.diagram_commands).insert("mermaid".to_owned(), command.to_vec());
}

/// Paging as `-p` asks, and the images loaded as `initial_load` says.
fn paged(sim: Sim, initial_load: InitialLoad) -> Sim {
    sim.settings(move |settings| {
        settings.paging = Paging::Always;
        settings.initial_load = initial_load;
    })
}

/// The text of the last frame drawn when `sim` has run kiri on `file`, and
/// whether any frame had a warning.
fn last_frame(sim: Sim, file: &str) -> (String, bool) {
    let ran = sim.kiri(&[file]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts: Vec<String> = ran.shown().iter().map(|seen| seen.text()).collect();
    let ever = texts.iter().any(|text| text.contains('\u{26a0}'));
    (texts.last().cloned().expect("a frame"), ever)
}

/// A load that comes `after` milliseconds as a red square.
fn red(sim: Sim, url: &str, after: u64) -> Sim {
    let pixel = image::Rgba([255, 0, 0, 255]);
    let square = Source::Raster((image::RgbaImage::from_pixel(20, 20, pixel)).into());
    sim.loads(url, Duration::from_millis(after), Ok(square))
}

/// A load that comes `after` milliseconds as a file that is not there.
fn missing(sim: Sim, url: &str, after: u64) -> Sim {
    let error = ImageError::Missing(url.into());
    sim.loads(url, Duration::from_millis(after), Err(error))
}

/// A document with a line, the picture `url` and a line.
fn pictured(url: &str) -> String {
    format!("Above\n\n![a]({url})\n\nBelow\n")
}

/// `count` paragraphs of one row each, `Line 1` to `Line count`.
fn paragraphs(count: usize) -> String {
    (1..=count).map(|n| format!("Line {n}\n\n")).collect()
}

/// A document longer than a window of 5 rows: `Line 1` to `Line 10`, one
/// row each and a blank row between.
fn long() -> String {
    paragraphs(10)
}

/// The text of `long.md` written anew: ten paragraphs of `Fresh`.
fn fresh() -> String {
    (1..=10).map(|n| format!("Fresh {n}\n\n")).collect()
}

/// Asserts that `ran` ended without an error and that a frame showed `text`.
#[track_caller]
fn ended_showing(ran: &Ran, text: &str) {
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(
        ran.texts().iter().any(|shown| shown.contains(text)),
        "{:?}",
        ran.texts()
    );
}

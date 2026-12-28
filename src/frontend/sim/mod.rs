//! A simulated frontend for the pager's tests: the terminal, the clock, the
//! files and the loads that the loop in `src/pager/mod.rs` reaches, all in
//! memory, so that a test runs the pager as kiri runs it without a
//! pseudo-terminal and without waiting on the wall clock.
//!
//! A [`Sim`] is a script. Each step of it happens at a time since the
//! start on a virtual clock: keys typed, a file written, moved or
//! removed, the window resized. The pager waits for keys as it does on a
//! terminal, for as long as [`Pager::wait`](crate::session::step) says,
//! and the clock moves on by that, or to the next step, whichever is
//! first; nothing sleeps. When the script has nothing more, the reader
//! quits, as with Ctrl+C. What the pager wrote comes back as bytes, the
//! same that go to a terminal, in [`Ran`]. The terminal is told what the scene
//! shows before each frame is written (`Terminal::drew`), and the sim keeps it
//! as a `Seen`, a screen for each frame (`Ran::shown`): what the pager shows,
//! with no bytes in it.
//!
//! The files are in a map in memory and look the way a file's `stat`
//! does, by when it was last written and its length, so that following
//! one sees a change as it does on a disk. Images that a reload brings
//! come as the script says, as a background load would.
//!
//! [`Sim::run`] runs the pager alone, on a document it is given.
//! [`Sim::kiri`] runs the route as `kiri <files>` does, through
//! `SimPlatform`, which implements the [`Platform`] the binary implements
//! for the process: the disk above, standard input and output and error
//! kept in memory, and a terminal that is the script's. The loads of images
//! come as the script says ([`Sim::loads`]), on the virtual clock: the
//! platform's loads run a `Runner` that runs nothing, and its waits move the
//! clock, so no load reads the real disk or runs a program, and no signal
//! handler is installed. A reload's stamps look at the image files through
//! the platform, so they see the simulated disk too.
//!
//! This is the frontend of the tests and, like the real ones, belongs to the
//! platform. What it does not do is what the terminal does: raw mode, the
//! alternate screen, signals, programs that draw, and sending the probe.
//! Those stay on a pseudo-terminal, in `tests/it/cli_tmux.rs` and the others.
//! `tests/it/cli_pager.rs` keeps the pager tests that need a real process:
//! the programs of diagrams, signals and Ctrl+C, `--doctor`, a named pipe,
//! follow on the real clock, the timing of reads, and the mouse and
//! leave-screen bytes; and, until G7.3.3, the reload's file stamps.
//! [`Sim::terminal`] names a recorded terminal: its recorded answers go
//! through `detect` as the probe's, and the capabilities are what it makes
//! of them.

#[cfg(test)]
mod files;
#[cfg(test)]
mod platform;
#[cfg(test)]
mod ran;
#[cfg(test)]
pub(crate) mod screen;
#[cfg(test)]
mod script;
#[cfg(test)]
mod terminal;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod world;

#[cfg(test)]
pub(crate) use platform::Raise;
#[cfg(test)]
pub(crate) use ran::{Ran, frames_in, plain};
#[cfg(test)]
pub(crate) use script::{
    NO_OUTLINE, Sim, by_page, drawing, opening, outline_answer, pages_answer, requests,
    requests_and_texts, text_by_page, three_pages,
};
#[cfg(test)]
pub(crate) use terminal::close_over_screen;

use crate::typeset::theme::Theme;

/// The theme the simulated pager draws with: the one the snapshots of
/// features use, `tests/fixtures/test-theme.toml`, which stays as it is
/// when the built-in theme changes. Like a theme loaded from a file, as
/// the snapshots load it, it is not the built-in one (`built_in` is
/// false), so the greys are not lightened for the terminal's colours.
pub(crate) fn fixed_theme() -> Theme {
    let mut theme =
        crate::typeset::theme::parse(include_str!("../../../tests/fixtures/test-theme.toml"))
            .expect("the test theme parses");
    theme.built_in = false;
    theme
}

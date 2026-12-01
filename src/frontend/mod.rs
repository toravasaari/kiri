//! The frontends: what shows the files that kiri is given, in the pager or
//! printed. They open the files and standard input, load the images and
//! diagrams the documents want, and run the pager's loop on the terminal.
//! The binary hands them what the command line asked for, `Asked`, and the
//! settings it resolved, `Configured`.
//!
//! The frontends reach files, standard input and output, the environment,
//! the terminal and the fonts (`fonts`) through the `Platform` trait, and
//! also the loads of images (`loads`), the catching of the signals
//! (`interrupt`) and what a wait for loads waits with (`pause`, a `Pause`),
//! each of the last three with a default for the process. `Failure` says
//! why a run ends without doing what it was asked. `Screen` (in
//! `pager.rs`), `Asked` and `Configured` (in `route.rs`) and what
//! `main.rs` and `src/reports.rs` call, `show_files`, `show_document` and
//! `shown`, are re-exported from the files that hold them. `main.rs`
//! implements `Platform` for the process (`Real`); the simulated frontend,
//! which the tests use, does it in memory.
//!
//! What does not belong here is a decision that needs no I/O, such as
//! whether a run pages, which is in the state engine
//! (`src/session/plan.rs`), nor what is shown of a document, which the
//! typesetting engine and the terminal layer decide.
//!
//! A new thing that shows files goes in a file of its own here, not in
//! this one: "Where a new thing goes" in docs/architecture.md says which.

use std::fmt::Display;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::config::{Environment, Passthrough};
use crate::images::Loads;
use crate::present::kitty::graphics::{Cells, ImageId};
use crate::session::look::Look;
use crate::term::{Interrupt, Mode, WindowSize};
use crate::typeset::caps::Capabilities;

mod adjusted;
mod given;
mod loads;
mod open;
mod pager;
mod print;
mod route;

pub use loads::Pause;
pub use pager::{Callback, Screen};
pub use route::{Asked, Configured, show_document, show_files, shown};

/// What the frontends reach of the world outside kiri: files, standard
/// input and output, the environment and the terminal. The binary
/// implements it for the process; `sim/` in memory, for the tests.
pub trait Platform {
    // Files
    /// Whether `path` is a directory, following links.
    fn is_dir(&self, path: &Path) -> bool;
    /// Whether `path` is a regular file, following links.
    fn is_file(&self, path: &Path) -> bool;
    /// How the file at `path` looks now (mtime and length), looked up by
    /// its path, so that a file replaced by another, as an editor saves
    /// through a rename, counts as changed; why it cannot be looked at
    /// otherwise.
    fn look(&self, path: &Path) -> Result<Look, String>;
    /// The file at `path`, opened for reading from its start.
    fn open(&self, path: &Path) -> io::Result<Box<dyn Read>>;
    /// The entries of the directory at `path`, as paths. Only an error
    /// message that names what is there uses it; without a listing there
    /// is nothing to name.
    fn list_dir(&self, _path: &Path) -> io::Result<Vec<PathBuf>> {
        Ok(Vec::new())
    }

    // Standard streams
    /// Standard input.
    fn stdin(&self) -> Box<dyn Read>;
    /// Standard output, for printing documents.
    fn stdout(&self) -> Box<dyn Write + '_>;
    /// Standard error, for what kiri tells and its progress lines. Not
    /// buffered: what is told is there at once, in order with standard
    /// output.
    fn stderr(&self) -> Box<dyn Write + Send + '_>;

    // Environment
    /// The environment variables kiri reads.
    fn environment(&self) -> &Environment;
    /// The fonts for text, one database for the run.
    fn fonts(&self) -> std::sync::Arc<crate::typeset::fonts::Fonts>;

    // Terminal
    /// Whether standard output is a terminal.
    fn stdout_is_terminal(&self) -> bool;
    /// Whether standard error is a terminal.
    fn stderr_is_terminal(&self) -> bool;
    /// The terminal's capabilities, as `--mode`, `--width` and
    /// `--passthrough` ask for them.
    fn capabilities(
        &self,
        mode: Mode,
        width: Option<u16>,
        passthrough: Passthrough,
    ) -> Capabilities;
    /// The window's size, as standard output's terminal tells it.
    fn window(&self) -> Option<WindowSize>;
    /// Which of the images `sent` the terminal lost, as
    /// the terminal layer's `lost_images` asks it; `None` when it did not
    /// answer.
    fn lost_images(&self, sent: &[(ImageId, Cells)]) -> Option<Vec<ImageId>>;
    /// No loads, to run the images' loads of a run: on threads of their
    /// own, in the process.
    fn loads(&self) -> Loads {
        Loads::new()
    }
    /// The catching of Ctrl-C and the other signals that end kiri, `None`
    /// when they cannot be caught or are ignored.
    fn interrupt(&self) -> Option<Interrupt> {
        Interrupt::catch()
    }
    /// What a wait for loads waits with: with `keys`, for Space and Enter
    /// too, `None` without a terminal to read them from.
    fn pause(&self, keys: bool) -> Option<Box<dyn Pause + '_>> {
        loads::pausing(keys)
    }
    /// The pager's screen, `None` without a terminal to read keys from.
    /// `before` runs once it opens, `caught` once it catches the signals.
    fn screen(
        &self,
        before_and_caught: (Callback<'_>, Callback<'_>),
        wrap: bool,
        mouse: bool,
    ) -> Option<Box<dyn Screen + '_>>;
}

/// What resolving the settings reads from the disk, through `platform`: the
/// text of a file, whether a path is a file or is there at all (`look`), and
/// a directory's entries.
pub fn reader(platform: &dyn Platform) -> crate::config::Reader<'_> {
    crate::config::Reader {
        read: Box::new(|path| {
            let mut text = String::new();
            platform.open(path)?.read_to_string(&mut text)?;
            Ok(text)
        }),
        is_file: Box::new(|path| platform.is_file(path)),
        exists: Box::new(|path| platform.look(path).is_ok()),
        list: Box::new(|path| platform.list_dir(path)),
    }
}

/// Tells `line` on standard error as kiri's own, after `kiri: `, and panics
/// should the write fail, as printing to standard error does.
fn tell(platform: &dyn Platform, line: impl Display) {
    let line = format!("kiri: {}\n", crate::term::printable(&line.to_string()));
    (platform.stderr().write_all(line.as_bytes())).expect("failed printing to stderr");
}

/// Why kiri ends without doing what it was asked.
#[derive(Debug)]
pub enum Failure {
    /// An error, which kiri tells.
    Error(String),
    /// An error that the output has told already.
    Told,
    /// A signal, such as Ctrl-C's, stopped it.
    Signal(i32),
}

impl From<String> for Failure {
    fn from(error: String) -> Self {
        Failure::Error(error)
    }
}

#[cfg(test)]
pub(crate) mod sim;

#[cfg(test)]
mod tests;

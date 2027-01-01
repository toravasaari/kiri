//! The kiri binary: the platform's entry point. It reads the command line
//! (`cli.rs`) and hands it to the frontends in the library
//! (`src/frontend/`), which resolve the settings from it, the environment
//! and the configuration file, through the platform, and show the files. It
//! wires the parts of the library together and does the I/O that they must
//! not do.
//!
//! The command line is handed to the frontends as `Asked` and the options;
//! what a frontend gives back is a `Failure`, which this file turns into an
//! exit code. `Real` is the `Platform` of the process:
//! its files, standard streams, environment and terminal. The startup
//! decisions, such as whether a run pages, are in `src/session/plan.rs`;
//! the frontends read the terminal and the files and pass the answers in.
//!
//! What does not belong here is a decision that needs no I/O, such as
//! whether a run prints, nor a rule about a document, a key or a setting.
//! A new function is a sign that the code has no place yet, not a place.
//!
//! Such decisions go to the state engine (`src/session/`), settings to
//! `src/config/`, and bytes for the terminal to the terminal layer
//! (`src/present/`). "Where a new thing goes" in docs/architecture.md says.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::error::ErrorKind;
use clap::{CommandFactory, FromArgMatches};
use kiri::config::{Environment, Passthrough};
use kiri::frontend::{Asked, Failure, Platform, Screen};
use kiri::present::adapter::{Cells, Identity, Sending};
use kiri::session::look::Look;
use kiri::session::plan::{self, Route};
use kiri::term::{Mode, WindowSize};
use kiri::typeset::caps::{Capabilities, Depth};

mod cli;
mod reports;

use cli::{Cli, completions, followed, options, refuse};
use reports::{doctor, list};

fn main() -> ExitCode {
    kiri::term::ignore_usr1();
    if let Some(arguments) = cli::worker(std::env::args_os()) {
        return kiri::load::worker::main(&arguments);
    }
    let real = Real {
        env: Environment::from_process(),
        fonts: kiri::load::fonts::system(),
    };
    let mut command = Cli::command();
    let matches = command
        .try_get_matches_from_mut(std::env::args_os())
        .unwrap_or_else(|error| refuse(&error));
    let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|error| refuse(&error));
    // clap's `requires` takes --doctor's default value for the flag itself.
    if cli.raw && !cli.doctor {
        refuse(&command.error(ErrorKind::MissingRequiredArgument, "--raw needs --doctor"));
    }
    let result = if let Some(shell) = cli.completions {
        completions(&mut command, shell, &mut io::stdout().lock())
    } else if cli.doctor {
        doctor(&real, &cli)
    } else if let Some(result) = list(&real, &cli) {
        result
    } else {
        match plan::route(&cli.files, kiri::term::stdin_is_terminal()) {
            // clap cannot require the file only when stdin is a terminal,
            // so this is its own error for a missing argument.
            Route::Missing => refuse(&command.error(
                ErrorKind::MissingRequiredArgument,
                "the following required arguments were not provided:\n  <FILE>...",
            )),
            Route::RepeatedStdin => refuse(&command.error(
                ErrorKind::ArgumentConflict,
                "- (standard input) can be given only once",
            )),
            route => run(&real, &cli, route),
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Error(error)) => {
            eprintln!("kiri: {}", kiri::term::printable(&error));
            ExitCode::FAILURE
        }
        Err(Failure::Told) => ExitCode::FAILURE,
        Err(Failure::Signal(signal)) => {
            // As the signal would have ended kiri, now that the programs
            // it started have stopped and their files are gone.
            kiri::term::end_by(signal);
            // As a shell tells that a signal ended a command, should the
            // signal not end kiri.
            ExitCode::from(128u8.saturating_add(signal as u8))
        }
    }
}

/// Shows the files `route` names, as the command line asks.
fn run(real: &Real, cli: &Cli, route: Route) -> Result<(), Failure> {
    let asked = Asked {
        files: &cli.files,
        format: cli.format,
        follow: followed(cli),
    };
    kiri::frontend::show_files(real, &asked, route, &options(cli))
}

/// The process: its files, standard streams, environment and terminal.
struct Real {
    env: Environment,
    fonts: std::sync::Arc<kiri::typeset::fonts::Fonts>,
}

impl Platform for Real {
    fn is_dir(&self, path: &Path) -> bool {
        path.is_dir()
    }

    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }

    fn look(&self, path: &Path) -> Result<Look, String> {
        let metadata = std::fs::metadata(path).map_err(|error| error.to_string())?;
        Ok(Look {
            modified: metadata.modified().ok(),
            length: metadata.len(),
        })
    }

    fn open(&self, path: &Path) -> io::Result<Box<dyn Read>> {
        Ok(Box::new(File::open(path)?))
    }

    fn list_dir(&self, path: &Path) -> io::Result<Vec<PathBuf>> {
        let entries = std::fs::read_dir(path)?.flatten();
        Ok(entries.map(|entry| entry.path()).collect())
    }

    fn stdin(&self) -> Box<dyn Read> {
        Box::new(io::stdin().lock())
    }

    fn stdout(&self) -> Box<dyn Write + '_> {
        Box::new(io::stdout().lock())
    }

    fn stderr(&self) -> Box<dyn Write + Send + '_> {
        Box::new(io::stderr())
    }

    fn environment(&self) -> &Environment {
        &self.env
    }

    fn fonts(&self) -> std::sync::Arc<kiri::typeset::fonts::Fonts> {
        std::sync::Arc::clone(&self.fonts)
    }

    fn stdout_is_terminal(&self) -> bool {
        kiri::term::stdout_is_terminal()
    }

    fn stderr_is_terminal(&self) -> bool {
        kiri::term::stderr_is_terminal()
    }

    fn capabilities(
        &self,
        mode: Mode,
        width: Option<u16>,
        passthrough: Passthrough,
        colours: Option<Depth>,
    ) -> (Capabilities, Sending) {
        kiri::term::capabilities(mode, width, &self.env, passthrough, colours)
    }

    fn window(&self) -> Option<WindowSize> {
        kiri::term::window_size(io::stdout())
    }

    fn ready_copy(&self, mode: Mode, passthrough: Passthrough) -> bool {
        kiri::term::ready_copy(mode, &self.env, passthrough)
    }

    fn pane_place(&self) -> Option<kiri::typeset::caps::PaneView> {
        kiri::term::tmux::place(&self.env, &kiri::term::tmux::run_soon)
    }

    fn lost_images(&self, sent: &[(Identity, Cells)]) -> Option<Vec<Identity>> {
        kiri::term::lost_images(sent)
    }

    fn reads_keys(&self) -> bool {
        kiri::term::Screen::can_open()
    }

    fn screen(
        &self,
        caught: Box<dyn FnOnce() + '_>,
        wrap: bool,
        (mouse, hooks): (bool, bool),
    ) -> Option<Box<dyn Screen + '_>> {
        let mut screen = kiri::term::Screen::open(caught, wrap, mouse)?;
        if hooks {
            screen.watch_moves(|| kiri::term::tmux::Hooks::for_this_process(&self.env));
        }
        Some(Box::new(screen))
    }
}

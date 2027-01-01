//! The simulated platform, the streams of the process and the [`Platform`] the frontends reach.

use super::terminal::{SimPause, SimTerminal};
use super::world::{Log, SimRunner, Stream, World};
use crate::config::{Environment, Passthrough};
use crate::frontend::{Pause, Platform, Screen};
use crate::images::Loads;
use crate::load::worker::limits::Limits;
use crate::load::worker::pool::Seat;
use crate::load::worker::protocol::Source;
use crate::load::worker::share::Share;
use crate::present::adapter::{Cells, Identity, Sending};
use crate::session::look::Look;
use crate::term::testing::Recorded;
use crate::term::{Mode, WindowSize};
use crate::typeset::caps::{Capabilities, Depth};
use std::cell::RefCell;
use std::io::{self, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// Standard output: the terminal's stream, one handle among several.
pub(super) struct SimOut<'a>(&'a SimPlatform);

impl Write for SimOut<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.windows(4).any(|window| window == b"a=T,") {
            self.0.pictures.set(self.0.pictures.get() + 1);
            self.0.raise(Raise::Picture(self.0.pictures.get()));
        }
        self.0.world.log.write(Stream::Out, buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Standard error: the same log, as the order of the two is what a terminal shows.
pub(super) struct SimErr(Arc<Log>);

impl Write for SimErr {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(Stream::Err, buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// What the frontends reach of the world, in memory: the simulated
/// disk, the streams of [`World`], and a terminal on the virtual clock.
pub(super) struct SimPlatform {
    pub(super) world: Rc<World>,
    pub(super) env: Environment,
    pub(super) caps: Capabilities,
    /// The recorded terminal that `capabilities` probes instead of
    /// giving `caps`.
    pub(super) recorded: Option<Recorded>,
    /// What standard input holds, until it is read.
    pub(super) stdin: RefCell<Option<Vec<u8>>>,
    /// Whether standard output is a pipe.
    pub(super) piped: bool,
    /// Whether standard error is a terminal.
    pub(super) stderr_terminal: bool,
    /// The signal that arrives, and when.
    pub(super) raising: Option<(i32, Raise)>,
    /// How many waits for loads alone have begun, for [`Raise::Wait`].
    pub(super) waits: std::cell::Cell<usize>,
    /// How many pictures have been written, for [`Raise::Picture`].
    pub(super) pictures: std::cell::Cell<usize>,
    /// The one terminal, until the pager takes it; `None` without keys.
    pub(super) terminal: RefCell<Option<SimTerminal>>,
    /// The fonts of the run: the fixture fonts, whatever is installed.
    pub(super) fonts: Arc<crate::typeset::fonts::Fonts>,
    /// The shell script of the workers of a PDF, which stand in for kiri's
    /// own; see [`Sim::worker`](super::Sim::worker).
    pub(super) worker: String,
    /// The scripts of the files that have their own; see
    /// [`Sim::worker_of`](super::Sim::worker_of).
    pub(super) workers_of: Vec<(std::path::PathBuf, String)>,
    /// How long the workers' open may take on the clock, when the script
    /// says; the handle's own rule otherwise.
    pub(super) open_within: Option<std::time::Duration>,
    /// When the opens of these files come on the virtual clock, by the files'
    /// numbers, or never; see [`Sim::opens_at`](super::Sim::opens_at).
    pub(super) opens_at: Vec<(usize, Option<std::time::Duration>)>,
    /// Whether the waits for the opens are as long as the process's.
    pub(super) opens_on_the_clock: bool,
    /// When a progress line is due, when the script says.
    pub(super) progress_after: Option<std::time::Duration>,
    /// Whether the first slice of the outline comes too late for the first
    /// view; see [`Sim::first_slice_late`](super::Sim::first_slice_late).
    pub(super) first_slice_late: bool,
    /// Whether the screen catches the signals and then does not open.
    pub(super) screen_fails: bool,
}

/// How long a look at the open of a PDF, or the first view for the outline,
/// waits for the fake worker, which runs on the real clock: until the handle's
/// own time is up.
const UNTIL_ANSWERED: std::time::Duration = std::time::Duration::from_secs(60);

impl SimPlatform {
    /// Notes how many files have been opened as the signals are caught.
    fn noted_catch(&self) {
        let opened = self.world.opened.borrow().len();
        self.world.caught.borrow_mut().push(opened);
    }

    /// The platform of `world`, with `caps` and the one `terminal`, and
    /// standard input holding nothing.
    pub(super) fn new(
        world: &Rc<World>,
        caps: Capabilities,
        terminal: Option<SimTerminal>,
    ) -> Self {
        SimPlatform {
            world: Rc::clone(world),
            env: Environment::default(),
            caps,
            recorded: None,
            stdin: RefCell::new(None),
            piped: false,
            stderr_terminal: false,
            raising: None,
            waits: std::cell::Cell::new(0),
            pictures: std::cell::Cell::new(0),
            terminal: RefCell::new(terminal),
            fonts: Arc::new(crate::typeset::fonts::Fonts::reading_fixture()),
            worker: super::script::three_pages(),
            workers_of: Vec::new(),
            open_within: None,
            opens_at: Vec::new(),
            opens_on_the_clock: false,
            progress_after: None,
            first_slice_late: false,
            screen_fails: false,
        }
    }

    /// Raises the script's signal, caught for real, if it arrives `now`.
    pub(super) fn raise(&self, now: Raise) {
        if let Some((signal, _)) = self.raising.filter(|&(_, when)| when == now) {
            signal_hook::low_level::raise(signal).unwrap();
        }
    }
}

/// When a script's signal arrives, for a test in a process of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Raise {
    /// In the very read of keys that skips the wait before the pager.
    Skip,
    /// As the wait opens its reader of keys.
    Open,
    /// Once the signals are caught, as a wait that has no reader of keys
    /// catches them, such as the wait for a PDF's open.
    Caught,
    /// After the wait, before the pager's screen catches the signals, as
    /// while the pager lays the document out.
    Screen,
    /// As the wait for loads alone numbered so begins, counted from 1, such
    /// as the wait for the second page of a PDF that is printed.
    Wait(usize),
    /// As a wait for loads alone is over and all that it started has come, such
    /// as the diagrams that a program draws before the pager opens.
    Waited,
    /// As the picture numbered so, counted from 1, is written, before it
    /// reaches the terminal: a signal during a write.
    Picture(usize),
}

impl Platform for SimPlatform {
    fn is_dir(&self, path: &Path) -> bool {
        self.world.disk.borrow().is_dir(&path.to_string_lossy())
    }

    fn is_file(&self, path: &Path) -> bool {
        self.world.disk.borrow().has(&path.to_string_lossy())
    }

    fn look(&self, path: &Path) -> Result<Look, String> {
        self.world.disk.borrow().look(&path.to_string_lossy())
    }

    fn open(&self, path: &Path) -> io::Result<Box<dyn Read>> {
        let written = self.world.log.written(Stream::Out);
        (self.world.opened.borrow_mut()).push((path.to_string_lossy().into_owned(), written));
        match self.world.disk.borrow().bytes(&path.to_string_lossy()) {
            Ok(bytes) => Ok(Box::new(Cursor::new(bytes))),
            Err(_) => Err(io::Error::from_raw_os_error(2)),
        }
    }

    fn list_dir(&self, path: &Path) -> io::Result<Vec<PathBuf>> {
        let inside = format!("{}/", path.to_string_lossy().trim_end_matches('/'));
        let files = self.world.disk.borrow();
        let mut entries: Vec<PathBuf> = (files.files.keys())
            .filter_map(|name| name.strip_prefix(&inside))
            .map(|rest| PathBuf::from(format!("{inside}{}", rest.split('/').next().unwrap())))
            .collect();
        entries.dedup();
        match entries.is_empty() {
            true => Err(io::Error::from_raw_os_error(2)),
            false => Ok(entries),
        }
    }

    fn stdin(&self) -> Box<dyn Read> {
        let bytes = self.stdin.borrow_mut().take().unwrap_or_default();
        Box::new(Cursor::new(bytes))
    }

    fn stdout(&self) -> Box<dyn Write + '_> {
        Box::new(SimOut(self))
    }

    fn stderr(&self) -> Box<dyn Write + Send + '_> {
        Box::new(SimErr(Arc::clone(&self.world.log)))
    }

    fn environment(&self) -> &Environment {
        &self.env
    }

    fn fonts(&self) -> Arc<crate::typeset::fonts::Fonts> {
        Arc::clone(&self.fonts)
    }

    fn stdout_is_terminal(&self) -> bool {
        !self.piped
    }

    fn stderr_is_terminal(&self) -> bool {
        self.stderr_terminal
    }

    fn capabilities(
        &self,
        mode: Mode,
        width: Option<u16>,
        passthrough: Passthrough,
        colours: Option<Depth>,
    ) -> (Capabilities, Sending) {
        let (mut caps, sending) = match self.recorded {
            Some(recorded) => {
                let size = self.world.size.get();
                let window = recorded.window(size.columns, size.rows);
                let terminal = self.stdout_is_terminal();
                let found = recorded
                    .detect(mode, width, passthrough, window, terminal, colours)
                    .0;
                (found.caps, found.sending)
            }
            // Made by hand: the terminal plays what its capabilities say.
            None => (self.caps.clone(), Sending::default()),
        };
        caps.window_width = self.window().map_or(caps.width, |window| window.columns);
        caps.width = width.unwrap_or(caps.width);
        caps.height = self.window().and_then(|window| window.height_in_rows());
        (caps, sending)
    }

    fn ready_copy(&self, mode: Mode, passthrough: Passthrough) -> bool {
        (self.recorded).is_some_and(|recorded| recorded.ready_copy(mode, passthrough))
    }

    fn window(&self) -> Option<WindowSize> {
        Some(self.world.size.get())
    }

    /// The place the hand-made capabilities have: tmux would tell it again.
    fn pane_place(&self, _: bool) -> Option<crate::typeset::caps::PaneView> {
        self.caps.carrier.place.map(Into::into)
    }

    fn lost_images(&self, _: &[(Identity, Cells)]) -> Option<Vec<Identity>> {
        Some(Vec::new())
    }

    /// The loads run as the script says, on the virtual clock.
    fn loads(&self) -> Loads {
        let world = Rc::clone(&self.world);
        Loads::with(Box::new(SimRunner { world }))
    }

    /// A fake worker that the script says what it does, in place of kiri's
    /// own, which in a test is the test's program.
    fn worker(&self, source: Source, limits: Limits, seat: Seat) -> io::Result<Share> {
        use crate::load::worker::handle::Rules;
        let rules = Rules {
            open: self.open_within.unwrap_or(Rules::of(limits).open),
            ..Rules::of(limits)
        };
        let own = match &source {
            Source::Path(path) => (self.workers_of.iter()).find(|(file, _)| path.ends_with(file)),
            Source::Bytes(_) => None,
        };
        let script = own.map_or(&self.worker, |(_, script)| script);
        Share::fake_in(source, script, rules, seat)
    }

    /// An open that the script gives a time has not come before it, and any
    /// other has: the real clock of its worker is waited for.
    fn open_wait(&self, file: usize, most: std::time::Duration) -> Option<std::time::Duration> {
        let at = self.opens_at.iter().find(|(of, _)| *of == file);
        match at {
            Some((_, at)) if at.is_none_or(|at| self.world.elapsed.get() < at) => None,
            _ if self.opens_on_the_clock => Some(most),
            _ => Some(UNTIL_ANSWERED),
        }
    }

    fn open_delay(&self) -> std::time::Duration {
        self.progress_after.unwrap_or(crate::term::progress::DELAY)
    }

    /// A first slice that the script makes late has not come, however soon
    /// the worker answers. Any other is waited for until it comes, on the real
    /// clock of its worker.
    fn outline_wait(&self, _: std::time::Duration) -> Option<std::time::Duration> {
        (!self.first_slice_late).then_some(UNTIL_ANSWERED)
    }

    fn pause(&self, keys: bool) -> Option<Box<dyn Pause + '_>> {
        // Without a terminal there are no keys to read, as for the real one.
        if keys && self.terminal.borrow().is_none() {
            return None;
        }
        if keys {
            self.raise(Raise::Open);
        } else {
            self.waits.set(self.waits.get() + 1);
            self.raise(Raise::Wait(self.waits.get()));
        }
        Some(Box::new(SimPause {
            platform: self,
            keys,
        }))
    }

    /// None: no signal handler in the test process; Ctrl-C stays on the
    /// pseudo-terminal. Except where a script raises a signal, which a
    /// process of its own catches for real.
    fn interrupt(&self) -> Option<crate::term::Interrupt> {
        self.noted_catch();
        let caught = self.raising.and_then(|_| crate::term::Interrupt::catch());
        self.raise(Raise::Caught);
        caught
    }

    fn reads_keys(&self) -> bool {
        self.terminal.borrow().is_some()
    }

    fn screen(
        &self,
        caught: Box<dyn FnOnce() + '_>,
        _: bool,
        _: (bool, bool),
    ) -> Option<Box<dyn Screen + '_>> {
        let mut terminal = self.terminal.borrow_mut().take()?;
        self.noted_catch();
        self.raise(Raise::Screen);
        // The screen catches the signals for real where a script raises one.
        terminal.signals = self.raising.and_then(|_| crate::term::Interrupt::catch());
        caught();
        if self.screen_fails {
            return None;
        }
        Some(Box::new(terminal))
    }
}

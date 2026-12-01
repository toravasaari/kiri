//! The simulated platform, the streams of the process and the [`Platform`] the frontends reach.

use super::terminal::{SimPause, SimTerminal};
use super::world::{SimRunner, World};
use crate::config::{Environment, Passthrough};
use crate::frontend::{Pause, Platform, Screen};
use crate::images::Loads;
use crate::present::kitty::graphics::{Cells, ImageId};
use crate::session::look::Look;
use crate::term::{Mode, WindowSize};
use crate::typeset::caps::Capabilities;
use std::cell::RefCell;
use std::io::{self, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

/// Standard output: the terminal's stream, one handle among several.
pub(super) struct SimOut(Rc<World>);

impl Write for SimOut {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.out.borrow_mut().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Standard error.
pub(super) struct SimErr(Arc<Mutex<Vec<u8>>>);

impl Write for SimErr {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        (self.0.lock().expect("no panic holds it")).extend_from_slice(buf);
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
    /// What standard input holds, until it is read.
    pub(super) stdin: RefCell<Option<Vec<u8>>>,
    /// Whether standard output is a pipe.
    pub(super) piped: bool,
    /// Whether standard error is a terminal.
    pub(super) stderr_terminal: bool,
    /// The signal that arrives, and when.
    pub(super) raising: Option<(i32, Raise)>,
    /// The one terminal, until the pager takes it; `None` without keys.
    pub(super) terminal: RefCell<Option<SimTerminal>>,
    /// The fonts of the run: the fixture fonts, whatever is installed.
    pub(super) fonts: Arc<crate::typeset::fonts::Fonts>,
}

impl SimPlatform {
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
            stdin: RefCell::new(None),
            piped: false,
            stderr_terminal: false,
            raising: None,
            terminal: RefCell::new(terminal),
            fonts: Arc::new(crate::typeset::fonts::Fonts::reading_fixture()),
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
    /// After the wait, before the pager's screen catches the signals, as
    /// while the pager lays the document out.
    Screen,
}

impl Platform for SimPlatform {
    fn is_dir(&self, path: &Path) -> bool {
        let inside = format!("{}/", path.to_string_lossy().trim_end_matches('/'));
        (self.world.disk.borrow().files.keys()).any(|name| name.starts_with(&inside))
    }

    fn is_file(&self, path: &Path) -> bool {
        self.world.disk.borrow().has(&path.to_string_lossy())
    }

    fn look(&self, path: &Path) -> Result<Look, String> {
        self.world.disk.borrow().look(&path.to_string_lossy())
    }

    fn open(&self, path: &Path) -> io::Result<Box<dyn Read>> {
        let written = self.world.out.borrow().len();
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
        Box::new(SimOut(Rc::clone(&self.world)))
    }

    fn stderr(&self) -> Box<dyn Write + Send + '_> {
        Box::new(SimErr(Arc::clone(&self.world.err)))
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

    fn capabilities(&self, _: Mode, width: Option<u16>, _: Passthrough) -> Capabilities {
        let mut caps = self.caps.clone();
        caps.window_width = self.window().map_or(caps.width, |window| window.columns);
        caps.width = width.unwrap_or(caps.width);
        caps.height = self.window().and_then(|window| window.height_in_rows());
        caps
    }

    fn window(&self) -> Option<WindowSize> {
        Some(self.world.size.get())
    }

    fn lost_images(&self, _: &[(ImageId, Cells)]) -> Option<Vec<ImageId>> {
        Some(Vec::new())
    }

    /// The loads run as the script says, on the virtual clock.
    fn loads(&self) -> Loads {
        let world = Rc::clone(&self.world);
        Loads::with(Box::new(SimRunner { world }))
    }

    fn pause(&self, keys: bool) -> Option<Box<dyn Pause + '_>> {
        // Without a terminal there are no keys to read, as for the real one.
        if keys && self.terminal.borrow().is_none() {
            return None;
        }
        if keys {
            self.raise(Raise::Open);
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
        self.raising.and_then(|_| crate::term::Interrupt::catch())
    }

    fn screen(
        &self,
        (settle, caught): (Box<dyn FnOnce() + '_>, Box<dyn FnOnce() + '_>),
        _: bool,
        _: bool,
    ) -> Option<Box<dyn Screen + '_>> {
        let mut terminal = self.terminal.borrow_mut().take()?;
        settle();
        self.raise(Raise::Screen);
        // The screen catches the signals for real where a script raises one.
        terminal.signals = self.raising.and_then(|_| crate::term::Interrupt::catch());
        caught();
        Some(Box::new(terminal))
    }
}

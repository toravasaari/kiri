//! The pager's screen: the alternate screen, and raw mode for keys.

use std::fs::File;
use std::io::{self, Read, Stdout, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use signal_hook::SigId;
use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGUSR1};

use rustix::termios::{OptionalActions, Termios, tcgetattr, tcsetattr};

use super::tmux::Hooks;
use super::window::{WindowSize, window_size};
use super::{interrupt, probe, stop};
use crate::present::tmux::Wrapping;

/// The signals that would end kiri, caught while the pager's screen is
/// open unless they are ignored: one that comes sets a flag instead.
/// Dropping it takes the handlers away.
struct Signals {
    /// The SIGTERM or SIGHUP that came, 0 before one did.
    ended: Arc<AtomicUsize>,
    /// The SIGINT or SIGQUIT that came, 0 before one did. The keyboard sends
    /// these to every program in the foreground, and a flag of their own
    /// keeps one from hiding a SIGTERM that came before it.
    typed: Arc<AtomicUsize>,
    /// The signals caught.
    caught: Vec<i32>,
    handlers: Vec<SigId>,
    /// Set by SIGUSR1, which tmux's hooks send when the pane may have
    /// moved; only caught once [`Screen::watch_moves`] asks.
    moved: Arc<AtomicBool>,
}

impl Signals {
    /// None caught.
    fn none() -> Self {
        Signals {
            ended: Arc::new(AtomicUsize::new(0)),
            typed: Arc::new(AtomicUsize::new(0)),
            caught: Vec::new(),
            handlers: Vec::new(),
            moved: Arc::new(AtomicBool::new(false)),
        }
    }

    /// SIGTERM, SIGHUP, SIGINT and SIGQUIT caught from now on, except one
    /// that is ignored, as under `nohup`. Ctrl+C sends no signal in raw
    /// mode; these come from elsewhere, such as `kill` or a terminal that
    /// closes, or from Ctrl+C before raw mode.
    fn catch() -> Self {
        let mut signals = Self::none();
        // One that is ignored stays so.
        for signal in [SIGTERM, SIGHUP, SIGINT, SIGQUIT] {
            if interrupt::ignored(signal) {
                continue;
            }
            let flag = match signal {
                SIGINT | SIGQUIT => Arc::clone(&signals.typed),
                _ => Arc::clone(&signals.ended),
            };
            if let Ok(id) = signal_hook::flag::register_usize(signal, flag, signal as usize) {
                signals.caught.push(signal);
                signals.handlers.push(id);
            }
        }
        signals
    }

    /// The signal that kiri is to end by, if one came: a SIGTERM or SIGHUP
    /// before a SIGINT or SIGQUIT, whichever came first.
    fn came(&self) -> Option<i32> {
        interrupt::came(&self.ended).or_else(|| interrupt::came(&self.typed))
    }

    /// Makes the signals end kiri again, as they do by default, for a
    /// screen that did not open; one that came meanwhile ends kiri now.
    /// Taking the handlers away would not do: signal-hook's own handler
    /// stays, and would leave the signals doing nothing while the
    /// document is printed instead. The new handlers stay as long as
    /// kiri runs.
    fn give_back(self) {
        let ends = Arc::new(AtomicBool::new(true));
        for &signal in &self.caught {
            let _ = signal_hook::flag::register_conditional_default(signal, Arc::clone(&ends));
        }
        if let Some(signal) = self.came() {
            interrupt::end_by(signal);
        }
    }
}

impl Drop for Signals {
    fn drop(&mut self) {
        for &id in &self.handlers {
            signal_hook::low_level::unregister(id);
        }
    }
}

/// Raw mode on a terminal until dropped, also when a panic unwinds: keys
/// arrive one by one without echo, and Ctrl+C is a key rather than a
/// signal.
pub(crate) struct RawMode {
    tty: File,
    original: Termios,
    /// Whether the terminal is raw, to be restored when this is dropped.
    raw: AtomicBool,
}

impl RawMode {
    pub(crate) fn enter(tty: &File) -> Option<Self> {
        let mode = Self {
            original: tcgetattr(tty).ok()?,
            tty: tty.try_clone().ok()?,
            raw: AtomicBool::new(false),
        };
        mode.set().ok()?;
        Some(mode)
    }

    /// Makes the terminal raw, also again after [`restore`](Self::restore):
    /// from the modes it had at first, whatever a program has set since.
    fn set(&self) -> io::Result<()> {
        let mut raw = self.original.clone();
        raw.make_raw();
        tcsetattr(&self.tty, OptionalActions::Now, &raw)?;
        self.raw.store(true, Ordering::SeqCst);
        Ok(())
    }

    /// Ends raw mode, until [`set`](Self::set) again.
    fn restore(&self) {
        self.raw.store(false, Ordering::SeqCst);
        // Input that arrived but was not read goes too, such as probe
        // answers after the timeout, so they do not show up at the shell
        // prompt. Keys typed meanwhile go with them. Answers that arrive
        // later still can show up; nothing here can wait for a terminal
        // that may never answer.
        super::set_back(&self.tty, &self.original);
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        // Once restored, the terminal is not touched again: from the
        // background that would stop kiri.
        if self.raw.load(Ordering::SeqCst) {
            self.restore();
        }
    }
}

/// Entering and leaving the pager's screen, as many times as needed: the
/// alternate screen and raw mode end once for each time they began, when the
/// screen is dropped or, before that, when a panic hook runs.
struct Leave {
    raw: RawMode,
    /// Whether the screen turns mouse reporting on.
    mouse: bool,
    /// Whether the screen is away: not entered yet, or left.
    away: AtomicBool,
}

impl Leave {
    /// Makes the terminal raw and enters the alternate screen on `out`, at
    /// first and again after [`run`](Self::run). After an error the terminal
    /// is as `run` leaves it; when it could not be made raw, nothing is
    /// written, as the main screen was never left.
    fn enter(&self, out: &mut impl Write) -> io::Result<()> {
        if let Err(error) = self.raw.set() {
            self.raw.restore();
            return Err(error);
        }
        // Before the first byte, so that a panic on the way leaves the
        // screen.
        self.away.store(false, Ordering::SeqCst);
        let mouse_on: &[u8] = if self.mouse { MOUSE_ON } else { b"" };
        let entered = out
            .write_all(&[ENTER_SCREEN, mouse_on].concat())
            .and_then(|()| out.flush());
        // And after, as a panic on another thread may have left the screen
        // in between, while it was being entered.
        self.away.store(false, Ordering::SeqCst);
        if entered.is_err() {
            self.run(out);
        }
        entered
    }

    /// Leaves the alternate screen on `out` and ends raw mode, unless the
    /// screen is away.
    fn run(&self, out: &mut impl Write) {
        if self.away.swap(true, Ordering::SeqCst) {
            return;
        }
        if self.mouse {
            let _ = out.write_all(MOUSE_OFF);
        }
        let _ = out.write_all(LEAVE_SCREEN);
        let _ = out.flush();
        self.raw.restore();
    }

    fn is_away(&self) -> bool {
        self.away.load(Ordering::SeqCst)
    }
}

/// The terminal while the pager shows a document: the alternate screen on
/// the output, and the controlling terminal in raw mode for keys. Both end
/// when it is dropped, also when a panic unwinds.
pub struct Screen<W: Write> {
    tty: File,
    out: W,
    /// What has been written and not yet flushed to `out`; dropped when a
    /// panic has left the screen, so no part of a frame lands on the main
    /// screen.
    buffer: Vec<u8>,
    leave: Arc<Leave>,
    /// Whether a panic hook of the screen's own is set.
    hooked: bool,
    /// The tmux hooks that signal the pane's moves, taken away when the
    /// screen is dropped, after the terminal is restored.
    hooks: Option<Hooks>,
    /// The signals that ask kiri to end. The last field, so that its
    /// handlers go only after the terminal is restored, and a signal that
    /// comes until then is caught rather than lost.
    signals: Signals,
}

impl Screen<Wrapping<Stdout>> {
    /// Whether [`open`](Self::open) finds a terminal to read keys from, which
    /// it does not open.
    pub fn can_open() -> bool {
        Self::usable_tty().is_some()
    }

    /// The controlling terminal, unless kiri is in the background, where
    /// raw mode would stop it.
    fn usable_tty() -> Option<File> {
        let tty = probe::controlling_terminal()?;
        (!probe::runs_in_background(&tty)).then_some(tty)
    }

    /// The pager's screen on standard output, with keys from the
    /// controlling terminal, so a piped document can be paged too, with
    /// kitty's graphics wrapped for tmux if `wrap`, and mouse reporting on
    /// if `mouse`. `None` without a controlling terminal or in the
    /// background, where raw mode would stop kiri until it is brought to
    /// the foreground. `caught` runs once the screen catches the signals,
    /// before the terminal is raw, such as to drop a guard that would
    /// otherwise end kiri by a signal with the terminal raw, and to hand
    /// the screen a signal the guard caught.
    pub fn open(caught: impl FnOnce(), wrap: bool, mouse: bool) -> Option<Self> {
        let tty = Self::usable_tty()?;
        let out = Wrapping::new(std::io::stdout(), wrap);
        let mut screen = Self::catching_on(tty, out, mouse, caught)?;
        screen.catch_panics();
        Some(screen)
    }
}

impl<W: Write> Screen<W> {
    /// The pager's screen on `out`, with keys from `tty`, catching the
    /// signals that would end kiri: [`read`](Self::read) fails once one
    /// comes, and [`close_then`](Self::close_then) then ends kiri with it,
    /// after the terminal is restored. They are caught before the terminal
    /// is raw, so that none can end kiri and leave it so; `caught` runs in
    /// between.
    fn catching_on(tty: File, out: W, mouse: bool, caught: impl FnOnce()) -> Option<Self> {
        let signals = Signals::catch();
        caught();
        Self::on(tty, out, signals, mouse)
    }

    /// The pager's screen on `out`, with keys from `tty`, mouse reporting
    /// on if `mouse`, and `signals` caught while it is open. When it
    /// cannot open, the signals end kiri again.
    fn on(tty: File, mut out: W, signals: Signals, mouse: bool) -> Option<Self> {
        let Some(raw) = RawMode::enter(&tty) else {
            signals.give_back();
            return None;
        };
        let leave = Leave {
            raw,
            mouse,
            away: AtomicBool::new(true),
        };
        if leave.enter(&mut out).is_err() {
            // `enter` restored the terminal, before a signal that came ends
            // kiri.
            signals.give_back();
            return None;
        }
        Some(Self {
            tty,
            out,
            buffer: Vec::new(),
            leave: Arc::new(leave),
            hooked: false,
            hooks: None,
            signals,
        })
    }

    /// Makes a panic leave the screen before its message is written, so the
    /// message stays on the main screen. A panic that
    /// [`crate::panics::catch`] catches, such as a load's in the
    /// background, which then fails, neither leaves the screen nor writes
    /// over it.
    fn catch_panics(&mut self) {
        let leave = Arc::clone(&self.leave);
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if crate::panics::catching() {
                return;
            }
            // Standard output is the screen's output: see `open`.
            leave.run(&mut std::io::stdout());
            previous(info);
        }));
        self.hooked = true;
    }

    /// Catches SIGUSR1 from now on, as a word that the pane may have moved
    /// (see [`moved`](Self::moved)), and then sets the hooks that send it.
    /// The handler only sets a flag. `set` gives none when there is no pane
    /// to hook; the signal is caught all the same. The hooks are taken
    /// away when the screen closes, on any way out.
    pub fn watch_moves(&mut self, set: impl FnOnce() -> Option<Hooks>) {
        let flag = Arc::clone(&self.signals.moved);
        if let Ok(id) = signal_hook::flag::register(SIGUSR1, flag) {
            self.signals.handlers.push(id);
            self.hooks = set();
        }
    }

    /// Whether a SIGUSR1 came since this was last asked.
    pub fn moved(&self) -> bool {
        self.signals.moved.swap(false, Ordering::SeqCst)
    }

    /// The signal that asked kiri to end, if one came.
    fn signal(&self) -> Option<i32> {
        self.signals.came()
    }

    /// Restores the terminal, and then ends kiri with the signal that
    /// asked it to end, if one came.
    #[cfg(test)]
    pub fn close(self) {
        self.close_then(|| {});
    }

    /// Restores the terminal, runs `after`, such as waiting for programs
    /// that are to end, and then ends kiri with the signal that asked it
    /// to end, if one came. The signals stay caught while `after` runs, so
    /// one that comes then ends kiri once `after` is over, as one that
    /// came while the screen was open does.
    pub fn close_then(mut self, after: impl FnOnce()) {
        let signals = std::mem::replace(&mut self.signals, Signals::none());
        // The hooks go with the screen, before `after` waits for programs.
        drop(self);
        after();
        if let Some(signal) = signals.came() {
            interrupt::end_by(signal);
        }
    }

    /// Gives the terminal away for `work`, such as an editor or a stop:
    /// leaves the screen, runs it and enters the screen again, and gives
    /// what `work` returned. What was written before is flushed first.
    ///
    /// A SIGINT or SIGQUIT that comes meanwhile is dropped, as Ctrl+C in an
    /// editor sends one to kiri too. After an error the screen stays away,
    /// with the terminal as it is, and the pager is to end: a signal asked
    /// kiri to end, or the screen could not be entered. `work` does not run
    /// when a signal came before.
    pub fn lend<R>(&mut self, work: impl FnOnce() -> R) -> io::Result<R> {
        if self.signal().is_some() {
            return Err(ended_by_signal());
        }
        self.flush()?;
        self.leave.run(&mut self.out);
        let done = work();
        let back = (self.await_foreground()).and_then(|()| self.leave.enter(&mut self.out));
        // Also after an error, or the Ctrl+\ of an editor would end kiri as
        // its own, with a core dump.
        self.signals.typed.store(0, Ordering::SeqCst);
        back.map(|()| done)
    }

    /// Waits, stopped, until kiri is in the foreground, where the screen can
    /// be entered. An error when it stays in the background without being
    /// stopped, and when a SIGTERM or SIGHUP came, as from `kill %1`, which
    /// continues a stopped kiri where it is, in the background: there SIGTTOU
    /// would stop it for good once it touches the terminal.
    fn await_foreground(&self) -> io::Result<()> {
        loop {
            if interrupt::came(&self.signals.ended).is_some() {
                return Err(ended_by_signal());
            }
            if !probe::runs_in_background(&self.tty) {
                return Ok(());
            }
            // Kiri does not stop where nothing can continue it, or with
            // SIGTTOU ignored or blocked, which would also let it write to
            // the shell's terminal.
            if !stop::stop_for_output() && probe::runs_in_background(&self.tty) {
                return Err(io::Error::other("kiri is in the background"));
            }
        }
    }

    /// The size of the window now.
    pub fn size(&self) -> Option<WindowSize> {
        window_size(&self.tty)
    }

    /// The bytes of the keys pressed, waiting at most `timeout` for the
    /// first; empty when none came, and an error when the terminal has
    /// gone away or a signal asked kiri to end.
    pub fn read(&mut self, timeout: Duration) -> io::Result<Vec<u8>> {
        let ready = super::readable(&self.tty, timeout);
        if self.signal().is_some() {
            return Err(ended_by_signal());
        }
        match ready {
            Ok(false) | Err(rustix::io::Errno::INTR) => return Ok(Vec::new()),
            Ok(true) => {}
            Err(error) => return Err(error.into()),
        }
        let mut buffer = [0; 1024];
        match self.tty.read(&mut buffer)? {
            // Ready but empty: the terminal has gone away.
            0 => Err(io::ErrorKind::UnexpectedEof.into()),
            read => Ok(buffer[..read].to_vec()),
        }
    }
}

impl<W: Write> Write for Screen<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.buffer.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        // The terminal is not the screen's to write to.
        if self.leave.is_away() {
            self.buffer.clear();
            return Ok(());
        }
        self.out.write_all(&self.buffer)?;
        self.buffer.clear();
        self.out.flush()
    }
}

impl<W: Write> Drop for Screen<W> {
    fn drop(&mut self) {
        let _ = self.flush();
        self.leave.run(&mut self.out);
        // Back to the default hook, as kiri sets no other. The hook cannot
        // be taken back while a panic runs it.
        if self.hooked && !std::thread::panicking() {
            let _ = std::panic::take_hook();
        }
    }
}

/// What the screen fails with once a signal asked kiri to end.
fn ended_by_signal() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "ended by a signal")
}

/// The alternate screen, with the cursor hidden, and focus reporting,
/// which tells the pager when its tmux pane is shown again.
const ENTER_SCREEN: &[u8] = b"\x1b[?1049h\x1b[?25l\x1b[?1004h";
/// Back to the main screen as it was, with the cursor shown.
const LEAVE_SCREEN: &[u8] = b"\x1b[?1004l\x1b[?25h\x1b[?1049l";
/// Mouse reporting on, in SGR encoding: presses and releases of the
/// buttons and the wheel, and the motion while a button is held, which
/// drags the help's bar. Motion with no button held is not asked for. tmux
/// passes these to the pane once it asks.
const MOUSE_ON: &[u8] = b"\x1b[?1000h\x1b[?1002h\x1b[?1006h";
/// Mouse reporting off.
const MOUSE_OFF: &[u8] = b"\x1b[?1006l\x1b[?1002l\x1b[?1000l";

#[cfg(test)]
mod tests;

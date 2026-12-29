//! Stopping kiri as Ctrl+Z stops a program, and learning whether it stopped.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rustix::process::{Signal, kill_current_process_group};
use signal_hook::consts::SIGCONT;

/// Stops kiri until the shell continues it, and returns whether it was
/// stopped; the terminal is to be as the shell expects it by then. The whole
/// process group stops, so that a pipeline such as `cat a.md | kiri` does.
///
/// With no shell to continue it, as in `kitty kiri a.md`, kiri goes on at
/// once: the system then ignores SIGTSTP. It would not ignore SIGSTOP, which
/// would stop kiri for good. Whether kiri was stopped shows from the SIGCONT
/// that continued it.
pub fn stop() -> bool {
    stop_by(Signal::TSTP)
}

/// As [`stop`], by SIGTTOU: the stop of a program that writes to its
/// terminal from the background.
pub(super) fn stop_for_output() -> bool {
    stop_by(Signal::TTOU)
}

/// Stops the process group by `signal`, which stops a process by default,
/// and returns whether kiri was stopped.
fn stop_by(signal: Signal) -> bool {
    let continued = Arc::new(AtomicBool::new(false));
    let Ok(handler) = signal_hook::flag::register(SIGCONT, Arc::clone(&continued)) else {
        return false;
    };
    let sent = kill_current_process_group(signal);
    // The signal may reach another thread a moment after the call returns,
    // and so may the SIGCONT. The turns are counted instead of the time, as
    // the clock also runs while kiri is stopped: a stop in the middle of the
    // wait leaves turns for the SIGCONT to arrive in.
    let stopped = sent.is_ok()
        && (0..WAIT_TURNS).any(|_| {
            std::thread::sleep(WAIT_TURN);
            continued.load(Ordering::SeqCst)
        });
    signal_hook::low_level::unregister(handler);
    stopped
}

/// How many times [`stop`] looks for the SIGCONT, about 100 ms in all: in
/// trials on Linux it came within 2 ms.
const WAIT_TURNS: u32 = 100;
/// The wait before each look.
const WAIT_TURN: Duration = Duration::from_millis(1);

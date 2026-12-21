//! Why a request to kiri's worker came to nothing, as the pager tells it:
//! one function turns how the worker ended or what it answered into a
//! reason.
//!
//! A worker that passes a limit is ended by a signal (`limits.rs`), so the
//! signal tells which limit it met: SIGXCPU the CPU time, SIGABRT after
//! `memory allocation of N bytes failed` the heap, SIGBUS a mapped file
//! that changed. SIGKILL and SIGTERM tell a kill from outside. Any text
//! from the worker is shown as one printable line.

use std::fmt;
use std::io;
use std::os::unix::process::ExitStatusExt;
use std::process::ExitStatus;

use rustix::process::Signal;

use super::protocol::FILE_CHANGED;

/// Why a request came to nothing, as the pager tells it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Failure {
    /// The worker passed its CPU time limit.
    Cpu,
    /// The worker's heap would have passed its limit.
    Heap,
    /// The file changed under the worker, or a new worker found another
    /// document than the first one did.
    Changed,
    /// The request passed its time on the clock.
    Slow,
    /// The worker could not do it: its error answer, the first line of its
    /// panic, or how it ended otherwise, as one printable line.
    Undrawn(String),
    /// The worker was killed by SIGKILL or SIGTERM: the signal. kiri's own
    /// kills at its limits are told otherwise, and the worker sends itself
    /// neither, so the kill came from outside the page, as from the user or
    /// the kernel's out-of-memory killer, or cannot be told from one that
    /// did.
    Killed(i32),
    /// The worker broke the protocol: why.
    Protocol(String),
    /// The request was stopped, or its handle ended, before it was done.
    Stopped,
    /// No worker was started for the request: the document's workers have
    /// ended too many times.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the handle tells it from the next commit on")
    )]
    NotTried,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::Cpu => f.write_str("too slow (CPU limit)"),
            Failure::Heap => f.write_str("too big (memory limit)"),
            Failure::Changed => f.write_str("the file changed, reload"),
            Failure::Slow => f.write_str("too slow"),
            Failure::Undrawn(why) => write!(f, "could not be drawn: {why}"),
            Failure::Killed(signal) => write!(f, "could not be drawn: {}", by_signal(*signal)),
            Failure::Protocol(why) => write!(f, "worker broke the protocol: {why}"),
            Failure::Stopped => f.write_str("stopped"),
            Failure::NotTried => f.write_str("not tried: its worker ended too many times"),
        }
    }
}

/// How a request ended without the answer it asked for.
#[derive(Debug)]
pub(crate) enum How {
    /// The worker answered with an error: its line.
    Answered(String),
    /// The worker said what the protocol does not allow: why.
    Refused(String),
    /// Its time on the clock ran out.
    TimedOut,
    /// The worker ended: how, and what it said on standard error while the
    /// request was at work.
    Ended {
        status: io::Result<ExitStatus>,
        said: Vec<u8>,
    },
    /// The worker could not be started or talked to.
    Failed(io::Error),
}

/// What the pager tells of a request that ended as `how` says: the one
/// place where a signal, an exit status or an answer becomes a reason.
pub(crate) fn failure(how: How) -> Failure {
    match how {
        How::Answered(line) if line == FILE_CHANGED => Failure::Changed,
        How::Answered(line) => Failure::Undrawn(one_line(&line)),
        How::Refused(why) => Failure::Protocol(one_line(&why)),
        How::TimedOut => Failure::Slow,
        How::Failed(error)
        | How::Ended {
            status: Err(error), ..
        } => Failure::Undrawn(one_line(&error.to_string())),
        How::Ended {
            status: Ok(status),
            said,
        } => ended(status, &String::from_utf8_lossy(&said)),
    }
}

/// Why a worker that ended with `status`, having said `said`, did not
/// answer.
fn ended(status: ExitStatus, said: &str) -> Failure {
    let heap = said.lines().any(|line| {
        let line = line.trim();
        line.starts_with("memory allocation of ") && line.ends_with(" bytes failed")
    });
    match status.signal() {
        Some(signal) if signal == Signal::XCPU.as_raw() => Failure::Cpu,
        Some(signal) if signal == Signal::ABORT.as_raw() && heap => Failure::Heap,
        Some(signal) if signal == Signal::BUS.as_raw() => Failure::Changed,
        Some(signal) if signal == Signal::KILL.as_raw() || signal == Signal::TERM.as_raw() => {
            Failure::Killed(signal)
        }
        Some(signal) => Failure::Undrawn(by_signal(signal)),
        None => Failure::Undrawn(last_words(said).unwrap_or_else(|| match status.code() {
            Some(0) => "the worker ended without answering".into(),
            Some(code) => format!("the worker ended with status {code}"),
            None => "the worker ended".into(),
        })),
    }
}

/// How a worker that ended by `signal` is told.
pub(crate) fn by_signal(signal: i32) -> String {
    format!("the worker ended by signal {signal}")
}

/// What a worker that ended said of why, as one printable line: the
/// message of its panic, or the first thing it said.
fn last_words(said: &str) -> Option<String> {
    let told = crate::child::first_lines(said)?;
    let lines: Vec<&str> = (told.lines().map(str::trim))
        .filter(|line| !line.is_empty() && !line.starts_with("note: "))
        .collect();
    let panicked = lines.iter().position(|line| line.contains(" panicked at "));
    let line = match panicked {
        Some(at) => lines.get(at + 1).or(lines.get(at)),
        None => lines.first(),
    }?;
    Some(one_line(line.strip_prefix("kiri: ").unwrap_or(line)))
}

/// `text` as one line that is safe to show: control characters replaced,
/// and a line break or a tab by a space.
fn one_line(text: &str) -> String {
    (crate::term::printable(text).chars())
        .map(|c| if c == '\n' || c == '\t' { ' ' } else { c })
        .collect()
}

#[cfg(test)]
mod tests;

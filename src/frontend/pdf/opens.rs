//! The opens of a run's PDFs: a handle for each, with a seat in the run's
//! pool of workers, asked side by side and waited for together.
//!
//! The wait ends when every open asked has come, each under its handle's own
//! deadline, which starts when the pool gives it a place. A line tells after a
//! moment that kiri waits, and Ctrl-C stops the wait and ends every handle.
//! Several files that go to the pager give the wait an end of its own
//! (`late.rs`), and the opens that have not come by then go on.

use std::io::Write;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use crate::load::worker::failure::Failure as WorkerFailure;
use crate::load::worker::handle::Pages;
use crate::load::worker::limits::{self, Limits};
use crate::load::worker::protocol::Source;
use crate::load::worker::share::Share;
use crate::term::progress::{DELAY, while_waiting};

use super::{Pdf, STEP, open_failure, pages_document};
use crate::frontend::loads::Guard;
use crate::frontend::route::Run;
use crate::frontend::{Failure, Platform};

/// A PDF whose worker's handle is started and whose open has not been taken.
/// Dropped, it ends the handle here and now, killing its worker, since kiri may
/// be about to end.
pub(in crate::frontend) struct Opening {
    /// The number of its file in the run.
    number: usize,
    /// Taken only as the opening ends.
    worker: Option<Share>,
    /// When the open was asked for, once it has been.
    asked: Option<Instant>,
    /// What the open will answer, once it has been asked.
    reply: Option<Receiver<Answer>>,
}

/// What an open came to.
type Answer = Result<Pages, WorkerFailure>;

impl Opening {
    /// The handle of the PDF in `file`, or held in memory when it came on
    /// standard input as `held`, which is the file numbered `number` of the
    /// run; or why there is none.
    pub(in crate::frontend) fn new(
        run: &Run,
        file: Option<&Path>,
        held: Option<Vec<u8>>,
        number: usize,
    ) -> Result<Opening, String> {
        #[cfg(test)]
        super::STARTED.with(crate::testing::Counter::bump);
        let source = match (held, file) {
            (Some(bytes), _) => Source::Bytes(bytes),
            (None, Some(file)) => Source::Path(file.to_path_buf()),
            (None, None) => return Err("there is no PDF to open".to_owned()),
        };
        let limits = Limits {
            cpu: limits::CPU,
            heap: run.settings.max_worker_heap.bytes(),
        };
        let seat = run.pool.seat(number);
        let worker = (run.context.platform.worker(source, limits, seat))
            .map_err(|error| format!("the worker cannot start: {error}"))?;
        Ok(Opening {
            number,
            worker: Some(worker),
            asked: None,
            reply: None,
        })
    }

    /// [`wait_for`] for this one.
    pub(in crate::frontend) fn wait(
        self,
        platform: &dyn Platform,
        guard: &mut Guard,
    ) -> Result<Result<Pdf, String>, Failure> {
        let opened = wait_for(platform, vec![self], guard)?.pop();
        Ok(opened.unwrap_or_else(|| Err("the open was stopped".to_owned())))
    }

    /// Asks for the open, unless it has been asked.
    pub(in crate::frontend) fn ask(&mut self) {
        if self.reply.is_none()
            && let Some(worker) = &self.worker
        {
            let (sender, receiver) = mpsc::channel();
            worker.open(move |pages| {
                let _ = sender.send(pages);
            });
            self.asked = Some(Instant::now());
            self.reply = Some(receiver);
        }
    }

    /// When the open was asked for, `None` before it is.
    pub(super) fn asked(&self) -> Option<Instant> {
        self.asked
    }

    /// The answer of the open, waited for at most `most`; `None` when it has
    /// not come, or is not asked for.
    pub(super) fn answer(&self, most: Duration) -> Option<Answer> {
        match self.reply.as_ref()?.recv_timeout(most) {
            Ok(pages) => Some(pages),
            Err(RecvTimeoutError::Disconnected) => Some(Err(WorkerFailure::Stopped)),
            Err(RecvTimeoutError::Timeout) => None,
        }
    }

    /// The PDF, whose open came to `answer`: its pages as a document and the
    /// handle that draws them, or why it cannot be shown with the handle, for
    /// the caller to end.
    pub(super) fn opened(mut self, answer: Answer) -> Result<Pdf, (Share, String)> {
        let worker = (self.worker.take()).expect("an opening has its worker until it ends");
        let document = answer
            .map_err(|why| open_failure(&why))
            .and_then(|pages| Ok((pages_document(&pages)?, pages)));
        match document {
            Ok((document, pages)) => {
                worker.adopt(pages);
                Ok(Pdf { document, worker })
            }
            Err(why) => Err((worker, why)),
        }
    }
}

impl Drop for Opening {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.end();
        }
    }
}

/// The PDFs of `openings`, in their order, each with its pages as a document
/// and the handle that draws them, or why it cannot be shown. Asks for the
/// opens not yet asked and waits for them all, as [`take`] does.
pub(in crate::frontend) fn wait_for(
    platform: &dyn Platform,
    openings: Vec<Opening>,
    guard: &mut Guard,
) -> Result<Vec<Result<Pdf, String>>, Failure> {
    let taken = take(platform, openings, None, guard)?;
    let stopped = |_| Err("the open was stopped".to_owned());
    Ok(taken
        .into_iter()
        .map(|taken| taken.unwrap_or_else(stopped))
        .collect())
}

/// What a wait came to for a PDF: what its open came to, or the open, which
/// had not come by the end of the wait.
pub(in crate::frontend) type Taken = Result<Result<Pdf, String>, Opening>;

/// Asks for the opens of `openings` not yet asked and waits for them, until
/// `until` when it is given; those that came before are taken however late
/// that is. A signal that `guard` catches meanwhile ends every handle and is
/// the failure. While an open still waits, the guard is held, since its worker
/// is then kiri's to end.
pub(super) fn take(
    platform: &dyn Platform,
    mut openings: Vec<Opening>,
    until: Option<Instant>,
    guard: &mut Guard,
) -> Result<Vec<Taken>, Failure> {
    if openings.is_empty() {
        return Ok(Vec::new());
    }
    openings.iter_mut().for_each(Opening::ask);
    let answers = match wait(platform, &openings, until, guard) {
        Ok(answers) => answers,
        Err(failure) => {
            // The last first: an ended handle leaves its place to none that
            // is about to be ended itself.
            openings.into_iter().rev().for_each(drop);
            return Err(failure);
        }
    };
    let taken = openings.into_iter().zip(answers);
    Ok(taken
        .map(|(opening, answer)| match answer {
            Some(answer) => Ok(opening.opened(answer).map_err(ended)),
            None => Err(opening),
        })
        .collect())
}

/// Waits for the answers of `openings`, all of them asked, until `until` when
/// it is given, and tells with a line on standard error, a terminal, that it
/// waits once it has gone on for a moment, as any wait of kiri's does
/// ([`while_waiting`]). A signal that `guard` catches stops the wait.
fn wait(
    platform: &dyn Platform,
    openings: &[Opening],
    until: Option<Instant>,
    guard: &mut Guard,
) -> Result<Vec<Option<Answer>>, Failure> {
    guard.catch(platform.interrupt());
    let mut answers: Vec<Option<Answer>> = vec![None; openings.len()];
    let mut signal = None;
    // Each open ends by itself, at its handle's deadline.
    let left = |opening: &Opening| match until {
        Some(until) => {
            let left = until.saturating_duration_since(Instant::now());
            platform.open_wait(opening.number, left)
        }
        None => Some(FOREVER),
    };
    let wait = |most: Duration| {
        let end = Instant::now() + most;
        loop {
            let mut missing = None;
            for (at, opening) in openings.iter().enumerate() {
                if answers[at].is_none()
                    && let Some(left) = left(opening)
                {
                    answers[at] = opening.answer(Duration::ZERO);
                    if answers[at].is_none() && !left.is_zero() {
                        missing.get_or_insert((at, left));
                    }
                }
            }
            signal = guard.signal();
            let Some((first, left)) = missing.filter(|_| signal.is_none()) else {
                return true;
            };
            let now = Instant::now();
            if now >= end {
                return false;
            }
            // Sleeps until the first that is missing comes, or a step.
            answers[first] = openings[first].answer(left.min(end - now).min(STEP));
        }
    };
    let out: Box<dyn Write> = match platform.stderr_is_terminal() {
        true => Box::new(platform.stderr()),
        false => Box::new(std::io::sink()),
    };
    let text = "kiri: opening the PDF…";
    while_waiting(out, DELAY, FOREVER, text, wait);
    if let Some(signal) = signal {
        return Err(guard.stopped(signal));
    }
    guard.hold(answers.iter().any(Option::is_none));
    // A signal that came as the last open came is not lost.
    match guard.release() {
        Some(signal) => Err(Failure::Signal(signal)),
        None => Ok(answers),
    }
}

/// Ends the worker of an open that failed, and gives why.
fn ended((worker, why): (Share, String)) -> String {
    worker.end();
    why
}

/// A limit for a wait that ends by itself.
const FOREVER: Duration = Duration::from_secs(365 * 24 * 3600);

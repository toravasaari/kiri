//! A PDF shown in the pager: the open of its worker, the document of its
//! pages and the handle that draws them.
//!
//! The open tells how many pages there are and how large, and the document is
//! one block a page.
//! The frontend asks the worker's handle for the open and waits for it
//! before the pager opens, as an image file is measured first, under the
//! handle's own deadline for an open: a line tells after a moment that it
//! waits, and Ctrl-C stops the wait. An encrypted or damaged PDF, a worker
//! that fails and a PDF of no pages give a message, not a page. The pages
//! are blocks (`Block::PdfPage`) of a document that is laid out and loaded
//! as any other: the pager's planner gives each page a job that the worker's
//! handle runs (`src/load/jobs.rs`).

use std::io::Write;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use crate::images::{ImageError, ImageKey};
use crate::load::jobs::{Answer, Ask};
use crate::load::worker::failure::{Failure as WorkerFailure, by_signal};
use crate::load::worker::handle::Pages;
use crate::load::worker::limits::{self, Limits};
use crate::load::worker::protocol::Source;
use crate::load::worker::share::Share;
use crate::session::plan;
use crate::session::settings::Paging;
use crate::term::progress::{DELAY, while_waiting};
use crate::typeset::diagnostic::{Code, Diagnostic};
use crate::typeset::model::{Block, Document, PdfPage};

use super::loads::Guard;
use super::route::Run;
use super::{Failure, Platform};

#[cfg(test)]
use crate::testing::Counter;

#[cfg(test)]
thread_local! {
    /// How many handles of workers this thread started, for the tests that
    /// say when one starts.
    pub(super) static STARTED: Counter = const { Counter::new() };
}

/// A PDF's pages as a document, and the handle of the worker that draws
/// them.
pub(super) struct Pdf {
    pub(super) document: Document,
    pub(super) worker: Share,
    /// What is told of the document besides its pages.
    pub(super) warnings: Vec<Diagnostic>,
}

/// Why the PDF of `run` cannot be shown, in plain words, or `None` when it
/// can: it is the one file, the output is a terminal that draws pictures,
/// paging is not off and the settings show pictures. The first of these that
/// fails is told.
pub(super) fn unshown(run: &Run) -> Option<&'static str> {
    let (context, caps) = (run.context, &run.caps);
    let terminal = context.platform.stdout_is_terminal() && caps.styling;
    let paged = terminal && run.adjusted.paging != Paging::Never;
    let caps = plan::for_output(paged, caps.clone());
    if !run.lone {
        Some("a PDF is shown on its own, not among other files")
    } else if !terminal {
        Some("PDF pages can be shown only on a terminal")
    } else if !paged {
        Some("PDF pages need the pager, and paging is off")
    } else if !run.settings.images.shown() {
        Some("PDF pages are pictures, and images are off")
    } else if !caps.draws_images() {
        Some("PDF pages need a terminal that draws pictures")
    } else {
        None
    }
}

/// Why the pages of a PDF that reach the printing are not printed: the
/// pager did not open, as it does not for a document that fits the window
/// with `paging = auto`.
pub(super) const NOT_PRINTED: &str = "PDF pages need the pager, which does not open for a document that fits the window: use --paging always";

/// Whether `document` is a PDF's: it has pages.
pub(super) fn has_pages(document: &Document) -> bool {
    (document.blocks.iter()).any(|block| matches!(block, Block::PdfPage(_)))
}

/// How long the wait for the open sleeps before it looks again at whether a
/// signal came and whether the line is due.
const STEP: Duration = Duration::from_millis(50);

/// The PDF in `file`, or held in memory when it came on standard input as
/// `held`, opened by a worker: its pages as a document with the handle that
/// draws them, or why it cannot be shown, as `name` is told. Waits for the
/// worker's open, and a signal that `guard` catches meanwhile ends the wait
/// and is the failure.
pub(super) fn open(
    run: &Run,
    file: Option<&Path>,
    held: Option<Vec<u8>>,
    guard: &mut Guard,
) -> Result<Result<Pdf, String>, Failure> {
    #[cfg(test)]
    STARTED.with(Counter::bump);
    let source = match (held, file) {
        (Some(bytes), _) => Source::Bytes(bytes),
        (None, Some(file)) => Source::Path(file.to_path_buf()),
        (None, None) => return Ok(Err("there is no PDF to open".to_owned())),
    };
    let limits = Limits {
        cpu: limits::CPU,
        heap: run.settings.max_worker_heap.bytes(),
    };
    let platform = run.context.platform;
    let worker = match platform.worker(source, limits) {
        Ok(worker) => worker,
        Err(error) => return Ok(Err(format!("the worker cannot start: {error}"))),
    };
    let (sender, receiver) = mpsc::channel();
    worker.open(move |pages| {
        let _ = sender.send(pages);
    });
    let opened = match wait(platform, &receiver, guard) {
        Ok(opened) => opened,
        Err(failure) => {
            worker.end();
            return Err(failure);
        }
    };
    match opened
        .map_err(|why| open_failure(&why))
        .and_then(|pages| pages_document(&pages))
    {
        Ok((document, warnings)) => Ok(Ok(Pdf {
            document,
            worker,
            warnings,
        })),
        Err(why) => {
            worker.end();
            Ok(Err(why))
        }
    }
}

/// Waits for the open `receiver` brings, and tells with a line on standard
/// error, a terminal, that it waits once it has gone on for a moment, as any
/// wait of kiri's does ([`while_waiting`]). A signal that `guard` catches
/// stops the wait.
fn wait(
    platform: &dyn Platform,
    receiver: &Receiver<Result<Pages, WorkerFailure>>,
    guard: &mut Guard,
) -> Result<Result<Pages, WorkerFailure>, Failure> {
    guard.catch(platform.interrupt());
    let (mut opened, mut signal) = (None, None);
    let wait = |most: Duration| {
        let end = Instant::now() + most;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match receiver.recv_timeout(left.min(STEP)) {
                Ok(pages) => opened = Some(pages),
                Err(RecvTimeoutError::Disconnected) => opened = Some(Err(WorkerFailure::Stopped)),
                Err(RecvTimeoutError::Timeout) => {}
            }
            signal = guard.signal();
            if opened.is_some() || signal.is_some() {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
        }
    };
    let out: Box<dyn Write> = match platform.stderr_is_terminal() {
        true => Box::new(platform.stderr()),
        false => Box::new(std::io::sink()),
    };
    // The open ends by itself, at the handle's deadline.
    let text = "kiri: opening the PDF…";
    while_waiting(out, DELAY, FOREVER, text, wait);
    if let Some(signal) = signal {
        return Err(guard.stopped(signal));
    }
    // A signal that came as the open came is not lost.
    match (guard.release(), opened) {
        (Some(signal), _) => Err(Failure::Signal(signal)),
        (None, Some(opened)) => Ok(opened),
        (None, None) => Ok(Err(WorkerFailure::Stopped)),
    }
}

/// A limit for a wait that ends by itself.
const FOREVER: Duration = Duration::from_secs(365 * 24 * 3600);

/// What is told of a worker that could not open the document: its own
/// words when it gave an error, and otherwise how it failed.
pub(super) fn open_failure(failure: &WorkerFailure) -> String {
    match failure {
        WorkerFailure::Undrawn(why) => why.clone(),
        WorkerFailure::Killed(signal) => by_signal(*signal),
        WorkerFailure::Cpu => "the PDF is too slow to open (CPU limit)".to_owned(),
        WorkerFailure::Heap => "the PDF is too big to open (memory limit)".to_owned(),
        WorkerFailure::Slow => "the PDF is too slow to open".to_owned(),
        WorkerFailure::Changed => "the file changed while it was opened".to_owned(),
        WorkerFailure::Protocol(why) => format!("the worker broke the protocol: {why}"),
        WorkerFailure::Stopped => "the open was stopped".to_owned(),
    }
}

/// The document of the pages `pages` lists, one block a page, with what is
/// told of it: that a PDF of more pages than an open lists shows only those;
/// why there is none when the PDF has no pages.
pub(super) fn pages_document(pages: &Pages) -> Result<(Document, Vec<Diagnostic>), String> {
    if pages.count == 0 || pages.sizes.is_empty() {
        return Err("the PDF has no pages".to_owned());
    }
    let blocks = (pages.sizes.iter().enumerate())
        .map(|(at, size)| Block::PdfPage(PdfPage::new(at + 1, size.width, size.height)));
    let warnings = match pages.count > pages.sizes.len() {
        true => vec![Diagnostic::new(
            Code::Pdf,
            format!(
                "the PDF has {} pages, of which the first {} are shown",
                pages.count,
                pages.sizes.len()
            ),
        )],
        false => Vec::new(),
    };
    Ok((Document::new(blocks.collect()), warnings))
}

/// What a reread of a PDF asks of its worker: the open of the document as it
/// is now, which the answer holds, as `Result<Pages, String>`: the pages, or
/// why they cannot be had. The work ends early when `stop` is set.
pub(super) fn reopening(worker: Share) -> Ask {
    Ask::new(move |stop| {
        let (sender, receiver) = mpsc::channel();
        worker.open(move |pages| {
            let _ = sender.send(pages);
        });
        loop {
            match receiver.recv_timeout(STEP) {
                Ok(pages) => {
                    let opened: Result<Pages, String> = pages.map_err(|why| open_failure(&why));
                    return Ok(Answer::new(opened));
                }
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) if stop.load(Ordering::SeqCst) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
        Err(ImageError::Corrupt("the open was stopped".to_owned()))
    })
}

/// The key of the work that opens the PDF of the document numbered
/// `document` again.
pub(super) fn open_key(document: usize) -> ImageKey {
    ImageKey::Answer {
        document,
        name: "open".to_owned(),
    }
}

/// Whether `key` is that of the work that opens a PDF again.
pub(super) fn is_open(key: &ImageKey) -> bool {
    matches!(key, ImageKey::Answer { name, .. } if name == "open")
}

//! A PDF shown in the pager: the open of its worker, the document of its
//! pages and the handle that draws them.
//!
//! The open tells how many pages there are and how large, and the document is
//! one block a page.
//! The frontend asks each PDF's handle for the open and waits for that of a
//! PDF alone before the pager opens, as an image file is measured first
//! (`opens`). Among several files the pager waits only [`FIRST_WAIT`], and a
//! PDF that opens later comes to its place while the pager shows the others
//! (`late`). An encrypted or damaged PDF, a worker
//! that fails and a PDF of no pages give a message, not a page. The pages
//! are blocks (`Block::PdfPage`) of a document that is laid out and loaded
//! as any other: the pager's planner gives each page a job that the worker's
//! handle runs (`src/load/jobs.rs`). Printed, without the pager, the pages
//! are asked for one at a time (`print.rs`).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

pub(super) mod late;
pub(super) mod opens;

use crate::images::{ImageError, ImageKey};
use crate::load::jobs::{Answer, Ask};
use crate::load::worker::failure::{Failure as WorkerFailure, by_signal};
use crate::load::worker::handle::{Pages, Slice};
use crate::load::worker::share::Share;
use crate::load::worker::workers::PdfWorkers;
use crate::session::plan;
use crate::session::settings::Paging;
use crate::typeset::diagnostic::Diagnostic;
use crate::typeset::fonts::Region;
use crate::typeset::images::bookmarks::Bookmarks;
use crate::typeset::model::{Block, Document, PdfPage};

use super::loads::CANNOT_SHOW_IMAGES;
use super::route::Run;

#[cfg(test)]
use crate::testing::Counter;

#[cfg(test)]
thread_local! {
    /// How many handles of workers this thread started, for the tests that
    /// say when one starts.
    pub(super) static STARTED: Counter = const { Counter::new() };
}

/// Why there are no pages when an open ended before it came.
const STOPPED: &str = "the open was stopped";

/// A PDF's pages as a document, and the handle of the worker that draws
/// them.
pub(super) struct Pdf {
    pub(super) document: Document,
    pub(super) worker: Share,
}

/// Why the PDFs of `run` cannot be shown, in plain words, or `None` when
/// they can: the output is a terminal that draws pictures, in the pager or
/// printed, and the settings show pictures. The first of these that fails
/// is told; output that draws no pictures is told as it is
/// for an image file.
pub(super) fn unshown(run: &Run) -> Option<&'static str> {
    let (context, caps) = (run.context, &run.caps);
    let terminal = context.platform.stdout_is_terminal() && caps.styling;
    let paged = terminal && run.adjusted.paging != Paging::Never;
    let caps = plan::for_output(paged, caps.clone());
    if !terminal {
        Some(CANNOT_SHOW_IMAGES)
    } else if !run.settings.images.shown() {
        Some("PDF pages are pictures, and images are off")
    } else if !caps.draws_images() {
        Some(CANNOT_SHOW_IMAGES)
    } else {
        None
    }
}

/// The warnings of the regions whose text the pages of the PDFs of `workers`
/// drawn so far lack a font for, each naming its file as `name_of` gives it
/// for the number of its document: `None` for a PDF shown alone.
pub(super) fn missing_fonts(
    workers: &PdfWorkers,
    name_of: impl Fn(usize) -> Option<String>,
) -> Vec<Diagnostic> {
    (workers.iter())
        .flat_map(|(document, worker)| {
            let file = name_of(document);
            (worker.missing_fonts().into_iter())
                .map(move |region| missing_font(region, file.as_deref()))
        })
        .collect()
}

/// That the text of `region` is left out of a PDF's pages, for want of a
/// font; `file` names the PDF among several.
pub(super) fn missing_font(region: Region, file: Option<&str>) -> Diagnostic {
    let warning = Diagnostic::missing_font(region);
    match file {
        Some(file) => warning.in_file(file),
        None => warning,
    }
}

/// How long the pager waits for the opens of the PDFs among several files, all
/// of them together, from when they were asked for: most PDFs open in less, and
/// a reader does not notice it.
const FIRST_WAIT: Duration = Duration::from_millis(100);

/// How long a wait for a worker sleeps before it looks again at whether it
/// is to go on.
const STEP: Duration = Duration::from_millis(50);

/// How long the worker reads the first slice of the outline, about. An
/// outline of thousands of entries is read in this.
const FIRST_SLICE: Duration = Duration::from_millis(200);

/// How long the first view waits for the first slice of the outline: the
/// slice, and what an entry may take past it.
const OUTLINE_WAIT: Duration = Duration::from_millis(300);

/// An outline of which nothing is read.
const UNREAD: Bookmarks = Bookmarks {
    entries: Vec::new(),
    more: true,
};

/// The first slice of the outline of the PDF that `worker` has opened, for
/// the first view in the pager, which waits for it. One that does not come in
/// time is an outline of which nothing is read yet: the contents bar does not
/// open by itself for it, so that the pages do not become narrower just after
/// they are shown.
pub(super) fn first_outline(worker: &Share, document: usize) -> Bookmarks {
    let (sender, receiver) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let slice = Slice {
        from: 0,
        most: FIRST_SLICE,
    };
    worker.outline(
        outline_key(document),
        slice,
        Arc::clone(&stop),
        move |read| {
            drop(sender.send(read));
        },
    );
    match receiver.recv_timeout(OUTLINE_WAIT) {
        Ok(read) => first_of(read),
        Err(_) => {
            // The pages may take the worker from it then.
            stop.store(true, Ordering::SeqCst);
            UNREAD
        }
    }
}

/// The outline whose first slice came to `read`. One that failed is taken for
/// a document without an outline: the same slice would end the next worker
/// too. One that was stopped has failed at nothing, and can be read yet.
fn first_of(read: Result<Bookmarks, WorkerFailure>) -> Bookmarks {
    read.unwrap_or_else(|why| match why {
        WorkerFailure::Stopped => UNREAD,
        _ => Bookmarks::default(),
    })
}

/// The key of the work that reads a slice of the outline of the PDF of the
/// document numbered `document`.
pub(super) fn outline_key(document: usize) -> ImageKey {
    ImageKey::Answer {
        document,
        name: "outline".to_owned(),
    }
}

/// Whether `key` is that of the work that reads a slice of an outline.
pub(super) fn is_outline(key: &ImageKey) -> bool {
    matches!(key, ImageKey::Answer { name, .. } if name == "outline")
}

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
        WorkerFailure::Stopped => STOPPED.to_owned(),
        WorkerFailure::NotTried => WorkerFailure::NotTried.to_string(),
    }
}

/// The document of the pages `pages` lists, one block a page, or why there
/// is none: the PDF has no pages.
pub(super) fn pages_document(pages: &Pages) -> Result<Document, String> {
    if pages.sizes.is_empty() {
        return Err("the PDF has no pages".to_owned());
    }
    let blocks = (pages.sizes.iter().enumerate())
        .map(|(at, size)| Block::PdfPage(PdfPage::new(at + 1, size.width, size.height)));
    Ok(Document::new(blocks.collect()))
}

/// What the open of a PDF read again came to: its pages and the first slice
/// of its outline, or why they cannot be had.
pub(super) type Reopened = Result<(Pages, Bookmarks), String>;

/// What a reread of a PDF asks of its worker: the open of the document as it
/// is now, which the answer holds, as [`Reopened`]. The outline comes with
/// the pages, so that the contents bar does not go and come back; the pages
/// shown before stay meanwhile, so the wait for it has no limit but the
/// handle's. The work ends early when `stop` is set.
pub(super) fn reopening(worker: Share) -> Ask {
    Ask::new(move |stop| {
        let ((sender, pages), (tell, outline)) = (mpsc::channel(), mpsc::channel());
        worker.open_with_outline(
            FIRST_SLICE,
            move |opened| drop(sender.send(opened)),
            move |read| drop(tell.send(read)),
        );
        let stopped = || ImageError::Corrupt(STOPPED.to_owned());
        let opened = heard(&pages, stop).ok_or_else(stopped)?;
        let read = heard(&outline, stop).ok_or_else(stopped)?;
        let reopened: Reopened =
            (opened.map_err(|why| open_failure(&why))).map(|pages| (pages, first_of(read)));
        Ok(Answer::new(reopened))
    })
}

/// How long the worker reads a later slice of the outline, about: the pages
/// that the view wants wait for no more than this.
const LATER_SLICE: Duration = Duration::from_millis(500);

/// The work that reads a slice of the outline of the document numbered
/// `document` from its entry `from`, which the answer holds, as
/// [`Bookmarks`]. It ends early when `stop` is set.
pub(super) fn reading_outline(worker: Share, document: usize, from: usize) -> Ask {
    Ask::new(move |stop| {
        let (sender, receiver) = mpsc::channel();
        let slice = Slice {
            from,
            most: LATER_SLICE,
        };
        let given_up = Arc::new(AtomicBool::new(false));
        let stops = Arc::clone(&given_up);
        worker.outline(outline_key(document), slice, stops, move |read| {
            drop(sender.send(read));
        });
        let read = heard(&receiver, stop);
        // The worker is not asked for it any more, if it has not been yet.
        given_up.store(true, Ordering::SeqCst);
        match read {
            Some(Ok(read)) => Ok(Answer::new(read)),
            Some(Err(why)) => Err(ImageError::Corrupt(why.to_string())),
            None => Err(ImageError::Corrupt("the outline was stopped".to_owned())),
        }
    })
}

/// What `receiver` brings; `None` when nothing comes, or `stop` is set first.
fn heard<T>(receiver: &Receiver<T>, stop: &AtomicBool) -> Option<T> {
    loop {
        match receiver.recv_timeout(STEP) {
            Ok(came) => return Some(came),
            Err(RecvTimeoutError::Disconnected) => return None,
            Err(RecvTimeoutError::Timeout) if stop.load(Ordering::SeqCst) => return None,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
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

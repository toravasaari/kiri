//! A PDF shown in the pager: the document of its pages, one block a page,
//! and the handle of the worker that draws them.
//!
//! The pages are blocks (`Block::PdfPage`) of a document that is laid out
//! and loaded as any other: the pager's planner gives each page a job that
//! the worker's handle runs (`src/load/jobs.rs`). The open, which tells how
//! many pages there are and how large, is a stub here: a fixed answer, the
//! three pages of `tests/fixtures/pdf/three-pages.pdf`, so that this part
//! stands alone. PDF-5.4 replaces it with the worker's own open and the wait
//! for it.

use std::path::Path;

use crate::load::worker::limits::{self, Limits};
use crate::load::worker::protocol::Source;
use crate::load::worker::share::Share;
use crate::session::plan;
use crate::session::settings::Paging;
use crate::typeset::model::{Block, Document, PdfPage};

use super::route::Run;

/// The stub of the open's answer: the size in points of each page, those of
/// `three-pages.pdf`. Another file shows its first pages at these sizes, and
/// a page that it lacks fails.
const STUB: [(f32, f32); 3] = [(595.0, 842.0), (842.0, 595.0), (300.0, 1200.0)];

#[cfg(test)]
thread_local! {
    /// How many handles of workers this thread started, for the tests that
    /// say when one starts.
    pub(super) static STARTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A PDF's pages as a document, and the handle of the worker that draws
/// them.
pub(super) struct Pdf {
    pub(super) document: Document,
    pub(super) worker: Share,
}

/// Whether the PDF of `run` can be shown: it is the one file, the output is
/// a terminal that draws pictures and pages, and the settings show pictures.
/// Otherwise it is told as it was until its pages were shown (PDF-5.4 tells
/// each case in its own words).
pub(super) fn shows(run: &Run) -> bool {
    let (context, caps) = (run.context, &run.caps);
    let terminal = context.platform.stdout_is_terminal() && caps.styling;
    let paged = terminal && run.adjusted.paging != Paging::Never;
    let caps = plan::for_output(paged, caps.clone());
    run.lone && run.documents && paged && run.settings.images.shown() && caps.draws_images()
}

/// Whether `document` is a PDF's: it has pages.
pub(super) fn has_pages(document: &Document) -> bool {
    (document.blocks.iter()).any(|block| matches!(block, Block::PdfPage(_)))
}

/// The PDF in `file`, or held in memory when it came on standard input as
/// `held`, as the pages of a document with the worker that draws them; `None`
/// when the worker's handle cannot be made.
pub(super) fn pdf(file: Option<&Path>, held: Option<Vec<u8>>) -> Option<Pdf> {
    #[cfg(test)]
    STARTED.with(|started| started.set(started.get() + 1));
    let source = match (held, file) {
        (Some(bytes), _) => Source::Bytes(bytes),
        (None, Some(file)) => Source::Path(file.to_path_buf()),
        (None, None) => return None,
    };
    let limits = Limits {
        cpu: limits::CPU,
        heap: limits::HEAP,
    };
    let worker = Share::start(source, limits).ok()?;
    let pages = (STUB.iter().enumerate())
        .map(|(at, &(width, height))| Block::PdfPage(PdfPage::new(at + 1, width, height)));
    let document = Document::new(pages.collect());
    Some(Pdf { document, worker })
}

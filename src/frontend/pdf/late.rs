//! The PDFs of a run in the pager: the workers of those that have opened, and
//! the opens that the pager does not wait for.
//!
//! The opens are waited for together, for [`FIRST_WAIT`] from when the first
//! was asked ([`first_wait`]). A PDF that has not opened by then is a note at
//! its place in the stream, and its open goes on. The pager's loop takes what
//! came at each poll of the loads ([`Pdfs::came`]): the pages, or why there are
//! none, which is told too once the pager has closed ([`Pdfs::take_failed`]).
//! Where the pager does not open after all, the rest are waited for before
//! anything is printed ([`Pdfs::wait`]), so the note is never printed.
//!
//! The opens still waiting when the pager closes end with their workers
//! ([`Pdfs::end`]), and nothing is told of them.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use super::opens::{Opening, wait_for};
use super::{FIRST_WAIT, Pdf, STEP};
use crate::frontend::loads::Guard;
use crate::frontend::{Failure, Platform};
use crate::load::worker::share::Share;
use crate::load::worker::workers::PdfWorkers;
use crate::typeset::model::{Block, Document};

/// What stands at the place of a PDF that has not opened yet.
const NOTE: &str = "opening the PDF…";

/// What the first wait came to for a PDF: what its open came to, or the open
/// that still waits.
pub(in crate::frontend) type First = Result<Result<Pdf, String>, Opening>;

/// The document of a PDF that was waited for, or why there is none, which
/// names the file, by the number of its file.
type Opened = (usize, Result<Document, String>);

/// Waits for the opens of `openings`, all of them asked, each with the number
/// of its file, until [`FIRST_WAIT`] after the first was asked. Those that came
/// before are taken however late this is called. A signal that `guard` catches
/// meanwhile ends every handle and is the failure. The guard is left held
/// while an open still waits, for the pager's screen to take over, since the
/// workers are then kiri's to end.
pub(in crate::frontend) fn first_wait(
    platform: &dyn Platform,
    openings: Vec<(usize, Opening)>,
    guard: &mut Guard,
) -> Result<Vec<First>, Failure> {
    let Some(asked) = (openings.iter())
        .filter_map(|(_, opening)| opening.asked())
        .min()
    else {
        return Ok(Vec::new());
    };
    guard.catch(platform.interrupt());
    let end = asked + FIRST_WAIT;
    let mut first = Vec::new();
    for (number, opening) in openings {
        let answer = loop {
            let left = end.saturating_duration_since(Instant::now());
            let most = platform.open_wait(number, left);
            let Some(most) = most.filter(|_| guard.signal().is_none()) else {
                break None;
            };
            let answer = opening.answer(most.min(STEP));
            if answer.is_some() || most <= STEP {
                break answer;
            }
        };
        first.push(match answer {
            Some(answer) => Ok(opening.opened(answer).map_err(ended)),
            None => Err(opening),
        });
    }
    if let Some(signal) = guard.signal() {
        // The last first, as in `wait_for`.
        while first.pop().is_some() {}
        return Err(guard.stopped(signal));
    }
    if first.iter().all(Result::is_ok)
        && let Some(signal) = guard.release()
    {
        return Err(Failure::Signal(signal));
    }
    Ok(first)
}

/// Ends the worker of an open that failed, and gives why.
pub(super) fn ended((worker, why): (Share, String)) -> String {
    worker.end();
    why
}

/// An open that still waits.
struct Late {
    /// The number of its file.
    number: usize,
    /// What the file is called.
    name: String,
    opening: Opening,
}

/// The PDFs of a run in the pager, by the numbers of their files.
#[derive(Default)]
pub(in crate::frontend) struct Pdfs {
    workers: RefCell<PdfWorkers>,
    waiting: RefCell<Vec<Late>>,
    /// The numbers of the files whose open failed in the pager, each with why,
    /// which names the file.
    failed: RefCell<Vec<(usize, String)>>,
}

impl Pdfs {
    /// The PDFs that have opened, whose pages `workers` draw.
    pub(in crate::frontend) fn new(workers: PdfWorkers) -> Self {
        Pdfs {
            workers: RefCell::new(workers),
            ..Self::default()
        }
    }

    /// The document that stands for the file numbered `number`, called `name`,
    /// until `opening` has come.
    pub(in crate::frontend) fn note(
        &self,
        number: usize,
        name: &str,
        opening: Opening,
    ) -> Document {
        self.waiting.borrow_mut().push(Late {
            number,
            name: name.to_owned(),
            opening,
        });
        Document::new(vec![Block::Note(NOTE.to_owned())])
    }

    /// The workers of the PDFs that have opened.
    pub(in crate::frontend) fn workers(&self) -> PdfWorkers {
        self.workers.borrow().clone()
    }

    /// Whether an open still waits.
    pub(in crate::frontend) fn waits(&self) -> bool {
        !self.waiting.borrow().is_empty()
    }

    /// The documents of the PDFs whose open came since the last call, each by
    /// the number of its file: its pages, or why it cannot be shown.
    pub(in crate::frontend) fn came(&self, platform: &dyn Platform) -> Vec<(usize, Document)> {
        let waiting = self.waiting.take();
        let mut came = Vec::new();
        for late in waiting {
            let look = platform.open_wait(late.number, Duration::ZERO);
            let Some(answer) = look.and_then(|most| late.opening.answer(most)) else {
                self.waiting.borrow_mut().push(late);
                continue;
            };
            let document = match late.opening.opened(answer) {
                Ok(pdf) => self.adopt(late.number, pdf),
                Err((worker, why)) => {
                    // Its last share, whose drop does not wait for the end.
                    drop(worker);
                    let told = format!("{}: {why}", late.name);
                    self.failed.borrow_mut().push((late.number, told));
                    Document::new(vec![Block::Error(why)])
                }
            };
            came.push((late.number, document));
        }
        came
    }

    /// Waits for the opens that are left, and gives the document of each, or
    /// why there is none, by the number of its file.
    pub(in crate::frontend) fn wait(
        &self,
        platform: &dyn Platform,
        guard: &mut Guard,
    ) -> Result<Vec<Opened>, Failure> {
        let waiting = self.waiting.take();
        let numbers: Vec<_> = (waiting.iter())
            .map(|late| (late.number, late.name.clone()))
            .collect();
        let openings = waiting.into_iter().map(|late| late.opening).collect();
        let opened = wait_for(platform, openings, guard)?;
        let opened = numbers.into_iter().zip(opened);
        Ok(opened
            .map(|((number, name), opened)| {
                let document = opened.map(|pdf| self.adopt(number, pdf));
                (number, document.map_err(|why| format!("{name}: {why}")))
            })
            .collect())
    }

    /// The document of the PDF numbered `number`, whose worker draws its pages
    /// from now on.
    fn adopt(&self, number: usize, pdf: Pdf) -> Document {
        self.draws(number, pdf.worker);
        pdf.document
    }

    /// `worker` draws the pages of the PDF numbered `number`.
    pub(in crate::frontend) fn draws(&self, number: usize, worker: Share) {
        self.workers.borrow_mut().insert(number, worker);
    }

    /// Why each PDF whose open failed in the pager cannot be shown, by the
    /// number of its file, once.
    pub(in crate::frontend) fn take_failed(&self) -> Vec<(usize, String)> {
        self.failed.take()
    }

    /// Ends the opens that still wait, and their workers with them.
    pub(in crate::frontend) fn end(&self) {
        // The last first: an ended worker leaves its place to none that is
        // about to be ended itself.
        let mut waiting = self.waiting.take();
        while waiting.pop().is_some() {}
    }
}

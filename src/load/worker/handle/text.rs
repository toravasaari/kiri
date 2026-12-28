//! The texts of pages that a handle asks its worker for: behind all else, a
//! slice of pages at a time, and what a page that ends its worker costs.
//!
//! Texts are read ahead of any need, so they give way to a page or an open: none
//! are asked for while one waits, and those that take long are ended for it.
//!
//! A slice that ends its worker does not tell which page did it. The pages are
//! then asked for one at a time, from the first of the slice on, until one ends
//! its worker alone: its text cannot be read, and the pages after it are asked
//! for a slice at a time again. So each such page ends two workers, however many
//! the slice had, and the owner is told of a page that has no text to read and
//! never has to look for it.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use super::{Failed, Failure, For, Handle, Shared, is_set};
use crate::base::lock::lock;
use crate::load::worker::failure::{How, failure};
use crate::load::worker::protocol::{Answer, MOST_TEXTS, Request, TEXT_SLICE};
use crate::load::worker::running::Running;
use crate::typeset::images::ImageKey;
use crate::typeset::images::page_text::PageText;

/// What reading a text leaves in the worker's heap, for each byte of the text
/// and its places: an estimate for the mark of the rules, as the pixels are of a
/// page drawn. It was measured to be 1.7 over the 100,000 pages of one document,
/// whose texts would else pass the heap limit at some 90,000.
pub(super) const LEFT_BY_TEXT: usize = 4;

/// What reading a page leaves in the worker's heap at least, also when it has
/// no text or cannot be read: hayro keeps what it parsed of the page. Pages of
/// vector drawings left 57 kB each, over 8,000 of them.
pub(super) const LEFT_BY_PAGE: usize = 64_000;

/// What reading a page that came as `text` leaves in the worker's heap, for the
/// mark of the rules.
fn left(text: &Option<PageText>) -> usize {
    let bytes = text.as_ref().map_or(0, PageText::bytes);
    bytes.saturating_mul(LEFT_BY_TEXT).max(LEFT_BY_PAGE)
}

/// The pages whose texts are asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Texts {
    /// The first, the first of the document being 1.
    pub from: usize,
    /// How many, at most: as many of them are read as come in
    /// [`TEXT_SLICE`].
    pub most: usize,
}

/// The texts of pages, one after the other from the first asked for: `None` for
/// a page whose text cannot be read, which need not be asked for again.
pub(crate) type Read = Vec<Option<PageText>>;

impl Handle {
    /// Asks for the texts of `pages`, unless `stop` is set before they are
    /// read. `key` is for the queue alone: they go behind all else. `reply` is
    /// told as that of [`Handle::page`]: the texts of at least one page, or why
    /// there are none:
    ///
    /// - [`Failure::Stopped`] when they were stopped, and when they gave way to a
    ///   page or an open: they may be asked for again once none waits.
    /// - Any other failure is not of a page, and the next pages would meet it
    ///   too: no worker starts, the file changed, or the workers ended too many
    ///   times ([`Failure::NotTried`]).
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the search of the pager is to ask for them")
    )]
    pub(crate) fn text(
        &self,
        key: ImageKey,
        pages: Texts,
        stop: Arc<AtomicBool>,
        reply: impl FnOnce(Result<Read, Failure>) + Send + 'static,
    ) {
        let task = self.asking(key, stop, reply, move |shared, stop| {
            shared.texts(pages, stop)
        });
        self.lane.add(task.behind());
    }
}

impl Shared {
    /// The texts of the first of `pages`, as [`Handle::text`] tells them.
    fn texts(&self, pages: Texts, stop: &AtomicBool) -> Result<Read, Failure> {
        let mut state = lock(&self.state);
        let until = Instant::now() + TEXT_SLICE;
        let first = pages.from.max(1);
        let wanted = pages.most.clamp(1, MOST_TEXTS);
        let mut texts = Read::new();
        let mut retried = false;
        let why = loop {
            if self.waits.pressing() || is_set(Some(stop)) {
                break Failure::Stopped;
            }
            let running = match self.worker(&mut state, For::Text, Some(stop)) {
                Ok(running) => running,
                Err(why) => {
                    let failed = Failed::from(why);
                    state.note_failure(For::Text, &failed);
                    break failed.why;
                }
            };
            // One may have come while the worker was waited for or opened.
            if self.waits.pressing() || is_set(Some(stop)) {
                self.seat.put_back(running);
                break Failure::Stopped;
            }
            let most = if state.one_by_one { 1 } else { wanted };
            let from = first.saturating_add(texts.len());
            let (read_before, count) = (running.drew, running.pages.sizes.len());
            let failed = match self.read_texts(running, Texts { from, most }) {
                Ok(read) => {
                    let known = read.iter().flatten().count();
                    state.texts_read = state.texts_read.saturating_add(known);
                    texts.extend(read);
                    retried = false;
                    let next = first.saturating_add(texts.len());
                    let over = texts.len() >= wanted || next > count || Instant::now() >= until;
                    if over || !state.one_by_one {
                        return Ok(texts);
                    }
                    continue;
                }
                Err(failed) => failed,
            };
            let ended = !failed.lived && !matches!(failed.why, Failure::Stopped | Failure::Changed);
            // Once more, as a page that is drawn: what was read before may have
            // taken the memory.
            let again = most == 1
                && read_before
                && !retried
                && matches!(failed.why, Failure::Heap | Failure::Killed(_));
            if again {
                retried = true;
                continue;
            }
            state.note_failure(For::Text, &failed);
            if !ended {
                break failed.why;
            }
            state.one_by_one = most > 1;
            if most == 1 {
                texts.push(None);
                return Ok(texts);
            }
        };
        // What stopped the reading is told to the next request, when some pages
        // were read before it.
        match texts.is_empty() {
            true => Err(why),
            false => Ok(texts),
        }
    }

    /// The texts of `pages` as `running` reads them, which is put back when it
    /// lives.
    fn read_texts(&self, running: Running, pages: Texts) -> Result<Read, Failed> {
        let Texts { from, most } = pages;
        let request = Request::Text { from, most };
        let (bytes, expect) = (request.to_bytes(), request.expect(0));
        let asked = self.request(running, &bytes, expect, self.rules.text, &|ran| {
            self.texts_give_way(ran)
        });
        let refused = |why: &str| Err(failure(How::Refused(why.into())).into());
        match asked? {
            (running, Answer::Text(texts)) => {
                if from - 1 + texts.len() > running.pages.sizes.len() {
                    return refused("the text of a page that the document does not have");
                }
                self.used(running, texts.iter().map(left).sum());
                Ok(texts)
            }
            (running, Answer::Error(line)) => {
                self.seat.put_back(running);
                Err(Failed::answered(line))
            }
            // The answer is refused as soon as its header is in.
            (_, Answer::Pages { .. } | Answer::Page(_) | Answer::Outline(_)) => {
                refused("no text in answer to a text")
            }
        }
    }

    /// Whether texts that `ran` so long give way: they are over the rules'
    /// `slow_text`, and a page or an open waits in the queue, or one of another
    /// document for a place, which is asked first, as in [`Shared::gives_way`].
    fn texts_give_way(&self, ran: Duration) -> bool {
        ran >= self.rules.slow_text && (self.seat.gives_way() || self.waits.pressing())
    }
}

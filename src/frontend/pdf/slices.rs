//! What the pager reads of a PDF a slice at a time while it is shown: each
//! slice is work that the loads run under an `ImageKey::Answer`, and that has
//! the PDF's worker bring it.
//!
//! One slice of a kind is under way at a time, whichever PDF it is of
//! ([`UnderWay`]). Which one is wanted next is the pager's choice
//! (`src/session/outline.rs` for the outline, `src/session/page_texts.rs` for
//! the texts of the pages).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use super::{heard, outline_key, text_key};
use crate::images::ImageError;
use crate::load::jobs::{Answer, Ask};
use crate::load::worker::failure::Failure;
use crate::load::worker::handle::{Slice, Texts as Pages};
use crate::load::worker::share::Share;
use crate::session::page_texts::{ReadText, Texts, TextsCame, Unread};

/// Where the slice of one kind that the pager asked for last is, with the
/// number of the document it is of.
#[derive(Debug, Default)]
pub(crate) enum UnderWay<T> {
    /// None is asked for.
    #[default]
    No,
    /// On its way.
    Asked(usize),
    /// It came, until [`UnderWay::take`] gives it.
    Came(usize, T),
}

impl<T> UnderWay<T> {
    /// Whether another slice may be asked for.
    pub(crate) fn is_free(&self) -> bool {
        matches!(self, Self::No)
    }

    /// `came` is the answer of the document numbered `document`: one that is
    /// not asked for is nobody's.
    pub(crate) fn came(&mut self, document: usize, came: T) {
        if matches!(self, Self::Asked(asked) if *asked == document) {
            *self = Self::Came(document, came);
        }
    }

    /// The slice that came, once, with the number of its document.
    pub(crate) fn take(&mut self) -> Option<(usize, T)> {
        match std::mem::take(self) {
            Self::Came(document, came) => Some((document, came)),
            other => {
                *self = other;
                None
            }
        }
    }

    /// Lets go of a slice of the document numbered `document`, which has
    /// become another.
    pub(crate) fn forget(&mut self, document: usize) {
        if matches!(self, Self::Asked(of) | Self::Came(of, _) if *of == document) {
            *self = Self::No;
        }
    }
}

/// What a worker replies to the sender that `ask` is given, with the flag
/// that is set once the reply is not waited for any more; `None` when `stop`
/// is set before it comes, or none is to come.
fn replied<T>(stop: &AtomicBool, ask: impl FnOnce(Arc<AtomicBool>, Sender<T>)) -> Option<T> {
    let (sender, receiver) = mpsc::channel();
    let given_up = Arc::new(AtomicBool::new(false));
    ask(Arc::clone(&given_up), sender);
    let reply = heard(&receiver, stop);
    // The worker is not asked for it any more, if it has not been yet.
    given_up.store(true, Ordering::SeqCst);
    reply
}

/// How long the worker reads a later slice of the outline, about: the pages
/// that the view wants wait for no more than this.
const LATER_SLICE: Duration = Duration::from_millis(500);

/// The work that reads a slice of the outline of the document numbered
/// `document` from its entry `from`, which the answer holds, as
/// [`Bookmarks`](crate::typeset::images::bookmarks::Bookmarks). It ends early
/// when `stop` is set.
pub(crate) fn reading_outline(worker: Share, document: usize, from: usize) -> Ask {
    Ask::new(move |stop| {
        let read = replied(stop, |given_up, sender| {
            let slice = Slice {
                from,
                most: LATER_SLICE,
            };
            worker.outline(outline_key(document), slice, given_up, move |read| {
                drop(sender.send(read));
            });
        });
        match read {
            Some(Ok(read)) => Ok(Answer::new(read)),
            Some(Err(why)) => Err(ImageError::Corrupt(why.to_string())),
            None => Err(ImageError::Corrupt("the outline was stopped".to_owned())),
        }
    })
}

/// The work that reads `texts` of a PDF, which the answer holds as
/// [`TextsCame`], also when none could be read. They are folded here, off the
/// pager's loop. It ends early when `stop` is set.
pub(crate) fn reading_texts(worker: Share, texts: Texts) -> Ask {
    let Texts { file, from, most } = texts;
    Ask::new(move |stop| {
        let read = replied(stop, |given_up, sender| {
            let pages = Pages {
                from: from + 1,
                most,
            };
            worker.text(text_key(file), pages, given_up, move |read| {
                drop(sender.send(read));
            });
        });
        let read = match read {
            Some(Ok(texts)) => Ok((texts.into_iter())
                .map(|text| Some(Arc::new(ReadText::new(text?))))
                .collect()),
            Some(Err(Failure::Stopped)) | None => Err(Unread::Stopped),
            Some(Err(why)) => Err(Unread::Lost(why.to_string())),
        };
        Ok(Answer::new(TextsCame { from, read }))
    })
}

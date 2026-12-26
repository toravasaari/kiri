//! The outline of a PDF as the pager reads on in it: which slice is wanted
//! next, and what one that came does to the contents.
//!
//! The first slice comes with the document ([`Document::outline`]). The rest
//! is read a slice at a time, and only while the contents bar shows it, or
//! the reader opened the bar and there is nothing in it yet. The pager asks
//! [`State::outline_wanted`] at each poll of the loads and gives what comes
//! to [`State::outline_came`]; the step then shows it. A PDF is the document
//! kiri was started with, so its outline is that of the base view.
//!
//! [`Document::outline`]: crate::typeset::model::Document::outline

use crate::session::contents_bar::NO_HEADINGS;
use crate::session::edition::Edition;
use crate::session::sidebar::Visibility;
use crate::session::state::{State, Told, Waiting};
use crate::typeset::images::bookmarks::{Bookmarks, MOST_ENTRIES};

/// Told when the contents bar is asked for before any of the outline is read.
pub(super) const READING: &str = "reading the contents…";

impl Edition {
    /// Whether more of its contents can be read.
    pub(super) fn reads_on(&self) -> bool {
        self.contents.is_partial() && !self.rest_lost
    }

    /// Whether it has no contents yet, and they can be read.
    pub(super) fn is_unread(&self) -> bool {
        self.contents.entries().is_empty() && self.reads_on()
    }
}

impl State {
    /// The entry that the next slice of the outline is wanted from, in a
    /// window of `columns`; `None` when none is wanted: all of it is read, or
    /// no bar shows it, or the document is being read again.
    pub(crate) fn outline_wanted(&self, columns: u16) -> Option<usize> {
        // Another document on top has contents of its own.
        if self.deck.document().is_some() || self.rereading != Waiting::No {
            return None;
        }
        let edition = (self.base.edition.as_ref()).filter(|edition| edition.reads_on())?;
        let read = edition.contents.entries().len();
        // A bar that shows by itself does not open for an outline that is
        // late, so nothing is read for it.
        let shown = read > 0 || self.sidebar.visibility == Visibility::Open;
        (shown && self.sidebar.width(columns, true) > 0).then_some(read)
    }

    /// Whether the bar is to open in a window of `columns` as soon as some of
    /// the outline is read.
    pub(super) fn waits_for_outline(&self, columns: u16) -> bool {
        self.sidebar.visibility == Visibility::Open
            && self.sidebar.width(columns, true) > 0
            && (self.document().edition.as_ref()).is_some_and(Edition::is_unread)
    }

    /// Takes in a slice of the outline that `read` has from the end of what
    /// was read before, or that it could not be read: the outline then stays
    /// as far as it came. The entries there keep their places, so the
    /// selection and the entry gone to stay, and so do the folds.
    pub(crate) fn outline_came(&mut self, read: Option<Bookmarks>) {
        let Some(edition) = &mut self.base.edition else {
            return;
        };
        match read {
            Some(Bookmarks { mut entries, more }) => {
                let contents = &edition.contents;
                let room = MOST_ENTRIES.saturating_sub(contents.entries().len());
                let more = more && entries.len() < room;
                entries.truncate(room);
                edition.contents = contents.grown(entries, more);
            }
            None => edition.rest_lost = true,
        }
        (self.sidebar.folds).follow(&edition.names, &edition.contents);
        // The reader still waits for the bar that was asked for.
        if self
            .told
            .as_ref()
            .is_some_and(|told| told.message == READING)
        {
            let none = edition.contents.entries().is_empty();
            match (none, edition.reads_on()) {
                (true, true) => {}
                (true, false) => self.told = Some(Told::new(NO_HEADINGS)),
                (false, _) => self.told = None,
            }
        }
        self.outline_grew = true;
    }
}

#[cfg(test)]
mod tests;

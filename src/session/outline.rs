//! The outline of a PDF as the pager reads on in it: which slice is wanted
//! next, and what one that came does to the contents.
//!
//! The first slice comes with the document ([`Document::outline`]). The rest
//! is read a slice at a time, and only while the contents bar shows it, or
//! the reader opened the bar and there is nothing in it yet. The pager asks
//! [`State::outline_wanted`] at each poll of the loads and gives what comes
//! to [`State::outline_came`]; the step then shows it. A PDF is a document
//! kiri was started with, alone or among files, so its outline is in the base
//! view's contents: under its file's header there, the file at the top of the
//! view read first. A PDF among files has nothing read before the pager.
//!
//! [`Document::outline`]: crate::typeset::model::Document::outline

use crate::session::contents_bar::NO_HEADINGS;
use crate::session::edition::Edition;
use crate::session::sidebar::{self, Visibility};
use crate::session::state::{State, Told, Waiting};
use crate::typeset::contents::Contents;
use crate::typeset::images::bookmarks::{Bookmarks, MOST_ENTRIES};

/// Told when the contents bar is asked for before any of the outline is read.
pub(super) const READING: &str = "reading the contents…";

impl Edition {
    /// Takes over from `old`, an edition of the same files, what was read of
    /// the outlines of those that are as they were: a PDF that came since has
    /// none read, and the others keep theirs.
    pub(super) fn carry_outlines(&mut self, old: &Edition) {
        let unread: Vec<usize> = self.contents.partial_files().collect();
        for file in unread {
            if old.versions().get(file) != self.versions().get(file) {
                continue;
            }
            self.contents = self.contents.carried(&old.contents, file);
            if old.lost.contains(&file) {
                self.lost.insert(file);
            }
        }
    }

    /// The files whose contents can be read further, in their order.
    fn to_read(&self) -> impl Iterator<Item = usize> + '_ {
        (self.contents.partial_files()).filter(|file| !self.lost.contains(file))
    }

    /// Whether more of its contents can be read.
    pub(super) fn reads_on(&self) -> bool {
        self.to_read().next().is_some()
    }

    /// Whether it has no contents yet, and they can be read.
    pub(super) fn is_unread(&self) -> bool {
        self.contents.entries().is_empty() && self.reads_on()
    }
}

impl State {
    /// The file whose outline the next slice is wanted of, and the entry it
    /// is wanted from, in a window of `columns` with file `top` at the top of
    /// the view: that file first, then the others in their order. `None` when
    /// none is wanted: all of them are read, or no bar shows them, or the
    /// document is being read again.
    pub(crate) fn outline_wanted(&self, columns: u16, top: usize) -> Option<(usize, usize)> {
        // Another document on top has contents of its own.
        if self.deck.document().is_some() || self.rereading != Waiting::No {
            return None;
        }
        let edition = self.base.edition.as_ref()?;
        let top = edition.to_read().find(|&file| file == top);
        let file = top.or_else(|| edition.to_read().next())?;
        let read = edition.contents.entries().len();
        // A bar that shows by itself does not open for an outline that is
        // late, so nothing is read for it.
        let shown = read > 0 || self.sidebar.visibility == Visibility::Open;
        let shown = shown && self.sidebar.width(columns, true) > 0;
        shown.then(|| (file, edition.contents.given_of(file).count()))
    }

    /// Whether the bar is to open in a window of `columns` as soon as some of
    /// the outline is read.
    pub(super) fn waits_for_outline(&self, columns: u16) -> bool {
        self.sidebar.visibility == Visibility::Open
            && self.sidebar.width(columns, true) > 0
            && (self.document().edition.as_ref()).is_some_and(Edition::is_unread)
    }

    /// Takes in a slice of the outline of file `file`, that `read` has from
    /// the end of what was read of it before, or that it could not be read:
    /// its outline then stays as far as it came. The selection, the entry
    /// gone to and the folds stay.
    pub(crate) fn outline_came(&mut self, file: usize, read: Option<Bookmarks>) {
        let Some(edition) = &mut self.base.edition else {
            return;
        };
        // The file may show another document since the slice was asked for.
        if !edition.contents.partial_files().any(|other| other == file) {
            return;
        }
        match read {
            Some(Bookmarks { mut entries, more }) => {
                let contents = &edition.contents;
                let room = MOST_ENTRIES.saturating_sub(contents.entries().len());
                let full = entries.len() >= room;
                entries.truncate(room);
                let mut grown = contents.grown(file, entries, more);
                if full {
                    grown.close();
                }
                let before = std::mem::replace(&mut edition.contents, grown);
                self.follow_insert(&before, file);
            }
            None => {
                edition.lost.insert(file);
                (self.sidebar.folds).follow(&edition.names, &edition.contents);
            }
        }
        let Some(edition) = &self.base.edition else {
            return;
        };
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

    /// Follows the folds, and what is kept by the number of an entry or a row
    /// of the bar's list, after entries came under file `file` of contents
    /// that were `before`: those after them have other numbers, and the
    /// list stays on the rows it showed.
    fn follow_insert(&mut self, before: &Contents, file: usize) {
        let Some(edition) = &self.base.edition else {
            return;
        };
        let names = &edition.names[..];
        let listed = sidebar::listed(before, (&self.sidebar.folds, names));
        self.sidebar.folds.follow(names, &edition.contents);
        let now = sidebar::listed(&edition.contents, (&self.sidebar.folds, names));
        // The entries of `file` and of the files before it keep their numbers.
        let at = before.entries().partition_point(|entry| entry.file <= file);
        let added = edition.contents.entries().len() - before.entries().len();
        let renumbered = |entry| if entry < at { entry } else { entry + added };
        // The row that shows the entry that row `row` did, or the first under
        // it that shows one.
        let row = |row: usize| {
            let under = listed.get(row..).unwrap_or_default();
            let found = (under.iter().enumerate()).find_map(|(below, &at)| Some((below, at?)));
            let row_now = found.and_then(|(below, entry)| {
                let entry = Some(renumbered(entry));
                let at = now.iter().position(|&other| other == entry)?;
                Some(at.saturating_sub(below))
            });
            row_now.unwrap_or(row)
        };
        let bar = &mut self.base.bar;
        bar.first = row(bar.first);
        if let Some(scrolled) = &mut bar.scrolled {
            scrolled.first = row(scrolled.first);
        }
        bar.renumber(renumbered);
        // With a view on top, the selection is that of its bar.
        if self.deck.document().is_none() {
            self.sidebar.selected = self.sidebar.selected.map(renumbered);
        }
    }
}

#[cfg(test)]
mod tests;

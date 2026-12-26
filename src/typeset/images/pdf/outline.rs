//! The outline of a PDF, its bookmarks, read a slice at a time.
//!
//! A `Walk` is how far the reading of one document's outline has come. It
//! keeps references into the file and not the entries, so a slice goes on
//! from where the one before ended with nothing read anew. The file may be
//! hostile: the entries may loop, nest without end or be too many, so they
//! are followed by reference, with those met before kept, and within the
//! limits of `bookmarks`.

use std::collections::HashSet;
use std::time::Instant;

use hayro::hayro_syntax::Pdf as Document;
use hayro::hayro_syntax::object::{Dict, ObjRef, String as Bytes};

use super::destinations::{Action, Destinations, action};
use super::text;
use crate::typeset::contents::Given;
use crate::typeset::images::bookmarks::{Bookmarks, DEEPEST, LONGEST_TITLE, MOST_ENTRIES};

/// How far the outline of one document has been read.
#[derive(Default)]
pub(super) struct Walk {
    /// The entries to read next, the last of them first, each with its level:
    /// the next one of every level there is. `None` before the first slice.
    ahead: Option<Vec<(ObjRef, u8)>>,
    /// Those met, listed or not: one met again is a loop.
    met: HashSet<ObjRef>,
    /// How many entries were passed.
    passed: usize,
}

impl Walk {
    /// Reads entries of the outline of `pdf` into `read`, from the one
    /// numbered `from`, the first being 0, until `until` or the end of the
    /// outline. At least one entry is passed however late it is. When
    /// hayro panics, `read` has the entries before that, as an outline that
    /// ends there.
    pub(super) fn read(
        &mut self,
        pdf: &Document,
        destinations: &Destinations,
        from: usize,
        until: Instant,
        read: &mut Bookmarks,
    ) {
        if from < self.passed {
            *self = Walk::default();
        }
        loop {
            let Some((entry, level)) = self.next(pdf) else {
                return;
            };
            if self.passed > from {
                read.entries.push(given(pdf, destinations, &entry, level));
            }
            if Instant::now() >= until {
                read.more = self.goes_on();
                return;
            }
        }
    }

    /// The next entry of the outline of `pdf`, with its level, which is then
    /// passed; `None` at the end and at the limit of entries.
    fn next<'a>(&mut self, pdf: &'a Document) -> Option<(Dict<'a>, u8)> {
        let ahead = self.ahead.get_or_insert_with(|| first(pdf));
        while self.passed < MOST_ENTRIES {
            let (reference, level) = ahead.pop()?;
            if !self.met.insert(reference) {
                continue;
            }
            let Some(entry) = pdf.xref().get::<Dict<'a>>(reference.into()) else {
                continue;
            };
            ahead.extend(entry.get_ref("Next").map(|next| (next, level)));
            if level < DEEPEST {
                ahead.extend(entry.get_ref("First").map(|first| (first, level + 1)));
            }
            self.passed += 1;
            return Some((entry, level));
        }
        None
    }

    /// Whether there may be more entries. One ahead may still be a loop, and
    /// the slice after this one is then empty.
    fn goes_on(&self) -> bool {
        self.passed < MOST_ENTRIES && self.ahead.as_ref().is_some_and(|ahead| !ahead.is_empty())
    }
}

/// The first entry of the outline of `pdf`, if it has one.
fn first(pdf: &Document) -> Vec<(ObjRef, u8)> {
    let xref = pdf.xref();
    let catalog = xref.get::<Dict<'_>>(xref.root_id());
    let outline = catalog.and_then(|catalog| catalog.get::<Dict<'_>>("Outlines"));
    let first = outline.and_then(|outline| outline.get_ref("First"));
    first.map(|first| (first, 1)).into_iter().collect()
}

/// `entry` of the outline of `pdf`, at `level`, as the contents bar has it.
fn given(pdf: &Document, destinations: &Destinations, entry: &Dict<'_>, level: u8) -> Given {
    let title = entry.get::<Bytes<'_>>("Title");
    let page = match action(entry) {
        Some(Action::GoTo(destination)) => destinations.page(pdf, &destination),
        Some(Action::Address(_)) | None => None,
    };
    Given {
        level,
        text: title.map_or(String::new(), |title| {
            text::line(title.as_bytes(), LONGEST_TITLE)
        }),
        page: page.map(|page| page - 1),
        // A count below zero is of the entries that opening it would show.
        folded: entry.get::<i32>("Count").is_some_and(|count| count < 0),
    }
}

#[cfg(test)]
mod tests;

//! The contents of the shown documents: their headings, or entries given as
//! a list, as a flat list, and the entry the reader is in.
//!
//! The list is made from the named places of [`Targets`], not from the
//! documents again: a heading there has its id and its place, and this adds
//! its level and its text, read from the block at that place, or for a
//! heading written in a block of HTML from `Named::inner`, which
//! `targets()` has read. It does not know where it is drawn, nor how a
//! heading is shown.
//!
//! `contents` makes the list: one entry for each heading, with its file, its
//! block path, its level, one line of plain text, its key and its `Target`,
//! where Enter on it goes.
//! `Contents::listed` makes it of entries given instead, each with a level,
//! a text, a page and whether it starts folded, such as the bookmarks of a
//! PDF; their levels may go past 6 and their pages need not be in order.
//! `Contents::current` finds the entry that a line of either layout is in, and
//! `Contents::at_page` the one a page of a file is in, by binary search. The
//! state engine's `Edition` holds the list.
//! `Contents::grown` puts more of a given list of a file under its header,
//! such as the bookmarks of a PDF among several files.

use std::collections::{BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};

use crate::typeset::anchors::anchor_text;
use crate::typeset::controls::{Special, shown};
use crate::typeset::hidden::disarmed;
use crate::typeset::images::bookmarks::{Bookmarks, MOST_ENTRIES};
use crate::typeset::locate::Map;
use crate::typeset::model::{Block, Document};
use crate::typeset::position::Pos;
use crate::typeset::targets::{NamedKind, Targets};

/// Where Enter on an entry goes, in the entry's file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// The start of the file.
    Top,
    /// The heading with this id.
    Heading(String),
    /// The top of this page of a PDF, counted from 0.
    Page(usize),
    /// No place: the entry names a page the document does not have.
    Nowhere,
}

/// An entry that is given, such as a bookmark of a PDF, and not read off
/// headings.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Given {
    /// 1 for an entry at the top, and more under it.
    pub level: u8,
    pub text: String,
    /// The page of the PDF it goes to, counted from 0; `None` without one
    /// in the document.
    pub page: Option<usize>,
    /// Whether the entry starts folded.
    pub folded: bool,
}

/// One line of the contents: a heading, or a file when several are shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub file: usize,
    /// The block of the heading; empty for a file.
    pub path: Vec<usize>,
    /// Where the heading is: the block, or for a heading written in a
    /// block of HTML, the bytes of the element, from its start tag to the
    /// end of its end tag; the start of the file for a file; the start of
    /// the page for a given entry, and `None` for one without a place.
    pub start: Option<Pos>,
    /// 1 to 6 for a heading, more for a given entry, 0 for a file.
    pub level: u8,
    /// What the heading says, on one line; the name of a file.
    pub text: String,
    /// What keeps the entry's fold, with the file's name: the id of a
    /// heading, as a link to `#id` names it, which is empty for a heading
    /// without text; a number made of the titles that lead to a given entry;
    /// `None` for a file. So `(file, key)` is a key of its own for each
    /// entry.
    pub key: Option<String>,
    pub target: Target,
    /// Whether the entry is folded when it is first listed.
    pub folded: bool,
}

impl Entry {
    /// What the entry was given as.
    fn as_given(&self) -> Given {
        Given {
            level: self.level,
            text: self.text.clone(),
            page: match self.target {
                Target::Page(page) => Some(page),
                Target::Top | Target::Heading(_) | Target::Nowhere => None,
            },
            folded: self.folded,
        }
    }
}

/// The entries of the shown documents, in the order of the documents.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Contents {
    entries: Vec<Entry>,
    /// The indexes of the entries that have a place, in the order of the
    /// places.
    order: Vec<usize>,
    /// The files whose entries go on past the ones here, which were not
    /// read.
    partial: BTreeSet<usize>,
}

/// The contents of `files`, each a document and the name its header shows
/// when several files are shown, with `targets` of the same documents.
pub fn contents<'a>(
    files: impl IntoIterator<Item = (Option<&'a str>, &'a Document)>,
    targets: &Targets,
) -> Contents {
    let mut entries = Vec::new();
    // `named` is in the order of the documents, so a file's headings are
    // one run of it.
    let mut named = targets.named.iter().peekable();
    // The PDFs among several files, with the bookmarks that came with them.
    let mut pdfs = Vec::new();
    for (file, (name, document)) in files.into_iter().enumerate() {
        if name.is_some() && document.is_pages() {
            pdfs.push((file, document.outline.as_ref()));
        }
        if let Some(name) = name {
            entries.push(Entry {
                file,
                path: Vec::new(),
                start: Some(Pos::block(file, &[])),
                level: 0,
                text: title(name),
                key: None,
                target: Target::Top,
                folded: false,
            });
        }
        let headings: Vec<_> =
            std::iter::from_fn(|| named.next_if(|named| named.range.start.file == file))
                .filter(|named| named.kind == NamedKind::Heading)
                .collect();
        if headings.is_empty() {
            continue;
        }
        // The blocks are listed once for the file, and only when one of its
        // headings is a block of its own: a file whose headings are all in
        // blocks of HTML costs nothing here.
        let blocks =
            (headings.iter().any(|named| named.inner.is_none())).then(|| document.blocks());
        entries.extend(headings.into_iter().filter_map(|named| {
            let path = &named.range.start.path;
            // A heading written in a block of HTML has its level and text
            // in `inner`, read by `targets()`: the block at its place holds
            // more than the heading.
            let (level, text) = match (&named.inner, &blocks) {
                (Some(inner), _) => (inner.level, title(&inner.text)),
                (None, Some(blocks)) => {
                    let at = blocks.binary_search_by(|(other, _)| other.cmp(path)).ok()?;
                    let Block::Heading { level, content, .. } = blocks[at].1 else {
                        return None;
                    };
                    (*level, title(&anchor_text(content)))
                }
                (None, None) => return None,
            };
            Some(Entry {
                file,
                path: path.clone(),
                start: Some(named.range.start.clone()),
                level,
                text,
                key: Some(named.id.clone()),
                target: Target::Heading(named.id.clone()),
                folded: false,
            })
        }));
    }
    // The headings are listed in the order of the documents.
    let order = (0..entries.len()).collect();
    let mut contents = Contents {
        entries,
        order,
        partial: BTreeSet::new(),
    };
    for (file, outline) in pdfs {
        contents = match outline {
            Some(Bookmarks { entries, more }) => {
                contents.grown(file, entries.iter().cloned(), *more)
            }
            None => contents.grown(file, [], true),
        };
    }
    contents
}

/// The key of a given entry made of `parts`: their hash, since the titles
/// themselves take a hundred megabytes in a long and deep outline.
fn key_of(parts: &impl Hash) -> String {
    let mut hasher = DefaultHasher::new();
    parts.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// `text` as the contents bar shows it: on one line, as [`one_line`] has it,
/// with no direction control or tag character.
fn title(text: &str) -> String {
    disarmed(&one_line(text)).into_owned()
}

/// `text` on one line: the runs of white space are one space, and any
/// other control character is U+FFFD, as `Span::new` has it, so that a
/// drawer that writes the text as it is sends no escape to the terminal.
fn one_line(text: &str) -> String {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|word| shown(word, Special::Replacement, Special::Replacement))
        .collect();
    words.join(" ")
}

impl Contents {
    /// The entries `given`, of a lone file, in the order they are given.
    /// Each is keyed by the titles that lead to it, so that its fold does not
    /// move to another entry when the list changes, and by a count for the
    /// second and later of those with the same titles. `partial` is whether
    /// the list goes on past them.
    pub fn listed(given: impl IntoIterator<Item = Given>, partial: bool) -> Self {
        let mut entries: Vec<Entry> = Vec::new();
        // The level and key of the entries that the next one may be under.
        let mut above: Vec<(u8, String)> = Vec::new();
        let mut same: HashMap<String, usize> = HashMap::new();
        for given in given {
            let level = given.level.max(1);
            while above.last().is_some_and(|(other, _)| *other >= level) {
                above.pop();
            }
            // The key is made of the title as it is kept, so that
            // [`Contents::grown`], which has only that, makes it again.
            let text = title(&given.text);
            let mut key = key_of(&(above.last().map(|(_, parent)| parent), &text));
            let count = same.entry(key.clone()).or_default();
            *count += 1;
            if *count > 1 {
                key = key_of(&(&key, *count));
            }
            above.push((level, key.clone()));
            entries.push(Entry {
                file: 0,
                path: Vec::new(),
                start: given.page.map(|page| Pos::block(0, &[page])),
                level,
                text,
                key: Some(key),
                target: given.page.map_or(Target::Nowhere, Target::Page),
                folded: given.folded,
            });
        }
        let mut order: Vec<usize> = (0..entries.len())
            .filter(|&at| entries[at].start.is_some())
            .collect();
        // A stable sort: entries of one page stay as given.
        order.sort_by(|&a, &b| entries[a].start.cmp(&entries[b].start));
        Self {
            entries,
            order,
            partial: partial.then_some(0).into_iter().collect(),
        }
    }

    /// This list with the entries `given` after the given ones of file
    /// `file`, when a list that is given comes in parts: as
    /// [`Contents::listed`] makes it of all of them, so the entries here keep
    /// their keys, and those before them their indexes. `more` is whether the
    /// list of the file goes on past them still.
    ///
    /// The whole list holds at most [`MOST_ENTRIES`]: what is past that is
    /// left out, and a full list goes on for no file.
    pub fn grown(&self, file: usize, given: impl IntoIterator<Item = Given>, more: bool) -> Self {
        let own = self.given_of(file).map(Entry::as_given);
        let listed = Self::listed(own.chain(given).take(self.room(file)), more);
        self.with_given(file, &listed, more)
    }

    /// This list with what `old` had of the given entries of file `file`,
    /// when this one has read none of them yet, as far as there is room.
    pub fn carried(&self, old: &Self, file: usize) -> Self {
        let more = old.partial.contains(&file);
        let given = old.given_of(file).map(Entry::as_given);
        let listed = Self::listed(given.take(self.room(file)), more);
        self.with_given(file, &listed, more)
    }

    /// How many given entries file `file` may have, so that the whole list
    /// holds no more than [`MOST_ENTRIES`].
    fn room(&self, file: usize) -> usize {
        let others = self.entries.len() - self.given_of(file).count();
        MOST_ENTRIES.saturating_sub(others)
    }

    /// This list with the entries of `listed`, a list that is given, as those
    /// of file `file`, in place of the ones it had. `more` is whether they go
    /// on.
    fn with_given(&self, file: usize, listed: &Self, more: bool) -> Self {
        let end = self.range_of(file).end;
        let start = end - self.given_of(file).count();
        let count = listed.entries.len();
        let mut entries = self.entries[..start].to_vec();
        entries.extend(listed.entries.iter().cloned().map(|mut entry| {
            entry.file = file;
            if let Some(at) = &mut entry.start {
                at.file = file;
            }
            entry
        }));
        entries.extend_from_slice(&self.entries[end..]);
        // The places are in the order of the files, and so are the three
        // runs of them: the file's header, then its given entries, then the
        // files after it.
        let before = (self.order.iter().copied()).filter(|&at| at < start);
        let after = (self.order.iter().copied())
            .filter(|&at| at >= end)
            .map(|at| at - end + start + count);
        let order = before
            .chain(listed.order.iter().map(|at| at + start))
            .chain(after)
            .collect();
        let mut partial = self.partial.clone();
        match more {
            true => partial.insert(file),
            false => partial.remove(&file),
        };
        if entries.len() >= MOST_ENTRIES {
            partial.clear();
        }
        Self {
            entries,
            order,
            partial,
        }
    }

    /// The given entries of file `file`: all of its entries but its header.
    /// Only a file of a list that is given has them beside the header.
    pub fn given_of(&self, file: usize) -> impl Iterator<Item = &Entry> {
        (self.entries[self.range_of(file)].iter()).filter(|entry| entry.level > 0)
    }

    /// Where the entries of file `file` are: they follow each other, its
    /// header first.
    pub(crate) fn range_of(&self, file: usize) -> std::ops::Range<usize> {
        let start = self.entries.partition_point(|entry| entry.file < file);
        let end = self.entries.partition_point(|entry| entry.file <= file);
        start..end
    }

    /// Whether the list goes on past the entries: an entry that is not among
    /// them may still be in a document.
    pub fn is_partial(&self) -> bool {
        !self.partial.is_empty()
    }

    /// The files whose entries go on, in their order.
    pub fn partial_files(&self) -> impl Iterator<Item = usize> + '_ {
        self.partial.iter().copied()
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The entry the reader is in, with the first line of the view at
    /// `top`: of the entries that the lines of `map` show at or above it,
    /// the last one in the order of the places, as an index of
    /// [`Contents::entries`]. Entries at one place count in their listed
    /// order. `None` before the first one, and when there are no entries.
    ///
    /// The places are in the order of the lines that show them, in either
    /// layout, so it is a binary search: for each probe, the line of an
    /// entry is asked of `map`. An entry that no line shows yet, as in a
    /// layout that is not done, is after `top`. A file entry is at the first
    /// line of the file's header, so the reader is in the file from its
    /// header on; the blank line above the header is still in the file
    /// before. With several files, the first entry is the first file, so the
    /// top of the document is in it, and `None` is only for a document whose
    /// first heading is below the top.
    pub fn current(&self, map: &Map, top: usize) -> Option<usize> {
        let shown = self.order.partition_point(|&at| {
            (self.entries[at].start.as_ref())
                .and_then(|start| map.line_of(start))
                .is_some_and(|line| line <= top)
        });
        shown.checked_sub(1).map(|last| self.order[last])
    }

    /// The entry of a reader on page `page` of file `file`, counted from 0:
    /// of the file's entries whose page is at or before it, those with the
    /// greatest page, and of them the last one listed, as an index of
    /// [`Contents::entries`]; else the file's header, when it has one.
    pub fn at_page(&self, file: usize, page: usize) -> Option<usize> {
        let before = self.order.partition_point(|&at| {
            let entry = &self.entries[at];
            let reached = match entry.target {
                Target::Page(other) => other <= page,
                Target::Top => true,
                Target::Heading(_) | Target::Nowhere => false,
            };
            entry.file < file || (entry.file == file && reached)
        });
        let at = self.order[before.checked_sub(1)?];
        (self.entries[at].file == file).then_some(at)
    }
}

#[cfg(test)]
mod tests;

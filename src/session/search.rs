//! Where a search term is in the document, and where that is shown. The term is
//! looked for in the document's text, each place is a range of it, and the
//! layout says on which lines the range is shown, or that it is not.
//! What the layout does not show, such as the text behind a picture or
//! hidden front matter, is not found, as in a browser. What it has not laid
//! out yet is not known not to be shown: such a match is kept without a line,
//! in the order of the document after those that have lines, and gets its
//! line when the layout reaches it ([`Search::extend`]), without the text
//! being searched again.
//!
//! What lays the matches over the lines is in the engines
//! (`src/typeset/layout/layers.rs` and `src/typeset/reading/layers.rs`).
//!
//! The pages of a PDF have no text in the document: theirs comes from the
//! worker while the reader reads, and their matches are kept apart, by page
//! (`src/session/search/pages.rs`). In the order of the matches those of a PDF
//! are where its file is among the others. `src/session/search/moves.rs` goes
//! from match to match.

use std::cmp::Ordering;
use std::hash::Hash;
use std::ops::Range;

use crate::session::pages::PageAt;
use crate::session::settings::SearchCase;
use crate::typeset::images::size::PageRoom;
use crate::typeset::locate::{Across, Hidden, Map};
use crate::typeset::position::{Pos, Within};
use crate::typeset::style::Line;
use crate::typeset::text::DocumentText;

#[cfg(test)]
use crate::testing::Counter;

mod moves;
mod pages;

use moves::Waiting;
pub(crate) use moves::{InView, Move, Moved};
pub(crate) use pages::PageRead;
use pages::Pages;
#[cfg(test)]
pub(crate) use pages::page_finds;

/// Where a search term is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    /// The range of the document's text it is.
    pub range: Range<Pos>,
    /// The line it starts on; `None` while the layout has not laid it out.
    pub line: Option<usize>,
    /// Where it is in a band of reading mode, when it is in one.
    pub band: Option<Across>,
    /// The row of its page it starts on, for a match on a page of a PDF: `line`
    /// may stand in for many rows.
    pub row: Option<u16>,
}

/// Which match of a search, however many others are found before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum At {
    /// The one of this index among those of the text.
    Text(usize),
    /// The one of this number on a page of a PDF.
    Page(PageAt, usize),
}

/// A match as the search keeps it: the bytes of one text of a block, and
/// the block by its number among the blocks of the search, rather than two
/// places that each hold the block's path. A common term in a log of a
/// million lines has millions of matches.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Found {
    /// The number of the block in [`Search::blocks`].
    in_block: u32,
    /// The number of the text in the block.
    text: u32,
    /// The bytes of the text.
    start: u32,
    end: u32,
    /// The line it starts on; `None` while the layout has not laid it out.
    line: Option<u32>,
    /// Where it is in a band of reading mode, when it is in one.
    band: Option<Across>,
}

impl Found {
    /// Where it starts, in the order of the document: the blocks of a search
    /// are in that order.
    fn start(&self) -> (u32, u32, u32) {
        (self.in_block, self.text, self.start)
    }

    /// The line it starts on.
    fn line(&self) -> Option<usize> {
        self.line.map(|line| line as usize)
    }
}

/// `n` as kept in a [`Found`]. Texts, their bytes and lines are counted in
/// `u32` by the layouts too.
fn small(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

#[cfg(test)]
thread_local! {
    static FINDS: Counter = const { Counter::new() };
}

/// How many times the text of a document was searched on this thread.
#[cfg(test)]
pub(crate) fn finds() -> usize {
    FINDS.with(Counter::get)
}

/// A search: its term, where it is in the document and which place the
/// reader is at. Two are equal when these are, whichever blocks they list
/// that no match is in any more.
#[derive(Debug, Clone)]
pub struct Search {
    term: String,
    /// Whether the letters are compared without case, as [`ignores_case`] has
    /// it for the term.
    ignore_case: bool,
    /// The blocks with a place of the term, each by its file and path, in
    /// the order of the documents; a match names its block by its number
    /// here.
    blocks: Vec<(usize, Vec<usize>)>,
    /// In the order of the lines they start on, and then of the document;
    /// those with no line yet after them, in the order of the document.
    matches: Vec<Found>,
    /// The matches on the pages of PDFs, and what of them is read.
    pages: Pages,
    /// The current match; `None` when there is none, when the first one is
    /// waited for, when the one the reader was at was dropped
    /// ([`Search::drop_current`]), or when it is not found in a new layout
    /// while a move waits.
    current: Option<At>,
    /// The move that waits for pages to be read.
    waits: Option<Waiting>,
}

impl Search {
    /// A search for `term` in `text`, the text of the documents the lines
    /// `lines` show, of which `map` is the map, at its first match on line
    /// `top` or below it, or at its first match when there is none there.
    /// The pages of PDFs are shown in `room`, `None` where they are not drawn.
    pub(crate) fn new(
        (map, lines): (&Map, &[Line]),
        text: &DocumentText,
        term: &str,
        (case, top): (SearchCase, usize),
        room: Option<PageRoom>,
    ) -> Self {
        let (blocks, matches) = find((map, lines), text, term, case);
        let current = matches
            .iter()
            .position(|found| found.line().is_none_or(|line| line >= top))
            .or((!matches.is_empty()).then_some(0));
        Self {
            term: term.to_owned(),
            ignore_case: ignores_case(term, case),
            blocks,
            matches,
            pages: Pages::new(room),
            current: current.map(At::Text),
            waits: None,
        }
    }

    /// This search again in `text`, the text of the documents the lines
    /// `lines` show, of which `map` is the map, laid out anew: at the match it was at
    /// (`current` when that is given) when that range is still found, as
    /// after a resize or when only a band was shown anew, and otherwise at
    /// the first on line `top` or below. A search whose match was dropped is
    /// at none until the reader moves to one, and so is one that waits for its
    /// first match; one with a waiting move whose match is no longer found is
    /// at none too.
    ///
    /// The pages of PDFs, shown in `room`, are not searched again: their
    /// matches get their lines in this layout, and a move that waits goes on
    /// waiting. Only when `case` has become another for the term are they all
    /// to be read anew.
    pub(crate) fn again(
        mut self,
        shown: (&Map, &[Line]),
        text: &DocumentText,
        (case, top): (SearchCase, usize),
        current: Option<&Range<Pos>>,
        room: Option<PageRoom>,
    ) -> Self {
        // The match it was at, which the caller gives when the document is
        // another version and it moved with it.
        let current = current
            .cloned()
            .or_else(|| self.current().map(|current| current.range));
        let at_none = self.current.is_none() && !(self.matches.is_empty() && self.pages.is_empty());
        let mut search = Self::new(shown, text, &self.term, (case, top), room);
        search.pages = std::mem::take(&mut self.pages);
        search.waits = self.waits;
        if search.ignore_case != self.ignore_case {
            search.pages.forget();
        }
        search.pages.lay(shown, room);
        if at_none {
            search.current = None;
            return search;
        }
        let kept = current.and_then(|current| search.find(&current));
        if kept.is_some() {
            search.current = kept;
        } else if search.waits.is_some() {
            // The move goes from the top of the view then.
            search.current = None;
        } else if !search.pages.is_empty() {
            search.current = search.first_known(shown.0, top);
        }
        search
    }

    /// Gives the matches that had no line their lines, now that the layout
    /// `shown`, which the search was made of, is laid out further. The text
    /// is not searched again: a match with no line is after all those that
    /// have one, in the order of the document, so those the layout reaches
    /// are the first of them; they take their places among the matches by
    /// their lines, as in a whole layout, and one that turns out not to be
    /// shown, as the text behind a picture, is gone. The match the reader is
    /// at stays the one. The pages of PDFs that the layout reaches get their
    /// lines too.
    pub fn extend(&mut self, (map, lines): (&Map, &[Line])) {
        self.pages.extend((map, lines));
        let from = self.matches.partition_point(|found| found.line.is_some());
        let at = match self.current {
            Some(At::Text(at)) if at >= from => Some(self.matches[at].start()),
            _ => None,
        };
        let mut left = self.matches.split_off(from).into_iter();
        let mut laid = Vec::new();
        let mut rest = Vec::new();
        // The ranges end later the later they start, so what is not laid out
        // is where the first of them is.
        for found in left.by_ref() {
            match place(map, lines, &self.range(&found)) {
                Placed::Laid(line, band) => laid.push(Found {
                    line: Some(small(line)),
                    band,
                    ..found
                }),
                Placed::Hidden => {}
                Placed::NotLaid => {
                    rest.push(found);
                    break;
                }
            }
        }
        rest.extend(left);
        laid.sort_by(by_line);
        self.matches.extend(laid);
        self.matches.extend(rest);
        if let Some(at) = at {
            let moved = self.matches[from..]
                .iter()
                .position(|found| found.start() == at);
            self.current = match moved {
                Some(moved) => Some(At::Text(from + moved)),
                // The match the reader was at turned out not to be shown: the
                // first match that starts after it in the document, or the
                // last when none does.
                None => {
                    let after = (self.matches[from..].iter())
                        .position(|found| found.start() > at)
                        .map_or(self.matches.len(), |after| from + after);
                    let file = self.blocks[at.0 as usize].0;
                    let number = after + self.pages.before_file(file);
                    self.nth(number.min(self.total().saturating_sub(1)))
                }
            };
        }
    }

    /// The block `found` is in: its file and its path.
    fn block_of(&self, found: &Found) -> &(usize, Vec<usize>) {
        &self.blocks[found.in_block as usize]
    }

    /// The range of the document's text that `found` is.
    fn range(&self, found: &Found) -> Range<Pos> {
        let (file, path) = self.block_of(found);
        let at = |offset: u32| Pos::text(*file, path, found.text as usize, offset as usize);
        at(found.start)..at(found.end)
    }

    /// Whether `found` is the range `range`.
    fn is(&self, found: &Found, range: &Range<Pos>) -> bool {
        let (file, path) = self.block_of(found);
        let is = |at: &Pos, offset: u32| {
            (at.file, at.path.as_slice()) == (*file, path.as_slice())
                && at.within
                    == Within::Text {
                        text: found.text as usize,
                        offset: offset as usize,
                    }
        };
        is(&range.start, found.start) && is(&range.end, found.end)
    }

    /// The match that is the range `range`.
    fn find(&self, range: &Range<Pos>) -> Option<At> {
        let text = || self.matches.iter().position(|found| self.is(found, range));
        let page = self.pages.find(range);
        (page.map(|(at, nth)| At::Page(at, nth))).or_else(|| text().map(At::Text))
    }

    /// The match `at`.
    fn as_match(&self, at: At) -> Option<Match> {
        Some(match at {
            At::Text(index) => {
                let found = self.matches.get(index)?;
                Match {
                    range: self.range(found),
                    line: found.line(),
                    band: found.band.clone(),
                    row: None,
                }
            }
            At::Page(page, nth) => Match {
                range: self.pages.range(page, nth)?,
                line: self.pages.line(page, nth),
                band: None,
                row: self.pages.row(page, nth),
            },
        })
    }

    /// The line the match `at` starts on.
    fn line(&self, at: At) -> Option<usize> {
        match at {
            At::Text(index) => self.matches.get(index)?.line(),
            At::Page(page, nth) => self.pages.line(page, nth),
        }
    }

    /// How many matches of the text are in the files before `file`: the lines
    /// are in the order of the files, and so are the matches that have none.
    fn texts_before(&self, file: usize) -> usize {
        (self.matches).partition_point(|found| self.block_of(found).0 < file)
    }

    /// The place of the match `at` among all of them, counted from 0.
    fn number(&self, at: At) -> usize {
        match at {
            At::Text(index) => {
                let file = self.block_of(&self.matches[index]).0;
                index + self.pages.before_file(file)
            }
            At::Page(page, nth) => self.texts_before(page.file) + self.pages.before(page) + nth,
        }
    }

    /// The match whose place among all of them is `number`, counted from 0.
    fn nth(&self, number: usize) -> Option<At> {
        // The matches on pages of the files gone past.
        let mut on_pages = 0;
        for (file, count) in self.pages.counts() {
            let first = self.texts_before(file) + on_pages;
            if number < first {
                break;
            }
            if number < first + count {
                let (page, nth) = self.pages.nth(file, number - first)?;
                return Some(At::Page(page, nth));
            }
            on_pages += count;
        }
        let index = number - on_pages;
        (index < self.matches.len()).then_some(At::Text(index))
    }

    /// The matches, in order.
    #[cfg(test)]
    pub(crate) fn matches(&self) -> Vec<Match> {
        (0..self.total())
            .filter_map(|number| self.as_match(self.nth(number)?))
            .collect()
    }

    /// The term searched for.
    pub fn term(&self) -> &str {
        &self.term
    }

    /// The match the reader is at.
    pub fn current(&self) -> Option<Match> {
        self.as_match(self.current?)
    }

    /// Forgets which match the reader is at, whose text is gone, and keeps the
    /// search: the reader goes on from the lines on the screen.
    pub(crate) fn drop_current(&mut self) {
        self.current = None;
    }

    /// The place of the current match among all of them, counted from 1,
    /// and how many there are; `None` when there is none.
    pub fn count(&self) -> Option<(usize, usize)> {
        Some((self.number(self.current?) + 1, self.total()))
    }

    /// Where the reader is among the matches: the same however many are found
    /// meanwhile, and another once a move goes to another match.
    pub(crate) fn stand(&self) -> impl Hash + use<> {
        self.current
    }

    /// How many matches there are, as far as is known.
    pub(crate) fn total(&self) -> usize {
        self.matches.len() + self.pages.total()
    }

    /// The range of each match of the text, in order, with whether it is the
    /// current match.
    #[cfg(test)]
    pub(crate) fn ranges(&self) -> impl Iterator<Item = (Range<Pos>, bool)> + '_ {
        (self.matches.iter().enumerate())
            .map(|(index, found)| (self.range(found), Some(At::Text(index)) == self.current))
    }

    /// The range of each match of the text that may be on lines that show the
    /// places `shown`, as [`Map::near`] tells it, in order, with whether it is
    /// the current match. Only those are made into ranges. Those on the pages of
    /// PDFs are not among them: [`Search::page_marks`] gives them by page.
    pub fn near(&self, shown: &Range<Pos>) -> Vec<(Range<Pos>, bool)> {
        let mut near = Vec::new();
        // A place in the block of the match before, whose text and byte are
        // set for each match: no path is copied for a match.
        let mut place: Option<(u32, Pos)> = None;
        for (index, found) in self.matches.iter().enumerate() {
            let at = match &mut place {
                Some((block, at)) if *block == found.in_block => at,
                _ => {
                    let (file, path) = &self.blocks[found.in_block as usize];
                    &mut place.insert((found.in_block, Pos::block(*file, path))).1
                }
            };
            let within = |offset: u32| Within::Text {
                text: found.text as usize,
                offset: offset as usize,
            };
            // As `Map::near` has it, without the ranges.
            at.within = within(found.end);
            let ends_after = *at > shown.start;
            at.within = within(found.start);
            if ends_after && *at <= shown.end {
                near.push((self.range(found), Some(At::Text(index)) == self.current));
            }
        }
        near
    }
}

impl PartialEq for Search {
    fn eq(&self, other: &Self) -> bool {
        let same = |a: &Found, b: &Found| {
            self.blocks[a.in_block as usize] == other.blocks[b.in_block as usize]
                && Found {
                    in_block: b.in_block,
                    ..a.clone()
                } == *b
        };
        (&self.term, self.current, self.matches.len())
            == (&other.term, other.current, other.matches.len())
            && (self.matches.iter().zip(&other.matches)).all(|(a, b)| same(a, b))
            && (&self.pages, self.waits) == (&other.pages, other.waits)
    }
}

impl Eq for Search {}

/// Whether a search for `term` ignores case: with `SearchCase::Smart`, one
/// with no upper-case letter does.
pub(crate) fn ignores_case(term: &str, case: SearchCase) -> bool {
    match case {
        SearchCase::Smart => !term.chars().any(char::is_uppercase),
        SearchCase::Literal => false,
    }
}

/// The blocks in which `term` is in the document, and its places there, from
/// the top and from left to right, none overlapping another, as far as
/// `map`, the map of `lines`, shows them. A no-break space matches a space,
/// and case is as [`ignores_case`] has it.
fn find(
    (map, lines): (&Map, &[Line]),
    text: &DocumentText,
    term: &str,
    case: SearchCase,
) -> (Vec<(usize, Vec<usize>)>, Vec<Found>) {
    let ignore_case = ignores_case(term, case);
    #[cfg(test)]
    FINDS.with(Counter::bump);
    let mut blocks: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut found = Vec::new();
    text.find_each(term, ignore_case, |file, path, text, bytes| {
        let range =
            Pos::text(file, path, text, bytes.start)..Pos::text(file, path, text, bytes.end);
        let line = match place(map, lines, &range) {
            Placed::Laid(line, band) => Some((small(line), band)),
            Placed::NotLaid => None,
            Placed::Hidden => return,
        };
        if blocks
            .last()
            .is_none_or(|(at, on)| (*at, on.as_slice()) != (file, path))
        {
            blocks.push((file, path.to_vec()));
        }
        let (line, band) = line.map_or((None, None), |(line, band)| (Some(line), band));
        found.push(Found {
            in_block: small(blocks.len() - 1),
            text: small(text),
            start: small(bytes.start),
            end: small(bytes.end),
            line,
            band,
        });
    });
    found.sort_by(by_line);
    (blocks, found)
}

/// Where a range is: on lines of the layout, or not laid out yet, or not
/// shown.
enum Placed {
    /// On a line, the one it starts on, and in a band of reading mode when
    /// it is in one.
    Laid(usize, Option<Across>),
    /// Where the layout has not reached: no line yet.
    NotLaid,
    /// What no line shows is not a match, as in a browser.
    Hidden,
}

/// Where `range` is, as the layout `map` of `lines` shows it.
fn place(map: &Map, lines: &[Line], range: &Range<Pos>) -> Placed {
    let parts = match map.locate(lines, range) {
        Ok(parts) => parts,
        Err(Hidden::NotLaidOut) => return Placed::NotLaid,
        Err(_) => return Placed::Hidden,
    };
    let Some(first) = parts.first() else {
        return Placed::Hidden;
    };
    let line = map.start(&first.piece).unwrap_or(0) + first.rows.start;
    Placed::Laid(line, first.band.clone())
}

/// The order of the matches: by the line each starts on and then by place,
/// those without a line after all the others, by place.
fn by_line(a: &Found, b: &Found) -> Ordering {
    (a.line.is_none(), a.line, a.start()).cmp(&(b.line.is_none(), b.line, b.start()))
}

#[cfg(test)]
mod tests;

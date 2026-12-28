//! Going from match to match: the first one of a search, `n` and `N`, over the
//! matches of the text and of the pages of PDFs in one order.
//!
//! A move goes to a match only when no page between is still to be read, so
//! that a match found later is never one that a move has gone past, and it goes
//! round an end only when none is left to read. Until then it waits
//! ([`Search::waits`]), and [`Search::go_on`] tries it again when more is read.

use std::ops::Range;

use super::pages::Place;
use super::{At, Search};
use crate::session::pages::PageAt;
use crate::typeset::locate::Map;

/// Which match a move goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Move {
    /// The first from the top of the view, as a new search does.
    First,
    /// The next one, `n`.
    Next,
    /// The previous one, `N`.
    Previous,
}

/// A move that waits, as it was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Waiting {
    to: Move,
    /// Whether it starts from the current match, which was in view then, and
    /// not from the top of the view. A view that has changed since, as in a
    /// window of another size, does not change that.
    from_current: bool,
}

/// What a move did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Moved {
    /// It went to a match, which is the current one now; `around` when that
    /// was round an end of the documents.
    To { around: bool },
    /// It waits for pages that are not read yet. The current match, if any, is
    /// still the one it was.
    Waits,
    /// There is no match.
    Nowhere,
}

/// The lines of a layout that the reader sees.
#[derive(Debug, Clone)]
pub(crate) struct InView<'a> {
    pub(crate) map: &'a Map,
    pub(crate) lines: Range<usize>,
}

/// Where a move would go.
enum Target {
    /// To the match of this number, round an end or not.
    Match { number: usize, around: bool },
    /// Past pages that are not read yet.
    Unread,
    /// There is no match.
    None,
}

impl Search {
    /// Moves to the first match from the top of the view, as a new search
    /// does, or round to the first of all; and forgets the one the reader was
    /// at, also while it waits.
    pub(crate) fn start(&mut self, view: &InView) -> Moved {
        self.current = None;
        let first = Waiting {
            to: Move::First,
            from_current: false,
        };
        self.go(first, view)
    }

    /// Moves to the next match, or from the last to the first. When the
    /// current match is out of the lines in view, or was dropped, the next is
    /// the first from the top of them, as in `less`: on a page, the first in
    /// the order of its text that is not above the top.
    pub(crate) fn forward(&mut self, view: &InView) -> Moved {
        self.step(Move::Next, view)
    }

    /// Moves to the previous match, or from the first to the last. When the
    /// current match is out of the lines in view, or was dropped, the previous
    /// is the last above them, as in `less`.
    pub(crate) fn backward(&mut self, view: &InView) -> Moved {
        self.step(Move::Previous, view)
    }

    /// Moves `to` the match beside the current one, when that is in view, or
    /// else beside the top of the view.
    fn step(&mut self, to: Move, view: &InView) -> Moved {
        let line = self.current.and_then(|at| self.line(at));
        let from_current = line.is_some_and(|line| view.lines.contains(&line));
        self.go(Waiting { to, from_current }, view)
    }

    /// The move that waits for pages to be read.
    pub(crate) fn waits(&self) -> Option<Move> {
        Some(self.waits?.to)
    }

    /// Tries the move that waits again, as after pages were read, from the
    /// match it was asked for at, or from the top of the view as it is now when
    /// that match was not in view then or is gone; `None` when none waits.
    pub(crate) fn go_on(&mut self, view: &InView) -> Option<Moved> {
        Some(self.go(self.waits?, view))
    }

    /// Lets go of the move that waits, as when the reader has moved since.
    pub(crate) fn stay(&mut self) {
        self.waits = None;
    }

    /// The pages that are still to be read, in the order they are best read in:
    /// from where the move that waits starts, or else from the top of the view,
    /// to the end of the documents and then from their start; and the other way,
    /// which the second value tells, for a move to the previous match.
    pub(crate) fn to_read(&self, view: &InView) -> (Vec<PageAt>, bool) {
        let mut pages = self.pages.to_read();
        let from_current = self.waits.is_some_and(|waits| waits.from_current);
        let current = self.current.filter(|_| from_current);
        let from = current.map_or_else(|| top_place(view), |at| self.place(at));
        let back = self.waits() == Some(Move::Previous);
        let place = |at: &PageAt| (at.file, Some(at.page));
        let split = match back {
            true => pages.partition_point(|at| place(at) <= from),
            false => pages.partition_point(|at| place(at) < from),
        };
        pages.rotate_left(split);
        if back {
            pages.reverse();
        }
        (pages, back)
    }

    fn go(&mut self, asked: Waiting, view: &InView) -> Moved {
        let to = asked.to;
        let target = match to {
            Move::First => self.first_match(view),
            Move::Next | Move::Previous => {
                let current = self.current.filter(|_| asked.from_current);
                self.beyond(current, to == Move::Previous, view)
            }
        };
        self.waits = None;
        match target {
            Target::Match { number, around } => {
                self.current = self.nth(number);
                Moved::To {
                    around: around && to != Move::First,
                }
            }
            Target::Unread => {
                self.waits = Some(asked);
                Moved::Waits
            }
            Target::None => Moved::Nowhere,
        }
    }

    /// Where the first jump of a search goes: the first match from the top of
    /// the view, once the pages before it are read. This is the only place
    /// that decides it, so another choice, such as a jump at once to the first
    /// match found, is a change of this function.
    fn first_match(&self, view: &InView) -> Target {
        self.beyond(None, false, view)
    }

    /// The first match on line `top` of `map` or below it, as
    /// [`Search::first_match`] has it, for a search that lost the one the
    /// reader was at; `None` where a first jump would wait.
    pub(super) fn first_known(&self, map: &Map, top: usize) -> Option<At> {
        let lines = top..top + 1;
        match self.first_match(&InView { map, lines }) {
            Target::Match { number, .. } => self.nth(number),
            Target::Unread | Target::None => None,
        }
    }

    /// The match after `current`, or with `back` before it; without one, the
    /// first from the top of the view, or the last above it.
    fn beyond(&self, current: Option<At>, back: bool, view: &InView) -> Target {
        let total = self.total();
        let top = view.lines.start;
        let next = match (current, back) {
            (Some(at), false) => Some(self.number(at) + 1).filter(|&next| next < total),
            (Some(at), true) => self.number(at).checked_sub(1),
            (None, false) => self.first_from(top).map(|at| self.number(at)),
            (None, true) => self.last_above(top).map(|at| self.number(at)),
        };
        let unread = match next.and_then(|next| self.nth(next)) {
            // The place in the documents is asked for only when it matters.
            Some(_) if !self.pages.is_reading() => false,
            Some(there) => {
                let there = self.place(there);
                let here = current.map_or_else(|| top_place(view), |at| self.place(at));
                self.pages.unread_between(here.min(there), here.max(there))
            }
            None => self.pages.is_reading(),
        };
        match next {
            _ if unread => Target::Unread,
            Some(number) => Target::Match {
                number,
                around: false,
            },
            None if total == 0 => Target::None,
            None => Target::Match {
                number: if back { total - 1 } else { 0 },
                around: true,
            },
        }
    }

    /// The first match in the order of the matches that is on line `top` or
    /// below it, or on no line yet.
    fn first_from(&self, top: usize) -> Option<At> {
        let text = self.texts_above(top);
        let text = (text < self.matches.len()).then_some(At::Text(text));
        let page = self.pages.first_from(top);
        let page = page.map(|(at, nth)| At::Page(at, nth));
        text.into_iter()
            .chain(page)
            .min_by_key(|&at| self.number(at))
    }

    /// The last match in that order that is above line `top`.
    fn last_above(&self, top: usize) -> Option<At> {
        let text = self.texts_above(top).checked_sub(1).map(At::Text);
        let page = self.pages.last_above(top);
        let page = page.map(|(at, nth)| At::Page(at, nth));
        text.into_iter()
            .chain(page)
            .max_by_key(|&at| self.number(at))
    }

    /// How many matches of the text are on the lines before `top`: those
    /// without a line are after all that have one.
    fn texts_above(&self, top: usize) -> usize {
        (self.matches).partition_point(|found| found.line().is_some_and(|line| line < top))
    }

    /// The place in the documents of the match `at`.
    fn place(&self, at: At) -> Place {
        match at {
            At::Text(index) => {
                let (file, path) = self.block_of(&self.matches[index]);
                (*file, path.first().copied())
            }
            At::Page(at, _) => (at.file, Some(at.page)),
        }
    }
}

/// The place that the top of `view` shows, or the first below it; after all
/// the documents when there is none.
fn top_place(view: &InView) -> Place {
    let top = view.map.first_from(view.lines.start);
    top.map_or((usize::MAX, None), |at| (at.file, at.top_block()))
}

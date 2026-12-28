//! Where a search term is in the text of a PDF's page, which is cut into
//! lines as the page draws them.
//!
//! The text is folded once, when the page's text comes: a run of spaces and
//! line breaks is one space, a U+00AD inside a line is gone, and so is the
//! break after a hyphen that ends a line. A table leads from the folded text
//! back to the bytes of the page's text, and letters are compared as in a
//! document ([`same`]). What may be left out of a place, the hyphen at the end
//! of a line, a line break between two Chinese or Japanese characters and a
//! space of the term that the page does not have, is left to the search: it
//! goes over the folded text once, with every way the term may be at a
//! character, so its time is in line with the text for any one term. There
//! are no columns: a place goes on only to the next line of the text.

use std::ops::Range;

use crate::typeset::images::page_text::PageText;
use crate::typeset::text::same;

/// The soft hyphen: kept in the folded text only where it ends a line, as the
/// hyphen that the page prints there.
const SOFT: char = '\u{ad}';

/// The text of a page made ready for searching.
#[derive(Clone, Debug, Default)]
pub struct Folded {
    text: String,
    /// Where the bytes of `text` are in the page's text: from each first
    /// number on, the second less the first is added. Only where that
    /// changes, and at the end of the two texts.
    back: Vec<(u32, u32)>,
    /// The bytes of `text` at which a character starts that a place may
    /// leave out: a hyphen at the end of a line, and the space of a line
    /// break between two Chinese or Japanese characters.
    optional: Vec<u32>,
}

impl PageText {
    /// The text made ready for searching.
    pub fn folded(&self) -> Folded {
        let mut folded = Folded::default();
        let mut rest = self.text.char_indices().peekable();
        // Whether the character before, but a U+00AD, is part of a word.
        let mut word = false;
        while let Some((at, c)) = rest.next() {
            let ends_line = rest.peek().is_some_and(|&(_, next)| next == '\n');
            let blank = |&(_, c): &(usize, char)| c.is_whitespace() || c == SOFT;
            if c.is_whitespace() {
                let mut end = at + c.len_utf8();
                while let Some((at, c)) = rest.next_if(blank) {
                    end = at + c.len_utf8();
                }
                let between = folded.text.chars().next_back().is_some_and(is_cjk)
                    && rest.peek().is_some_and(|&(_, next)| is_cjk(next));
                if between && &self.text[at..end] == "\n" {
                    folded.optional.push(small(folded.text.len()));
                }
                folded.push(at, ' ');
                word = false;
            } else if matches!(c, '-' | '\u{2010}' | SOFT) && ends_line && word {
                folded.optional.push(small(folded.text.len()));
                folded.push(at, c);
                // The break, and what is blank after it.
                while rest.next_if(blank).is_some() {}
                word = false;
            } else if c != SOFT {
                folded.push(at, c);
                word = true;
            }
        }
        folded.lead(self.text.len());
        folded
    }
}

impl Folded {
    /// Adds `c`, which is at byte `at` of the page's text.
    fn push(&mut self, at: usize, c: char) {
        self.lead(at);
        self.text.push(c);
    }

    /// Records that the next byte of the folded text is byte `at` of the
    /// page's text.
    fn lead(&mut self, at: usize) {
        let here = self.text.len();
        if self.origin(here) != at {
            self.back.push((small(here), small(at)));
        }
    }

    /// The byte of the page's text that byte `at` of the folded text is.
    fn origin(&self, at: usize) -> usize {
        let after = self.back.partition_point(|&(from, _)| from as usize <= at);
        let (from, to) = after.checked_sub(1).map_or((0, 0), |last| self.back[last]);
        at - from as usize + to as usize
    }

    /// The bytes it takes, beside the page's text.
    pub fn bytes(&self) -> usize {
        self.text.len() + size_of_val(&self.back[..]) + size_of_val(&self.optional[..])
    }

    /// The bytes of the page's text of the first `most` places of `term`, in
    /// the order of the text and none over another. A run of spaces in the
    /// term is one space, and one between other characters may be missing on
    /// the page.
    pub fn find(&self, term: &str, ignore_case: bool, most: usize) -> Vec<Range<usize>> {
        let term = Term::new(term, ignore_case);
        let mut found = Vec::new();
        let mut from = 0;
        while found.len() < most && !term.characters.is_empty() {
            let Some(place) = self.first(&term, from) else {
                break;
            };
            from = place.end;
            let last = self.text[..place.end].chars().next_back();
            // A space stands for its whole run.
            let end = match last {
                Some(' ') => self.origin(place.end),
                last => {
                    let length = last.map_or(0, char::len_utf8);
                    self.origin(place.end - length) + length
                }
            };
            found.push(self.origin(place.start)..end);
        }
        found
    }

    /// The bytes of the folded text of the place of `term` that starts first
    /// at `from` or after it.
    fn first(&self, term: &Term, from: usize) -> Option<Range<usize>> {
        let mut optional = self.optional.partition_point(|&at| (at as usize) < from);
        // The ways the term may be at the character, by how many characters
        // of the term are behind, each with where it started.
        let mut ways: Vec<(usize, usize)> = Vec::new();
        let mut next = Vec::new();
        let mut best: Option<Range<usize>> = None;
        for (at, c) in self.text[from..].char_indices() {
            let at = from + at;
            let left_out = self.optional.get(optional) == Some(&small(at));
            optional += usize::from(left_out);
            let end = at + c.len_utf8();
            next.clear();
            let mut take = |next: &mut Vec<_>, behind: usize, start: usize| {
                if !term.takes(behind, c) {
                } else if behind + 1 < term.characters.len() {
                    term.add(next, behind + 1, start);
                } else if best.as_ref().is_none_or(|best| start < best.start) {
                    best = Some(start..end);
                }
            };
            for &(behind, start) in &ways {
                take(&mut next, behind, start);
                if left_out {
                    term.add(&mut next, behind, start);
                }
            }
            // A place that starts here: after those that started before.
            take(&mut next, 0, at);
            if let Some(best) = &best {
                // Only a way that started before it may still be better.
                next.retain(|&(_, start)| start < best.start);
                if next.is_empty() {
                    break;
                }
            }
            std::mem::swap(&mut ways, &mut next);
        }
        best
    }
}

/// A term as it is looked for.
struct Term {
    characters: Vec<char>,
    ignore_case: bool,
}

impl Term {
    /// `term` with each run of spaces as one, and without U+00AD.
    fn new(term: &str, ignore_case: bool) -> Self {
        let mut characters: Vec<char> = Vec::new();
        for c in term.chars().filter(|&c| c != SOFT) {
            let c = if c.is_whitespace() { ' ' } else { c };
            if c != ' ' || characters.last() != Some(&' ') {
                characters.push(c);
            }
        }
        Self {
            characters,
            ignore_case,
        }
    }

    /// Whether character `number` of the term matches `c` of the page.
    fn takes(&self, number: usize, c: char) -> bool {
        let c = if c == SOFT { '-' } else { c };
        same(c, self.characters[number], self.ignore_case)
    }

    /// Adds to `ways`, which are in the order of their first numbers, that
    /// with `behind` characters behind and started at `start`; of two with as
    /// many behind, the one that started first stays. A space between other
    /// characters may be missing, so then one more is behind too.
    fn add(&self, ways: &mut Vec<(usize, usize)>, behind: usize, start: usize) {
        let mut at = ways.len();
        while at > 0 && ways[at - 1].0 > behind {
            at -= 1;
        }
        match at.checked_sub(1).map(|before| &mut ways[before]) {
            Some(way) if way.0 == behind => way.1 = way.1.min(start),
            _ => ways.insert(at, (behind, start)),
        }
        let inner = behind > 0 && behind + 1 < self.characters.len();
        if inner && self.characters[behind] == ' ' {
            self.add(ways, behind + 1, start);
        }
    }
}

/// Whether `c` is Chinese or Japanese writing, which has no spaces between
/// words: kana, ideographs and their punctuation. Korean has spaces.
fn is_cjk(c: char) -> bool {
    matches!(c,
        '\u{3000}'..='\u{30ff}'
        | '\u{31f0}'..='\u{31ff}'
        | '\u{3400}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}'
        | '\u{ff00}'..='\u{ff9f}'
        | '\u{20000}'..='\u{3ffff}')
}

/// `n` as kept in a [`Folded`]; a page's text is far shorter than `u32`
/// counts.
fn small(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests;

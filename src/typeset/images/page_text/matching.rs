//! Where a search term is in the text of a PDF's page, which is cut into
//! lines as the page draws them.
//!
//! The text is folded once, when the page's text comes: a run of spaces and
//! line breaks is one space, a U+00AD inside a line is gone, and so is the
//! break after a hyphen that ends a line. A table leads from the folded text
//! back to the bytes of the page's text, and letters are compared as in a
//! document ([`same`](crate::typeset::text::same)). What may be left out of a
//! place, the hyphen at the end of a line, a line break between two Chinese or
//! Japanese characters and a space of the term that the page does not have, is
//! left to the search.
//!
//! The file chooses the text and the reader may paste a long term, so every
//! way the term may be at a character is kept as one bit of a set, and a set
//! is worked on 64 ways at a time. The text is gone over from its end to find
//! where places start, and then each place from its start to find its end, so
//! the time is in line with the length of the text times that of the term
//! divided by 64. There are no columns: a place goes on only to the next line
//! of the text.

use std::collections::HashMap;
use std::ops::Range;

use crate::typeset::images::page_text::PageText;
use crate::typeset::text::{MatchedAs, matched_as};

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
        let mut found = Vec::new();
        let Some(term) = Term::new(term, ignore_case, self.text.chars().count()) else {
            return found;
        };
        if most == 0 {
            return found;
        }
        let mut from = 0;
        for start in self.starts(&term).into_iter().rev() {
            if start < from {
                continue;
            }
            from = self.end(&term, start);
            found.push(self.spot(start..from));
            if found.len() == most {
                break;
            }
        }
        found
    }

    /// The bytes of the page's text that the bytes `place` of the folded text
    /// are.
    fn spot(&self, place: Range<usize>) -> Range<usize> {
        let last = self.text[..place.end].chars().next_back();
        // A space stands for its whole run.
        let end = match last {
            Some(' ') => self.origin(place.end),
            last => {
                let length = last.map_or(0, char::len_utf8);
                self.origin(place.end - length) + length
            }
        };
        self.origin(place.start)..end
    }

    /// Whether a place may leave out the character at byte `at`.
    fn may_leave_out(&self, at: usize) -> bool {
        self.optional.binary_search(&small(at)).is_ok()
    }

    /// Where in the folded text a place of `term` starts, from the last to
    /// the first.
    fn starts(&self, term: &Term) -> Vec<usize> {
        let mut starts = Vec::new();
        // Bit n: with n characters of the term behind, the rest of it is
        // found from this character on. With all behind, nothing is left.
        let mut after = term.set(term.length);
        let mut here = term.set(term.length);
        for (at, c) in self.text.char_indices().rev() {
            here.fill(0);
            // This character is the next one of the term, and the rest is
            // found after it.
            for &(word, bits) in term.takes(c) {
                here[word] = bits & down(&after, word);
            }
            if here[0] & 1 != 0 {
                starts.push(at);
            }
            // Or, within a place, this character is left out.
            if self.may_leave_out(at) {
                for (here, after) in here.iter_mut().zip(&after) {
                    *here |= after;
                }
            }
            // Or a space of the term is missing here. No two of those are side
            // by side, so one step is enough.
            for word in 0..here.len() {
                here[word] |= down(&here, word) & term.spaces[word];
            }
            here[term.length / 64] |= 1 << (term.length % 64);
            std::mem::swap(&mut after, &mut here);
        }
        starts
    }

    /// Where the shortest place of `term` that starts at byte `start` of the
    /// folded text ends; [`Folded::starts`] has found that one starts there.
    fn end(&self, term: &Term, start: usize) -> usize {
        // Bit n: the term may be at n characters behind.
        let mut ways = term.set(0);
        let mut next = term.set(0);
        for (at, c) in self.text[start..].char_indices() {
            next.fill(0);
            for &(word, bits) in term.takes(c) {
                let taken = ways[word] & bits;
                next[word] |= taken << 1;
                if let Some(above) = next.get_mut(word + 1) {
                    *above |= taken >> 63;
                }
            }
            // A place does not start by leaving a character out.
            if at > 0 && self.may_leave_out(start + at) {
                for (next, way) in next.iter_mut().zip(&ways) {
                    *next |= way;
                }
            }
            let mut carried = 0;
            for (next, spaces) in next.iter_mut().zip(&term.spaces) {
                let skipped = *next & spaces;
                *next |= skipped << 1 | carried;
                carried = skipped >> 63;
            }
            if next[term.length / 64] >> (term.length % 64) & 1 != 0 {
                return start + at + c.len_utf8();
            }
            std::mem::swap(&mut ways, &mut next);
        }
        self.text.len()
    }
}

/// A set of numbers of characters of a term, a bit each.
type Set = Vec<u64>;

/// Word `word` of `set` with each number one less.
fn down(set: &[u64], word: usize) -> u64 {
    set[word] >> 1 | set.get(word + 1).map_or(0, |above| above << 63)
}

/// The characters of `term` as they are looked for: each run of spaces as
/// one, and no U+00AD.
fn characters(term: &str) -> impl Iterator<Item = char> {
    let mut after_space = false;
    term.chars().filter(|&c| c != SOFT).filter_map(move |c| {
        let space = c.is_whitespace();
        let again = space && after_space;
        after_space = space;
        (!again).then_some(if space { ' ' } else { c })
    })
}

/// A term as it is looked for.
struct Term {
    /// How many characters it has.
    length: usize,
    ignore_case: bool,
    /// Which of its characters each character of a page may be, as the words
    /// of a [`Set`] that are not empty, by what the character is compared as.
    takes: HashMap<MatchedAs, Vec<(usize, u64)>>,
    /// The spaces between other characters, which a page may not have.
    spaces: Set,
}

impl Term {
    /// `term` ready for a page of `page` characters; `None` when it can be
    /// nowhere on one: it is empty, or more of its characters must be on the
    /// page than the page has. That is found before anything is built, as the
    /// term may be very long.
    fn new(term: &str, ignore_case: bool, page: usize) -> Option<Self> {
        let length = characters(term).count();
        let may_miss = |number: usize, c: char| c == ' ' && number > 0 && number + 1 < length;
        let needed = (characters(term).enumerate())
            .filter(|&(number, c)| !may_miss(number, c))
            .count();
        if length == 0 || needed > page {
            return None;
        }
        let mut built = Self {
            length,
            ignore_case,
            takes: HashMap::new(),
            spaces: vec![0; length / 64 + 1],
        };
        for (number, c) in characters(term).enumerate() {
            let (word, bit) = (number / 64, 1 << (number % 64));
            let words = built.takes.entry(matched_as(c, ignore_case)).or_default();
            match words.last_mut() {
                Some(last) if last.0 == word => last.1 |= bit,
                _ => words.push((word, bit)),
            }
            if may_miss(number, c) {
                built.spaces[word] |= bit;
            }
        }
        Some(built)
    }

    /// The set of the number `number` alone.
    fn set(&self, number: usize) -> Set {
        let mut set = vec![0; self.spaces.len()];
        set[number / 64] = 1 << (number % 64);
        set
    }

    /// The characters of the term that `c` of the page may be.
    fn takes(&self, c: char) -> &[(usize, u64)] {
        // The hyphen that ends a line.
        let c = if c == SOFT { '-' } else { c };
        let words = self.takes.get(&matched_as(c, self.ignore_case));
        words.map_or(&[], Vec::as_slice)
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

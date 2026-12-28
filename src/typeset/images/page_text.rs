//! The text of a PDF's page: its lines, and where each character of them is
//! on the page, so that a part of the text can be boxed.
//!
//! The types are apart from `pdf.rs`, which reads them from a file and is
//! built only with the feature `pdf`: the worker's protocol carries them in
//! both builds. The limits of a page's text are here too, for both sides
//! of that protocol.

use std::ops::Range;

use crate::typeset::images::page_links::Piece;

mod matching;
pub use matching::Folded;

/// The most characters of the glyphs of a page that are kept. The text of a
/// page, with the spaces and line breaks it adds, has at most
/// [`MOST_TEXT`].
pub const MOST_CHARS: usize = 100_000;

/// The most characters of a page's text.
pub const MOST_TEXT: usize = 2 * MOST_CHARS;

/// The text of a page. The lines are in the order the file draws them, each
/// ended by a line break.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageText {
    /// The lines, each with a `\n` after it.
    pub text: String,
    /// For each character of `text`, how far in points from the left edge of
    /// the page it starts, and for a line break, where its line ends. A
    /// character reaches to where the next one starts, so within a line they
    /// never go back.
    pub edges: Vec<f32>,
    /// The top and the bottom of each line in points from the top of the
    /// page.
    pub lines: Vec<(f32, f32)>,
}

impl PageText {
    /// Whether it is as its fields say, within [`MOST_TEXT`], so that the
    /// boxes of any part of it can be had: a text that came from a worker may
    /// be anything. No line has a control character.
    pub fn holds(&self) -> bool {
        let PageText { text, edges, lines } = self;
        let place = |at: f32| at.is_finite() && at >= 0.0;
        let across = |line: &[f32]| line.iter().all(|&at| place(at)) && line.is_sorted();
        let mut characters = 0;
        let mut found = 0;
        for line in text.split_inclusive('\n') {
            let Some(line) = line.strip_suffix('\n') else {
                return false;
            };
            let first = characters;
            characters += line.chars().count() + 1;
            found += 1;
            let edges = edges.get(first..characters);
            if line.chars().any(char::is_control) || !edges.is_some_and(across) {
                return false;
            }
        }
        let down = |&(top, bottom): &(f32, f32)| place(top) && place(bottom) && top <= bottom;
        characters <= MOST_TEXT
            && edges.len() == characters
            && lines.len() == found
            && lines.iter().all(down)
    }

    /// The bytes that its text and its places take.
    pub fn bytes(&self) -> usize {
        self.text.len() + size_of_val(&self.edges[..]) + size_of_val(&self.lines[..])
    }

    /// The boxes of the parts of the text asked for.
    pub fn boxes(&self) -> Boxes<'_> {
        let mut starts = Vec::new();
        let mut breaks = Vec::new();
        for (byte, c) in self.text.char_indices() {
            if c == '\n' {
                breaks.push(starts.len());
            }
            starts.push(byte);
        }
        Boxes {
            page: self,
            starts,
            breaks,
        }
    }
}

/// The boxes of parts of a [`PageText`], asked for in any order: the text is
/// walked once, when this is made.
pub struct Boxes<'t> {
    page: &'t PageText,
    /// The byte where each character of the text starts.
    starts: Vec<usize>,
    /// Which characters are line breaks.
    breaks: Vec<usize>,
}

impl Boxes<'_> {
    /// A box for each line that the bytes `range` of the text have characters
    /// on, in the order of the text, which need not be from the top of the
    /// page down. The range ends and starts between characters.
    pub fn of(&self, range: Range<usize>) -> Vec<Piece> {
        let mut character = self.starts.partition_point(|&byte| byte < range.start);
        let mut line = self.breaks.partition_point(|&at| at < character);
        let mut boxes = Vec::new();
        let mut first = character;
        for c in self.page.text[range].chars() {
            if c == '\n' {
                boxes.extend(self.line_box(line, first, character));
                line += 1;
                first = character + 1;
            }
            character += 1;
        }
        boxes.extend(self.line_box(line, first, character));
        boxes
    }

    /// How far in points from the top of the page the line is that byte `at` of
    /// the text is on; a line break is on the line it ends.
    pub fn top_of(&self, at: usize) -> f32 {
        let character = self.starts.partition_point(|&byte| byte < at);
        let line = self.breaks.partition_point(|&at| at < character);
        self.page.lines.get(line).map_or(0.0, |&(top, _)| top)
    }

    /// The box of the characters from `first` to before `after`, both of line
    /// `line`; none when it has no width.
    fn line_box(&self, line: usize, first: usize, after: usize) -> Option<Piece> {
        if first >= after {
            return None;
        }
        let (left, right) = (self.page.edges[first], self.page.edges[after]);
        let (top, bottom) = self.page.lines[line];
        (left < right).then_some(Piece {
            left,
            top,
            right,
            bottom,
        })
    }
}

#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;

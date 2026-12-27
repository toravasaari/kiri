//! The text of a PDF's page: its lines, and where each character of them is
//! on the page, so that a part of the text can be boxed.
//!
//! The types are apart from `pdf.rs`, which reads them from a file and is
//! built only with the feature `pdf`: the worker's protocol is to carry them
//! in both builds. The limits of a page's text are here too, for both sides
//! of that protocol.

use std::ops::Range;

use crate::typeset::images::page_links::Piece;

/// The most characters of the glyphs of a page that are kept. The text of a
/// page, with the spaces and line breaks it adds, has at most
/// [`MOST_TEXT`].
pub const MOST_CHARS: usize = 100_000;

/// The most characters of a page's text.
pub const MOST_TEXT: usize = 3 * MOST_CHARS;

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
    /// The boxes of the parts of the text asked for.
    pub fn boxes(&self) -> Boxes<'_> {
        Boxes {
            page: self,
            at: Position::default(),
        }
    }
}

/// Where in a text a walk of it has come.
#[derive(Clone, Copy, Debug, Default)]
struct Position {
    byte: usize,
    character: usize,
    line: usize,
}

/// The boxes of parts of a [`PageText`]. Parts asked for in the order of the
/// text are found in one walk of it.
pub struct Boxes<'t> {
    page: &'t PageText,
    at: Position,
}

impl Boxes<'_> {
    /// A box for each line that the bytes `range` of the text have characters
    /// on, in the order of the text, which need not be from the top of the
    /// page down. The range ends and starts between characters.
    pub fn of(&mut self, range: Range<usize>) -> Vec<Piece> {
        if range.start < self.at.byte {
            self.at = Position::default();
        }
        let text = &self.page.text;
        for c in text[self.at.byte..range.start].chars() {
            self.at.character += 1;
            self.at.line += usize::from(c == '\n');
        }
        self.at.byte = range.start;
        let Position {
            mut character,
            mut line,
            ..
        } = self.at;
        let mut boxes = Vec::new();
        let mut first = character;
        for c in text[range].chars() {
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
mod tests;

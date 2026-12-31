//! Hyperlinks over a run of cells, written in one place, and the cells
//! themselves: their colours, and the grid of characters a picture is cut
//! into.
//!
//! The walk along a row lets a caller write the cells of each run.
//! A caller says which cells there are and what they hold: the blank cells
//! under sixel's tiles and under a placed image, and kitty's placeholders.
//! The link around them is written here, with the same filter of control
//! characters everywhere.

use std::io::{self, Write};
use std::ops::Range;

use crate::typeset::reading::engine::RowLink;

/// A colour as red, green and blue.
pub type Rgb = [u8; 3];

/// A colour of a cell's character: a true colour, an entry of the terminal's
/// palette, or the terminal's own default foreground or background.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    Rgb(Rgb),
    /// 0 to 15 are the terminal's 16 colours, 16 to 255 the 256 palette.
    Index(u8),
    /// The terminal's default foreground.
    Fg,
    /// The terminal's default background.
    Default,
}

/// One cell: a character and the colours of its foreground and background.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub fg: Ink,
    pub bg: Ink,
}

/// The cells of a picture, row by row: `cells[row * cols + col]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<Cell>,
}

impl Grid {
    /// The cell at `row`, `col`, or none past the picture.
    pub fn cell(&self, row: u16, col: u16) -> Option<Cell> {
        let (row, col) = (usize::from(row), usize::from(col));
        (row < self.rows && col < self.cols).then(|| self.cells[row * self.cols + col])
    }

    /// About how many bytes the grid holds, for a cache's budget.
    pub fn weight(&self) -> usize {
        self.cells.len() * std::mem::size_of::<Cell>()
    }
}

/// A hyperlink over some of a row's cells, counted from the first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link<'a> {
    pub columns: Range<u16>,
    pub url: &'a str,
}

/// `links` as runs over the cells of the image's columns `written`, counted
/// from the first of them: what is over other columns is left out and a link
/// that reaches past them ends at their edge.
pub fn clip<'a>(links: &'a [RowLink], written: &Range<u16>) -> Vec<Link<'a>> {
    (links.iter())
        .filter_map(|link| {
            let from = link.columns.start.max(written.start);
            let to = link.columns.end.min(written.end);
            (from < to).then(|| Link {
                columns: from - written.start..to - written.start,
                url: &link.url,
            })
        })
        .collect()
}

/// Opens a hyperlink to `url`. Control characters are left out of it: they
/// would end the sequence early.
pub fn open_link(out: &mut impl Write, url: &str) -> io::Result<()> {
    let url: String = url.chars().filter(|c| !c.is_control()).collect();
    write!(out, "\x1b]8;;{url}\x1b\\")
}

/// Closes the open hyperlink.
pub fn close_link(out: &mut impl Write) -> io::Result<()> {
    out.write_all(b"\x1b]8;;\x1b\\")
}

/// Walks `width` cells, calling `cell(out, at, fresh)` to write the cell
/// `at` and putting each of `links` round the cells it covers: the link
/// opens before its first cell and closes after its last, and one that
/// reaches past the last cell ends there.
///
/// `fresh` is true for the first cell and for each cell that starts or
/// follows the end of a link, for a caller whose cells depend on the run
/// they are in.
pub fn write_runs<W: Write>(
    out: &mut W,
    width: u16,
    links: &[Link<'_>],
    mut cell: impl FnMut(&mut W, u16, bool) -> io::Result<()>,
) -> io::Result<()> {
    let mut open = false;
    let mut fresh = true;
    for at in 0..width {
        if let Some(link) = links.iter().find(|link| link.columns.start == at) {
            open_link(out, link.url)?;
            open = true;
            fresh = true;
        }
        cell(out, at, fresh)?;
        fresh = false;
        if links.iter().any(|link| link.columns.end == at + 1) {
            close_link(out)?;
            open = false;
            fresh = true;
        }
    }
    if open {
        close_link(out)?;
    }
    Ok(())
}

/// Saves the cursor, writes `width` blank cells in the style the terminal has
/// now with each of `links` over its cells, and puts the cursor back on the
/// first of them, for something drawn over the cells from there.
pub fn write_blanks(out: &mut impl Write, width: u16, links: &[Link<'_>]) -> io::Result<()> {
    out.write_all(b"\x1b7")?;
    write_runs(out, width, links, |out, _, _| out.write_all(b" "))?;
    out.write_all(b"\x1b8")
}

/// Moves the cursor from the first of `width` cells to the one after them,
/// unless that is past the last column of the window (`reaches_last`): a
/// terminal stops the cursor on the last cell then, and no move is written.
pub fn step_past(out: &mut impl Write, width: u16, reaches_last: bool) -> io::Result<()> {
    if !reaches_last && width > 0 {
        write!(out, "\x1b[{width}C")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;

    fn link(columns: Range<u16>) -> RowLink {
        RowLink {
            columns,
            url: Rc::from("https://l.example/"),
            link: (0, 0),
        }
    }

    #[test]
    fn links_are_clipped_to_the_written_columns_and_counted_from_the_first() {
        let runs = |links: &[RowLink], written: Range<u16>| -> Vec<Range<u16>> {
            clip(links, &written)
                .into_iter()
                .map(|run| run.columns)
                .collect()
        };
        let written = 4..10;
        // Before, across the start, inside, across the end and after.
        assert_eq!(
            runs(&[link(0..3)], written.clone()),
            Vec::<Range<u16>>::new()
        );
        assert_eq!(runs(&[link(2..6)], written.clone()), vec![0..2]);
        assert_eq!(runs(&[link(5..8)], written.clone()), vec![1..4]);
        assert_eq!(runs(&[link(8..14)], written.clone()), vec![4..6]);
        assert_eq!(
            runs(&[link(10..12)], written.clone()),
            Vec::<Range<u16>>::new()
        );
        // Touching the edges leaves nothing, and a link over all of them
        // is all of them.
        assert_eq!(
            runs(&[link(0..4)], written.clone()),
            Vec::<Range<u16>>::new()
        );
        assert_eq!(runs(&[link(0..20)], written), vec![0..6]);
        // Several, in order, each by itself.
        assert_eq!(
            runs(&[link(0..5), link(6..7), link(9..12)], 4..10),
            [0..1, 2..3, 5..6]
        );
    }

    #[test]
    fn a_link_opens_before_its_first_cell_and_closes_after_its_last() {
        let links = [Link {
            columns: 1..3,
            url: "https://a.example/\x1b]8;;evil",
        }];
        let mut out = Vec::new();
        let mut fresh = Vec::new();
        write_runs(&mut out, 5, &links, |out, at, first| {
            fresh.push(first);
            write!(out, "{at}")
        })
        .unwrap();
        let expected = "0\x1b]8;;https://a.example/]8;;evil\x1b\\12\x1b]8;;\x1b\\34";
        assert_eq!(String::from_utf8(out).unwrap(), expected);
        assert_eq!(fresh, [true, true, false, true, false]);
    }

    #[test]
    fn a_link_that_touches_the_next_closes_before_the_next_opens() {
        let links = [
            Link {
                columns: 1..3,
                url: "a",
            },
            Link {
                columns: 3..5,
                url: "b",
            },
        ];
        let mut out = Vec::new();
        let mut fresh = Vec::new();
        write_runs(&mut out, 5, &links, |out, at, first| {
            fresh.push(first);
            write!(out, "{at}")
        })
        .unwrap();
        let expected = "0\x1b]8;;a\x1b\\12\x1b]8;;\x1b\\\x1b]8;;b\x1b\\34\x1b]8;;\x1b\\";
        assert_eq!(String::from_utf8(out).unwrap(), expected);
        assert_eq!(fresh, [true, true, false, true, false]);
    }

    #[test]
    fn a_link_past_the_last_cell_ends_there() {
        let links = [Link {
            columns: 1..9,
            url: "u",
        }];
        let mut out = Vec::new();
        write_runs(&mut out, 2, &links, |out, _, _| out.write_all(b"x")).unwrap();
        assert_eq!(out, b"x\x1b]8;;u\x1b\\x\x1b]8;;\x1b\\");
    }
}

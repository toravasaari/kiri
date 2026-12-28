//! The boxes over the picture of a page of a PDF: those of the matches of a
//! search and of the selected link, in pixels, cut into bands of a few rows.
//!
//! The encoder draws each band as an image of its own (`present/encoder`), so
//! that a change of the current match sends the bands of the two matches and
//! not the page: for a common word the lines with a match are so close that all
//! their boxes would make one image. A box over the edge of a band is in both,
//! and each draws its own part of it.
//!
//! The state engine puts the bands on the rows of a layout
//! (`session/frame.rs`), as it does all highlights.
//!
//! Tests: `tests.rs`.

use std::collections::BTreeMap;
use std::ops::Range;

use super::pdf_page::whole_pixels;
use crate::typeset::caps::Capabilities;
use crate::typeset::cells::cells_over;
use crate::typeset::images::page_links::{LINK_BLUE, Piece};
use crate::typeset::images::size::{BoxKind, LinkPlace, PageBox, PageBoxes, Size};
use crate::typeset::reading::mark_colors;
use crate::typeset::reading::paint::LINK_BOX_REACH;
use crate::typeset::reading::text::Brush;
use crate::typeset::theme::SearchTheme;

/// How many rows of a page a band has.
pub(crate) const BAND: u16 = 4;

/// The colours of the boxes of a search's matches on a page of a PDF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoxColors {
    pub found: Brush,
    /// That of the match the reader is at.
    pub current: Brush,
}

impl BoxColors {
    /// The colours for `search` of the theme on a terminal with `caps`: the
    /// background of a match, or where it has none its foreground, as the
    /// text under the box keeps its own colour. A theme that gives neither,
    /// and a terminal without colours, whose pictures have them all the same,
    /// have those of a browser.
    pub fn new(search: &SearchTheme, caps: &Capabilities) -> Self {
        let browser = mark_colors(&SearchTheme::default(), caps, None);
        let marks = match caps.color {
            true => mark_colors(search, caps, None),
            false => browser,
        };
        let one = |(text, ground): (Option<Brush>, Option<Brush>), other| {
            ground.or(text).or(other).unwrap_or(LINK_BLUE)
        };
        Self {
            found: one(marks.found, browser.found.1),
            current: one(marks.current, browser.current.1),
        }
    }
}

/// How a page of a PDF is shown.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ShownPage {
    /// The size of the page in points.
    pub(crate) points: (f64, f64),
    /// The size of its picture.
    pub(crate) size: Size,
    /// The pixels of a cell.
    pub(crate) cell: (u16, u16),
}

/// The bands of `page` that have some of the rows `rows` and a box on them,
/// from the top: the boxes of `marks`, each match with its pieces in points
/// and whether it is the current one, in `colors`, and over them those of the
/// selected link at `link`.
pub(crate) fn bands<'a>(
    marks: impl Iterator<Item = (&'a [Piece], bool)>,
    link: Option<&LinkPlace>,
    page: ShownPage,
    rows: Range<u16>,
    colors: &BoxColors,
) -> Vec<PageBoxes> {
    let mut bands = Bands {
        page,
        rows,
        bands: BTreeMap::new(),
    };
    let mut current = &[][..];
    for (pieces, is_current) in marks {
        match is_current {
            // Over the others, whose boxes may touch its frame.
            true => current = pieces,
            false => bands.add_all(pieces, BoxKind::Match, colors.found),
        }
    }
    bands.add_all(current, BoxKind::Current, colors.current);
    for &(at, size) in link.iter().flat_map(|link| &link.pieces) {
        bands.add(PageBox {
            at,
            size,
            colour: LINK_BLUE,
            kind: BoxKind::Link,
        });
    }
    bands.bands.into_values().collect()
}

/// The bands of a page as they are filled.
struct Bands {
    page: ShownPage,
    /// The rows whose bands are wanted.
    rows: Range<u16>,
    bands: BTreeMap<u16, PageBoxes>,
}

impl Bands {
    /// Adds a box of `kind` in `colour` for each of `pieces`.
    fn add_all(&mut self, pieces: &[Piece], kind: BoxKind, colour: Brush) {
        for piece in pieces {
            let (at, size) = whole_pixels(piece, self.page.points, self.page.size);
            self.add(PageBox {
                at,
                size,
                colour,
                kind,
            });
        }
    }

    /// Adds `one` to each band that it touches a cell of.
    fn add(&mut self, one: PageBox) {
        let (across, down) = reach(one.kind);
        let cells = |at: u32, size: u32, reach: u32, cell: u16, most: u16| {
            let pixels = at.saturating_sub(reach)..at + size + reach;
            cells_over(pixels, u32::from(cell), most)
        };
        let (cell, size) = (self.page.cell, self.page.size);
        let columns = cells(one.at.0, one.size.0, across, cell.0, size.columns);
        let rows = cells(one.at.1, one.size.1, down, cell.1, size.rows);
        if columns.is_empty() || rows.is_empty() || self.rows.is_empty() {
            return;
        }
        let first = (rows.start / BAND).max(self.rows.start / BAND);
        let last = ((rows.end - 1) / BAND).min((self.rows.end - 1) / BAND);
        for band in first..=last {
            let start = band * BAND;
            let rows = rows.start.max(start)..rows.end.min(start.saturating_add(BAND));
            let boxes = self.bands.entry(band).or_insert_with(|| PageBoxes {
                band,
                columns: columns.clone(),
                rows: rows.clone(),
                boxes: Vec::new(),
            });
            boxes.columns = over(&boxes.columns, &columns);
            boxes.rows = over(&boxes.rows, &rows);
            boxes.boxes.push(one.clone());
        }
    }
}

/// How many pixels a box of `kind` reaches past what it is of, to each side and
/// up and down: as far as its frame, where it has one.
pub(crate) fn reach(kind: BoxKind) -> (u32, u32) {
    match kind {
        BoxKind::Match => (0, 0),
        BoxKind::Current | BoxKind::Link => (LINK_BOX_REACH.0 as u32, LINK_BOX_REACH.1 as u32),
    }
}

/// The range from the first of `a` and `b` to the last.
fn over(a: &Range<u16>, b: &Range<u16>) -> Range<u16> {
    a.start.min(b.start)..a.end.max(b.end)
}

#[cfg(test)]
mod tests;

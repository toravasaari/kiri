//! The boxes over the picture of a page of a PDF: those of the matches of a
//! search and of the selected link, in pixels, cut into bands of a few rows.
//!
//! The encoder draws each band as an image of its own (`present/encoder`), so
//! that a change of the current match sends the bands of the two matches and
//! not the page: for a common word the lines with a match are so close that all
//! their boxes would make one image. A box over the edge of a band is in both,
//! and each draws its own part of it.
//!
//! The work of a frame is bounded whatever a page holds, as the file is not
//! trusted and may have a hundred thousand matches, each as large as the page:
//! a band has a limited number of boxes, no two of one kind at one place, and
//! drawing those of the matches takes time in line with their number and the
//! pixels of the band, not with the pixels of each box.
//!
//! The state engine puts the bands on the rows of a layout
//! (`session/frame.rs`), as it does all highlights.
//!
//! Tests: `tests.rs`.

use std::collections::{BTreeMap, HashSet};
use std::ops::Range;

use super::pdf_page::whole_pixels;
use crate::typeset::caps::Capabilities;
use crate::typeset::cells::cells_over;
use crate::typeset::images::page_links::{LINK_BLUE, MOST_PIECES, Piece};
use crate::typeset::images::size::{BoxKind, LinkPlace, PageBox, PageBoxes, Size};
use crate::typeset::reading::mark_colors;
use crate::typeset::reading::paint::LINK_BOX_REACH;
use crate::typeset::reading::text::Brush;
use crate::typeset::theme::SearchTheme;

/// How many rows of a page a band has.
pub(crate) const BAND: u16 = 4;

/// The most boxes of matches that a band has, the first in the order of the
/// page's text; the current match has its own beside them. Of 12,789 real pages
/// none had more than 6,500 matches of any one character, so even one shown in
/// a single band has all its boxes.
const MOST_BOXES: usize = 8_000;

/// The most boxes of the current match in a band, one for each line it is on.
/// Each has a frame of its own to draw.
const MOST_CURRENT: usize = 100;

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
        added: BTreeMap::new(),
    };
    let mut current = &[][..];
    let mut others = Vec::new();
    for (pieces, is_current) in marks {
        match is_current {
            // Over the others, whose boxes may touch its frame.
            true => current = pieces,
            false => others.push(pieces),
        }
    }
    let place = |piece: &Piece| whole_pixels(piece, page.points, page.size);
    let others = others.into_iter().flatten().map(place);
    bands.add_all(others, (BoxKind::Match, colors.found), MOST_BOXES);
    let current = current.iter().map(place);
    bands.add_all(current, (BoxKind::Current, colors.current), MOST_CURRENT);
    let link = link.iter().flat_map(|link| link.pieces.iter().copied());
    bands.add_all(link, (BoxKind::Link, LINK_BLUE), MOST_PIECES);
    bands.bands.into_values().collect()
}

/// The bands of a page as they are filled.
struct Bands {
    page: ShownPage,
    /// The rows whose bands are wanted.
    rows: Range<u16>,
    bands: BTreeMap<u16, PageBoxes>,
    /// How many boxes of the kind that is being added each band has.
    added: BTreeMap<u16, usize>,
}

impl Bands {
    /// Adds a box of `kind` in `colour` at each of `places`, a corner and a
    /// size, but one at the place of another: at most `most` to a band.
    fn add_all(
        &mut self,
        places: impl Iterator<Item = ((u32, u32), (u32, u32))>,
        (kind, colour): (BoxKind, Brush),
        most: usize,
    ) {
        self.added.clear();
        let mut seen = HashSet::new();
        for (at, size) in places.filter(|&place| seen.insert(place)) {
            let one = PageBox {
                at,
                size,
                colour,
                kind,
            };
            self.add(&one, most);
        }
    }

    /// Adds `one` to each band that it touches a cell of and that has fewer
    /// than `most` of its kind.
    fn add(&mut self, one: &PageBox, most: usize) {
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
            let added = self.added.entry(band).or_default();
            if *added == most {
                continue;
            }
            *added += 1;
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

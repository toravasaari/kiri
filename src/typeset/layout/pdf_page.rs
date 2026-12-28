//! A page of a PDF, at its natural size at the run's zoom.
//!
//! The page's size is known from the worker's open, so its box is sized by
//! that, and the picture drawn by the worker stands in it when it comes, as
//! big as the picture, which is the box less the strip under it. At another
//! width than it is now shown at, the picture of the width before, scaled to
//! the picture, is shown meanwhile. A page narrower than the window stands in
//! its middle. A page far from the view, where the pager says so, stands in
//! as a few blank lines of its height.
//!
//! The links of a page that the images hold are on the lines of the rows they
//! cover, and as hyperlinks on the cells of the rows of the picture. Their
//! frames are in the placement of a picture that shows the page, for the
//! encoder to paint.
//!
//! Tests: `tests.rs`.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use super::centred::pad_picture;
use super::{Layout, image_rows};
use crate::typeset::cells::{cells_over, columns_of_piece, owned_runs, piece_on_row};
use crate::typeset::images::build::line_width;
use crate::typeset::images::page_links::{
    LINK_BLUE, LinkMarks, LinkTarget, MOST_LINKS, PageLink, Piece, joined,
};
use crate::typeset::images::size::{
    LinkFrameBox, LinkPlace, PageRoom, Placement, Shows, Size, page_fit, page_rows,
};
use crate::typeset::images::{ImageKey, Images};
use crate::typeset::model::{Inline, PdfPage};
use crate::typeset::reading::engine::RowLink;
use crate::typeset::reading::paint::LINK_BOX_REACH;
use crate::typeset::rendition::{self, PictureState};
use crate::typeset::style::{Aside, DrawnLink, Line, LineLink, Style};

/// The most claims of the links of one page on its rows, a claim being one
/// piece on one row: a page of large links on top of each other has no more of
/// them on its lines.
const MOST_ON_ROWS: usize = 20_000;

/// The colours of the frames of [`LinkMarks::All`]: blue on a link to the web
/// or to mail, magenta on one to a page.
const WEB: [u8; 3] = LINK_BLUE;
const INSIDE: [u8; 3] = [200, 30, 140];

/// Whether `page` failed to draw at the width it has in `room`, so that the
/// lines of the reason stand in its place; `keys` is the number of its
/// document, as its picture's key carries.
pub(crate) fn page_failed(images: &Images, page: &PdfPage, room: PageRoom, keys: usize) -> bool {
    let key = ImageKey::page(page, room).in_document(keys);
    matches!(images.get(&key), Some(Err(_)))
}

impl Layout<'_> {
    /// Whether `page` is drawn: a picture, or the stand-in of one far from
    /// the view, and not an error or the words of a page that cannot be
    /// drawn. A drawn page joins the drawn page before it with no blank line.
    pub(super) fn pdf_page_drawn(&self, page: &PdfPage) -> bool {
        let room = self.looks.page;
        !page_failed(self.images, page, room, self.keys)
            && self.caps.draws_images()
            && page_fit(page.points(), room).is_some()
    }

    /// The page `page` shown on its own, as [`page_fit`] sizes it, in the
    /// middle of the window; `width` cells is the room of its alt text,
    /// where the terminal cannot draw it. A page that failed to draw shows
    /// why, as an image file does.
    pub(super) fn pdf_page(&self, page: &PdfPage, width: usize) -> Vec<Line> {
        let room = self.looks.page;
        let key = ImageKey::page(page, room).in_document(self.keys);
        if let Some(Err(error)) = self.images.get(&key) {
            let reason = format!("page {}: {error}", page.number);
            return self.error_lines(&reason, width);
        }
        let fit = page_fit(page.points(), room);
        if self.caps.draws_images()
            && let Some(fit) = fit
        {
            // The picture, drawn at its own size, fills the box but for its strip;
            // the one of the width before is scaled to the picture; what is not
            // there yet is a box.
            let shows = match rendition::picture_state(self.images, &key) {
                PictureState::Loaded(_) => Shows::Image,
                PictureState::Old(_)
                | PictureState::Evicted(_)
                | PictureState::Rows(_)
                | PictureState::Missing => Shows::Placeholder,
            };
            let links = self.images.page_links(self.keys, page.number);
            let claims = claims(links, page.points(), fit.size, room.cell);
            // A page far from the view is a few blank lines of the same
            // height, which no picture is drawn on.
            if let Some(near) = self
                .near_pages
                .filter(|near| !near.holds(self.document, page.number))
            {
                return stand_ins(page_rows(page.points(), room), near.rows, &claims);
            }
            let columns = usize::from(fit.size.columns);
            let mut placement = Placement::block(key.clone(), fit.size, shows);
            // Only a picture of the page as it is now has them: the one of the
            // width before is not this one scaled.
            if shows == Shows::Image {
                let marks = self.link_marks;
                placement.link_frames =
                    link_frames(links, page.points(), fit.size, room.cell, marks);
            }
            let mut lines = image_rows(placement);
            carry(&mut lines, 1, &claims);
            hyperlink(&mut lines, page.number, links, fit.size.columns);
            // In the middle of the window, which is wider than the text's
            // column can be, and than the cells an image may cover.
            pad_picture(&mut lines, columns, usize::from(self.caps.width));
            self.loading_band(&key, columns, &mut lines);
            return lines;
        }
        let words = [Inline::Text(format!("PDF page {}", page.number))];
        let mut spans = Vec::new();
        self.whole_text(&words, &Style::default(), &mut spans);
        super::wrap(&spans, width)
            .into_iter()
            .map(Line::new)
            .collect()
    }
}

/// Where the links of a page of `points` are on the rows of its picture of
/// `size`, in cells of `cell` pixels: each claim of a piece of a link on a row,
/// in the order of the rows and then of the links. At most [`MOST_ON_ROWS`],
/// those of the earlier links.
fn claims(links: &[PageLink], points: (f64, f64), size: Size, cell: (u16, u16)) -> Vec<LineLink> {
    let mut claims: Vec<LineLink> = (links.iter().zip(joined(links)))
        .flat_map(|(link, number)| {
            let drawn = Rc::new(DrawnLink {
                target: link.target.clone(),
                place: place(&link.pieces, points, size, cell),
            });
            (link.pieces.iter())
                .flat_map(move |piece| piece_claims(piece, points, size, cell))
                .map(move |(row, columns, over)| LineLink {
                    number,
                    row,
                    columns,
                    over,
                    link: Rc::clone(&drawn),
                })
        })
        .take(MOST_ON_ROWS)
        .collect();
    claims.sort_by_key(|claim| claim.row);
    claims
}

/// The frames of `links` on the picture of `size` of a page of `points`, on
/// cells of `cell` pixels, as `marks` says: one for each piece, the first
/// [`MOST_LINKS`] of them.
fn link_frames(
    links: &[PageLink],
    points: (f64, f64),
    size: Size,
    cell: (u16, u16),
    marks: LinkMarks,
) -> Arc<[LinkFrameBox]> {
    let thin = line_width(cell.1);
    let scale = f64::from(size.width) / points.0;
    (links.iter())
        .filter_map(|link| {
            let (line, colour) = match marks {
                LinkMarks::Off => return None,
                LinkMarks::Document => {
                    let frame = link.frame.as_ref()?;
                    let line = (f64::from(frame.width) * scale).round();
                    ((line as u32).max(1), frame.colour)
                }
                LinkMarks::All => match link.target {
                    LinkTarget::Address(_) => (thin, WEB),
                    LinkTarget::Page(_) => (thin, INSIDE),
                },
            };
            Some(link.pieces.iter().map(move |piece| {
                let (at, size) = whole_pixels(piece, points, size);
                LinkFrameBox {
                    at,
                    size,
                    line,
                    colour,
                }
            }))
        })
        .flatten()
        .take(MOST_LINKS)
        .collect()
}

/// Where `pieces` are on the picture of `size` of a page of `points`, on cells
/// of `cell` pixels, with the cells that the box round them touches.
fn place(pieces: &[Piece], points: (f64, f64), size: Size, cell: (u16, u16)) -> LinkPlace {
    let pieces: Vec<_> = (pieces.iter())
        .map(|piece| whole_pixels(piece, points, size))
        .collect();
    let (across, down) = LINK_BOX_REACH;
    let columns = pieces.iter().map(|(at, size)| (at.0, at.0 + size.0));
    let rows = pieces.iter().map(|(at, size)| (at.1, at.1 + size.1));
    LinkPlace {
        columns: cells_touched(columns, across, cell.0, size.columns),
        rows: cells_touched(rows, down, cell.1, size.rows),
        pieces,
    }
}

/// The cells, of `most`, from the first that one of `stretches` in pixels
/// touches to the last, when each reaches `reach` pixels past its ends and a
/// cell has `cell` pixels.
fn cells_touched(
    stretches: impl Iterator<Item = (u32, u32)>,
    reach: f32,
    cell: u16,
    most: u16,
) -> Range<u16> {
    let (reach, cell) = (reach as u32, u32::from(cell));
    let (first, last) = stretches.fold((u32::MAX, 0), |(first, last), (from, to)| {
        (first.min(from), last.max(to))
    });
    cells_over(first.saturating_sub(reach)..last + reach, cell, most)
}

/// [`pixels`] as whole ones, at least one each way: the top left corner and
/// the size.
fn whole_pixels(piece: &Piece, points: (f64, f64), size: Size) -> ((u32, u32), (u32, u32)) {
    let [left, top, right, bottom] = pixels(piece, points, size).map(|at| at.round() as u32);
    ((left, top), ((right - left).max(1), (bottom - top).max(1)))
}

/// `piece` of a page of `points` in pixels of its picture of `size`, no
/// further than its edges: left, top, right and bottom.
fn pixels(piece: &Piece, points: (f64, f64), size: Size) -> [f32; 4] {
    [
        along(piece.left, points.0, size.width),
        along(piece.top, points.1, size.height),
        along(piece.right, points.0, size.width),
        along(piece.bottom, points.1, size.height),
    ]
}

/// `at` points along a side of a page of `of` points, in pixels of the side of
/// its picture, `to` pixels long, and no further than its ends.
fn along(at: f32, of: f64, to: u32) -> f32 {
    (f64::from(at) * f64::from(to) / of).clamp(0.0, f64::from(to)) as f32
}

/// The row of a page of `points`, as `room` shows it, that a place so many
/// points from the page's top is on; the first row of a page that has no size
/// there.
pub(crate) fn rows_on_page(points: (f64, f64), room: PageRoom) -> impl Fn(f32) -> u16 {
    let size = page_fit(points, room).map(|fit| fit.size);
    move |top| {
        size.map_or(0, |size| {
            let row = (along(top, points.1, size.height) / f32::from(room.cell.1)) as u16;
            row.min(size.rows.saturating_sub(1))
        })
    }
}

/// The rows that `piece` is on, each with the columns it claims there and
/// whether it is over their middles.
fn piece_claims(
    piece: &Piece,
    points: (f64, f64),
    size: Size,
    cell: (u16, u16),
) -> impl Iterator<Item = (u16, Range<u16>, bool)> {
    let [left, top, right, bottom] = pixels(piece, points, size);
    let columns = columns_of_piece(left, right, f32::from(cell.0));
    let columns = (columns.first().zip(columns.last()))
        .filter(|_| bottom > top)
        .map(|(&(first, over), &(last, _))| (first..last + 1, over));
    let cell_height = f32::from(cell.1);
    let rows = (top / cell_height) as u16..(bottom / cell_height).ceil() as u16;
    columns.into_iter().flat_map(move |(columns, over)| {
        (rows.clone())
            .filter(move |&row| piece_on_row(top, bottom - top, row, cell_height, true))
            .map(move |row| (row, columns.clone(), over))
    })
}

/// Puts the `claims`, in the order of their rows, on the `lines` that have
/// `rows` rows of the page each.
fn carry(lines: &mut [Line], rows: u16, claims: &[LineLink]) {
    for on_line in claims.chunk_by(|a, b| a.row / rows == b.row / rows) {
        let line = on_line.first().map(|claim| usize::from(claim.row / rows));
        if let Some(line) = line.and_then(|line| lines.get_mut(line)) {
            line.aside = Some(Box::new(Aside::PageLinks(on_line.to_vec())));
        }
    }
}

/// Makes the cells of the rows of the picture of page `page`, of `columns`
/// columns, the hyperlinks of the `links` that they carry.
fn hyperlink(lines: &mut [Line], page: usize, links: &[PageLink], columns: u16) {
    let mut urls: Vec<Option<Rc<str>>> = vec![None; links.len()];
    for line in lines {
        let (Some(Aside::PageLinks(claims)), Some(image)) =
            (line.aside.as_deref(), &mut line.image)
        else {
            continue;
        };
        let claimed = (claims.iter()).map(|c| (c.columns.clone(), c.over, c.number));
        image.links = (owned_runs(claimed, columns).into_iter())
            .filter_map(|(columns, number)| {
                let target = &links.get(number)?.target;
                let url = urls[number].get_or_insert_with(|| target.url().into());
                Some(RowLink {
                    columns,
                    url: Rc::clone(url),
                    link: (page, number),
                })
            })
            .collect();
    }
}

/// Lines that stand in the place of `rows` rows, each of at most `most`, with
/// the `claims` of the links on those rows.
fn stand_ins(rows: usize, most: u8, claims: &[LineLink]) -> Vec<Line> {
    let most = most.max(1);
    let mut lines: Vec<Line> = (0..rows.div_ceil(usize::from(most)))
        .map(|at| {
            let mut line = Line::blank();
            let left = rows - at * usize::from(most);
            line.stand_in = u8::try_from(left.min(usize::from(most))).unwrap_or(u8::MAX);
            line
        })
        .collect();
    carry(&mut lines, u16::from(most), claims);
    lines
}

#[cfg(test)]
mod tests;

//! kitty's graphics protocol behind the adapter contract without Unicode
//! placeholders: each row of an image is placed over blank cells.
//!
//! It is for a terminal that draws no placeholders, as zellij, and it is
//! in the Held model.
//!
//! The images are sent once without a placement, as for kitty's adapter.
//! A row's cells are written blank, in the row's style, with its links over
//! them, and each image in the row is kept back as a piece that says what
//! it shows: the image, the crop of the row, the cells it covers and the
//! frame. The presenter places the piece over its cells under a number from
//! its cell, and deletes that placement before the row is written again;
//! the bytes of both are `graphics`', through [`Held::place_crop`] and
//! [`Held::unplace`].
//!
//! It checks nothing: kitty's check places with `U=1`, which such a
//! terminal rejects, so it would never be answered. zellij stops storing
//! new images without a word past about 251 MB, so where the table of
//! facts says a terminal does (`StopsStoringImages`), the adapter's facts
//! say how much it stores ([`Facts::stores_at_most`]): the encoder's budget
//! stays under it, and the images a frame does not use are deleted with
//! their data. zellij also lets go of every image it stores when the pane
//! is resized or split (`LosesImagesOnResize`), which the facts say too
//! ([`Facts::loses_on_resize`]): the encoder forgets what it sent, and the
//! frame drawn whole after the resize sends the images again. A terminal
//! the table does not name is taken as kitty is: no limit, and its images
//! kept over a resize.

use std::io::{self, Write};
use std::ops::Range;
use std::sync::Arc;

use crate::present::adapter::{
    Adapter, Answer, Body, Cells, Crop, Drawing, Facts, FrameSignal, Held, Identity, Kept, Kind,
    Model, Outgoing, Placing, Play, PrepareStill, Row, Sending,
};
use crate::present::cells::clip;
use crate::present::cells::{Link, step_past, write_blanks};
use crate::present::kitty::adapter::{kept_bytes, not_a_still, pixels};
use crate::present::kitty::graphics;
use crate::present::kitty::still::Still;
use crate::typeset::caps::Effort;
use crate::typeset::reading::engine::RowLink;

#[cfg(test)]
mod tests;

/// The most bytes of images that zellij stores: past about 251 MB it
/// draws no new image and says nothing (measured with zellij 0.46.1). The
/// encoder's budget is soft by what one frame sends, so this is well under.
/// The table's `StopsStoringImages` row decides where it applies: only for
/// a terminal it names.
pub const STORES: usize = 200_000_000;

const _: () = assert!(STORES < 250_000_000);

/// kitty's graphics protocol for a terminal that places each row of an
/// image itself.
#[derive(Debug, Clone, Default)]
pub struct Placed {
    /// Whether the terminal stops storing images past [`STORES`].
    stops_storing: bool,
    /// Whether the terminal lets go of its images on a resize.
    loses_on_resize: bool,
    /// The pieces of the row written last, kept back.
    kept: Vec<Kept>,
    /// The number the last band was placed under, which is never used
    /// again.
    band: u32,
    /// The images sent or deleted since [`Held::take_unplaced`] was last
    /// asked: either takes every placement of the image away.
    unplaced: Vec<Identity>,
}

impl Placed {
    /// The adapter, which has kept nothing back, for a terminal with the
    /// facts of `sending`: a terminal the table does not name has no limit
    /// on what it stores and keeps its images over a resize.
    pub fn new(sending: Sending) -> Self {
        Self {
            stops_storing: sending.stops_storing_images,
            loses_on_resize: sending.loses_images_on_resize,
            ..Self::default()
        }
    }
}

impl Adapter for Placed {
    fn facts(&self) -> Facts {
        Facts {
            model: Model::Held,
            frame_gap: None,
            // It checks nothing, so a frame would be known to be drawn by
            // the answer to a query for the cursor. Its rows are never a
            // frame's traffic, as the images are held, so nothing asks:
            // an animation kiri draws keeps its timer, as on Ghostty.
            signal: FrameSignal::CursorQuery,
            // The same limit as kitty's, so that the layout is the same.
            max_cells: Some(graphics::MAX_CELLS),
            max_pixels_across: None,
            drawing: Drawing::Pixels,
            rows_moved_by_picture: 0,
            draws_by_row: false,
            redraws_on_focus: false,
            stores_at_most: self.stops_storing.then_some(STORES),
            loses_on_resize: self.loses_on_resize,
            erase_keeps_pictures: false,
        }
    }

    /// Blank cells in the style the terminal has now, with the row's links
    /// over them, and a piece kept back for each image in the row: the
    /// row's, or where a picture plays over a part of a page, the still's
    /// cells left of its inset, the inset's, and the still's right of it.
    fn write_row(&mut self, row: &Row<'_>, mut out: &mut dyn Write) -> io::Result<()> {
        let (image, at, columns) = (row.image, row.row, row.columns.clone());
        self.kept.clear();
        let pieces = match row.inset.filter(|inset| inset.rows.contains(&at)) {
            None => vec![(image, at, columns.clone(), 0, row.frame)],
            Some(inset) => {
                // A part of a page is written whole, so the inset's columns
                // are the part's; the frame is the picture's.
                debug_assert_eq!(columns.start, 0, "a part written whole");
                let over = inset.columns.clone();
                vec![
                    (
                        image,
                        at,
                        columns.start..over.start.max(columns.start),
                        0,
                        None,
                    ),
                    (
                        inset.image,
                        at - inset.rows.start,
                        over.clone(),
                        over.start,
                        row.frame,
                    ),
                    (image, at, over.end.min(columns.end)..columns.end, 0, None),
                ]
            }
        };
        // From left to right, each at its offset from the row's first cell.
        for (image, at, written, from, frame) in pieces {
            if written.is_empty() {
                continue;
            }
            let cells = written.start - from..written.end - from;
            self.kept.push(Kept {
                offset: written.start - columns.start,
                bytes: Vec::new(),
                away: Vec::new(),
                shows: Some(Crop {
                    frame,
                    ..crop(image, at, &cells, row.cell)
                }),
            });
        }
        let width = columns.end.saturating_sub(columns.start);
        write_blanks(&mut out, width, &links(row.links, &columns))?;
        step_past(&mut out, width, row.last)
    }

    fn take_kept(&mut self) -> Vec<Kept> {
        std::mem::take(&mut self.kept)
    }

    /// The terminal holds the images: there is nothing of kiri's to let go.
    fn release_unused(&mut self) {}

    fn release_all(&mut self) {}

    fn held(&mut self) -> Option<&mut dyn Held> {
        Some(self)
    }

    fn preparing_still(&self) -> Option<Arc<dyn PrepareStill>> {
        Some(Arc::new(Still))
    }
}

impl Held for Placed {
    /// Every kind goes without a placement: a still as RGB when it is
    /// opaque, the root of an animation and a picture to be placed whole
    /// as RGBA, a frame as kitty's adapter sends it. An image sent again
    /// under its id replaces the one the terminal holds, placements and
    /// all; a frame is added to it.
    fn send(&mut self, image: &Outgoing<'_>, mut out: &mut dyn Write) -> io::Result<()> {
        let (id, effort) = (image.image, image.effort);
        let pixels = match image.body {
            Body::Pixels(pixels) => pixels,
            Body::Prepared(ready) => {
                let Kind::Image(_) = image.kind else {
                    return Err(not_a_still());
                };
                let size = (ready.width, ready.height);
                let (opaque, payload) = (ready.opaque, ready.payload);
                graphics::transmit_unplaced_prepared(&mut out, id, size, opaque, payload)?;
                self.unplaced.push(id);
                return Ok(());
            }
        };
        let sent = self::pixels(pixels);
        match image.kind {
            Kind::Image(_) => graphics::transmit_unplaced(&mut out, id, &sent, effort)?,
            Kind::Animated { .. } | Kind::Bare => {
                graphics::transmit_only(&mut out, id, &sent, effort)?;
            }
            Kind::Frame { gap, .. } => {
                return graphics::transmit_frame(&mut out, id, &sent, gap, effort);
            }
        }
        self.unplaced.push(id);
        Ok(())
    }

    /// The image with its placements and its data, which frees the room
    /// the terminal keeps for it.
    fn delete(&mut self, image: Identity, mut out: &mut dyn Write) -> io::Result<()> {
        graphics::delete(&mut out, image)?;
        self.unplaced.push(image);
        Ok(())
    }

    /// Nothing is written: see the module's comment.
    fn check(&mut self, _image: Identity, _cells: Cells, _out: &mut dyn Write) -> io::Result<bool> {
        Ok(false)
    }

    /// Nothing was asked, so nothing is an answer.
    fn read_answer(&self, _bytes: &[u8]) -> Option<Answer> {
        None
    }

    fn nudge(&mut self, mut out: &mut dyn Write) -> io::Result<()> {
        graphics::nudge(&mut out)
    }

    fn control(&mut self, image: Identity, play: Play, mut out: &mut dyn Write) -> io::Result<()> {
        graphics::control(&mut out, image, play)
    }

    /// A band under a number nothing else in the run has: a frame that has
    /// one is drawn whole, which takes the last one away, and a number that
    /// is used again for a band somewhere else would leave a copy in
    /// zellij that nothing takes away. Never 0, which is no number.
    fn place(&mut self, placing: Placing, mut out: &mut dyn Write) -> io::Result<()> {
        self.band = self.band.wrapping_add(1).max(1);
        graphics::place_numbered(&mut out, placing.image, self.band, placing.down)
    }

    fn send_shade(&mut self, alpha: u8, effort: Effort, mut out: &mut dyn Write) -> io::Result<()> {
        graphics::send_shade(&mut out, alpha, effort)
    }

    fn place_shade(
        &mut self,
        number: u32,
        area: (usize, usize),
        mut out: &mut dyn Write,
    ) -> io::Result<()> {
        graphics::place_shade(&mut out, number, area)
    }

    fn delete_shade(&mut self, mut out: &mut dyn Write) -> io::Result<()> {
        graphics::delete_shade(&mut out)
    }

    /// An opaque still is kept at three bytes a pixel, as it is sent.
    fn kept_bytes(&self, image: &Outgoing<'_>) -> usize {
        kept_bytes(image)
    }

    fn place_crop(&mut self, crop: &Crop, number: u32, mut out: &mut dyn Write) -> io::Result<()> {
        graphics::place_row(&mut out, crop, number)
    }

    fn unplace(&mut self, image: Identity, number: u32, mut out: &mut dyn Write) -> io::Result<()> {
        graphics::delete_placement(&mut out, image, number)
    }

    fn take_unplaced(&mut self) -> Vec<Identity> {
        std::mem::take(&mut self.unplaced)
    }
}

/// What the image's columns `columns` of its row `at` show, on cells of
/// `cell` pixels: the image is as many pixels as its cells, as the encoder
/// scales it.
fn crop(image: Identity, at: u16, columns: &Range<u16>, cell: (u16, u16)) -> Crop {
    let (width, height) = (u32::from(cell.0), u32::from(cell.1));
    let across = columns.end - columns.start;
    Crop {
        image,
        x: u32::from(columns.start) * width,
        y: u32::from(at) * height,
        width: u32::from(across) * width,
        height,
        columns: across,
        frame: None,
    }
}

/// `links` as the blank cells of `written` take them.
fn links<'a>(links: &'a [RowLink], written: &Range<u16>) -> Vec<Link<'a>> {
    (clip(links, written).into_iter())
        .map(|run| Link {
            columns: run.columns,
            url: run.url,
        })
        .collect()
}

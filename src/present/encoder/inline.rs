//! The encoder's side of an Inline adapter: the identity of the image a row
//! shows, and the pixels the adapter asks for to draw the row itself.
//!
//! Nothing is sent, so what the terminal holds is not tracked: the ledger
//! keeps its table of placements to identities, which tells whether a
//! placement's pixels are still the ones scaled, and the adapter keeps what
//! it makes of the pixels (sixel's slices, `crate::present::sixel::adapter`).
//! The rows a placement was last written with are noted here too, so that the
//! thread that builds an animation's frames can slice them ahead
//! (`Encoder::preparing`, in `frames.rs`); what it makes comes back with the
//! frames and goes to the adapter.

use std::collections::HashMap;
use std::io::{self, Write};
use std::rc::Rc;

use image::RgbaImage;

use super::frames::Frames;
use super::{Encoder, Scaled, cells_of, cells_of_size, frame_of, no_frames, still_marks_of};
use crate::present::adapter::{Adapter as _, Identity, Inset, Model, Row};
use crate::present::ledger::Held;
use crate::typeset::caps::{Capabilities, Playback};
use crate::typeset::images::ImageKey;
use crate::typeset::images::Images;
use crate::typeset::images::marks::State;
use crate::typeset::images::size::{Placement, cell_size};
use crate::typeset::reading::animated::Rect;

/// The frame of `placement` among the `built` ones that has the identity
/// `image`: the pixels of a frame, which the still's are not.
fn built_frame(
    built: &HashMap<(Placement, ImageKey), Rc<Vec<RgbaImage>>>,
    placement: &Placement,
    image: Identity,
    run: Option<u64>,
) -> Option<Rc<RgbaImage>> {
    let cells = cells_of_size(placement.size);
    (built.iter())
        .filter(|((at, _), _)| at == placement)
        .flat_map(|(_, frames)| frames.iter())
        .find(|pixels| {
            let (width, height) = pixels.dimensions();
            Identity::of(pixels.as_raw(), width, height, cells, run) == image
        })
        .map(|pixels| Rc::new(pixels.clone()))
}

impl Encoder {
    /// The identity of the pixels `placement` shows, from `images`, on a
    /// terminal with `caps` that holds no images: the ledger's, while they
    /// are the ones scaled, and otherwise they are scaled again and kept for
    /// the adapter to ask for. Nothing is sent anywhere, so a terminal that
    /// lost what it drew changes nothing here.
    pub(super) fn inline_id(
        &mut self,
        placement: &Placement,
        images: &Images,
        caps: &Capabilities,
    ) -> io::Result<Identity> {
        if let Some(frame) = self.playing_frame(placement, images, caps) {
            return self.inline_frame_id(placement, frame, images, caps);
        }
        let cell = cell_size(caps);
        // A part of a page stands as it would with its picture stopped; the
        // picture that plays is an inset over it.
        let marks = self.still_marks(placement);
        let states = self.state_hash(placement, images, &marks);
        let current = (self.ledger.still(placement))
            .filter(|held| held.cell == cell && held.checked && held.states == states);
        if let Some(held) = current {
            return Ok(held.id);
        }
        let scaled = Scaled::new(
            placement,
            images,
            (&self.pages, &self.overlays),
            cell,
            self.sending.image_run,
            frame_of(placement, caps),
            &marks,
        )?;
        let held = Held {
            id: scaled.id,
            cell,
            checked: true,
            sent: true,
            states,
        };
        self.ledger.put_still(placement.clone(), held);
        self.last_scaled = Some((scaled.id, Rc::new(scaled.pixels)));
        Ok(scaled.id)
    }

    /// The frame, counted from 0, that row `row` of `placement` shows on a
    /// terminal with `caps`, when kiri plays the picture by writing its
    /// rows again and it plays now: the row is then a frame of a stream,
    /// [`Row::frame`]. In a part of a page, those are the rows `inset`, the
    /// picture's, lies on. `None` for any other row, and for every row an
    /// adapter of the Held model writes.
    pub fn row_frame(
        &self,
        placement: &Placement,
        (row, inset): (u16, Option<&Inset>),
        images: &Images,
        caps: &Capabilities,
    ) -> Option<u32> {
        if self.adapter.facts().model != Model::Inline {
            return None;
        }
        let (_, index) = self.playing_picture(placement, images, caps)?;
        let page = matches!(placement.key, ImageKey::Page { .. });
        if page && !inset.is_some_and(|inset| inset.rows.contains(&row)) {
            return None;
        }
        u32::try_from(index).ok()
    }

    /// The picture `placement` shows as an image, when kiri plays it and it
    /// plays now, and the number of the frame it is on. A part of a page
    /// has none: its picture is an inset over it
    /// ([`Encoder::playing_picture`]).
    fn playing_frame(
        &self,
        placement: &Placement,
        images: &Images,
        caps: &Capabilities,
    ) -> Option<(ImageKey, usize)> {
        match placement.key {
            ImageKey::Page { .. } => None,
            _ => self.playing_picture(placement, images, caps),
        }
    }

    /// The picture that plays now in `placement`, an image or a part of a
    /// page, when kiri plays it, and the number of the frame it is on.
    fn playing_picture(
        &self,
        placement: &Placement,
        images: &Images,
        caps: &Capabilities,
    ) -> Option<(ImageKey, usize)> {
        match caps.playback {
            Playback::Redraw => self.playing_now(placement, images),
            _ => None,
        }
    }

    /// The picture that plays now in `placement`, whoever plays it, and the
    /// number of the frame kiri shows of it: the first when kiri does not
    /// tell. The one place that says which picture plays.
    pub(super) fn playing_now(
        &self,
        placement: &Placement,
        images: &Images,
    ) -> Option<(ImageKey, usize)> {
        let (picture, _) = (self.states_in(placement, images).into_iter())
            .find(|(_, state)| *state == State::Playing)?;
        let index = self.shown_frames.get(&picture).copied().unwrap_or(0);
        Some((picture, index))
    }

    /// [`Encoder::part_id`] for a terminal that holds no images: the id of
    /// the pixels the cells show, and for a part of a page with a picture
    /// that plays and a terminal where kiri plays it, the picture's frame
    /// as an inset, which the adapter draws over the part's cells.
    pub(super) fn inline_part_id(
        &mut self,
        placement: &Placement,
        images: &Images,
        caps: &Capabilities,
    ) -> io::Result<(Identity, Option<Inset>)> {
        let id = self.inline_id(placement, images, caps)?;
        let page = matches!(placement.key, ImageKey::Page { .. });
        let playing = self.playing_picture(placement, images, caps);
        let Some((picture, index)) = playing.filter(|_| page) else {
            return Ok((id, None));
        };
        let Some(rect) = self.rect_of(placement, &picture, images) else {
            return Ok((id, None));
        };
        let image = self.inline_inset_id(placement, (picture, index), &rect, images, caps)?;
        let (columns, rows) = (rect.columns, rect.rows);
        let inset = Inset {
            image,
            columns,
            rows,
        };
        Ok((id, Some(inset)))
    }

    /// The pixels of frame `index` of `picture` in `placement`, a frame
    /// past the last being the last: those built off the loop, or else
    /// drawn now. `None` when the placement has no frames of the picture.
    /// The one place that says how a frame's pixels are found.
    pub(super) fn frame_pixels(
        &self,
        placement: &Placement,
        (picture, index): (&ImageKey, usize),
        images: &Images,
        caps: &Capabilities,
    ) -> Option<RgbaImage> {
        let pages = (&self.pages, &self.overlays);
        let driver = (Some(picture), &self.marks);
        let frames = Frames::of(placement, images, pages, cell_size(caps), caps, driver)?;
        let index = index.min(frames.animation.frames.len() - 1);
        let built = self.built.get(&(placement.clone(), picture.clone()));
        Some(match built.and_then(|built| built.get(index)) {
            Some(pixels) => pixels.clone(),
            None => frames.pixels(index),
        })
    }

    /// The identity of frame `index` of `picture`, an inset over the cells
    /// `rect` of the part of a page `placement` shows, from the frames
    /// built off the loop or drawn now. The ledger holds it by placement,
    /// picture and frame, and the pixels are kept for the adapter to ask
    /// for until the next draw, not as the last scaled: the part's own are.
    fn inline_inset_id(
        &mut self,
        placement: &Placement,
        (picture, index): (ImageKey, usize),
        rect: &Rect,
        images: &Images,
        caps: &Capabilities,
    ) -> io::Result<Identity> {
        let cell = cell_size(caps);
        let at = (placement.clone(), picture.clone(), index);
        let states = self.state_hash(placement, images, &self.marks);
        let current = (self.ledger.frame(&at)).filter(|held| {
            let kept = self.drawn_frames.contains_key(&held.id);
            held.cell == cell && held.checked && held.states == states && kept
        });
        if let Some(held) = current {
            return Ok(held.id);
        }
        let pixels = (self.frame_pixels(placement, (&picture, index), images, caps))
            .ok_or_else(|| no_frames(&picture))?;
        let scaled = Scaled::of_frame(cells_of(rect), pixels, self.sending.image_run);
        let held = Held {
            id: scaled.id,
            cell,
            checked: true,
            sent: true,
            states,
        };
        self.ledger.put_frame(at, held);
        self.drawn_frames.insert(scaled.id, Rc::new(scaled.pixels));
        Ok(scaled.id)
    }

    /// [`Encoder::inline_id`] for frame `index` of `picture`: its identity
    /// comes from the frame's pixels, taken from the frames built off the
    /// loop or drawn now. The ledger holds it by placement, picture and
    /// frame, apart from the still.
    fn inline_frame_id(
        &mut self,
        placement: &Placement,
        (picture, index): (ImageKey, usize),
        images: &Images,
        caps: &Capabilities,
    ) -> io::Result<Identity> {
        let cell = cell_size(caps);
        let at = (placement.clone(), picture.clone(), index);
        let states = self.state_hash(placement, images, &self.marks);
        // The pixels are offered to the adapter, so they are kept while the
        // frame is the last one asked.
        let last = self.last_scaled.as_ref().map(|(id, _)| *id);
        let current = (self.ledger.frame(&at)).filter(|held| {
            held.cell == cell && held.checked && held.states == states && last == Some(held.id)
        });
        if let Some(held) = current {
            return Ok(held.id);
        }
        let pixels = (self.frame_pixels(placement, (&picture, index), images, caps))
            .ok_or_else(|| no_frames(&picture))?;
        let scaled = Scaled::of_frame(
            cells_of_size(placement.size),
            pixels,
            self.sending.image_run,
        );
        let held = Held {
            id: scaled.id,
            cell,
            checked: true,
            sent: true,
            states,
        };
        self.ledger.put_frame(at, held);
        let pixels = Rc::new(scaled.pixels);
        self.drawn_frames.insert(scaled.id, Rc::clone(&pixels));
        self.last_scaled = Some((scaled.id, pixels));
        Ok(scaled.id)
    }

    /// Writes `row` through the adapter, on a terminal with `caps`, with the
    /// pixels of its image offered to an adapter that draws them itself:
    /// those scaled last, when they are the image's, or else scaled anew.
    pub fn write_row(
        &mut self,
        row: Row<'_>,
        caps: &Capabilities,
        mut out: &mut impl Write,
    ) -> io::Result<()> {
        let (image, placement, images) = (row.image, row.placement, row.images);
        if caps.playback == Playback::Redraw {
            self.note_row(&row);
        }
        let Self {
            ref mut adapter,
            ref last_scaled,
            ref built,
            ref drawn_frames,
            ref pages,
            ref overlays,
            ref marks,
            ref sending,
            ..
        } = *self;
        let pixels = |wanted: Identity| match last_scaled {
            Some((id, pixels)) if *id == wanted => Ok(Rc::clone(pixels)),
            // A frame of the picture that plays is never the still's pixels.
            _ => match (drawn_frames.get(&wanted).map(Rc::clone))
                .or_else(|| built_frame(built, placement, wanted, sending.image_run))
            {
                Some(pixels) => Ok(pixels),
                // The pixels of the row's own image: the part of a page as
                // it stands, with its picture stopped.
                None if wanted == image => Scaled::new(
                    placement,
                    images,
                    (pages, overlays),
                    cell_size(caps),
                    sending.image_run,
                    frame_of(placement, caps),
                    &still_marks_of(marks, placement),
                )
                .map(|scaled| Rc::new(scaled.pixels)),
                None => Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("no pixels for the image {}", wanted.value()),
                )),
            },
        };
        let row = Row {
            pixels: Some(&pixels),
            ..row
        };
        adapter.write_row(&row, &mut out)
    }

    /// Notes the columns and the colour `row` is written with, which the
    /// adapter prepares the frames' rows with. For a part of a page, whose
    /// picture's frames are an inset, only the colour under the cells is
    /// noted, and only where the adapter draws pixels itself: the inset's
    /// rows are the picture's own.
    fn note_row(&mut self, row: &Row<'_>) {
        if matches!(row.placement.key, ImageKey::Page { .. }) {
            if !self.adapter.holds_images() {
                match self.part_backgrounds.get_mut(row.placement) {
                    Some(noted) => *noted = row.background,
                    None => {
                        let at = row.placement.clone();
                        self.part_backgrounds.insert(at, row.background);
                    }
                }
            }
            return;
        }
        let rows = match self.written.get_mut(row.placement) {
            Some(rows) => rows,
            None => self.written.entry(row.placement.clone()).or_default(),
        };
        rows.insert(row.row, (row.columns.clone(), row.background));
    }

    /// Lets go of the ids the lines no longer place, which the terminal
    /// holds nothing of; their sizes go with them, and the adapter lets go
    /// of what it keeps for them.
    pub fn discard_unused(&mut self) {
        self.end_frame();
        for id in self.ledger.take_unused() {
            self.ledger.forget(id);
        }
        self.adapter.release_unused();
    }

    /// Lets go of everything, as when the pager quits, with nothing to
    /// delete from the terminal.
    pub fn discard_all(&mut self) {
        self.end_frame();
        self.ledger.drain();
        self.adapter.release_all();
        self.last_scaled = None;
    }
}

#[cfg(test)]
mod tests;

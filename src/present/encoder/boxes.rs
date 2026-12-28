//! The boxes over a page of a PDF, such as that round the selected link: an
//! inset over the cells of the page's picture that they touch.
//!
//! It is cut from the picture as the page is sent, with the frames of its
//! links, so that only those cells are sent when the boxes change. A page may
//! have several, each with a number, and the ledger holds one for each number.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Write};

use image::{RgbaImage, imageops};

use super::{Encoder, Scaled, as_sent, fit, inset_at};
use crate::present::adapter::{Adapter as _, Cells, Inset};
use crate::present::ledger::Held;
use crate::typeset::caps::Capabilities;
use crate::typeset::images::Images;
use crate::typeset::images::size::{PageBoxes, Placement, Shows, cell_size};
use crate::typeset::reading::glyph_cache::GlyphCache;
use crate::typeset::reading::paint::{Canvas, LINK_RADIUS};

impl Encoder {
    /// The inset of `boxes` on the page of a PDF that `placement` shows: its
    /// image is sent to `out` first where the terminal holds images and not
    /// this one. `None` while the page's picture, from `images`, is not there
    /// or an old one stands in for it.
    pub fn boxed_inset(
        &mut self,
        placement: &Placement,
        boxes: &PageBoxes,
        images: &Images,
        caps: &Capabilities,
        out: &mut impl Write,
    ) -> io::Result<Option<Inset>> {
        let cell = cell_size(caps);
        let states = hash_of(boxes);
        let inset = |image| inset_at(image, boxes.columns.clone(), boxes.rows.clone());
        // Each row of the page asks, so the ledger is asked before the page
        // is scaled.
        let at = (placement.clone(), boxes.number);
        let held = self.ledger.boxes(&at);
        if !self.adapter.holds_images() {
            if let Some(id) = self.inset_offered(held, cell, states) {
                return Ok(Some(inset(id)));
            }
        } else if let Some(held) = held.filter(|held| held.serves(cell, states)) {
            let id = held.id;
            self.ledger.touch(id);
            return Ok(Some(inset(id)));
        }
        let Some(pixels) = boxed(placement, boxes, images, cell) else {
            return Ok(None);
        };
        let cells = Cells {
            columns: boxes.columns.end - boxes.columns.start,
            rows: boxes.rows.end - boxes.rows.start,
        };
        let scaled = Scaled::of_frame(cells, pixels, self.sending.image_run);
        let id = scaled.id;
        let held = Held::now(id, cell, states);
        if self.adapter.holds_images() {
            let put = |ledger: &mut super::Ledger, held| ledger.put_boxes(at, held);
            self.hold(&scaled, held, put, caps, out)?;
        } else {
            self.ledger.put_boxes(at, held);
            self.offer_inset(scaled);
        }
        Ok(Some(inset(id)))
    }
}

/// What tells `boxes` from others on the same placement.
fn hash_of(boxes: &PageBoxes) -> u64 {
    let mut hasher = DefaultHasher::new();
    boxes.hash(&mut hasher);
    hasher.finish()
}

/// The pixels of the cells of `boxes` on the page `placement` shows, in cells
/// of `cell` pixels, with the boxes drawn on them. `None` when the page's
/// picture is not shown or not in `images`, or `boxes` has no cells.
fn boxed(
    placement: &Placement,
    boxes: &PageBoxes,
    images: &Images,
    cell: (u16, u16),
) -> Option<RgbaImage> {
    if placement.shows != Shows::Image || boxes.columns.is_empty() || boxes.rows.is_empty() {
        return None;
    }
    let source = images.get(placement.key.image()?)?.as_ref().ok()?;
    let whole = fit(source, placement.size, placement.at, cell);
    let whole = as_sent(whole, cell.1, &placement.link_frames, None);
    let (across, down) = (u32::from(cell.0), u32::from(cell.1));
    let (left, top) = (
        u32::from(boxes.columns.start) * across,
        u32::from(boxes.rows.start) * down,
    );
    let (width, height) = (
        boxes.columns.len() as u32 * across,
        boxes.rows.len() as u32 * down,
    );
    let mut pixels = imageops::crop_imm(&whole, left, top, width, height).to_image();
    let mut glyphs = GlyphCache::default();
    let mut canvas = Canvas::new(width, height, &mut glyphs);
    for one in &boxes.boxes {
        let from = |at: u32, start: u32| at as f32 - start as f32;
        let size = (one.size.0 as f32, one.size.1 as f32);
        // Reading mode rounds the corners to a quarter of its text's size,
        // which a line of a page is about as high as. A linked picture is
        // higher.
        let radius = LINK_RADIUS * size.1.min(down as f32);
        let at = (from(one.at.0, left), from(one.at.1, top));
        canvas.link_box(at, size, radius, one.colour);
    }
    imageops::overlay(&mut pixels, &canvas.into_image(), 0, 0);
    Some(pixels)
}

#[cfg(test)]
mod tests;

//! The box of the selected link on a page of a PDF: an inset over the cells of
//! the page's picture that the box touches.
//!
//! It is cut from the picture as the page is sent, with the frames of its
//! links, so that only those cells are sent when the selection moves. The
//! ledger holds one for a placement.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Write};

use image::{RgbaImage, imageops};

use super::{Encoder, Scaled, fit};
use crate::present::adapter::{Adapter as _, Cells, Inset};
use crate::present::ledger::Held;
use crate::typeset::caps::Capabilities;
use crate::typeset::images::Images;
use crate::typeset::images::build::frame_links;
use crate::typeset::images::page_links::LINK_BLUE;
use crate::typeset::images::size::{LinkPlace, Placement, Shows, cell_size};
use crate::typeset::reading::glyph_cache::GlyphCache;
use crate::typeset::reading::paint::Canvas;

impl Encoder {
    /// The inset of the box of the selected link at `link` on the page of a
    /// PDF that `placement` shows: its image is sent to `out` first where the
    /// terminal holds images and not this one. `None` while the page's
    /// picture, from `images`, is not there or an old one stands in for it.
    pub fn selected_inset(
        &mut self,
        placement: &Placement,
        link: &LinkPlace,
        images: &Images,
        caps: &Capabilities,
        out: &mut impl Write,
    ) -> io::Result<Option<Inset>> {
        let cell = cell_size(caps);
        let states = hash_of(link);
        let inset = |image| Inset {
            image,
            columns: link.columns.clone(),
            rows: link.rows.clone(),
        };
        // Each row of the page asks, so the ledger is asked before the page
        // is scaled.
        let held = self.ledger.selected(placement);
        if !self.adapter.holds_images() {
            if let Some(id) = self.inset_offered(held, cell, states) {
                return Ok(Some(inset(id)));
            }
        } else if let Some(held) = held.filter(|held| held.serves(cell, states)) {
            let id = held.id;
            self.ledger.touch(id);
            return Ok(Some(inset(id)));
        }
        let Some(pixels) = boxed(placement, link, images, cell) else {
            return Ok(None);
        };
        let cells = Cells {
            columns: link.columns.end - link.columns.start,
            rows: link.rows.end - link.rows.start,
        };
        let scaled = Scaled::of_frame(cells, pixels, self.sending.image_run);
        let id = scaled.id;
        let held = Held::now(id, cell, states);
        let at = placement.clone();
        if self.adapter.holds_images() {
            let put = |ledger: &mut super::Ledger, held| ledger.put_selected(at, held);
            self.hold(&scaled, held, put, caps, out)?;
        } else {
            self.ledger.put_selected(at, held);
            self.offer_inset(scaled);
        }
        Ok(Some(inset(id)))
    }
}

/// What tells the box at `link` from another on the same placement.
fn hash_of(link: &LinkPlace) -> u64 {
    let mut hasher = DefaultHasher::new();
    link.hash(&mut hasher);
    hasher.finish()
}

/// The pixels of the cells of `link` on the page `placement` shows, in cells
/// of `cell` pixels, with the box drawn on them. `None` when the page's
/// picture is not shown or not in `images`, or `link` has no cells.
fn boxed(
    placement: &Placement,
    link: &LinkPlace,
    images: &Images,
    cell: (u16, u16),
) -> Option<RgbaImage> {
    if placement.shows != Shows::Image || link.columns.is_empty() || link.rows.is_empty() {
        return None;
    }
    let source = images.get(placement.key.image()?)?.as_ref().ok()?;
    let mut whole = fit(source, placement.size, placement.at, cell);
    frame_links(&mut whole, &placement.link_frames);
    let (across, down) = (u32::from(cell.0), u32::from(cell.1));
    let (left, top) = (
        u32::from(link.columns.start) * across,
        u32::from(link.rows.start) * down,
    );
    let (width, height) = (
        link.columns.len() as u32 * across,
        link.rows.len() as u32 * down,
    );
    let mut pixels = imageops::crop_imm(&whole, left, top, width, height).to_image();
    let mut glyphs = GlyphCache::default();
    let mut canvas = Canvas::new(width, height, &mut glyphs);
    for &(at, size) in &link.pieces {
        let from = |at: u32, start: u32| at as f32 - start as f32;
        let size = (size.0 as f32, size.1 as f32);
        // Reading mode rounds the corners to a quarter of its text's size,
        // which a line of a page is about as high as. A linked picture is
        // higher.
        let radius = 0.25 * size.1.min(down as f32);
        let at = (from(at.0, left), from(at.1, top));
        canvas.link_box(at, size, radius, LINK_BLUE);
    }
    imageops::overlay(&mut pixels, &canvas.into_image(), 0, 0);
    Some(pixels)
}

#[cfg(test)]
mod tests;

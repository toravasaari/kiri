//! The boxes over a page of a PDF, of the matches of a search and of the
//! selected link: an inset for each band of the page's rows that has some.
//!
//! An inset is cut from the picture as the page is sent, with the frames of its
//! links, and only the cells that the boxes touch are. When the boxes change,
//! those of the bands they are on are sent. The ledger holds one for each
//! band. The page is scaled once for all that a frame asks for.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Write};

use image::{RgbaImage, imageops};

use super::{Encoder, Scaled, as_sent, fit, inset_at};
use crate::present::adapter::{Adapter as _, Cells, Inset};
use crate::present::ledger::Held;
#[cfg(test)]
use crate::testing::Counter;
use crate::typeset::caps::Capabilities;
use crate::typeset::images::Images;
use crate::typeset::images::size::{BoxKind, PageBoxes, Placement, Shows, cell_size};
use crate::typeset::reading::glyph_cache::GlyphCache;
use crate::typeset::reading::paint::{Canvas, LINK_RADIUS};

#[cfg(test)]
thread_local! {
    /// How many times a page was scaled for its insets on this thread.
    static SCALED: Counter = const { Counter::new() };
}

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
        let at = (placement.clone(), boxes.band);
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
        if placement.shows != Shows::Image || boxes.columns.is_empty() || boxes.rows.is_empty() {
            return Ok(None);
        }
        let kept = (self.boxed_page.take()).filter(|page| page.is_of(placement, cell));
        let Some(page) = kept.or_else(|| BoxedPage::new(placement, images, cell)) else {
            return Ok(None);
        };
        let pixels = page.cut(boxes);
        self.boxed_page = Some(page);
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

/// The picture of a page as it is sent, which the insets of a frame are cut
/// from: scaled once for all of them.
#[derive(Debug)]
pub(super) struct BoxedPage {
    placement: Placement,
    cell: (u16, u16),
    pixels: RgbaImage,
}

impl BoxedPage {
    /// The page `placement` shows, in cells of `cell` pixels. `None` when its
    /// picture is not in `images`.
    fn new(placement: &Placement, images: &Images, cell: (u16, u16)) -> Option<Self> {
        let source = images.get(placement.key.image()?)?.as_ref().ok()?;
        #[cfg(test)]
        SCALED.with(Counter::bump);
        let whole = fit(source, placement.size, placement.at, cell);
        Some(Self {
            placement: placement.clone(),
            cell,
            pixels: as_sent(whole, cell.1, &placement.link_frames, None),
        })
    }

    fn is_of(&self, placement: &Placement, cell: (u16, u16)) -> bool {
        self.placement == *placement && self.cell == cell
    }

    /// The pixels of the cells of `boxes`, with the boxes drawn on them.
    fn cut(&self, boxes: &PageBoxes) -> RgbaImage {
        let (across, down) = (u32::from(self.cell.0), u32::from(self.cell.1));
        let (left, top) = (
            u32::from(boxes.columns.start) * across,
            u32::from(boxes.rows.start) * down,
        );
        let (width, height) = (
            boxes.columns.len() as u32 * across,
            boxes.rows.len() as u32 * down,
        );
        let mut pixels = imageops::crop_imm(&self.pixels, left, top, width, height).to_image();
        let mut glyphs = GlyphCache::default();
        let mut canvas = Canvas::new(width, height, &mut glyphs);
        let from = |at: u32, start: u32| at as f32 - start as f32;
        // The boxes of a kind are one after the other and of one colour.
        for alike in boxes
            .boxes
            .chunk_by(|a, b| (a.kind, a.colour) == (b.kind, b.colour))
        {
            let places: Vec<_> = (alike.iter())
                .map(|one| {
                    let at = (from(one.at.0, left), from(one.at.1, top));
                    (at, (one.size.0 as f32, one.size.1 as f32))
                })
                .collect();
            let (kind, colour) = (alike[0].kind, alike[0].colour);
            match kind {
                BoxKind::Match => canvas.match_boxes(&places, colour, false),
                BoxKind::Current => canvas.match_boxes(&places, colour, true),
                BoxKind::Link => {
                    for (at, size) in places {
                        // Reading mode rounds the corners to a quarter of its
                        // text's size, which a line of a page is about as high
                        // as. A linked picture is higher.
                        let radius = LINK_RADIUS * size.1.min(down as f32);
                        canvas.link_box(at, size, radius, colour);
                    }
                }
            }
        }
        imageops::overlay(&mut pixels, &canvas.into_image(), 0, 0);
        pixels
    }
}

#[cfg(test)]
mod tests;

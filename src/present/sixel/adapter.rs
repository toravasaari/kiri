//! Sixel behind the adapter contract, in the Inline model: each row of an
//! image is a sixel one cell high over blank cells, written each time it is
//! drawn.
//!
//! A row that a picture plays over, in a part of a page, is three sixels
//! side by side: the still's cells left of the picture, the picture's frame,
//! and the still's cells right of it. Only the frame's changes from one
//! frame of the animation to the next.
//!
//! Nothing is held, so the adapter has no held part and answers nothing.
//! What it keeps between frames is kiri's own: the slices it encoded, by
//! image, row, columns and the colour under them, and the pictures they are
//! cut from, each in a cache of its own with a budget. A picture is asked of
//! the row only when it is not kept.
//!
//! Some of its facts are sixel's and not the Inline model's: a sixel drawn
//! moves the cursor down a row (two in zellij), so one on the last row of
//! the screen scrolls it; the terminal shows each row of sixels anew as soon
//! as it is written; xterm keeps only some of the sixels it drew when it
//! redraws its window; and in zellij an erase leaves the pictures under the
//! cells.

use std::collections::HashMap;
use std::io::{self, Write};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use crate::present::adapter::{
    Adapter, Drawing, Facts, FrameSignal, Identity, Inset, Kept, Model, Plan, Prepare, Row, Slices,
};
use crate::present::cache::Lru;
use crate::present::cells::{Link, Rgb};
use crate::present::sixel::prepare::Preparer;
use crate::present::sixel::{Options, Prepared, Tile, slice_row, write_cells};
use crate::typeset::caps::SixelGraphics;
use crate::typeset::reading::engine::RowLink;

#[cfg(test)]
mod tests;

/// What the encoded slices may take, in bytes.
const SLICES: usize = 64 << 20;
/// What the pictures the slices are cut from may take: about four bytes a
/// pixel.
const PREPARED: usize = 128 << 20;

/// A row of an image as the terminal is sent it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SliceKey {
    image: Identity,
    row: u16,
    columns: (u16, u16),
    background: Option<Rgb>,
}

/// Sixel, with the limits the terminal told.
#[derive(Debug)]
pub struct Sixel {
    /// The widest sixel the terminal takes, in pixels.
    max_width: u16,
    /// The colour registers a sixel may use.
    registers: u16,
    /// Whether erasing cells leaves the pixels of a sixel under them.
    erase_keeps_pictures: bool,
    /// Whether the terminal grows a sixel to whole bands of six pixels and
    /// moves the cursor below that height.
    pads_to_bands: bool,
    slices: Lru<SliceKey, Vec<Tile>>,
    /// What the slices may take, in bytes.
    slices_budget: usize,
    /// Pictures ready for slicing, by image and the colour under them.
    prepared: Lru<(Identity, Option<Rgb>), Prepared>,
    /// Whether a row's tiles are kept back from its cells for
    /// [`Adapter::take_kept`], not written among them.
    keep_tiles: bool,
    /// The tiles of the row written last, kept back.
    kept: Vec<Kept>,
}

impl Sixel {
    /// The adapter for a terminal with `limits`, which has kept nothing.
    /// With `keep_tiles` it writes the blank cells of a row and keeps its
    /// tiles for the writer to place; without, it writes the tiles over the
    /// cells.
    pub fn new(limits: &SixelGraphics, keep_tiles: bool) -> Self {
        Self::sized(limits, SLICES, keep_tiles)
    }

    /// [`Sixel::new`] with a slice cache of `budget` bytes.
    fn sized(limits: &SixelGraphics, budget: usize, keep_tiles: bool) -> Self {
        Self {
            max_width: limits.max_width,
            registers: limits.registers,
            erase_keeps_pictures: limits.erase_keeps_pictures,
            pads_to_bands: limits.pads_to_bands,
            slices: Lru::new(budget),
            slices_budget: budget,
            prepared: Lru::new(PREPARED),
            keep_tiles,
            kept: Vec::new(),
        }
    }

    /// The sixels of `columns` of row `at` of `image`, which is `row`'s
    /// image or its inset's: one, or tiles side by side when they are wider
    /// than the terminal takes. The picture is flattened onto the row's
    /// background, the colour the cells show under it; without one the
    /// pixels that are mostly transparent are left undrawn.
    fn tiles(
        &mut self,
        row: &Row<'_>,
        (image, at, columns): (Identity, u16, Range<u16>),
    ) -> io::Result<Rc<Vec<Tile>>> {
        let background = row.background;
        let key = SliceKey {
            image,
            row: at,
            columns: (columns.start, columns.end),
            background,
        };
        if let Some(tiles) = self.slices.get(&key) {
            return Ok(tiles);
        }
        let options = Options {
            registers: usize::from(self.registers).max(2),
            background,
        };
        let prepared = self.prepared(row, image, options)?;
        let tiles = slice_row(&prepared, row.cell, at, &columns, self.max_width);
        let weight = tiles.iter().map(|tile| tile.bytes.len() + 16).sum();
        Ok(self.slices.put(key, tiles, weight))
    }

    /// The sixels of a row that a picture plays over, side by side: the
    /// still's cells left of the picture, the picture's frame, and the
    /// still's cells right of it. Only the middle ones change with the frame.
    fn inset_tiles(&mut self, row: &Row<'_>, inset: &Inset) -> io::Result<Vec<Tile>> {
        let columns = &row.columns;
        let over = inset.columns.start.max(columns.start)..inset.columns.end.min(columns.end);
        let mut tiles = Vec::new();
        if over.is_empty() {
            let still = (row.image, row.row, columns.clone());
            shift(&self.tiles(row, still)?, 0, &mut tiles);
            return Ok(tiles);
        }
        // The picture's cells, counted in the image of the inset.
        let frame = (
            inset.image,
            row.row - inset.rows.start,
            over.start - inset.columns.start..over.end - inset.columns.start,
        );
        let sides = [columns.start..over.start, over.end..columns.end];
        let [left, right] = sides.map(|side| (row.image, row.row, side));
        for (cells, start) in [
            (left, columns.start),
            (frame, over.start),
            (right, over.end),
        ] {
            if cells.2.is_empty() {
                continue;
            }
            shift(&self.tiles(row, cells)?, start - columns.start, &mut tiles);
        }
        Ok(tiles)
    }

    /// The picture of `image`, an image of `row`, ready for slicing with
    /// `options`, from the pixels the row offers when it is not kept.
    fn prepared(
        &mut self,
        row: &Row<'_>,
        image: Identity,
        options: Options,
    ) -> io::Result<Rc<Prepared>> {
        let key = (image, options.background);
        if let Some(prepared) = self.prepared.get(&key) {
            return Ok(prepared);
        }
        let pixels = row.pixels.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("no pixels for the sixel of image {}", image.value()),
            )
        })?;
        let prepared = Prepared::new(pixels(image)?.as_ref(), options);
        let weight = prepared.weight();
        Ok(self.prepared.put(key, prepared, weight))
    }

    /// The kept slices of each of `images`, as the keys that name them, for
    /// the images in the order given, each with its own: an image of which
    /// nothing is kept has none.
    fn keys_of(&self, images: &[Identity]) -> Vec<Vec<SliceKey>> {
        let mut by_image: HashMap<Identity, Vec<SliceKey>> = HashMap::new();
        for key in self.slices.keys() {
            by_image.entry(key.image).or_default().push(key.clone());
        }
        (images.iter())
            .filter_map(|image| by_image.get(image).cloned())
            .collect()
    }

    /// How many slices are kept.
    #[cfg(test)]
    pub(crate) fn kept(&self) -> usize {
        self.slices.len()
    }

    /// How many bytes of slices are pinned.
    #[cfg(test)]
    pub(crate) fn pinned(&self) -> usize {
        self.slices.pinned()
    }

    /// How many pictures were made ready for slicing, which only a row that
    /// is encoded here needs.
    #[cfg(test)]
    pub(crate) fn encoded_pictures(&self) -> usize {
        self.prepared.len()
    }
}

impl Adapter for Sixel {
    fn facts(&self) -> Facts {
        Facts {
            model: Model::Inline,
            frame_gap: None,
            signal: FrameSignal::CursorQuery,
            max_cells: None,
            max_pixels_across: Some(u32::from(self.max_width)),
            drawing: Drawing::Pixels,
            // A terminal that pads the picture to whole bands of six pixels
            // moves the cursor below the padded height: at most five pixels
            // more than a row, so two rows for a cell over five pixels high.
            rows_moved_by_picture: if self.pads_to_bands { 2 } else { 1 },
            draws_by_row: true,
            redraws_on_focus: true,
            stores_at_most: None,
            loses_on_resize: false,
            erase_keeps_pictures: self.erase_keeps_pictures,
        }
    }

    /// Blank cells in the style the terminal has now, with the row's links
    /// over them, and the sixels of the row drawn over the cells: a row
    /// that the inset covers has the picture's slice between the still's
    /// cells on either side, where there are any. Built to keep its tiles
    /// back, the adapter writes the cells alone and keeps the sixels for
    /// [`Adapter::take_kept`].
    fn write_row(&mut self, row: &Row<'_>, mut out: &mut dyn Write) -> io::Result<()> {
        let own;
        let inset;
        let tiles: &[Tile] = match row.inset.filter(|inset| inset.rows.contains(&row.row)) {
            Some(over) => {
                inset = self.inset_tiles(row, over)?;
                &inset
            }
            None => {
                own = self.tiles(row, (row.image, row.row, row.columns.clone()))?;
                &own
            }
        };
        let links = clip(row.links, &row.columns);
        let cells = row.columns.end.saturating_sub(row.columns.start);
        // Kept back, the tiles are the writer's to place, and the cells are
        // written blank as before.
        self.kept.clear();
        if self.keep_tiles {
            self.kept = tiles
                .iter()
                .filter(|tile| !tile.bytes.is_empty())
                .map(|tile| Kept {
                    offset: tile.offset,
                    bytes: tile.bytes.clone(),
                    // Text written over a sixel removes it.
                    away: Vec::new(),
                    shows: None,
                })
                .collect();
            return write_cells(&mut out, cells, &[], &links, row.last);
        }
        write_cells(&mut out, cells, tiles, &links, row.last)
    }

    fn take_kept(&mut self) -> Vec<Kept> {
        std::mem::take(&mut self.kept)
    }

    /// The caches keep within their budgets themselves, so a slice of an
    /// image the frame did not draw stays until a newer one needs its room.
    fn release_unused(&mut self) {}

    fn release_all(&mut self) {
        self.slices = Lru::new(self.slices_budget);
        self.prepared = Lru::new(PREPARED);
    }

    /// The slices a thread may make for the placement: the pins take half
    /// the cache's budget, and the placements of a picture share it.
    fn preparing(&self, plan: Plan) -> Option<Arc<dyn Prepare>> {
        let budget = self.slices_budget / 2 / plan.share.max(1);
        let preparer = Preparer::new(self.registers, self.max_width, plan, budget);
        Some(Arc::new(preparer))
    }

    fn adopt(&mut self, slices: Vec<Slices>, pinned: bool) {
        for frame in slices {
            let mut keys = Vec::with_capacity(frame.rows.len());
            for row in frame.rows {
                let key = SliceKey {
                    image: frame.image,
                    row: row.row,
                    columns: (row.columns.start, row.columns.end),
                    background: row.background,
                };
                keys.push(key.clone());
                if self.slices.get(&key).is_some() {
                    continue;
                }
                let tiles: Vec<Tile> = (row.pieces.into_iter())
                    .map(|piece| Tile {
                        offset: piece.offset,
                        bytes: piece.bytes,
                    })
                    .collect();
                let weight = tiles.iter().map(|tile| tile.bytes.len() + 16).sum();
                self.slices.put(key, tiles, weight);
            }
            if pinned {
                self.slices.pin_all(&keys);
            }
        }
    }

    fn pin(&mut self, images: &[Identity]) {
        for keys in self.keys_of(images) {
            self.slices.pin_all(&keys);
        }
    }

    fn unpin(&mut self, images: &[Identity]) {
        for keys in self.keys_of(images) {
            self.slices.unpin_all(&keys);
        }
    }
}

/// Adds `tiles` to `to`, each `by` cells further right.
fn shift(tiles: &[Tile], by: u16, to: &mut Vec<Tile>) {
    to.extend(tiles.iter().map(|tile| Tile {
        offset: tile.offset + by,
        bytes: tile.bytes.clone(),
    }));
}

/// `links` as links over the sixel of the image's columns `written`,
/// counted from the first of them: what is over other columns is left out
/// and a link that reaches past them ends at their edge. (kitty's adapter
/// clips the links over its placeholders the same way.)
fn clip<'a>(links: &'a [RowLink], written: &Range<u16>) -> Vec<Link<'a>> {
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

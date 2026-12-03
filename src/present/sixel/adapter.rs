//! Sixel behind the adapter contract, in the Inline model: each row of an
//! image is a sixel one cell high over blank cells, written each time it is
//! drawn.
//!
//! Nothing is held, so the adapter has no held part and answers nothing.
//! What it keeps between frames is kiri's own: the slices it encoded, by
//! image, row, columns and the colour under them, and the pictures they are
//! cut from, each in a cache of its own with a budget. A picture is asked of
//! the row only when it is not kept.
//!
//! Three of its facts are sixel's and not the Inline model's: a sixel drawn
//! on the last row of the screen scrolls it, the terminal shows each row of
//! sixels anew as soon as it is written, and xterm keeps only some of the
//! sixels it drew when it redraws its window.

use std::io::{self, Write};
use std::ops::Range;
use std::rc::Rc;

use crate::present::adapter::{Adapter, Drawing, Facts, FrameSignal, Identity, Model, Row};
use crate::present::sixel::{Link, Lru, Options, Prepared, Rgb, Tile, tiles, write_cells};
use crate::typeset::caps::{Playback, SixelGraphics};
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
    slices: Lru<SliceKey, Vec<Tile>>,
    /// Pictures ready for slicing, by image and the colour under them.
    prepared: Lru<(Identity, Option<Rgb>), Prepared>,
}

impl Sixel {
    /// The adapter for a terminal with `limits`, which has kept nothing.
    pub fn new(limits: &SixelGraphics) -> Self {
        Self {
            max_width: limits.max_width,
            registers: limits.registers,
            slices: Lru::new(SLICES),
            prepared: Lru::new(PREPARED),
        }
    }

    /// The sixels of `row`: one, or tiles side by side when the row is
    /// wider than the terminal takes. The picture is flattened onto the
    /// row's background, the colour the cells show under it; without one
    /// the pixels that are mostly transparent are left undrawn.
    fn tiles(&mut self, row: &Row<'_>) -> io::Result<Rc<Vec<Tile>>> {
        let (columns, background) = (&row.columns, row.background);
        let key = SliceKey {
            image: row.image,
            row: row.row,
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
        let prepared = self.prepared(row, options)?;
        let (width, height) = (u32::from(row.cell.0), u32::from(row.cell.1));
        let left = u32::from(columns.start) * width;
        let across = u32::from(columns.end.saturating_sub(columns.start)) * width;
        let top = u32::from(row.row) * height;
        let tiles: Vec<Tile> = tiles(across, width, u32::from(self.max_width))
            .into_iter()
            .map(|(x, w)| Tile {
                offset: (x / width) as u16,
                bytes: prepared.slice(left + x, top, w, height),
            })
            .collect();
        let weight = tiles.iter().map(|tile| tile.bytes.len() + 16).sum();
        Ok(self.slices.put(key, tiles, weight))
    }

    /// The picture of `row`'s image ready for slicing with `options`, from
    /// the pixels the row offers when it is not kept.
    fn prepared(&mut self, row: &Row<'_>, options: Options) -> io::Result<Rc<Prepared>> {
        let key = (row.image, options.background);
        if let Some(prepared) = self.prepared.get(&key) {
            return Ok(prepared);
        }
        let pixels = row.pixels.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("no pixels for the sixel of image {}", row.image.value()),
            )
        })?;
        let prepared = Prepared::new(pixels()?.as_ref(), options);
        let weight = prepared.weight();
        Ok(self.prepared.put(key, prepared, weight))
    }

    /// How many slices are kept.
    #[cfg(test)]
    pub(crate) fn kept(&self) -> usize {
        self.slices.len()
    }
}

impl Adapter for Sixel {
    fn facts(&self) -> Facts {
        Facts {
            model: Model::Inline,
            playback: Playback::None,
            frame_gap: None,
            signal: FrameSignal::Nothing,
            max_cells: None,
            max_pixels_across: Some(u32::from(self.max_width)),
            places: false,
            drawing: Drawing::Pixels,
            scrolls_on_last_row: true,
            draws_by_row: true,
            redraws_on_focus: true,
        }
    }

    /// Blank cells in the style the terminal has now, with the row's links
    /// over them, and the sixels of the row drawn over the cells.
    fn write_row(&mut self, row: &Row<'_>, mut out: &mut dyn Write) -> io::Result<()> {
        let tiles = self.tiles(row)?;
        let links = clip(row.links, &row.columns);
        let cells = row.columns.end.saturating_sub(row.columns.start);
        write_cells(&mut out, cells, &tiles, &links, row.last)
    }

    /// The caches keep within their budgets themselves, so a slice of an
    /// image the frame did not draw stays until a newer one needs its room.
    fn release_unused(&mut self) {}

    fn release_all(&mut self) {
        self.slices = Lru::new(SLICES);
        self.prepared = Lru::new(PREPARED);
    }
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

//! The hashes that name a reading-mode page's pixels to the terminal: the
//! inputs its parts share, the page's id made from them, and each part's own.
//!
//! The terminal keeps an image it holds under the same id, so a hash must
//! cover everything that changes the pixels it names. The page id
//! (`Parts::id`, `src/typeset/reading/engine.rs`) is made here from the
//! blocks, the pictures and the inputs the whole page shares; a part's hash
//! (`Named`) from those inputs and what the paint takes for the part's rows,
//! so that a part that looks the same on a page laid out again keeps it.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::ops::Range;

use crate::typeset::images::Images;
use crate::typeset::reading::Fonts;
use crate::typeset::reading::engine::{PART_ROWS, Parts, Reading};
use crate::typeset::reading::page::{Open, Page, Wide};
use crate::typeset::reading::pen::Setting;

/// What every part of a page is drawn with, besides its blocks and
/// pictures: the fonts by their fingerprint, once the text was laid out in
/// them (a page without text does not scan the fonts), the look (every
/// colour, and the font size), the sizes, whether wide blocks wrap or
/// scroll, whether headings snap to rows, the code theme (its tokens'
/// colours can differ where the block's do not), the margin the page goes
/// on with, and the stretches of code blocks it holds the end or the start
/// of.
pub(super) struct Shared<'a> {
    pub(super) fonts: &'a Fonts,
    /// The look, as its debug text: it has floats, which do not hash.
    pub(super) look: String,
    /// The width of the text, the pixels of a cell and the columns.
    pub(super) sizes: (f32, (u16, u16), u16),
    pub(super) wide: Wide,
    pub(super) snap: bool,
    pub(super) theme: &'a Option<String>,
    pub(super) margin: Option<f32>,
    /// What the page goes on from and what the page after it goes on with.
    pub(super) open: [Option<&'a Open>; 2],
}

impl<'a> Shared<'a> {
    /// What the pages of `setting` laid out for `reading` share, for the
    /// page that goes on with `open`.
    pub(super) fn of(reading: &'a Reading, setting: &'a Setting, open: Option<&'a Open>) -> Self {
        Shared {
            fonts: &reading.fonts,
            look: format!("{:?}", setting.look),
            sizes: (setting.area.text, setting.cell, setting.columns),
            wide: reading.wide,
            snap: reading.snap,
            theme: &setting.inputs.code.theme,
            margin: setting.margin,
            open: [setting.open.as_ref(), open],
        }
    }

    /// The fonts, the look and the sizes.
    fn hash_look(&self, hasher: &mut impl Hasher) {
        (self.fonts.loaded().then(|| self.fonts.fingerprint())).hash(hasher);
        self.look.hash(hasher);
        let (text, cell, columns) = self.sizes;
        (
            text.to_bits(),
            cell,
            columns,
            self.wide,
            self.snap,
            self.theme,
        )
            .hash(hasher);
    }

    /// The margin and the stretches. A stretch of a code block is its text,
    /// what is before it, which its colours come from, and how wide the
    /// block is, which its box has from. A page may hold the end of one
    /// block and the start of another, and then covers both.
    fn hash_flow(&self, hasher: &mut impl Hasher) {
        self.margin.map(f32::to_bits).hash(hasher);
        for open in self.open.into_iter().flatten() {
            (open.before, open.natural.to_bits()).hash(hasher);
        }
    }
}

/// The id of `page`, which shows `blocks` and is drawn with `shared`: the
/// blocks, the inputs it shares, and the pictures, by their pixels, or by
/// the room they take while they load. An input to the pixels that is not
/// here yet goes in here too.
pub(super) fn page_id(blocks: &[impl Hash], shared: &Shared<'_>, page: &Page) -> u64 {
    let mut hasher = DefaultHasher::new();
    blocks.hash(&mut hasher);
    shared.hash_look(&mut hasher);
    let ids: Vec<u64> = page.pictures.iter().map(|picture| picture.id).collect();
    ids.hash(&mut hasher);
    for loading in page.loading.iter().filter(|loading| loading.loading) {
        let (rows, x, width) = (&loading.rows, loading.x, loading.width);
        let room = [rows.start, rows.end, x, width].map(f32::to_bits);
        (&loading.key, room).hash(&mut hasher);
    }
    shared.hash_flow(&mut hasher);
    hasher.finish()
}

/// The hashes of the parts of a page and of the slices of its bands, each
/// of what the paint takes for its rows: the inputs the page shares, each
/// block that reaches the rows, with its place from their top and the
/// places of the blocks inside it (a block's place depends on the blocks
/// above it), each picture that reaches them, by its place and its name,
/// and by its key and the room it takes while it loads; and for a part, the
/// columns it is drawn at, the colours of a search's marks and the animated
/// pictures in it. A block reaches the rows as the paint reaches its items,
/// with their glyphs' reach, and more: a hash that covers too much costs a
/// part sent again, one that covers too little shows stale pixels. What an
/// animation shows now is the encoder's, beside the hash.
pub(super) struct Named {
    parts: Vec<u64>,
    bands: Vec<Vec<u64>>,
}

impl Named {
    /// The hashes of the parts and band slices of `parts`, which shows
    /// `blocks` and is drawn with `shared`, its animations from `images`.
    pub(super) fn of(
        parts: &Parts,
        blocks: &[impl Hash],
        shared: &Shared<'_>,
        images: &Images,
    ) -> Self {
        let cell = f32::from(parts.cell.1);
        let rows = |part: u32| {
            let first = part * u32::from(PART_ROWS);
            let count = (u32::from(parts.rows) - first).min(u32::from(PART_ROWS));
            first as f32 * cell..(first + count) as f32 * cell
        };
        let animated = parts.animated(images);
        // A block reaches many parts: each is hashed once.
        let blocks: Vec<u64> = (blocks.iter())
            .map(|block| {
                let mut hasher = DefaultHasher::new();
                block.hash(&mut hasher);
                hasher.finish()
            })
            .collect();
        let count = u32::from(parts.rows).div_ceil(u32::from(PART_ROWS));
        let parts_named = (0..count)
            .map(|part| {
                let mut hasher = drawn(&blocks, shared, &parts.page, rows(part));
                let here = parts.in_part(part, &animated);
                let here: Vec<_> = (here.iter())
                    .map(|(pic, top)| (&pic.key, top.to_bits(), pic.x.to_bits()))
                    .collect();
                (parts.columns_of(part), parts.marks, here).hash(&mut hasher);
                hasher.finish()
            })
            .collect();
        let step = f32::from(PART_ROWS) * cell;
        let bands = (parts.page.bands.iter())
            .map(|band| {
                let slices = (band.height / step).ceil().max(1.0) as u32;
                (0..slices)
                    .map(|slice| {
                        let from = band.top + slice as f32 * step;
                        let to = (from + step).min(band.top + band.height);
                        let mut hasher = drawn(&blocks, shared, &parts.page, from..to);
                        let geometry = [band.x, band.width, band.visible, band.height];
                        (geometry.map(f32::to_bits), band.continues).hash(&mut hasher);
                        hasher.finish()
                    })
                    .collect()
            })
            .collect();
        Named {
            parts: parts_named,
            bands,
        }
    }

    /// The hash of part `part`.
    pub(super) fn part(&self, part: u32) -> u64 {
        self.parts.get(part as usize).copied().unwrap_or_default()
    }

    /// The hash of slice `slice` of band `band`.
    pub(super) fn band(&self, band: u32, slice: u32) -> u64 {
        (self.bands.get(band as usize))
            .and_then(|slices| slices.get(slice as usize))
            .copied()
            .unwrap_or_default()
    }
}

/// A hasher that has taken what `page`, which shows the blocks of the
/// hashes `blocks` and is drawn with `shared`, draws over the pixel rows
/// `rows` from its top: the blocks and the pictures that reach them, as
/// `Named` says.
fn drawn(blocks: &[u64], shared: &Shared<'_>, page: &Page, rows: Range<f32>) -> DefaultHasher {
    let mut hasher = DefaultHasher::new();
    shared.hash_look(&mut hasher);
    shared.hash_flow(&mut hasher);
    // Glyphs reach a font size past their line, and the paint takes an item
    // that touches the rows: twice that, to be safe.
    let reach = 2.0 * page.look().size;
    let reaches = |covered: &Range<f32>| {
        !(covered.end + reach < rows.start || covered.start - reach > rows.end)
    };
    let from = |covered: &Range<f32>| [covered.start - rows.start, covered.end - rows.start];
    let at = |covered: &Range<f32>| from(covered).map(f32::to_bits);
    (rows.end - rows.start).to_bits().hash(&mut hasher);
    for (block, placed) in blocks.iter().zip(&page.blocks) {
        if !reaches(&placed.rows) {
            continue;
        }
        block.hash(&mut hasher);
        at(&placed.rows).hash(&mut hasher);
        for (path, inner) in &placed.inner {
            (path, at(inner)).hash(&mut hasher);
        }
    }
    for picture in page
        .pictures
        .iter()
        .filter(|picture| reaches(&picture.rows))
    {
        (at(&picture.rows), picture.name).hash(&mut hasher);
    }
    for loading in page.loading.iter().filter(|loading| reaches(&loading.rows)) {
        let room = [loading.x, loading.width].map(f32::to_bits);
        (&loading.key, at(&loading.rows), room, loading.loading).hash(&mut hasher);
    }
    hasher
}

#[cfg(test)]
mod tests;

//! The hashes that name a reading-mode page's pixels to the terminal: the
//! inputs every part of a page shares, and the page's id made from them.
//!
//! The terminal keeps an image it holds under the same id, so a hash must
//! cover everything that changes the pixels it names. The page id
//! (`Parts::id`, `src/typeset/reading/engine.rs`) is made here from the
//! blocks, the pictures and the inputs the whole page shares.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use crate::typeset::reading::Fonts;
use crate::typeset::reading::page::{Open, Page, Wide};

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

impl Shared<'_> {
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

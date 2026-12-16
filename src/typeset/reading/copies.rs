//! Images scaled to the size a layout shows them at, kept between layouts,
//! so that a layout does not scale every picture again. Reading mode holds
//! the cache and the pages of a layout take their pictures from it.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use image::RgbaImage;

use crate::typeset::images::ImageKey;
use crate::typeset::reading::pixels::Pixels;

/// Images scaled to the size a layout shows them at, kept from one layout
/// to the next so that a layout does not scale every picture again. Only
/// what the last layout used stays, and while a layout goes on, only what
/// the pages it holds laid out use: a page let go lets its pictures go.
#[derive(Debug, Default)]
pub struct PictureCache {
    entries: HashMap<PictureKey, (Rc<Pixels>, u64)>,
    /// What the page being laid out has used, until it is said where it is.
    pending: HashSet<PictureKey>,
    /// What each page laid out has used, by the page's first row.
    pages: HashMap<usize, HashSet<PictureKey>>,
    /// How many pages use a picture.
    users: HashMap<PictureKey, usize>,
    /// How many pictures were scaled, not taken from here.
    scaled: usize,
}

/// An image, by its key, what its pixels are and the size it is scaled to.
type PictureKey = (ImageKey, u64, (u32, u32));

impl PictureCache {
    /// The pictures held, and how many were ever scaled.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[cfg(test)]
    pub fn scaled(&self) -> usize {
        self.scaled
    }

    /// Begins a layout: no page is laid out yet. What the last layout held
    /// stays until this one ends. The records are the cache's, not a layout's.
    pub fn begin(&mut self) {
        self.pending.clear();
        self.pages.clear();
        self.users.clear();
    }

    /// Ends a layout: what its pages did not use is let go.
    pub fn finish(&mut self) {
        let (users, pending) = (&self.users, &self.pending);
        self.entries
            .retain(|key, _| users.contains_key(key) || pending.contains(key));
        self.pending.clear();
    }

    /// Says that the page whose first row is `first` is laid out, with the
    /// pictures used since the last page. A page laid out again replaces
    /// what it used before.
    pub fn page_laid(&mut self, first: usize) {
        let used = std::mem::take(&mut self.pending);
        self.forget(first);
        for key in &used {
            *self.users.entry(key.clone()).or_default() += 1;
        }
        self.pages.insert(first, used);
    }

    /// Lets go of the page whose first row is `first`: its pictures that no
    /// other page uses are let go of.
    pub fn page_gone(&mut self, first: usize) {
        for key in self.forget(first) {
            self.entries.remove(&key);
        }
    }

    /// Takes the page `first` from the pages, and gives the pictures that no
    /// other page uses.
    fn forget(&mut self, first: usize) -> Vec<PictureKey> {
        let Some(used) = self.pages.remove(&first) else {
            return Vec::new();
        };
        let mut unused = Vec::new();
        for key in used {
            if let Some(count) = self.users.get_mut(&key) {
                *count -= 1;
                if *count == 0 {
                    self.users.remove(&key);
                    unused.push(key);
                }
            }
        }
        unused
    }

    /// The picture under `key`, scaled by `scale` when it is not held.
    pub(super) fn get(
        &mut self,
        key: PictureKey,
        scale: impl FnOnce() -> RgbaImage,
    ) -> (Rc<Pixels>, u64) {
        self.pending.insert(key.clone());
        if let Some((pixels, id)) = self.entries.get(&key) {
            return (Rc::clone(pixels), *id);
        }
        self.scaled += 1;
        let (pixels, id) = Pixels::with_id(scale());
        let pixels = Rc::new(pixels);
        self.entries.insert(key, (Rc::clone(&pixels), id));
        (pixels, id)
    }
}

#[cfg(test)]
mod tests;

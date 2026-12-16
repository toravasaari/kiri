//! Images scaled to the size a layout shows them at, kept between layouts,
//! so that a layout does not scale every picture again. Reading mode holds
//! the cache and the pages of a layout take their pictures from it.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

use image::RgbaImage;

use crate::typeset::images::ImageKey;
use crate::typeset::images::decode::pixel_bytes;
use crate::typeset::reading::page::Wide;
use crate::typeset::reading::pixels::Pixels;

/// What sizes the pictures of a layout: the cell, the zoom, the width of the
/// window and what becomes of wide blocks. A layout with another scale
/// shows its pictures at other sizes, so copies made for one are of no use
/// to the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Scale {
    pub cell: (u16, u16),
    pub zoom: u16,
    pub width: u16,
    pub wide: Wide,
}

/// An image, by its key, what its pixels are and the size it is scaled to.
pub type PictureKey = (ImageKey, u64, (u32, u32));

/// A copy: its pixels, their id, and the scale of the layout that made or
/// last found it.
#[derive(Debug)]
struct Entry {
    pixels: Rc<Pixels>,
    id: u64,
    scale: Scale,
}

impl Entry {
    /// Whether some layout holds the copy.
    ///
    /// The count is what tells: the pages of the encoder and the lines of
    /// the pager hold the pixels as long as they are shown or kept, so a
    /// copy is spare once the last of them goes. What the count cannot tell
    /// is which sheet holds a copy, so no rule can prefer the copies of one
    /// sheet over those of another, or say why a copy is held. When that is
    /// needed, a record per sheet, kept in step with the pager's layouts,
    /// is the way to go.
    fn in_use(&self) -> bool {
        Rc::strong_count(&self.pixels) > 1
    }
}

/// One copy as the budget weighs it: its key, its bytes, and whether a
/// layout holds it, whether it is the hole of an animation, whether a copy
/// of its image was looked for and not found since its document was last
/// laid out, and whether it is of the scale before the layout's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Weight {
    pub key: PictureKey,
    pub bytes: u64,
    pub in_use: bool,
    pub hole: bool,
    pub missed: bool,
    pub earlier: bool,
}

/// Images scaled to the size a layout shows them at, kept from one layout
/// to the next so that a layout does not scale every picture again. A copy
/// a layout holds is in use; the others are spare and stay, until the
/// budget lets them go, a new size or print of their picture replaces
/// them, or a layout of a scale two before this one begins.
#[derive(Debug, Default)]
pub struct PictureCache {
    entries: HashMap<PictureKey, Entry>,
    /// The scale of the layout that is going on, or went on last.
    scale: Scale,
    /// The scale of the layout before the one of `scale`, whose spares stay.
    before: Option<Scale>,
    /// The copies a lookup looked for and did not find since their
    /// documents were last laid out, until a scaling makes the copy or one
    /// of another print of its image. A layout of other documents keeps
    /// them, so that a box a kept layout shows is told as missed until its
    /// picture is read.
    missed: HashSet<PictureKey>,
    /// How many pictures were scaled, not taken from here.
    scaled: usize,
    /// How many layouts began.
    #[cfg(test)]
    begun: usize,
}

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

    #[cfg(test)]
    pub fn begun(&self) -> usize {
        self.begun
    }

    /// Begins a layout of `scale` of the documents numbered `documents`.
    /// Spare copies of the scale before this one and of this one stay; the
    /// older ones go. Nothing of those documents is missed yet.
    pub fn begin(&mut self, scale: Scale, documents: Range<usize>) {
        #[cfg(test)]
        {
            self.begun += 1;
        }
        if scale != self.scale {
            self.before = Some(self.scale);
            self.scale = scale;
        }
        let (now, before) = (self.scale, self.before);
        self.entries
            .retain(|_, entry| entry.in_use() || entry.scale == now || Some(entry.scale) == before);
        (self.missed).retain(|key| !documents.contains(&key.0.document()));
    }

    /// The picture under `key`, scaled by `scale` when it is not held. A
    /// scaling lets go of the spare copies of the same picture at other
    /// sizes or prints, and clears the miss of that copy and those of other
    /// prints of the picture; a miss of another size of the same print
    /// stays, as a layout may show the picture at two sizes.
    pub(super) fn get(
        &mut self,
        key: PictureKey,
        scale: impl FnOnce() -> RgbaImage,
    ) -> (Rc<Pixels>, u64) {
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.scale = self.scale;
            return (Rc::clone(&entry.pixels), entry.id);
        }
        self.scaled += 1;
        (self.missed).retain(|other| other.0 != key.0 || (other.1 == key.1 && other.2 != key.2));
        self.entries
            .retain(|other, entry| other.0 != key.0 || entry.in_use());
        let (pixels, id) = Pixels::with_id(scale());
        let pixels = Rc::new(pixels);
        let scale = self.scale;
        let entry = Entry {
            pixels: Rc::clone(&pixels),
            id,
            scale,
        };
        self.entries.insert(key, entry);
        (pixels, id)
    }

    /// The copy under `key`, if there is one and it is not a hole, without
    /// scaling. When there is none, `key` is noted as missed.
    pub(super) fn find(&mut self, key: &PictureKey) -> Option<(Rc<Pixels>, u64)> {
        match self.entries.get_mut(key) {
            Some(entry) if entry.pixels.hole().is_none() => {
                entry.scale = self.scale;
                Some((Rc::clone(&entry.pixels), entry.id))
            }
            _ => {
                self.missed.insert(key.clone());
                None
            }
        }
    }

    /// Lets go of the copy under `key`, unless a layout holds it. Whether
    /// it went.
    pub fn let_go(&mut self, key: &PictureKey) -> bool {
        if self.entries.get(key).is_some_and(Entry::in_use) {
            return false;
        }
        self.entries.remove(key).is_some()
    }

    /// Lets go of the spare copies of the images of `document`.
    pub fn forget(&mut self, document: usize) {
        self.entries
            .retain(|key, entry| key.0.document() != document || entry.in_use());
        self.missed.retain(|key| key.0.document() != document);
    }

    /// Every copy with what the budget weighs it by.
    pub fn weights(&self) -> Vec<Weight> {
        let missed: HashSet<&ImageKey> = self.missed.iter().map(|key| &key.0).collect();
        (self.entries.iter())
            .map(|(key, entry)| Weight {
                key: key.clone(),
                bytes: pixel_bytes(entry.pixels.dimensions()),
                in_use: entry.in_use(),
                hole: entry.pixels.hole().is_some(),
                missed: missed.contains(&key.0),
                earlier: entry.scale != self.scale,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;

//! The store of loaded images that layout reads: every image of a document by
//! its key, loaded or not, with what stands in for the ones still loading.
//!
//! The store is `Images`, and `Placeholder` is what stands in for an image that
//! is loading. It also keeps the notes that the layout leaves, such as an
//! animation kept on its first frame (`note_still`, `notes`): each layout
//! replaces them, the pager shows them with its warnings, `late_warnings` tells
//! them when the pager quits, and the print frontend tells them after a file.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::typeset::diagnostic::{Code, Diagnostic};
use crate::typeset::images::decode::{Measured, Source, opaque_rows};
use crate::typeset::images::error::ImageError;
use crate::typeset::images::key::ImageKey;
use crate::typeset::images::page_links::PageLink;
use crate::typeset::images::size::Unit;
use crate::typeset::images::store::links::KeptLinks;
use crate::typeset::images::svg::Svg;
use crate::typeset::images::warnings;

mod links;

#[cfg(test)]
thread_local! {
    /// How many entries [`Images::iter`] yielded on this thread, by which a
    /// test tells how many pictures the walks of the store looked at.
    pub(crate) static LOOKED: crate::testing::Counter = const { crate::testing::Counter::new() };
}

/// Every image of a document by its key, loaded or not.
#[derive(Debug, Default)]
pub struct Images {
    pub(crate) by_key: HashMap<ImageKey, Result<Source, ImageError>>,
    /// The keys in the order they were first inserted, the document's order.
    order: Vec<ImageKey>,
    /// The images of the document before a reload in the background that
    /// the new one no longer shows, or that are loading anew, until they
    /// are taken: what was there while the new ones load.
    pub(crate) replaced: HashMap<ImageKey, Source>,
    /// The images loading in the background, each with what stands in
    /// for it meanwhile.
    loading: HashMap<ImageKey, Placeholder>,
    /// The images whose outcome came from loading in the background, which
    /// nothing has told about yet.
    pub(crate) late: HashSet<ImageKey>,
    /// The natural size of image files that are not decoded, which the
    /// layout sizes them by, until the image itself is inserted.
    extents: HashMap<ImageKey, ((u32, u32), Unit)>,
    /// The links of the pages of PDFs that have been drawn, by document and
    /// page number, not by picture: they stay when a picture is let go of or
    /// removed, and at other widths, until their document is forgotten or
    /// read again, or past their limit while no picture of the page is held.
    links: KeptLinks,
    /// The keys whose pixels were let go of by [`Images::evict`], or that
    /// were only measured by [`Images::sized`] and never held any, each with
    /// the bytes it held or will hold; their natural size is in `extents`.
    evicted: HashMap<ImageKey, u64>,
    /// The keys of the images the documents show, in their order, as a
    /// load in the background last found them.
    pub(crate) shown: Vec<ImageKey>,
    /// What each loaded image is, by a hash of it, kept for an image whose
    /// pixels were let go of ([`Images::evict`]).
    prints: std::cell::RefCell<HashMap<ImageKey, u64>>,
    /// The opaque rows of each loaded image, as fractions of its height,
    /// found when asked for.
    opaques: std::cell::RefCell<HashMap<ImageKey, Range<f64>>>,
    /// What the last layout said of an image that it left on its first
    /// frame, once for each image and size shown at, as warnings; with
    /// whether the layout under way has said it again.
    notes: std::cell::RefCell<Vec<(Note, bool)>>,
    /// The alt text each image was shown with, first come first kept, as
    /// the layouts say it.
    alts: std::cell::RefCell<HashMap<ImageKey, String>>,
    /// The use clock: the frames drawn so far, and the last of them that
    /// showed each picture ([`Images::touch`]).
    used: std::cell::RefCell<(u64, HashMap<ImageKey, u64>)>,
}

/// A note of the layout: the image and the size it is shown at, and what it
/// says.
type Note = ((ImageKey, (u32, u32)), String);

/// The opaque rows of `image` as fractions of its height.
fn fractions(image: &image::RgbaImage) -> Range<f64> {
    let height = f64::from(image.height().max(1));
    match opaque_rows(image) {
        Some(rows) => f64::from(rows.start) / height..f64::from(rows.end) / height,
        None => 0.0..1.0,
    }
}

/// The most columns and rows of pixels an SVG is drawn in to find its opaque
/// rows. The rows are found as fractions, so a larger drawing, which could
/// take gigabytes for an image shown a line high, would only make them finer.
const MEASURING_SIZE: (u32, u32) = (4096, 1024);

/// The size `svg` is drawn at to find its opaque rows: its natural size, as
/// far as [`MEASURING_SIZE`]. A longer side is squeezed on its own, so that a
/// long formula keeps its rows.
fn measuring_size(svg: &Svg) -> (u32, u32) {
    let ((width, height), (wide, high)) = (svg.size, MEASURING_SIZE);

    (width.clamp(1, wide), height.clamp(1, high))
}

/// What a block shows in place of its image while the image loads.
#[derive(Debug, Clone)]
pub enum Placeholder {
    /// The image the block showed before, which stands in for it: dimmed
    /// when it is an image or a diagram that changed, and plain, scaled to the
    /// new box, for a page of a PDF at a new width ([`ImageKey::Page`]).
    Old(Source),
    /// Nothing that tells a size: the block shows as it does without its
    /// image.
    Unsized,
    /// A box of this many rows, only to measure how tall the documents are
    /// before their images come; never drawn.
    Rows(u16),
}

impl Images {
    pub fn new() -> Self {
        Self::default()
    }

    /// Notes that the image `key` is shown with the alt text `alt`, which
    /// names it where it is told of, such as in the status line. The first
    /// text kept for an image stays; an empty one is not kept.
    pub fn note_alt(&self, key: &ImageKey, alt: &str) {
        let alt = alt.trim();
        if alt.is_empty() {
            return;
        }
        (self.alts.borrow_mut())
            .entry(key.clone())
            .or_insert_with(|| alt.to_owned());
    }

    /// The alt text the image `key` was shown with, if it had one.
    pub fn alt(&self, key: &ImageKey) -> Option<String> {
        self.alts.borrow().get(key).cloned()
    }

    /// Records the outcome of loading `key`, replacing an earlier one,
    /// and what stood in for it while it loaded.
    pub fn insert(&mut self, key: impl Into<ImageKey>, image: Result<Source, ImageError>) {
        let key = key.into();
        self.extents.remove(&key);
        // An evicted key is in `order` still.
        let evicted = self.evicted.remove(&key).is_some();
        self.loading.remove(&key);
        self.late.remove(&key);
        if !evicted && !self.by_key.contains_key(&key) {
            self.order.push(key.clone());
        }
        // A hash of the new image is made when it is asked for.
        self.notes.get_mut().retain(|((at, _), _)| at.0 != key);
        self.forget_derived(&key);
        self.by_key.insert(key, image);
    }

    /// The natural size and its unit that [`Self::sized`] noted for `key`.
    pub fn extent(&self, key: &ImageKey) -> Option<((u32, u32), Unit)> {
        self.extents.get(key).copied()
    }

    /// Notes that the layout under way left the animation `key`, shown
    /// `size` pixels large, on its first frame, for the reason `text`; once
    /// for each image and size, whatever number of pages say it.
    pub fn note_still(&self, key: &ImageKey, size: (u32, u32), text: String) {
        let mut notes = self.notes.borrow_mut();
        match notes
            .iter_mut()
            .find(|(((k, s), _), _)| k == key && *s == size)
        {
            // The first page of a layout to say it gives the text: a note of an
            // earlier layout has the reason of that layout.
            Some((note, said)) => {
                if !*said {
                    note.1 = text;
                }
                *said = true;
            }
            None => notes.push((((key.clone(), size), text), true)),
        }
    }

    /// Ends a layout of the documents numbered `documents`: the notes of
    /// those are the ones it said, and those of the layouts before that it
    /// did not say again are taken back. The notes of other documents,
    /// which belong to the layouts of other views or to files of the same
    /// layout that are laid out apart, stay, and so does what a layout of
    /// them that goes on has said so far.
    pub fn end_notes(&self, documents: Range<usize>) {
        let mut notes = self.notes.borrow_mut();
        notes.retain(|(((key, _), _), said)| *said || !documents.contains(&key.document()));
        for (((key, _), _), said) in notes.iter_mut() {
            *said &= !documents.contains(&key.document());
        }
    }

    /// The notes of the last layout, as warnings, with the number of the
    /// document of each image.
    pub fn notes(&self) -> Vec<(usize, Diagnostic)> {
        self.notes_in(0..usize::MAX)
    }

    /// The notes of the documents numbered `documents`, as [`Images::notes`].
    pub fn notes_in(&self, documents: Range<usize>) -> Vec<(usize, Diagnostic)> {
        (self.notes.borrow().iter())
            .filter(|(((key, _), _), _)| documents.contains(&key.document()))
            .map(|(((key, _), text), _)| {
                let note = Diagnostic::new(Code::Image, text.clone()).about(key.to_string());
                (key.document(), note)
            })
            .collect()
    }

    /// A hash of the image loaded under `key`, which another image under
    /// the same key does not have; for an image whose pixels were let go
    /// of, the hash they had if it was made before. `None` when none loaded.
    pub fn print(&self, key: &ImageKey) -> Option<u64> {
        if let Some(print) = self.prints.borrow().get(key) {
            return Some(*print);
        }
        let print = self.by_key.get(key)?.as_ref().ok()?.fingerprint();
        self.prints.borrow_mut().insert(key.clone(), print);
        Some(print)
    }

    /// Takes the outcome for `key` out, as for an image shown on its own;
    /// `None` when it was never loaded.
    pub fn remove(&mut self, key: &ImageKey) -> Option<Result<Source, ImageError>> {
        let outcome = self.forget_key(key);
        self.order.retain(|loaded| loaded != key);
        outcome
    }

    /// [`Images::remove`] for each of `keys`, with the document's order
    /// walked once for all of them instead of once for each.
    pub fn remove_all(&mut self, keys: &HashSet<ImageKey>) {
        for key in keys {
            self.forget_key(key);
        }
        self.order.retain(|loaded| !keys.contains(loaded));
    }

    /// Lets go of what [`Images::remove`] lets go of, except the order.
    fn forget_key(&mut self, key: &ImageKey) -> Option<Result<Source, ImageError>> {
        self.evicted.remove(key);
        self.late.remove(key);
        self.forget_derived(key);
        self.by_key.remove(key)
    }

    /// Lets go of what the layout derived from the pixels under `key`: their
    /// hash and their opaque rows.
    fn forget_derived(&mut self, key: &ImageKey) {
        self.prints.get_mut().remove(key);
        self.opaques.get_mut().remove(key);
    }

    /// Lets go of the pixels of the image under `key`, to hold fewer bytes,
    /// and notes that it did, with the bytes it held, which it returns;
    /// `None` when there are no pixels under `key`, because it never came,
    /// failed, is evicted already or was only measured.
    ///
    /// What stays is what lays the picture out and tells it again: its
    /// natural size and unit (the extent, as for an image file not decoded
    /// yet), its place in the document's order, its `late` mark, and its
    /// print, if a layout asked for it ([`Images::print`]). The print names
    /// the copies reading mode scaled of the pixels, which lay the picture
    /// out again without them; [`Images::insert`] of other pixels drops it.
    /// The `late` mark means that nobody was told of the outcome yet, and
    /// only a failure is told, so it is moot for a picture that came and is
    /// read again: [`Images::insert`] clears it, as it clears the note of
    /// the eviction and the extent. [`Images::remove`] would drop the order
    /// and the mark, and a picture put back would then come last in the
    /// order.
    pub fn evict(&mut self, key: &ImageKey) -> Option<u64> {
        let source = self.by_key.get(key)?.as_ref().ok()?;
        let (bytes, extent) = (source.bytes(), (source.size(), source.unit()));
        self.by_key.remove(key);
        // The opaque rows go: only the cell layout reads them, and it reads
        // the picture again first.
        self.opaques.get_mut().remove(key);
        self.note_without_pixels(key, extent, bytes);
        Some(bytes)
    }

    /// Notes that an image that has no outcome of its own holds no pixels
    /// now, but is `bytes` of them once it has: its natural size and unit
    /// are its extent, which lays it out as a box of its rows, and the
    /// bytes are those the budget counts when it is read. It is
    /// [`Images::evict`]'s state, reached by a measure instead of a decode.
    fn note_without_pixels(&mut self, key: &ImageKey, extent: ((u32, u32), Unit), bytes: u64) {
        self.extents.insert(key.clone(), extent);
        self.evicted.insert(key.clone(), bytes);
    }

    /// Notes that the image `key`, which was never read, measures `measured`
    /// without its pixels: it is then as an image whose pixels were let go of
    /// ([`Images::is_evicted`]), with a box of its size and the bytes it
    /// will take, and the pager reads it when it is wanted near the view.
    ///
    /// It keeps what [`Images::insert`] does for a key that is new: the key
    /// is put in the document's order, which an evicted key is in already,
    /// and the placeholder that stood in for it while its size was not known
    /// is taken away. It sets no `late` mark: nothing is told of a size, and
    /// a failure is not one. It does nothing for a key that has an outcome
    /// already, which is not made less by a size.
    pub fn sized(&mut self, key: ImageKey, measured: Measured) {
        if self.by_key.contains_key(&key) {
            return;
        }
        if !self.evicted.contains_key(&key) {
            self.order.push(key.clone());
        }
        self.loading.remove(&key);
        // The print of the pixels let go of comes only with their note, as a
        // reload carries it for a file that did not change; a measure of the
        // file has none, and a print kept from before may be of other pixels.
        match measured.print {
            Some(print) => self.prints.get_mut().insert(key.clone(), print),
            None => self.prints.get_mut().remove(&key),
        };
        let extent = (measured.size, measured.unit);
        self.note_without_pixels(&key, extent, measured.bytes);
    }

    /// The notes of the keys of the documents `numbers` that hold no pixels
    /// ([`Images::is_evicted`]), each with the print of the pixels let go
    /// of, if it was made: what [`Images::sized`] takes to note them again,
    /// as a reload that carries them over does.
    pub fn size_notes(&self, numbers: &[usize]) -> HashMap<ImageKey, Measured> {
        (self.evicted.iter())
            .filter(|(key, _)| numbers.contains(&key.document()))
            .filter_map(|(key, bytes)| {
                let (size, unit) = self.extents.get(key).copied()?;
                Some((
                    key.clone(),
                    Measured {
                        size,
                        unit,
                        bytes: *bytes,
                        print: self.prints.borrow().get(key).copied(),
                    },
                ))
            })
            .collect()
    }

    /// Whether `key` holds no pixels and has a note of its size: they were
    /// let go of and have not come again, or it was only measured
    /// ([`Images::sized`]) and has never come.
    pub fn is_evicted(&self, key: &ImageKey) -> bool {
        self.evicted.contains_key(key)
    }

    /// The natural size of the picture `key` if it is evicted (let go of or
    /// only measured), which a box stands in for it by.
    pub fn evicted_size(&self, key: &ImageKey) -> Option<(u32, u32)> {
        let (natural, _) = self.extent(key)?;
        self.is_evicted(key).then_some(natural)
    }

    /// The bytes the pixels of `key` held before [`Images::evict`] let go of
    /// them, or those its measure says it will take ([`Images::sized`]).
    pub fn evicted_bytes(&self, key: &ImageKey) -> Option<u64> {
        self.evicted.get(key).copied()
    }

    /// Whether any image is without pixels but noted: let go of and not come
    /// again, or only measured.
    pub fn has_evicted(&self) -> bool {
        !self.evicted.is_empty()
    }

    /// The bytes of the pixels held, of every image loaded
    /// ([`Source::bytes`]).
    pub fn held_bytes(&self) -> u64 {
        (self.by_key.values())
            .filter_map(|image| image.as_ref().ok())
            .map(Source::bytes)
            .sum()
    }

    /// The bytes the picture `key` takes when it is held: its pixels, or
    /// those it had before they were let go of, or those its measure says
    /// it will take; none for one that has not come.
    pub fn bytes_of(&self, key: &ImageKey) -> u64 {
        match self.get(key) {
            Some(Ok(source)) => source.bytes(),
            _ => self.evicted_bytes(key).unwrap_or(0),
        }
    }

    /// Notes that a frame was drawn that shows the pictures `keys`: the use
    /// clock moves on by one, and each of them was last shown now. It takes
    /// `&self`, as the writer of the frame holds the store.
    pub fn touch<'k>(&self, keys: impl IntoIterator<Item = &'k ImageKey>) {
        let (clock, used) = &mut *self.used.borrow_mut();
        *clock += 1;
        for key in keys {
            used.insert(key.clone(), *clock);
        }
    }

    /// The frame that last showed the picture `key`, by the use clock: a
    /// smaller number is longer ago, and 0 is never.
    pub fn used(&self, key: &ImageKey) -> u64 {
        self.used.borrow().1.get(key).copied().unwrap_or(0)
    }

    /// The rows of the image under `key` that are not transparent (alpha
    /// above 8), as fractions of its height: `0.0..1.0` for an image that
    /// is wholly transparent. `None` when the key holds no image. An SVG
    /// is drawn to find them, at its natural size when that is not large
    /// ([`MEASURING_SIZE`]), a raster image is scanned as it is; the answer
    /// is kept.
    pub fn opaque(&self, key: &ImageKey) -> Option<Range<f64>> {
        if let Some(rows) = self.opaques.borrow().get(key) {
            return Some(rows.clone());
        }
        let rows = match self.by_key.get(key)?.as_ref().ok()? {
            Source::Raster(image) => fractions(image),
            Source::Dense { image, .. } | Source::Text { image, .. } => fractions(image),
            Source::Animated(animation) => fractions(animation.first()),
            Source::Svg(svg) => {
                let (width, height) = measuring_size(svg);
                fractions(&svg.render(width, height))
            }
        };
        self.opaques.borrow_mut().insert(key.clone(), rows.clone());
        Some(rows)
    }

    /// Keeps `links` as those of the page that `key` is a picture of, at any
    /// width; with none, the page has none. A key of no page changes nothing.
    pub fn set_page_links(&mut self, key: &ImageKey, links: Vec<PageLink>) {
        let &ImageKey::Page {
            document, number, ..
        } = key
        else {
            return;
        };
        self.links.keep((document, number), links);
        if self.links.over_limit() {
            let mut shown = self.pages_with_pictures();
            // Its picture goes in with these links, after them.
            shown.insert((document, number));
            self.links.trim(&shown);
        }
    }

    /// The pages of PDFs, by document and page number, that have a picture,
    /// or a stand-in made of one: those that can be shown without being drawn
    /// again, or before they are.
    fn pages_with_pictures(&self) -> HashSet<(usize, usize)> {
        let held = (self.by_key.iter())
            .filter(|(_, image)| image.is_ok())
            .map(|(key, _)| key);
        let standing = (self.loading.iter())
            .filter(|(_, stand)| matches!(stand, Placeholder::Old(_)))
            .map(|(key, _)| key);
        (held.chain(standing))
            .filter_map(|key| match *key {
                ImageKey::Page {
                    document, number, ..
                } => Some((document, number)),
                _ => None,
            })
            .collect()
    }

    /// Sets the most bytes of links kept, in place of [`links::LINKS_LIMIT`].
    #[cfg(test)]
    pub(crate) fn set_link_limit(&mut self, bytes: u64) {
        self.links.limit = bytes;
    }

    /// The links of page `number` of the document numbered `document`: those
    /// that came with its picture drawn last; none before one has come, or
    /// when they were dropped past the limit and it has not come again.
    pub fn page_links(&self, document: usize, number: usize) -> &[PageLink] {
        self.links.of((document, number))
    }

    /// Takes out what is held of the documents whose numbers are not
    /// `numbers`: their outcomes in their order, the late marks, the
    /// extents, the prints, the alt texts, the shown keys and when each was
    /// last shown, with the use clock. [`Images::restore`] puts them back.
    pub fn take_besides(&mut self, numbers: &[usize]) -> Images {
        let other = |key: &ImageKey| !numbers.contains(&key.document());
        let mut taken = Images::new();
        taken.links = self.links.take_besides(numbers);
        // `remove` forgets that a key was evicted and its print, so the notes
        // and the prints go first.
        let evicted = std::mem::take(&mut self.evicted);
        (taken.evicted, self.evicted) = evicted.into_iter().partition(|(key, _)| other(key));
        let prints = std::mem::take(self.prints.get_mut());
        let (prints, mine) = prints.into_iter().partition(|(key, _)| other(key));
        *self.prints.get_mut() = mine;
        for key in self
            .order
            .iter()
            .filter(|key| other(key))
            .cloned()
            .collect::<Vec<_>>()
        {
            let late = self.late.contains(&key);
            if let Some(image) = self.remove(&key) {
                taken.insert(key.clone(), image);
            } else if taken.evicted.contains_key(&key) {
                // No pixels, but its place in the order goes with it.
                taken.order.push(key.clone());
            }
            if late {
                taken.late.insert(key);
            }
        }
        // `insert` drops a print, so the prints come after the walk.
        *taken.prints.get_mut() = prints;
        let extents = std::mem::take(&mut self.extents);
        (taken.extents, self.extents) = extents.into_iter().partition(|(key, _)| other(key));
        let alts = std::mem::take(self.alts.get_mut());
        let (theirs, mine) = alts.into_iter().partition(|(key, _)| other(key));
        (*taken.alts.get_mut(), *self.alts.get_mut()) = (theirs, mine);
        let shown = std::mem::take(&mut self.shown);
        (taken.shown, self.shown) = shown.into_iter().partition(other);
        let (clock, used) = std::mem::take(self.used.get_mut());
        let (theirs, mine) = used.into_iter().partition(|(key, _)| other(key));
        (*taken.used.get_mut(), *self.used.get_mut()) = ((clock, theirs), (clock, mine));
        taken
    }

    /// Forgets everything held of the document numbered `document`, as its
    /// view is closed: its outcomes, what stands in for its loads, its late
    /// marks, extents, alt texts and shown keys, and what was set aside of it.
    pub fn forget(&mut self, document: usize) {
        let there = |key: &ImageKey| key.document() == document;
        let keys = self
            .order
            .iter()
            .filter(|key| there(key))
            .cloned()
            .collect();
        self.remove_all(&keys);
        self.replaced.retain(|key, _| !there(key));
        self.loading.retain(|key, _| !there(key));
        self.late.retain(|key| !there(key));
        self.extents.retain(|key, _| !there(key));
        self.links.forget(document);
        self.evicted.retain(|key, _| !there(key));
        self.shown.retain(|key| !there(key));
        self.alts.get_mut().retain(|key, _| !there(key));
        self.used.get_mut().1.retain(|key, _| !there(key));
        self.notes.get_mut().retain(|(note, _)| !there(&note.0.0));
    }

    /// Puts back what [`Images::take_besides`] took, after what is held.
    pub fn restore(&mut self, mut taken: Images) {
        self.alts.get_mut().extend(taken.alts.get_mut().drain());
        // The clock goes on from the later of the two.
        let (clock, used) = std::mem::take(taken.used.get_mut());
        let mine = self.used.get_mut();
        mine.0 = mine.0.max(clock);
        mine.1.extend(used);
        self.shown.append(&mut taken.shown);
        self.links.append(std::mem::take(&mut taken.links));
        let extents = std::mem::take(&mut taken.extents);
        let late = std::mem::take(&mut taken.late);
        let evicted = std::mem::take(&mut taken.evicted);
        let prints = std::mem::take(taken.prints.get_mut());
        // One walk in the order taken: an outcome goes in as `extend` puts
        // it, and a key with no pixels has its place only.
        for key in std::mem::take(&mut taken.order) {
            match taken.by_key.remove(&key) {
                Some(image) => self.insert(key, image),
                None if evicted.contains_key(&key) => self.order.push(key),
                None => {}
            }
        }
        self.evicted.extend(evicted);
        // Putting an image back drops its print, so the prints come after
        // it: they are of the pixels that came back, or that were let go of.
        self.prints.get_mut().extend(prints);
        // Putting an image back drops its extent, so the extents come
        // after it: they are kept whether the key has an outcome or not.
        self.extents.extend(extents);
        self.late.extend(late);
    }

    /// Takes in every outcome of `other`, after those it holds.
    pub fn extend(&mut self, mut other: Images) {
        self.links.append(std::mem::take(&mut other.links));
        for key in std::mem::take(&mut other.order) {
            if let Some(image) = other.by_key.remove(&key) {
                self.insert(key, image);
            }
        }
    }

    /// Records the outcome of loading `key` in the background, as
    /// [`Images::insert`] does; [`Images::late_warnings`] tells it if it
    /// failed.
    pub fn came(&mut self, key: ImageKey, image: Result<Source, ImageError>) {
        self.insert(key.clone(), image);
        self.late.insert(key);
    }

    /// The outcome for `key`, or `None` when it was never loaded.
    pub fn get(&self, key: &ImageKey) -> Option<&Result<Source, ImageError>> {
        self.by_key.get(key)
    }

    /// How many distinct keys were loaded.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.by_key.len()
    }

    /// Whether no image was loaded: one whose pixels were let go of was,
    /// and counts, as its box is laid out and it may load again.
    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty() && self.evicted.is_empty()
    }

    /// Every key and its outcome, in the order they were first inserted;
    /// an evicted key has none.
    pub fn iter(&self) -> impl Iterator<Item = (&ImageKey, &Result<Source, ImageError>)> {
        (self.order.iter())
            .filter_map(|key| Some((key, self.by_key.get(key)?)))
            .inspect(|_| {
                #[cfg(test)]
                LOOKED.with(crate::testing::Counter::bump);
            })
    }

    /// Takes `key` as loading, with `placeholder` in its place until it
    /// comes.
    pub fn wait(&mut self, key: ImageKey, placeholder: Placeholder) {
        self.loading.insert(key, placeholder);
    }

    /// The keys of the images loading.
    pub fn stand_ins(&self) -> impl Iterator<Item = &ImageKey> {
        self.loading.keys()
    }

    /// Lets go of what stands in for `key`, which is then not loading as far
    /// as `self` tells: the load of `key` is not wanted any more.
    pub fn forget_waiting(&mut self, key: &ImageKey) {
        self.loading.remove(key);
    }

    /// What stands in for `key` while it loads; `None` when it is not
    /// loading.
    pub fn placeholder(&self, key: &ImageKey) -> Option<&Placeholder> {
        self.loading.get(key)
    }

    /// Whether any image is loading.
    pub fn loading(&self) -> bool {
        !self.loading.is_empty()
    }

    /// Takes the placeholders of the images loading, which are then no
    /// longer loading as far as `self` tells.
    pub fn take_placeholders(&mut self) -> HashMap<ImageKey, Placeholder> {
        std::mem::take(&mut self.loading)
    }

    /// Sets the image `key` aside, as `reload_in_background` does with
    /// one that is no longer shown or that loads anew.
    #[cfg(test)]
    pub(crate) fn set_aside(&mut self, key: &ImageKey) {
        if let Some(Ok(image)) = self.remove(key) {
            self.replaced.insert(key.clone(), image);
        }
    }

    /// Takes the images `reload_in_background` replaced.
    pub fn take_replaced(&mut self) -> HashMap<ImageKey, Source> {
        std::mem::take(&mut self.replaced)
    }

    /// One message for each image that did not load, in document order.
    #[cfg_attr(
        kiri_dead_code,
        expect(dead_code, reason = "tests/it/render_image_formats.rs")
    )]
    pub fn warnings(&self) -> Vec<Diagnostic> {
        self.warnings_with(true)
    }

    /// `warnings`, with one for each diagram that could not be drawn only
    /// when `render_errors`.
    pub fn warnings_with(&self, render_errors: bool) -> Vec<Diagnostic> {
        warnings::warnings(self.iter(), render_errors)
    }

    /// `warnings_with` for the images that came from loading in the
    /// background and are still shown, in the documents' order, each with
    /// the number of its document, and then the notes of the last layout,
    /// which the pager tells when it quits.
    pub fn late_warnings(&self, render_errors: bool) -> Vec<(usize, Diagnostic)> {
        let mut told = HashSet::new();
        let late: Vec<(usize, Diagnostic)> = (self.shown.iter())
            .filter(|key| self.late.contains(*key) && told.insert(*key))
            .filter_map(|key| Some((key, self.by_key.get(key)?)))
            .flat_map(|(key, image)| {
                let warnings = warnings::warnings(std::iter::once((key, image)), render_errors);
                warnings
                    .into_iter()
                    .map(|warning| (key.document(), warning))
            })
            .collect();
        // What the layouts left still, told when the pager quits as well.
        late.into_iter().chain(self.notes()).collect()
    }

    /// `warnings_with` for the images of the document numbered
    /// `document` alone.
    pub fn warnings_in(&self, document: usize, render_errors: bool) -> Vec<Diagnostic> {
        let images = self.iter().filter(|(key, _)| key.document() == document);
        warnings::warnings(images, render_errors)
    }
}

#[cfg(test)]
mod props;
#[cfg(test)]
mod tests;

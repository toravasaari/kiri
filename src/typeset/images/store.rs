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
use crate::typeset::images::size::Unit;
use crate::typeset::images::warnings;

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
    /// The keys whose pixels were let go of by [`Images::evict`], or that
    /// were only measured by [`Images::sized`] and never held any, each with
    /// the bytes it held or will hold; their natural size is in `extents`.
    evicted: HashMap<ImageKey, u64>,
    /// The keys of the images the documents show, in their order, as a
    /// load in the background last found them.
    pub(crate) shown: Vec<ImageKey>,
    /// What each loaded image is, by a hash of it.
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

/// What a block shows in place of its image while the image loads.
#[derive(Debug, Clone)]
pub enum Placeholder {
    /// The image the block showed before, dimmed.
    Dimmed(Source),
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
        self.prints.get_mut().remove(&key);
        self.opaques.get_mut().remove(&key);
        self.by_key.insert(key, image);
    }

    /// Notes that the image file `key`, not decoded, has the natural size
    /// `natural` in `unit`, so that the layout can size it without its
    /// pixels. [`Self::insert`] of the image takes the note back.
    pub fn set_extent(&mut self, key: impl Into<ImageKey>, natural: (u32, u32), unit: Unit) {
        self.extents.insert(key.into(), (natural, unit));
    }

    /// Takes the note of `key`'s natural size back, as an image file that
    /// could not be decoded has none to show.
    pub fn clear_extent(&mut self, key: &ImageKey) {
        self.extents.remove(key);
    }

    /// Whether `image` is of the natural size and unit that
    /// [`Self::set_extent`] noted for `key`, as a layout by the note holds
    /// for it; true when nothing is noted.
    pub fn is_of_extent(&self, key: &ImageKey, image: &Source) -> bool {
        (self.extent(key)).is_none_or(|noted| noted == (image.size(), image.unit()))
    }

    /// The natural size and its unit that [`Self::set_extent`] noted for
    /// `key`.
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
    /// which belong to the layouts of other views, stay.
    pub fn end_notes(&self, documents: Range<usize>) {
        let mut notes = self.notes.borrow_mut();
        notes.retain(|(((key, _), _), said)| *said || !documents.contains(&key.document()));
        notes.iter_mut().for_each(|(_, said)| *said = false);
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
    /// the same key does not have; `None` when none loaded.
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
        self.evicted.remove(key);
        self.order.retain(|loaded| loaded != key);
        self.late.remove(key);
        self.prints.get_mut().remove(key);
        self.opaques.get_mut().remove(key);
        self.by_key.remove(key)
    }

    /// Lets go of the pixels of the image under `key`, to hold fewer bytes,
    /// and notes that it did, with the bytes it held, which it returns;
    /// `None` when there are no pixels under `key`, because it never came,
    /// failed, is evicted already or was only measured.
    ///
    /// What stays is what lays the picture out and tells it again: its
    /// natural size and unit (the extent, as for an image file not decoded
    /// yet), its place in the document's order, and its `late` mark. That
    /// mark means that nobody was told of the outcome yet, and only a failure
    /// is told, so it is moot for a picture that came and is read again:
    /// [`Images::insert`] clears it, as it clears the note of the eviction
    /// and the extent. [`Images::remove`] would drop the order and the mark,
    /// and a picture put back would then come last in the order.
    pub fn evict(&mut self, key: &ImageKey) -> Option<u64> {
        let source = self.by_key.get(key)?.as_ref().ok()?;
        let (bytes, extent) = (source.bytes(), (source.size(), source.unit()));
        self.by_key.remove(key);
        self.prints.get_mut().remove(key);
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
        let extent = (measured.size, measured.unit);
        self.note_without_pixels(&key, extent, measured.bytes);
    }

    /// The notes of the keys of the documents `numbers` that hold no pixels
    /// ([`Images::is_evicted`]): what [`Images::sized`] takes to note them
    /// again, as a reload that carries them over does.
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
    /// is drawn at its natural size to find them, a raster image is
    /// scanned as it is; the answer is kept.
    pub fn opaque(&self, key: &ImageKey) -> Option<Range<f64>> {
        if let Some(rows) = self.opaques.borrow().get(key) {
            return Some(rows.clone());
        }
        let rows = match self.by_key.get(key)?.as_ref().ok()? {
            Source::Raster(image) | Source::Dense { image, .. } | Source::Text { image, .. } => {
                fractions(image)
            }
            Source::Animated(animation) => fractions(animation.first()),
            Source::Svg(svg) => {
                let (width, height) = svg.size;
                fractions(&svg.render(width.max(1), height.max(1)))
            }
        };
        self.opaques.borrow_mut().insert(key.clone(), rows.clone());
        Some(rows)
    }

    /// Takes out what is held of the documents whose numbers are not
    /// `numbers`: their outcomes in their order, the late marks, the
    /// extents, the alt texts, the shown keys and when each was last shown,
    /// with the use clock. [`Images::restore`] puts them back.
    pub fn take_besides(&mut self, numbers: &[usize]) -> Images {
        let other = |key: &ImageKey| !numbers.contains(&key.document());
        let mut taken = Images::new();
        // `remove` forgets that a key was evicted, so the notes go first.
        let evicted = std::mem::take(&mut self.evicted);
        (taken.evicted, self.evicted) = evicted.into_iter().partition(|(key, _)| other(key));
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
        let keys: Vec<ImageKey> = self
            .order
            .iter()
            .filter(|key| there(key))
            .cloned()
            .collect();
        for key in keys {
            self.remove(&key);
        }
        self.replaced.retain(|key, _| !there(key));
        self.loading.retain(|key, _| !there(key));
        self.late.retain(|key| !there(key));
        self.extents.retain(|key, _| !there(key));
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
        let extents = std::mem::take(&mut taken.extents);
        let late = std::mem::take(&mut taken.late);
        let evicted = std::mem::take(&mut taken.evicted);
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
        // Putting an image back drops its extent, so the extents come
        // after it: they are kept whether the key has an outcome or not.
        self.extents.extend(extents);
        self.late.extend(late);
    }

    /// Takes in every outcome of `other`, after those it holds.
    pub fn extend(&mut self, mut other: Images) {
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
        (self.order.iter()).filter_map(|key| Some((key, self.by_key.get(key)?)))
    }

    /// Takes `key` as loading, with `placeholder` in its place until it
    /// comes.
    pub fn wait(&mut self, key: ImageKey, placeholder: Placeholder) {
        self.loading.insert(key, placeholder);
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
mod tests {
    use std::path::PathBuf;

    use image::RgbaImage;

    use super::*;
    use crate::typeset::diagnostic::Code;

    /// The text of each of `diagnostics`, as standard error tells them.
    fn texts(diagnostics: Vec<Diagnostic>) -> Vec<String> {
        diagnostics.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn forgetting_a_document_drops_all_that_is_held_of_it_and_only_that() {
        let mut images = Images::new();
        let key = |document: usize| ImageKey::from("a.png").in_document(document);
        let loading = ImageKey::from("b.png").in_document(3);
        for document in [0, 3] {
            images.insert(key(document), Ok(Source::Raster(RgbaImage::new(1, 1))));
            images.came(key(document), Ok(Source::Raster(RgbaImage::new(1, 1))));
            images.note_alt(&key(document), "alt");
            images.shown.push(key(document));
        }
        images.set_extent(ImageKey::from("c.png").in_document(3), (3, 4), Unit::Css);
        images.wait(loading.clone(), Placeholder::Unsized);
        images
            .replaced
            .insert(key(3), Source::Raster(RgbaImage::new(1, 1)));
        images.forget(3);
        assert!(images.get(&key(3)).is_none());
        assert!(!images.late.contains(&key(3)));
        assert!(images.alt(&key(3)).is_none());
        assert!(!images.shown.contains(&key(3)));
        assert!(
            images
                .extent(&ImageKey::from("c.png").in_document(3))
                .is_none()
        );
        assert!(images.placeholder(&loading).is_none());
        assert!(!images.replaced.contains_key(&key(3)));
        // The base's own stay.
        assert!(images.get(&key(0)).is_some());
        assert!(images.late.contains(&key(0)));
        assert_eq!(images.alt(&key(0)).as_deref(), Some("alt"));
        assert_eq!(images.shown, [key(0)]);
        assert_eq!(images.iter().count(), 1);
    }

    fn raster(width: u32, height: u32) -> Result<Source, ImageError> {
        Ok(Source::Raster(RgbaImage::new(width, height)))
    }

    #[test]
    fn an_evicted_image_lets_go_of_its_pixels_and_keeps_its_size_its_place_and_its_late_mark() {
        let mut images = Images::new();
        let (a, b) = (ImageKey::from("a.png"), ImageKey::from("b.png"));
        images.insert(a.clone(), raster(40, 30));
        images.came(b.clone(), raster(10, 10));
        // What the layout asked of it is let go with the pixels.
        assert!(images.print(&b).is_some() && images.opaque(&b).is_some());
        assert_eq!(images.evict(&b), Some(10 * 10 * 4));
        assert!(images.get(&b).is_none());
        assert!(images.is_evicted(&b));
        assert_eq!(images.evicted_bytes(&b), Some(400));
        assert_eq!(images.extent(&b), Some(((10, 10), Unit::Pixel)));
        assert!(images.print(&b).is_none());
        assert!(images.opaque(&b).is_none());
        // `order` and `late` stay: `remove` would have dropped both.
        assert!(images.late.contains(&b));
        assert_eq!(images.order, [a.clone(), b.clone()]);
        assert_eq!(images.len(), 1);
        // The other is not touched, and a key cannot be evicted twice.
        assert!(images.get(&a).is_some() && !images.is_evicted(&a));
        assert_eq!(images.evict(&b), None);
        assert_eq!(images.evict(&ImageKey::from("never.png")), None);
    }

    #[test]
    fn the_bytes_held_are_those_of_the_pixels_loaded_and_not_of_those_let_go_of() {
        let mut images = Images::new();
        let (a, b) = (ImageKey::from("a.png"), ImageKey::from("b.png"));
        assert_eq!(images.held_bytes(), 0);
        images.insert(a.clone(), raster(10, 10));
        images.insert(b.clone(), raster(20, 10));
        images.insert("failed.png", Err(ImageError::Remote));
        assert_eq!(images.held_bytes(), 400 + 800);
        assert!(!images.has_evicted());
        images.evict(&b);
        assert_eq!(images.held_bytes(), 400);
        assert!(images.has_evicted());
        images.insert(b, raster(20, 10));
        assert!(!images.has_evicted());
    }

    #[test]
    fn the_use_clock_tells_which_picture_was_shown_longest_ago() {
        let mut images = Images::new();
        let key = |name: &str, document: usize| ImageKey::from(name).in_document(document);
        let (a, b, c) = (key("a.png", 0), key("b.png", 0), key("c.png", 3));
        assert_eq!(images.used(&a), 0, "never shown");
        images.touch([&a, &c]);
        images.touch([&b]);
        images.touch([&c]);
        assert!(images.used(&a) < images.used(&b) && images.used(&b) < images.used(&c));
        assert_eq!(images.used(&key("d.png", 0)), 0);
        // What is set aside of another document keeps its uses, and the
        // clock goes on from where it was.
        let (b_used, c_used) = (images.used(&b), images.used(&c));
        let taken = images.take_besides(&[0]);
        assert_eq!(images.used(&c), 0);
        let mut kept = Images::new();
        kept.restore(taken);
        assert_eq!(kept.used(&c), c_used);
        kept.touch([&a]);
        assert!(kept.used(&a) > c_used);
        assert!(b_used < c_used);
        // A document closed forgets its uses.
        kept.forget(3);
        assert_eq!(kept.used(&c), 0);
    }

    #[test]
    fn a_store_whose_only_image_was_evicted_is_not_empty() {
        let mut images = Images::new();
        let a = ImageKey::from("a.png");
        images.insert(a.clone(), raster(4, 4));
        images.evict(&a);
        // The layout reads an empty store as one with no images at all.
        assert!(!images.is_empty());
        images.forget(0);
        assert!(images.is_empty());
    }

    #[test]
    fn iterating_gives_the_images_that_are_held_and_skips_the_evicted_ones() {
        let mut images = Images::new();
        let (a, b) = (ImageKey::from("a.png"), ImageKey::from("b.png"));
        images.insert(a.clone(), raster(4, 4));
        images.insert(b.clone(), raster(4, 4));
        images.evict(&a);
        let keys: Vec<&ImageKey> = images.iter().map(|(key, _)| key).collect();
        assert_eq!(keys, [&b]);
    }

    #[test]
    fn restoring_keeps_the_place_of_an_evicted_key_among_the_loaded_ones() {
        let mut images = Images::new();
        let key = |name: &str| ImageKey::from(name).in_document(3);
        for name in ["a.png", "b.png", "c.png"] {
            images.insert(key(name), raster(4, 4));
        }
        images.evict(&key("b.png"));
        let taken = images.take_besides(&[0]);
        assert_eq!(taken.order, [key("a.png"), key("b.png"), key("c.png")]);
        images.restore(taken);
        assert_eq!(images.order, [key("a.png"), key("b.png"), key("c.png")]);
        assert!(images.is_evicted(&key("b.png")));
    }

    #[test]
    fn an_image_that_failed_has_no_pixels_to_evict() {
        let mut images = Images::new();
        let key = ImageKey::from("a.png");
        images.insert(key.clone(), Err(ImageError::Remote));
        assert_eq!(images.evict(&key), None);
        assert!(!images.is_evicted(&key));
        assert!(matches!(images.get(&key), Some(Err(_))));
    }

    #[test]
    fn an_image_read_again_is_not_evicted_and_has_no_stale_size() {
        let mut images = Images::new();
        let key = ImageKey::from("a.png");
        images.insert(key.clone(), raster(40, 30));
        images.evict(&key);
        // The file changed and came again, at another size.
        images.came(key.clone(), raster(8, 6));
        assert!(!images.is_evicted(&key));
        assert_eq!(images.evicted_bytes(&key), None);
        assert_eq!(images.extent(&key), None);
        assert_eq!(images.order, std::slice::from_ref(&key));
    }

    #[test]
    fn what_is_held_of_a_document_is_forgotten_and_taken_with_its_evicted_keys() {
        let mut images = Images::new();
        let key = |document: usize| ImageKey::from("a.png").in_document(document);
        for document in [0, 3] {
            images.insert(key(document), raster(4, 4));
            images.evict(&key(document));
        }
        let taken = images.take_besides(&[0]);
        assert!(images.is_evicted(&key(0)) && !images.is_evicted(&key(3)));
        assert!(taken.is_evicted(&key(3)) && !taken.is_evicted(&key(0)));
        assert_eq!(taken.order, [key(3)]);
        assert_eq!(taken.extent(&key(3)), Some(((4, 4), Unit::Pixel)));
        images.restore(taken);
        assert_eq!(images.order, [key(0), key(3)]);
        assert!(images.is_evicted(&key(3)));
        assert_eq!(images.extent(&key(3)), Some(((4, 4), Unit::Pixel)));
        images.forget(3);
        assert!(!images.is_evicted(&key(3)));
        assert!(images.is_evicted(&key(0)));
    }

    #[test]
    fn removing_an_image_forgets_that_it_was_evicted() {
        let mut images = Images::new();
        let key = ImageKey::from("a.png");
        images.insert(key.clone(), raster(4, 4));
        images.evict(&key);
        images.remove(&key);
        assert!(!images.is_evicted(&key));
    }

    #[test]
    fn an_image_is_of_the_extent_noted_for_it_when_its_size_and_unit_are_the_same() {
        let mut images = Images::new();
        let key = ImageKey::from("a.png");
        let image = Source::Raster(RgbaImage::new(4, 2));
        // Nothing noted: nothing to differ from.
        assert!(images.is_of_extent(&key, &image));
        images.set_extent(key.clone(), (4, 2), Unit::Pixel);
        assert!(images.is_of_extent(&key, &image));
        images.set_extent(key.clone(), (2, 4), Unit::Pixel);
        assert!(!images.is_of_extent(&key, &image));
        images.set_extent(key.clone(), (4, 2), Unit::Css);
        assert!(!images.is_of_extent(&key, &image));
    }

    #[test]
    fn a_note_is_kept_once_for_each_image_and_size_and_goes_with_a_new_image() {
        let mut images = Images::new();
        let key = ImageKey::from("a.gif");
        for _ in 0..3 {
            images.note_still(&key, (20, 200), "only the first frame shows".into());
        }
        images.note_still(&key, (40, 400), "only the first frame shows".into());
        assert_eq!(images.notes().len(), 2);
        let told: Vec<String> = images.notes().iter().map(|(_, n)| n.to_string()).collect();
        assert_eq!(told[0], "a.gif: only the first frame shows");
        // The quitting pager tells them with the late warnings.
        assert_eq!(images.late_warnings(true).len(), 2);
        images.insert("a.gif", Ok(Source::Raster(RgbaImage::new(1, 1))));
        assert!(images.notes().is_empty());
    }

    #[test]
    fn an_animation_over_the_budget_is_warned_of() {
        use crate::typeset::images::animation::{Animation, Frame, Plays};
        let frame = Frame {
            image: RgbaImage::new(2, 2),
            gap: std::time::Duration::ZERO,
        };
        let animation = |over_budget| {
            Ok(Source::Animated(std::sync::Arc::new(Animation {
                frames: vec![frame.clone()],
                plays: Plays::Forever,
                over_budget,
            })))
        };
        let mut images = Images::new();
        images.insert("big.gif", animation(true));
        images.insert("fine.gif", animation(false));
        assert_eq!(
            texts(images.warnings()),
            ["big.gif: shows only its first frame: its frames take more than the limit of 64 MiB"]
        );
    }

    #[test]
    fn late_warnings_tell_what_came_failed_once_in_the_documents_order() {
        let missing = |url: &str| Err(ImageError::Missing(PathBuf::from(url)));
        let mut images = Images::new();
        let (a, b, c) = (
            ImageKey::from("a.png"),
            ImageKey::from("b.png"),
            ImageKey::from("c.png"),
        );
        images.shown = vec![a.clone(), b.clone(), c.clone(), b.clone()];
        images.came(b.clone(), missing("b.png"));
        images.came(a.clone(), missing("a.png"));
        // Told before the pager opened, as when it loaded first.
        images.insert(c.clone(), missing("c.png"));
        let told: Vec<_> = images
            .late_warnings(true)
            .into_iter()
            .map(|(_, w)| w.to_string())
            .collect();
        assert_eq!(told, [missing_text("a.png"), missing_text("b.png")]);
        // Loaded at last.
        images.came(a, Ok(Source::Raster(RgbaImage::new(1, 1))));
        assert_eq!(images.late_warnings(true).len(), 1);
    }

    /// The warning about the missing file `url`.
    fn missing_text(url: &str) -> String {
        ImageError::Missing(PathBuf::from(url)).to_string()
    }

    #[test]
    fn the_opaque_rows_of_an_image_are_found_once() {
        let mut images = Images::new();
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="20">
            <rect x="0" y="5" width="10" height="10" fill="red"/></svg>"#;
        let source = crate::typeset::images::decode::decode(
            svg,
            crate::typeset::images::decode::DEFAULT_MAX_FILE_SIZE,
            &crate::typeset::fonts::Fonts::none(),
        )
        .expect("an SVG");
        images.insert("a.svg", Ok(source));
        let mut pixels = RgbaImage::new(4, 8);
        pixels.put_pixel(0, 2, image::Rgba([0, 0, 0, 255]));
        images.insert("b.png", Ok(Source::Raster(pixels)));
        images.insert("c.png", Ok(Source::Raster(RgbaImage::new(4, 8))));
        let (a, b, c) = (
            ImageKey::from("a.svg"),
            ImageKey::from("b.png"),
            ImageKey::from("c.png"),
        );
        assert_eq!(images.opaque(&a), Some(0.25..0.75));
        assert_eq!(images.opaque(&b), Some(0.25..0.375));
        assert_eq!(images.opaque(&c), Some(0.0..1.0));
        assert_eq!(images.opaque(&ImageKey::from("none.png")), None);
        // A second call reads the answer kept, not the image.
        images.by_key.remove(&a);
        assert_eq!(images.opaque(&a), Some(0.25..0.75));
        // A new image under the key has its own.
        images.insert("b.png", Ok(Source::Raster(RgbaImage::new(4, 8))));
        assert_eq!(images.opaque(&b), Some(0.0..1.0));
    }

    #[test]
    fn an_image_is_hashed_when_asked_and_once_and_not_when_it_is_inserted() {
        let mut images = Images::new();
        let pixels = |red| image::RgbaImage::from_pixel(8, 8, image::Rgba([red, 0, 0, 255]));
        images.insert("a.png", Ok(Source::Raster(pixels(1))));
        // Inserting costs no hash: it is made when the cache asks.
        assert!(images.prints.borrow().is_empty());
        let key = ImageKey::from("a.png");
        let first = images.print(&key).expect("a loaded image has one");
        assert_eq!(images.prints.borrow().len(), 1);
        assert_eq!(images.print(&key), Some(first));
        // The same pixels loaded again are the same, other pixels not, and
        // a failure has none.
        images.insert("a.png", Ok(Source::Raster(pixels(1))));
        assert_eq!(images.print(&key), Some(first));
        images.insert("a.png", Ok(Source::Raster(pixels(2))));
        assert_ne!(images.print(&key), Some(first));
        images.insert("a.png", Err(ImageError::Missing("a.png".into())));
        assert_eq!(images.print(&key), None);
    }

    #[test]
    fn keeps_the_document_order() {
        let mut images = Images::new();
        for url in ["b.png", "a.png", "c.png"] {
            images.insert(url, Err(ImageError::Remote));
        }
        images.insert("a.png", Err(ImageError::InvalidData));
        let urls: Vec<String> = images.iter().map(|(key, _)| key.to_string()).collect();
        assert_eq!(urls, ["b.png", "a.png", "c.png"]);
        assert_eq!(
            images.get(&"a.png".into()),
            Some(&Err(ImageError::InvalidData))
        );
    }

    #[test]
    fn keeps_a_block_apart_from_a_url_with_the_same_text() {
        let block = ImageKey::rendered("mermaid", "a.png");
        let mut images = Images::new();
        images.insert("a.png", Err(ImageError::Remote));
        images.insert(block.clone(), Err(ImageError::UnknownFormat));
        assert_eq!(images.len(), 2);
        assert_eq!(images.get(&block), Some(&Err(ImageError::UnknownFormat)));
        assert_eq!(
            texts(images.warnings()),
            [
                "a.png: remote images are not loaded",
                "mermaid block: not an image format kiri knows",
            ]
        );
    }

    #[test]
    fn a_warning_has_the_kind_and_the_subject_it_is_about() {
        let mut images = Images::new();
        images.insert("gone.png", Err(ImageError::Missing("/doc/gone.png".into())));
        images.insert(
            ImageKey::rendered("mermaid", "x"),
            Err(ImageError::Diagram {
                name: "mermaid diagram on line 3".into(),
                reason: "parse error".into(),
            }),
        );
        images.insert("https://example.com/a.png", Err(ImageError::Remote));
        images.insert("", Err(ImageError::NoPath));
        let told = images.warnings();
        let seen: Vec<_> = told
            .iter()
            .map(|d| (d.code, d.subject.as_deref(), d.message.as_str()))
            .collect();
        assert_eq!(
            seen,
            [
                (Code::Image, Some("/doc/gone.png"), "file not found"),
                (
                    Code::Diagram,
                    Some("mermaid diagram on line 3"),
                    "parse error"
                ),
                (
                    Code::Image,
                    Some("https://example.com/a.png"),
                    "remote images are not loaded"
                ),
                (Code::Image, None, "an image URL is empty"),
            ]
        );
        assert!(told.iter().all(|d| d.file.is_none()));
    }

    #[test]
    fn warns_about_each_image_that_did_not_load_in_document_order() {
        let mut images = Images::new();
        images.insert("https://example.com/a.png", Err(ImageError::Remote));
        images.insert("ok.png", Ok(Source::Raster(RgbaImage::new(1, 1))));
        images.insert("gone.png", Err(ImageError::Missing("/doc/gone.png".into())));
        images.insert("data:image/png;base64,AAAA", Err(ImageError::UnknownFormat));
        images.insert("file://?x", Err(ImageError::NoPath));
        images.insert("", Err(ImageError::NoPath));
        assert_eq!(
            texts(images.warnings()),
            [
                "https://example.com/a.png: remote images are not loaded",
                "/doc/gone.png: file not found",
                "data: URL: not an image format kiri knows",
                "file://?x: the URL names no file",
                "an image URL is empty",
            ]
        );
    }

    fn measured(size: (u32, u32), bytes: u64) -> Measured {
        Measured {
            size,
            unit: Unit::Pixel,
            bytes,
        }
    }

    #[test]
    fn a_sized_key_is_as_one_whose_pixels_were_let_go_of() {
        let mut images = Images::new();
        let a = ImageKey::from("a.png");
        images.wait(a.clone(), Placeholder::Unsized);
        images.sized(a.clone(), measured((40, 30), 4800));
        assert!(images.get(&a).is_none());
        assert!(images.is_evicted(&a));
        assert!(images.has_evicted());
        assert_eq!(images.evicted_size(&a), Some((40, 30)));
        assert_eq!(images.evicted_bytes(&a), Some(4800));
        assert_eq!(images.extent(&a), Some(((40, 30), Unit::Pixel)));
        // It holds no bytes of pixels, and it is a picture of the store.
        assert_eq!(images.held_bytes(), 0);
        assert!(!images.is_empty());
        // The size is no outcome to tell of: no late mark, and the
        // placeholder of a size not yet known is gone.
        assert!(images.late.is_empty());
        assert!(images.placeholder(&a).is_none());
        assert!(images.late_warnings(true).is_empty());
    }

    #[test]
    fn a_sized_key_comes_once_in_the_order_whether_or_not_its_pixels_come_after() {
        let mut images = Images::new();
        let (a, b, c) = (
            ImageKey::from("a.png"),
            ImageKey::from("b.png"),
            ImageKey::from("c.png"),
        );
        images.insert(a.clone(), raster(2, 2));
        images.sized(b.clone(), measured((9, 9), 324));
        images.sized(b.clone(), measured((9, 9), 324));
        images.insert(c.clone(), raster(2, 2));
        // The pixels of the sized key come at last, in the order it had.
        images.came(b.clone(), Ok(Source::Raster(RgbaImage::new(9, 9))));
        let keys: Vec<_> = images.iter().map(|(key, _)| key.clone()).collect();
        assert_eq!(keys, [a, b.clone(), c]);
        assert_eq!(images.order.iter().filter(|key| **key == b).count(), 1);
        // Reading it brings the note away, as it does for an evicted key.
        assert!(!images.is_evicted(&b));
        assert_eq!(images.extent(&b), None);
    }

    #[test]
    fn a_size_does_not_replace_an_outcome_and_an_evicted_key_gets_the_new_note() {
        let mut images = Images::new();
        let a = ImageKey::from("a.png");
        images.insert(a.clone(), raster(2, 2));
        images.sized(a.clone(), measured((9, 9), 324));
        assert!(images.get(&a).is_some() && !images.is_evicted(&a));
        // A key that was let go of and is measured again, as when its file
        // changed, has the new size and bytes, and is in the order once.
        images.evict(&a);
        images.sized(a.clone(), measured((5, 5), 100));
        assert_eq!(images.evicted_size(&a), Some((5, 5)));
        assert_eq!(images.evicted_bytes(&a), Some(100));
        assert_eq!(images.order.iter().filter(|key| **key == a).count(), 1);
    }

    #[test]
    fn a_sized_key_is_taken_aside_restored_and_forgotten_as_an_evicted_one() {
        let mut images = Images::new();
        let key = |name: &str, document: usize| ImageKey::from(name).in_document(document);
        images.insert(key("a.png", 3), raster(4, 4));
        images.sized(key("b.png", 3), measured((9, 7), 252));
        images.insert(key("c.png", 3), raster(4, 4));
        images.sized(key("d.png", 0), measured((5, 5), 100));
        let taken = images.take_besides(&[0]);
        // The sized key of document 3 went, with its place and its note.
        assert_eq!(
            taken.order,
            [key("a.png", 3), key("b.png", 3), key("c.png", 3)]
        );
        assert!(taken.is_evicted(&key("b.png", 3)));
        assert_eq!(taken.extent(&key("b.png", 3)), Some(((9, 7), Unit::Pixel)));
        assert!(!images.is_evicted(&key("b.png", 3)));
        assert_eq!(images.extent(&key("b.png", 3)), None);
        assert!(images.is_evicted(&key("d.png", 0)));
        images.restore(taken);
        assert_eq!(
            images.order,
            [
                key("d.png", 0),
                key("a.png", 3),
                key("b.png", 3),
                key("c.png", 3)
            ]
        );
        assert!(images.is_evicted(&key("b.png", 3)));
        assert_eq!(images.evicted_size(&key("b.png", 3)), Some((9, 7)));
        assert_eq!(images.evicted_bytes(&key("b.png", 3)), Some(252));
        let keys: Vec<_> = images.iter().map(|(key, _)| key.clone()).collect();
        assert_eq!(keys, [key("a.png", 3), key("c.png", 3)]);
        // Forgetting the document takes the note and the place away.
        images.forget(3);
        assert!(!images.is_evicted(&key("b.png", 3)));
        assert_eq!(images.extent(&key("b.png", 3)), None);
        assert_eq!(images.order, [key("d.png", 0)]);
    }
}

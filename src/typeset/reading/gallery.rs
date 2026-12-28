//! The pictures of a page in reading mode, found in the images that were
//! loaded for the document.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use image::RgbaImage;

use crate::typeset::diagrams::{names, renderer, request::INLINE_FORMULA};
use crate::typeset::images::size::{self as sizes, Wanted};
use crate::typeset::images::{ImageError, ImageKey, Images, Source};
use crate::typeset::loading;
use crate::typeset::model;
use crate::typeset::reading::copies::PictureKey;
use crate::typeset::reading::engine::{MAX_ROWS, Reading};
use crate::typeset::reading::page::{Picture, Pictures};
use crate::typeset::reading::pixels::Pixels;
use crate::typeset::rendition::{self, PictureState};
use crate::typeset::text::plain;

/// The pictures of a document, found in the images that were loaded for it.
pub(super) struct Gallery<'a> {
    pub(super) images: &'a Images,
    /// The number of the document in the session, which the keys of its
    /// images carry.
    pub(super) document: usize,
    /// The fingerprint of how diagrams are drawn, which their keys carry.
    pub(super) diagrams: u64,
    pub(super) cell: (u16, u16),
    /// Whether a diagram that could not be drawn tells why below its code.
    pub(super) inline_errors: bool,
    /// The run's zoom in whole percent, which sizes the pictures.
    pub(super) zoom: u16,
    /// The reading mode this lays out for: the scaled pictures that earlier
    /// layouts left, which this one takes from, are in it.
    pub(super) reading: &'a Reading,
}

impl Gallery<'_> {
    /// The picture the images hold under `key`, at the size `wanted` asks
    /// for in `room`; `language` when it is a diagram.
    fn picture(
        &self,
        key: ImageKey,
        wanted: Wanted,
        room: (f32, f32),
        language: Option<&str>,
    ) -> Picture {
        let css = sizes::css_pixel(self.cell) * (f64::from(self.zoom) / 100.0);
        let room = (
            f64::from(room.0),
            f64::from(room.1).min(f64::from(MAX_ROWS) * f64::from(self.cell.1)),
        );
        let drawn = |source: &Source, dimmed: bool| {
            let size = sizes::pixel_size(source.size(), wanted, css, room)?;
            let mut pixels = source.render(size.0, size.1);
            if dimmed {
                pixels = loading::dimmed(pixels);
            }
            Some(pixels)
        };
        // A failure shows nothing (a diagram shows its reason), even when
        // something stands in while it loads again.
        if let Some(Err(error)) = self.images.get(&key) {
            return match (error, language) {
                (ImageError::Diagram { reason, .. }, Some(language)) => {
                    let noun = names::noun(language);
                    let message = format!("✗ {noun} could not be drawn: {reason}");
                    Picture::Failed(self.inline_errors.then_some(message))
                }
                _ => Picture::None,
            };
        }
        match rendition::picture_state(self.images, &key) {
            PictureState::Loaded(source) => {
                let Some(size) = sizes::pixel_size(source.size(), wanted, css, room) else {
                    return Picture::None;
                };
                let print = self.images.print(&key).unwrap_or(0);
                let pkey: PictureKey = (key, print, size);
                let (pixels, id) = (self.reading.pictures.borrow_mut()).get(pkey.clone(), || {
                    super::animated::render(source, &pkey.0, size)
                });
                copy((pixels, id), pkey)
            }
            PictureState::Old(old) => match drawn(old, true) {
                Some(pixels) => ready(pixels, key),
                None => Picture::None,
            },
            // Its pixels were let go of, or it was only measured: sized as
            // the decoded picture is, as its extent is the size it had. A
            // copy scaled from its pixels at that size shows it as they did;
            // without one, a box as large as the picture stands in.
            PictureState::Evicted(natural) => {
                let Some(size) = sizes::pixel_size(natural, wanted, css, room) else {
                    return Picture::None;
                };
                // A picture only measured has no print and no copy. The
                // cache notes a picture that has none at this size as missed,
                // and never finds the hole of an animation.
                let found = self.images.print(&key).and_then(|print| {
                    let pkey: PictureKey = (key.clone(), print, size);
                    let found = (self.reading.pictures.borrow_mut()).find(&pkey)?;
                    Some((found, pkey))
                });
                match found {
                    Some((found, pkey)) => copy(found, pkey),
                    None => Picture::Loading {
                        width: size.0,
                        height: size.1,
                        key,
                    },
                }
            }
            PictureState::Rows(rows) => Picture::Loading {
                width: u32::from(self.cell.0),
                height: u32::from(rows) * u32::from(self.cell.1),
                key,
            },
            PictureState::Missing => Picture::None,
        }
    }
}

/// The copy `(pixels, id)` of the picture under `pkey`, scaled from the
/// pixels of its print to its size, named by what it is drawn from and at:
/// a copy found for a picture let go of has the name the decoded picture's
/// has, so the page and its parts are named as they were.
fn copy((pixels, id): (Rc<Pixels>, u64), pkey: PictureKey) -> Picture {
    let mut hasher = DefaultHasher::new();
    pkey.hash(&mut hasher);
    let key = pkey.0;
    Picture::Ready {
        pixels,
        id,
        name: hasher.finish(),
        key,
        loading: false,
        depth: 0.0,
    }
}

/// `pixels` as the stand-in of the picture `key`, with an id from what they
/// are.
fn ready(pixels: RgbaImage, key: ImageKey) -> Picture {
    let (pixels, id) = Pixels::with_id(pixels);
    Picture::Ready {
        pixels: Rc::new(pixels),
        id,
        name: id,
        key,
        loading: true,
        depth: 0.0,
    }
}

impl Pictures for Gallery<'_> {
    fn formula(&self, source: &str, room: (f32, f32)) -> Picture {
        let key = ImageKey::diagram(INLINE_FORMULA, source, self.diagrams, self.document);
        let picture = self.picture(key, Wanted::default(), room, Some(INLINE_FORMULA));
        match picture {
            Picture::Ready {
                pixels,
                id,
                name,
                key,
                loading,
                ..
            } => {
                // The renderer tells how much of the image is below the
                // formula's baseline.
                let below = renderer::baseline_depth(INLINE_FORMULA, source);
                let depth = below.map_or(0.0, |below| below as f32 * pixels.height() as f32);
                Picture::Ready {
                    pixels,
                    id,
                    name,
                    key,
                    loading,
                    depth,
                }
            }
            other => other,
        }
    }

    fn image(&self, shown: &model::Image, room: (f32, f32)) -> Picture {
        let key = ImageKey::from(shown.url.as_str()).in_document(self.document);
        self.images.note_alt(&key, &plain(&shown.alt));
        let wanted = Wanted {
            width: shown.width,
            height: shown.height,
        };
        match self.picture(key.clone(), wanted, room, None) {
            // An animation at a later place has a hole of its own, so that
            // the place plays apart from the others.
            Picture::Ready {
                pixels,
                name,
                key: held,
                loading,
                depth,
                ..
            } if shown.copy > 0 && pixels.hole().is_some() => {
                let hole = super::animated::hole(&key.copy(shown.copy), pixels.dimensions());
                let (pixels, id) = Pixels::with_id(hole);
                Picture::Ready {
                    pixels: Rc::new(pixels),
                    id,
                    name,
                    key: held,
                    loading,
                    depth,
                }
            }
            other => other,
        }
    }

    fn diagram(&self, language: &str, code: &str, room: (f32, f32)) -> Picture {
        // Spares building a key for every code block of a document
        // without images.
        if self.images.is_empty() && !self.images.loading() {
            return Picture::None;
        }
        let key = ImageKey::diagram(language, code, self.diagrams, self.document);
        self.picture(key, Wanted::default(), room, Some(language))
    }
}

#[cfg(test)]
mod tests;

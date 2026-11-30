//! When the files behind a document's images were last changed, so that a
//! reload loads again an image whose file has.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::{ImageError, ImageKey, Images, Part, Source};
use crate::session::look::Look;
use crate::typeset::images::plan::shown_urls;
use crate::typeset::images::url::local_file;

/// The look of the file behind each image of the documents shown, when the
/// image was last loaded, with the file's path: `None` for a file that could
/// not be looked at. The files are looked at through a closure, as the
/// platform does it. A file is taken for changed when its modification time
/// is not the one stamped. Images in the middle of text are stamped whatever
/// the mode is, so that turning reading mode on does not make a reload
/// take them for new. An image that does not come from a local file, such
/// as a diagram or a `data:` URL, has no stamp and stays as it is.
#[derive(Debug, Default)]
pub struct Stamps {
    by_key: HashMap<ImageKey, Stamp>,
}

/// What was seen of an image's file: where it is and how it looked, or
/// nothing for a file that could not be looked at.
type Stamp = Option<(PathBuf, Look)>;

/// What the stamps compare: when the file was last modified.
fn modified(stamp: &Stamp) -> Option<SystemTime> {
    stamp.as_ref().and_then(|(_, look)| look.modified)
}

impl Stamps {
    /// The stamps of the images that `parts` show, as the files are now,
    /// which `look` tells.
    pub fn of(parts: &[Part<'_>], look: &dyn Fn(&Path) -> Result<Look, String>) -> Self {
        Self {
            by_key: stamped(parts, look),
        }
    }

    /// Takes out of `images` the ones whose files have changed since their
    /// stamps, so that loading them again is a matter of loading what is
    /// missing, and stamps what `parts` show as the files are now; the stamps of
    /// other documents stay. Gives
    /// the keys of the files that changed, with what `images` held of
    /// them.
    pub fn refresh(
        &mut self,
        parts: &[Part<'_>],
        images: &mut Images,
        look: &dyn Fn(&Path) -> Result<Look, String>,
    ) -> Vec<(ImageKey, Option<Result<Source, ImageError>>)> {
        let now = stamped(parts, look);
        let mut changed = Vec::new();
        for (key, stamp) in &now {
            let before = self.by_key.get(key).map(modified);
            if before != Some(modified(stamp)) {
                changed.push((key.clone(), images.remove(key)));
            }
        }
        // The stamps of the documents that are not these are of other views.
        self.by_key
            .retain(|key, _| !parts.iter().any(|part| part.number == key.document()));
        self.by_key.extend(now);
        changed
    }

    /// Forgets the stamps of the document numbered `document`, as its view
    /// is closed.
    pub fn forget(&mut self, document: usize) {
        self.by_key.retain(|key, _| key.document() != document);
    }
}

/// The stamp of the file behind each image of `parts` that comes from a
/// local file, those in the middle of text too, as `look` sees it.
fn stamped(
    parts: &[Part<'_>],
    look: &dyn Fn(&Path) -> Result<Look, String>,
) -> HashMap<ImageKey, Stamp> {
    let mut stamps = HashMap::new();
    for part in parts {
        for url in shown_urls(part.document) {
            let Some(path) = local_file(url, part.base) else {
                continue;
            };
            let stamp = look(&path).ok().map(|look| (path, look));
            stamps.insert(ImageKey::from(url).in_document(part.number), stamp);
        }
    }
    stamps
}

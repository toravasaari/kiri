//! How the files behind a document's images looked when they were loaded,
//! so that a reload loads again an image whose file has changed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::{ImageError, ImageKey, Images, Part, Source};
use crate::session::look::Look;
use crate::typeset::images::plan::shown_urls;
use crate::typeset::images::url::local_file;

/// The look of the file behind each image of the documents shown, when the
/// image was last loaded, with the file's path: no look for a file that
/// could not be looked at. The caller passes how a file looks, as the closure
/// `look`. A file is taken for changed when its look, its modification
/// time and its length, is not the one stamped. Images in the middle of
/// text are stamped whatever the mode is, so that turning reading mode on
/// does not make a reload take them for new. An image that does not come
/// from a local file, such as a diagram or a `data:` URL, has no stamp and
/// stays as it is.
#[derive(Debug, Default)]
pub struct Stamps {
    by_key: HashMap<ImageKey, Stamp>,
}

/// What was seen of an image's file: where it is and how it looked, or
/// nothing for a file that could not be looked at.
type Stamp = (PathBuf, Option<Look>);

impl Stamps {
    /// The stamps of the images that `parts` show, as `look` tells the
    /// files are now.
    pub fn of(parts: &[Part<'_>], look: &dyn Fn(&Path) -> Result<Look, String>) -> Self {
        Self {
            by_key: stamped(parts, look),
        }
    }

    /// Takes out of `images` the ones whose files have changed since their
    /// stamps, so that loading them again is a matter of loading what is
    /// missing, and stamps what `parts` show as the files are now; the
    /// stamps of other documents stay. Gives the keys of the files that
    /// changed, with what `images` held of them.
    pub fn refresh(
        &mut self,
        parts: &[Part<'_>],
        images: &mut Images,
        look: &dyn Fn(&Path) -> Result<Look, String>,
    ) -> Vec<(ImageKey, Option<Result<Source, ImageError>>)> {
        let now = stamped(parts, look);
        let mut changed = Vec::new();
        for (key, stamp) in &now {
            let before = self.by_key.get(key).map(|(_, look)| look);
            if before != Some(&stamp.1) {
                changed.push((key.clone(), images.remove(key)));
            }
        }
        // The stamps of the documents that are not these are of other views.
        self.by_key
            .retain(|key, _| !parts.iter().any(|part| part.number == key.document()));
        self.by_key.extend(now);
        changed
    }

    /// The files behind the images of the document numbered `document`,
    /// each once, with how it looked when it was stamped: `None` for one
    /// that could not be looked at.
    pub fn files(&self, document: usize) -> Vec<(PathBuf, Option<Look>)> {
        let mut files: Vec<(PathBuf, Option<Look>)> = Vec::new();
        for (key, (path, look)) in &self.by_key {
            if key.document() == document && !files.iter().any(|(seen, _)| seen == path) {
                files.push((path.clone(), *look));
            }
        }
        files.sort_by(|a, b| a.0.cmp(&b.0));
        files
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
            let looked = look(&path).ok();
            let key = ImageKey::from(url).in_document(part.number);
            stamps.insert(key, (path, looked));
        }
    }
    stamps
}

//! The fonts reading mode lays text out in: the shared fontdb database that SVG
//! images use (`typeset::fonts::Fonts`), handed to parley. The fallbacks kiri
//! lists for emoji and for the scripts the sans-serif font may lack are added.
//!
//! This `Fonts` lays text out with parley in the shared database
//! (`src/typeset/fonts.rs`), and builds parley's contexts on the first layout.
//! It registers the font files of the database by path, so that parley maps
//! only the files it tries for the text, when it tries them; fonts held in
//! memory, and a file with two faces alike in style (`twin_files`), are
//! registered by their bytes. Parley drops a file's font that the last
//! layouts have not used, and reads it again when one does, so its glyphs are
//! drawn again. That is I/O inside typesetting. The system's fonts are scanned
//! by `src/load/fonts.rs`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use parley::fontique::{Blob, Collection, CollectionOptions, GenericFamily, Script, SourceCache};
use parley::{FontContext, LayoutContext};
use resvg::usvg::fontdb;

use crate::typeset::fonts::{self, EMOJI, SCRIPTS, installed};
use crate::typeset::reading::text::Brush;

/// The shared fonts, loaded when text is first laid out in them, and
/// parley's contexts, which are kept for the next layout.
pub struct Fonts {
    source: Arc<fonts::Fonts>,
    contexts: RefCell<Option<Contexts>>,
}

/// What parley lays text out with: the fonts, and room it reuses.
pub(crate) struct Contexts {
    pub fonts: FontContext,
    pub layout: LayoutContext<Brush>,
}

impl Fonts {
    /// The fixture fonts, so that tests do not depend on what is
    /// installed: DejaVu Sans and Noto Sans Mono.
    #[cfg(test)]
    pub(crate) fn fixture() -> Self {
        Self::new(Arc::new(fonts::Fonts::reading_fixture()))
    }

    /// Reading mode's fonts over the shared fonts `source`.
    pub fn new(source: Arc<fonts::Fonts>) -> Self {
        Self {
            source,
            contexts: RefCell::new(None),
        }
    }

    /// A number that names the faces of the fonts text is laid out in, as
    /// `typeset::fonts::Fonts::fingerprint` has it.
    pub(crate) fn fingerprint(&self) -> u64 {
        self.source.fingerprint()
    }

    /// Whether the shared fonts are loaded: something has used them, and a
    /// page whose text was laid out in them has depended on them.
    pub(crate) fn loaded(&self) -> bool {
        self.source.loaded()
    }

    /// What `lay_out` returns, given parley's contexts.
    pub(crate) fn with<T>(&self, lay_out: impl FnOnce(&mut Contexts) -> T) -> T {
        let mut contexts = self.contexts.borrow_mut();
        let contexts = contexts.get_or_insert_with(|| Contexts {
            fonts: FontContext {
                collection: collection(&self.source.database()),
                source_cache: SourceCache::default(),
            },
            layout: LayoutContext::new(),
        });
        lay_out(contexts)
    }
}

impl fmt::Debug for Fonts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Fonts")
            .field("loaded", &self.contexts.borrow().is_some())
            .finish()
    }
}

/// The fonts of `database` as parley's collection, with the generic
/// families the database names and the fallbacks kiri lists.
fn collection(database: &fontdb::Database) -> Collection {
    let mut collection = Collection::new(CollectionOptions {
        shared: false,
        system_fonts: false,
    });
    // Each file is registered once, with all its faces; the database itself
    // is shared with SVG images and stays as it is.
    let mut database = database.clone();
    let twins = twin_files(&database);
    let mut files = HashSet::new();
    let faces: Vec<_> = (database.faces())
        .map(|face| (face.id, face.source.clone()))
        .collect();
    for (id, source) in faces {
        // A font file is registered by its path: parley reads it when it
        // first tries one of its faces, and maps it then. Registering its
        // bytes would keep every file mapped as long as kiri runs. Only a
        // file of twins is registered by its bytes.
        if let fontdb::Source::File(path) | fontdb::Source::SharedFile(path, _) = source {
            if !files.insert(path.clone()) {
                continue;
            }
            if !twins.contains(&path) {
                collection.load_fonts_from_paths([&path]);
                continue;
            }
        }
        if let Some((data, _)) = fonts::face_data(&mut database, id) {
            collection.register_fonts(Blob::new(data), None);
        }
    }
    let names: HashSet<&str> = (database.faces())
        .flat_map(|face| face.families.iter().map(|(name, _)| name.as_str()))
        .collect();
    let mut families = |names: &[&str]| -> Vec<_> {
        (names.iter())
            .filter_map(|name| collection.family_id(name))
            .collect()
    };
    let sans_serif = families(&[database.family_name(&fontdb::Family::SansSerif)]);
    let monospace = families(&[database.family_name(&fontdb::Family::Monospace)]);
    let emoji = families(&installed(EMOJI, &names));
    let scripts: Vec<_> = (SCRIPTS.iter())
        .map(|(script, fonts)| (*script, families(&installed(fonts, &names))))
        .collect();
    collection.set_generic_families(GenericFamily::SansSerif, sans_serif.into_iter());
    collection.set_generic_families(GenericFamily::Monospace, monospace.into_iter());
    collection.set_generic_families(GenericFamily::Emoji, emoji.into_iter());
    for (script, fonts) in scripts {
        let mut code = [0; 4];
        code.copy_from_slice(&script.as_bytes()[..4]);
        collection.set_fallbacks(Script::from_bytes(code), fonts.into_iter());
    }
    collection
}

/// The files of `database` with two faces of one family, weight, style and
/// width, as a collection file may have. Parley lists such faces in the
/// other order when it reads the file by its path than by its bytes, and the
/// first of them is the one drawn with.
fn twin_files(database: &fontdb::Database) -> HashSet<PathBuf> {
    let mut seen = HashMap::new();
    let mut twins = HashSet::new();
    for face in database.faces() {
        let (fontdb::Source::File(path) | fontdb::Source::SharedFile(path, _)) = &face.source
        else {
            continue;
        };
        for (family, _) in &face.families {
            let alike = (path, family, face.weight.0, face.style, face.stretch);
            if *seen.entry(alike).or_insert(face.index) != face.index {
                twins.insert(path.clone());
            }
        }
    }
    twins
}

#[cfg(test)]
mod tests;

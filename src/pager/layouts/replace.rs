//! Files of the stream that get other documents between two rounds: what the
//! loop shows, their versions and the layout kept are brought to them.
//!
//! The places of the reader are the state's to keep, before this
//! (`src/session/replaced.rs`).

use std::collections::BTreeSet;

use super::{Keeps, Layouts, Shows, Views};
use crate::session::deck::Sheet;
use crate::session::replaced::Replaced;
use crate::session::sources::Session;
use crate::typeset::driver::Content;

/// Has the stream that the base view shows have the documents of `replaced`
/// from the round that begins on: their sources come to the next version,
/// without which the state would keep what it worked out of the documents
/// before, and only they are laid out again. The other files share the
/// documents they had. A base that is no stream has no files to replace. Files
/// are replaced only while the stream is on top, so `top`, the sheet of the
/// document on top, is the base's: the state keeps the places of that one.
pub(crate) fn take_in(
    replaced: Vec<Replaced>,
    top: Sheet,
    (layouts, views, session): (&mut Layouts, &mut Views, &mut Session),
) {
    debug_assert!(top == Sheet::Base, "the stream is on top");
    let Content::Files(files) = views.content(Sheet::Base) else {
        return;
    };
    let mut files = files.to_vec();
    let mut changed = BTreeSet::new();
    for Replaced { file, document } in replaced {
        if let Some(shown) = files.get_mut(file) {
            shown.document = document;
            changed.insert(file);
        }
    }
    views.shows.insert(Sheet::Base, Shows::Stream(files));
    let base = session.base();
    let numbers = changed.iter().map(|&file| base.document(file)).collect();
    layouts.documents_changed(Sheet::Base, &numbers);
    let sources: Vec<_> = changed.iter().map(|&file| base.shows()[file]).collect();
    for source in sources {
        session.reload(source, None);
    }
}

impl Layouts {
    /// The documents whose keys carry `numbers` are others in the stream of
    /// `sheet`: a layout kept to have files laid out again has those among
    /// them, and any other is of the documents before.
    fn documents_changed(&mut self, sheet: Sheet, numbers: &BTreeSet<usize>) {
        match self.kept.get_mut(&sheet).map(|kept| &mut kept.keeps) {
            Some(Keeps::Files(again)) => again.extend(numbers),
            _ => self.drop_layout(sheet),
        }
    }
}

#[cfg(test)]
mod tests;

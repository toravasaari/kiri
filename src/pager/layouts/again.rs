//! A stream's layout kept to have files of it laid out again in place.
//!
//! Those are the files whose pictures came or went since the layout was made,
//! those that show another document, and the PDFs of which other pages are near
//! the view. The laying out is [`Laid::lay_again`].

use std::collections::BTreeSet;

use super::super::extend::NEAR;
use super::{Keeps, Kept, Layouts};
use crate::images::ImageKey;
use crate::session::deck::Sheet;
use crate::session::pages::is_pages;
use crate::session::view::Anchor;
use crate::typeset::driver::Content;
use crate::typeset::in_place::near_differs;
use crate::typeset::inputs::{Inputs, NearPages};
use crate::typeset::laid::Laid;
use crate::typeset::model::File;
use crate::typeset::stretch::Tables;

/// What a layout kept for this is laid out again by.
pub(super) struct Again {
    /// The documents that are others or whose pictures changed, by the number
    /// the keys of their pictures carry.
    documents: BTreeSet<usize>,
    /// What the long tables were measured to ask for when it was made.
    tables: Option<Tables>,
}

impl Again {
    /// Nothing to lay out again yet, of a layout made with `inputs`.
    pub(super) fn of(inputs: &Inputs) -> Self {
        Again {
            documents: BTreeSet::new(),
            tables: inputs.tables.clone(),
        }
    }

    /// Has the files of the documents numbered `documents` laid out again.
    pub(super) fn extend(&mut self, documents: &BTreeSet<usize>) {
        self.documents.extend(documents);
    }
}

impl Layouts {
    /// The pictures `keys` came, went or have others to stand in for them: a
    /// layout kept to have files laid out again has theirs among them.
    pub(super) fn pictures_changed<'k>(&mut self, keys: impl IntoIterator<Item = &'k ImageKey>) {
        let documents: BTreeSet<usize> = keys.into_iter().map(ImageKey::document).collect();
        for kept in self.kept.values_mut() {
            if let Keeps::Files(again) = &mut kept.keeps {
                again.extend(&documents);
            }
        }
    }

    /// Forgets the layout of the document of `sheet`, whose pictures changed,
    /// unless it is kept to have the files of those laid out again.
    pub(super) fn drop_unless_again(&mut self, sheet: Sheet) {
        if !self.has_again(sheet) {
            self.drop_layout(sheet);
        }
    }

    /// Whether the layout of `sheet` is kept to have files laid out again.
    pub(super) fn has_again(&self, sheet: Sheet) -> bool {
        let kept = self.kept.get(&sheet);
        kept.is_some_and(|kept| matches!(kept.keeps, Keeps::Files(_)))
    }
}

/// The layout `kept`, for `again`, with the files that changed laid out again
/// for `content`, whose images' keys carry the numbers from `first`, in a
/// window of `rows` rows where the view goes to `anchor`. `None` when it is to
/// be made anew: a lone document has no other files to keep.
pub(super) fn laid_again(
    kept: Kept,
    again: &Again,
    (content, first): (Content, usize),
    inputs: &Inputs,
    (rows, anchor): (usize, Option<&Anchor>),
) -> Option<Laid> {
    let Content::Files(files) = content else {
        return None;
    };
    if again.tables != inputs.tables {
        return None;
    }
    let changed = changed_files(files, again, first, (&kept.near, &inputs.near_pages));
    // The cell layout is always whole. Reading mode lays out what the first
    // frame needs and the rest while the pager is idle, so of a long file the
    // view is in or before only as much is laid out at once.
    let view = match anchor {
        None | Some(Anchor::Start) => 0,
        Some(Anchor::At { pos, .. }) => pos.file,
        Some(Anchor::End) => usize::MAX,
    };
    let until =
        |at: usize| match inputs.reading.is_none() || at < view || is_pages(&files[at].document) {
            true => usize::MAX,
            false => rows + NEAR,
        };
    let mut laid = kept.laid;
    laid.lay_again(content, inputs, changed, until)
        .then_some(laid)
}

/// The files of `files`, whose images' keys carry the numbers from `first`,
/// to lay out again: those whose pictures changed, and the PDFs of which the
/// pages near the view are others in `new` than in `old`.
fn changed_files(
    files: &[File],
    again: &Again,
    first: usize,
    (old, new): (&Option<NearPages>, &Option<NearPages>),
) -> Vec<usize> {
    (files.iter().enumerate())
        .filter(|(at, file)| {
            let near = near_differs(old.as_ref(), new.as_ref(), *at, &file.document);
            again.documents.contains(&(first + at)) || near
        })
        .map(|(at, _)| at)
        .collect()
}

#[cfg(test)]
mod tests;

//! Files of a stream that get other documents while the reader looks at it,
//! as a PDF that opened late gets its pages in the place of the note that
//! stood for it.
//!
//! The rule for the reader's place: *what the reader has at the top of the
//! view stays there until the reader moves*, whichever files are replaced and
//! in whatever order. So:
//!
//! - a place in another file stays, wherever its lines are now; the end of
//!   the stream too is where the reader saw it, and not the new end;
//! - a place on the header of a replaced file stays, as the header does;
//! - a place on what the file showed has nothing left to stay on. It becomes
//!   the first line of the file's first block, which for a PDF is the top of
//!   its first page. The blank line above the block is not on it, and stays;
//! - a line with nothing on it goes with what is below it. So a line under
//!   the last thing the file showed goes with the header of the next file,
//!   which stays on its row of the window;
//! - a range that starts or ends in what the file showed, such as a match of
//!   a search, is dropped. One on the header stays, and so does one that goes
//!   over the whole file.
//!
//! The view stays, and with it the last search and its match, the selected
//! link, the bands, the places of the history and what the contents bar
//! keeps. The view is short of its place only where the stream has too few
//! lines left below it.
//!
//! Going back to a place puts a blank line at its top out of view, as it does
//! without a file replaced, and an end that was kept while the stream was not
//! laid out to its end is the end of the new files: no line says where the
//! old one was.
//!
//! What the view waits for is no place the reader has. It is where they are
//! going, and a jump that waited ends as the same jump on a whole layout of
//! the new files: a `G` at the new end, a jump to a replaced file on its
//! header. A jump that has landed waits for nothing.
//!
//! A file that is replaced is no reload: nothing is compared or tinted, and
//! the status line shows no message.
//!
//! [`State::replace_files`] keeps the places while the lines they were on
//! still are there, and [`Moves::replacing`](super::edition::Moves::replacing)
//! moves them once the new documents are shown.

use std::sync::Arc;

use crate::session::edition::{Edition, Held};
use crate::session::far_pages;
use crate::session::frame::Layout;
use crate::session::state::State;
use crate::session::view::{Anchor, Motion};
use crate::typeset::model::Document;
use crate::typeset::position::{Pos, Within};

/// A file of the stream, by its number in it, and the document it shows from
/// the next layout on.
#[derive(Debug, Clone)]
pub(crate) struct Replaced {
    pub(crate) file: usize,
    pub(crate) document: Arc<Document>,
}

/// Whether `pos` is on the file itself, its header, and not on a block of its
/// document.
pub(super) fn on_header(pos: &Pos) -> bool {
    pos.path.is_empty()
}

/// The place that one on what file `file` showed becomes.
pub(super) fn first_block(file: usize) -> Pos {
    Pos::block(file, &[0])
}

/// Whether `pos` is the first place of what its file shows, at the start of
/// its first block or of one that this starts with.
pub(super) fn starts_file(pos: &Pos) -> bool {
    let within = matches!(
        pos.within,
        Within::Block | Within::Text { text: 0, offset: 0 }
    );
    within && !on_header(pos) && pos.path.iter().all(|&index| index == 0)
}

impl Held<Anchor> {
    /// Has the end of the documents of `edition` be the place `end`.
    pub(super) fn pin_end(&mut self, edition: &Edition, end: &Anchor) {
        if self.get(edition) == Some(&Anchor::End) {
            *self = Held::new(edition, end.clone());
        }
    }
}

impl State {
    /// Keeps the places of the stream that `layout` shows, for the layout that
    /// has the documents of `files`: that one is to be of the next versions of
    /// the files. The view's own place is kept as for any layout.
    pub(crate) fn replace_files(&mut self, files: &[Replaced], layout: &Layout) {
        let doc = doc!(self);
        let Some(edition) = &doc.edition else {
            return;
        };
        // The end is a place only while the lines it is the end of are here.
        // In a stream that is not laid out to its end it stays the end.
        if layout.view.is_whole() {
            let mut view = (*layout.view).clone();
            view.scroll(Motion::End);
            let end = far_pages::anchor_in(layout.lines, &view, layout.map, true);
            self.history.pin_end(edition, &end);
            if let Some(before) = &mut doc.bar.before {
                before.place.pin_end(edition, &end);
            }
        }
        // A jump that the view has left since does not come back.
        doc.bar.keep_reached(layout.view.top());
        // The files that stay keep the hashes they have.
        let hashes = doc
            .next
            .hashes
            .get_or_insert_with(|| edition.all_hashes().to_vec());
        for Replaced { file, document } in files {
            if let Some(hashes) = hashes.get_mut(*file) {
                *hashes = document.hashes();
            }
        }
        doc.next
            .replaced
            .extend(files.iter().map(|replaced| replaced.file));
    }
}

#[cfg(test)]
mod tests;

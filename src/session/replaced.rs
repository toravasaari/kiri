//! Files of a stream that get other documents while the reader looks at it,
//! as a PDF that opened late gets its pages in the place of the note that
//! stood for it.
//!
//! The rule for the reader's place: *what the reader has at the top of the
//! view stays there until the reader moves*, whichever files are replaced and
//! in whatever order. So:
//!
//! - a place in another file stays, wherever its lines are now;
//! - a place at the end of the stream is where the end was in the last layout
//!   of the old files that went that far, and not the new end, also when the
//!   layout on the screen has not come to the end;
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
//! lines left below it. A place in text that the reader came to is kept for the
//! layouts that follow, unless the end holds the view back from it and no wait
//! goes on.
//!
//! Going back to a place keeps a blank line at its top, as it does without a
//! file replaced. An end that is kept before any layout of the old files went
//! that far, as by a jump from a `G` that still waits, is the end of the new
//! files: no line shows where the old one was.
//!
//! While the view waits, the row on the screen is not read as the place. What
//! it waits for is where the reader is going, which a `G` or a way back keeps
//! as their place, and a jump that waited ends as the same jump on a whole
//! layout of the new files: a `G` at the new end, a jump to a replaced file on
//! its header. A jump that has landed waits for nothing. Going back to the end
//! is no `G`: it ends where the end was.
//!
//! In the contents bar the selected entry and the one last jumped to stay the
//! same entries. A selected heading of a replaced file becomes the entry of
//! the file. A search whose match was dropped is at none of its matches, and
//! `n` goes on from the top of the window.
//!
//! A move to a file, or to an entry of the contents, may stop short of the
//! top. The status line and the bar name what it went to only while some of it
//! is on the screen ([`DocumentState::leave_unseen`]): pages that push it off
//! the screen end that, and `:n` goes on from the file at the top.
//!
//! A file that is replaced is no reload: nothing is compared or tinted, and
//! the status line shows no message.
//!
//! Files are replaced only while the stream is on top, with no view opened over
//! it: the places kept are those of the view on top.
//!
//! [`DocumentState::leave_unseen`]:
//! super::document::DocumentState::leave_unseen
//!
//! [`State::note_end`] keeps where the end is as each layout ends,
//! [`State::replace_files`] keeps the places while the lines they were on
//! still are there, and [`Moves::replacing`](super::edition::Moves::replacing)
//! moves them once the new documents are shown.

use std::sync::Arc;

use crate::session::edition::Held;
use crate::session::far_pages;
use crate::session::frame::Layout;
use crate::session::history::Spot;
use crate::session::reader_place::ReaderPlace;
use crate::session::state::State;
use crate::session::view::{Anchor, Motion, Need};
use crate::typeset::driver::Content;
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

impl State {
    /// Notes where the end of the stream is as `layout`, which ends, has it:
    /// on a page as a place on that page, elsewhere as a place in the lines.
    /// One that is not laid out to its end leaves what the last whole one had,
    /// and so does one whose last window has lines that stand in for a far page,
    /// which are too coarse to say where the end is.
    pub(crate) fn note_end(&mut self, layout: &Layout) {
        let doc = doc!(self);
        let Some(edition) = &doc.edition else {
            return;
        };
        if matches!(layout.shown.content, Content::Files(_)) && layout.view.is_whole() {
            let mut view = (*layout.view).clone();
            view.scroll(Motion::End);
            // A tall line above the top, too, is one that did not fit.
            let last = layout.lines.get(view.top().saturating_sub(1)..=view.top());
            let stands_in = last.is_some_and(|lines| lines.iter().any(|line| line.stand_in > 0));
            if stands_in && doc.end.as_ref().is_some_and(|end| end.is_of(edition)) {
                return;
            }
            let at_end = Layout {
                view: &mut view,
                ..*layout
            };
            doc.end = Some(match ReaderPlace::on_row(&at_end) {
                Some(page) => Spot::Page(Held::new(edition, page)),
                None => {
                    let end = far_pages::anchor_in(at_end.lines, at_end.view, at_end.map, true);
                    Spot::Anchor(Held::new(edition, end))
                }
            });
        }
    }

    /// Has the places that `layout`, which has ended with them kept, was left
    /// with be those of the layout that has the documents of `files`: that one
    /// is to be of the next versions of the files. Files are replaced only
    /// while the stream is on top, as the places kept are those of the view on
    /// top.
    pub(crate) fn replace_files(&mut self, files: &[Replaced], layout: &Layout) {
        debug_assert!(self.deck.document().is_none(), "the stream is on top");
        let doc = doc!(self);
        let Some(edition) = &doc.edition else {
            return;
        };
        // The place is where the view is, and not one in the pages that the end
        // of the lines held the view back from: more lines would move it there.
        let page = ReaderPlace::on_row(layout);
        let anchor = page.as_ref().map(ReaderPlace::anchor);
        let anchor = anchor.unwrap_or_else(|| far_pages::anchor_of(layout, true));
        doc.next.anchor = Some(Held::new(edition, anchor));
        // While the view waits for a place or the end, the place stays as it
        // is: it is where the reader is going, not what is on the screen.
        let waits = layout.view.need().is_some_and(Need::outlasts_layout);
        // A place in text stays, as the row does, unless the end holds the view
        // back from it, as it does where the place is the end: then it is read
        // off the new view.
        let held_back = !waits
            && (layout.view.at_end()
                || layout.view.top() == 0 && layout.view.visible().end >= layout.lines.len());
        doc.place = match page {
            Some(page) if !waits => Some(Held::new(edition, page)),
            _ => doc.place.take().filter(|_| !held_back),
        };
        // The end is a place only as a layout of the old files had it.
        if let Some(end) = doc.end.take().filter(|end| end.is_of(edition)) {
            self.history.pin_end(edition, &end);
            if let Some(before) = &mut doc.bar.before {
                before.place.pin_end(edition, &end);
            }
            let next = &mut doc.next;
            let need = next.need.as_ref().and_then(|need| need.get(edition));
            let goes_back = need == Some(&Need::KeptEnd);
            if goes_back {
                next.need = None;
            }
            if goes_back || next.place() == Some(&Anchor::End) {
                next.anchor = Some(end.anchor());
                doc.place = match end {
                    Spot::Page(page) => Some(page),
                    Spot::Anchor(end) => {
                        goes_back.then(|| end.map(|end| ReaderPlace::unput(end.clone())))
                    }
                };
            }
        }
        // A jump that the view has left since does not come back.
        doc.bar.keep_reached(layout.view.top());
        // The files that stay keep the hashes they have.
        let hashes = (doc.next.hashes).get_or_insert_with(|| edition.all_hashes().to_vec());
        for Replaced { file, document } in files {
            if let Some(hashes) = hashes.get_mut(*file) {
                *hashes = document.hashes();
            }
        }
        let files = files.iter().map(|replaced| replaced.file);
        doc.next.replaced.extend(files);
    }
}

#[cfg(test)]
mod tests;

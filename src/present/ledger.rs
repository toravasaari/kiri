//! What the terminal holds of the images kiri sent it, kept from what kiri sends
//! and from the terminal's answers.
//!
//! The answers it reads are `lost`, the pane coming back (`lose_away`) and
//! the checks behind tmux. The `Ledger` records which image id each
//! placement and frame was sent under, at which cells, whether it is checked
//! and sent, the ids to delete, the images behind tmux that kitty is asked
//! about or is to be asked about, of which those just sent are lost when tmux
//! shows the pane again after hiding it, the answers to checks that may
//! still arrive, the stills replaced through tmux that wait until tmux has
//! taken in the cells that replaced them, the tries to send a lost image
//! again, the bytes each image counts and when it was last asked for, which
//! the budget reads, and the bands that tell an image is loading.
//!
//! This is kitty's bookkeeping: ids, placements and the cell sizes they
//! were scaled for, which another image protocol may not share. It holds
//! no pixels (those are the encoder's) and writes no bytes
//! (`kitty::graphics` does). It was taken out of the encoder.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::time::Instant;

use crate::base::budget::{self, Candidate};
use crate::present::adapter::{Cells, Identity};
use crate::present::keys::may_arrive;
use crate::present::question::{AGAIN, Question, Unanswered};
use crate::typeset::images::size::Placement;
use crate::typeset::images::{ImageKey, PlacedKey};

/// A megabyte of images, as the budget counts them: 1 000 000 bytes.
pub const MEGABYTE: usize = 1_000_000;

/// The megabytes of images the terminal may hold for the pager when the
/// `image_memory` setting says nothing. Kitty and Ghostty keep about 320 MB
/// for a screen, so two windows at this size fit under it and three do not.
pub const DEFAULT_IMAGE_MEMORY_MB: u64 = 128;

/// The megabytes of decoded pictures the pager keeps in kiri's own memory,
/// past which it lets go of those far from the view: a budget of its own,
/// beside the terminal's, which counts what was sent.
pub const DEFAULT_IMAGE_BUDGET_MB: u64 = 256;

/// The frame number under which an image sent with a picture's frames is
/// held, such as the inset of a picture in a part of a page, as opposed to
/// one frame that kiri plays.
pub(crate) const DRIVEN: usize = usize::MAX;

/// An image the terminal holds.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Held {
    pub(crate) id: Identity,
    /// The pixels of the cells it was scaled to fit.
    pub(crate) cell: (u16, u16),
    /// Whether `id` is known to be that of the pixels as they are now:
    /// not after they may have changed, until the image is scaled again.
    pub(crate) checked: bool,
    /// Whether the terminal is known to have been sent the image: not
    /// after it may have lost it, until it is sent again.
    pub(crate) sent: bool,
    /// The states of the animated pictures in it that its pixels were drawn
    /// with, or the boxes over it, hashed: another state is
    /// another image.
    pub(crate) states: u64,
}

impl Held {
    /// The image `id`, scaled to cells of `cell` pixels and drawn with
    /// `states` now, and sent, or about to be.
    pub(crate) fn now(id: Identity, cell: (u16, u16), states: u64) -> Self {
        Self {
            id,
            cell,
            checked: true,
            sent: true,
            states,
        }
    }

    /// Whether it is of the pixels as they are now, for cells of `cell`
    /// pixels drawn with `states`; whether it is sent is not asked.
    pub(crate) fn is_of(&self, cell: (u16, u16), states: u64) -> bool {
        self.cell == cell && self.checked && self.states == states
    }

    /// [`Held::is_of`] for an image that was sent, which is shown as it is.
    pub(crate) fn serves(&self, cell: (u16, u16), states: u64) -> bool {
        self.sent && self.is_of(cell, states)
    }
}

/// The images the terminal holds, by where and how large they are shown.
#[derive(Debug, Default)]
pub(crate) struct Ledger {
    /// The images shown as one, by placement.
    stills: HashMap<Placement, Held>,
    /// The frames of the animations kiri plays, which are held as images
    /// of their own, by placement, picture and frame; and the images sent
    /// with a picture's frames, under [`DRIVEN`]. For a picture in a part of
    /// a page they are its inset, and the part itself is a still.
    frames: HashMap<(Placement, ImageKey, usize), Held>,
    /// The insets of the boxes over the pages of PDFs, by the placement of the
    /// page and the band there: for each band the last one shown.
    boxes: HashMap<(Placement, u16), Held>,
    /// Images the terminal holds that no placement has any more, to be
    /// deleted once the frame being drawn has taken back those it shows.
    unused: Vec<Identity>,
    /// The ids among the unused that the terminal is known to hold as sent,
    /// with the states their pixels were drawn with: a frame that shows one
    /// again takes it back ([`Ledger::take_back`]) instead of sending it.
    idle: HashMap<Identity, u64>,
    /// Images replaced through tmux, each with whether tmux was asked where
    /// the cursor is since. tmux passes a delete on at once, but draws the
    /// cells of the frame after it, so each waits until tmux has answered
    /// that ([`Ledger::cells_taken`]), or until the screen is drawn anew, as
    /// by a new layout or after a loss.
    replaced: Vec<(Identity, bool)>,
    /// The images replaced that were deleted since tmux last said that kiri's
    /// pane is the active one: it may have passed nothing on, as in copy mode
    /// or to a window not shown, so they are deleted once more when it does
    /// ([`Ledger::take_deleted`]).
    deleted: Vec<Identity>,
    /// The bands that tell an image is loading, by their columns and the
    /// pixels of their cells: one image for all the bands of a width
    /// drawn since the screen was last cleared.
    bands: HashMap<(u16, (u16, u16)), Identity>,
    /// The bands drawn since the screen was last cleared, which are the
    /// ones on it.
    shown: HashSet<(u16, (u16, u16))>,
    /// The images behind tmux that kitty is to be asked about, or was asked
    /// about and has not answered for, each id once: those sent, as the focus
    /// may go while they are being written, and tmux then drops the rest of
    /// them without a word, and those of the view at rest.
    doubts: Vec<Doubt>,
    /// Whether an image was sent through tmux since
    /// [`Ledger::take_sent_lately`] last asked.
    sent_lately: bool,
    /// The checks whose answers may still arrive, with when each was asked,
    /// the oldest first: an image checked twice is here twice. What is taken
    /// for lost does not change them ([`Ledger::owes_answers`]).
    owed: Vec<(Identity, Instant)>,
    /// How many times each image has been sent again for being lost.
    again: HashMap<Identity, u8>,
    /// What the terminal holds for each id, as sent, and when it was last
    /// asked for.
    images: HashMap<Identity, Weight>,
    /// The use counter, which [`Ledger::tick`] moves on once a frame.
    now: u64,
}

/// The images a frame is about to draw and the images near it, which the
/// budget keeps.
#[derive(Debug, Default)]
pub(crate) struct Kept {
    /// The images of the lines the frame draws.
    pub(crate) view: HashSet<Identity>,
    /// The images of the lines near the view.
    pub(crate) near: HashSet<Identity>,
}

/// An image that kitty is asked about behind tmux, until it answers.
#[derive(Debug, Clone, Copy)]
struct Doubt {
    id: Identity,
    cells: Cells,
    /// Whether it was sent and kitty has not said since that it holds it:
    /// then the pane coming back takes it for lost. One that is only in the
    /// view of a reader at rest was confirmed before.
    sent: bool,
    /// How many answers may still come to questions asked before it was sent,
    /// which tell nothing of the send.
    stale: usize,
    question: Question,
}

/// The size of an image the terminal holds and its age, by its id.
#[derive(Debug, Clone, Copy)]
struct Weight {
    /// The bytes of the pixels as they were sent, frames included.
    bytes: usize,
    /// The use counter when the image was last asked for.
    used: u64,
}

impl Ledger {
    /// Notes that `id` is asked for now and that the terminal holds `bytes`
    /// for it as sent: for an id that is already here, its size stays.
    pub(crate) fn weigh(&mut self, id: Identity, bytes: usize) {
        let now = self.now;
        self.images
            .entry(id)
            .or_insert(Weight { bytes, used: now })
            .used = now;
    }

    /// Notes that `id` is asked for now, though nothing is sent for it.
    pub(crate) fn touch(&mut self, id: Identity) {
        if let Some(weight) = self.images.get_mut(&id) {
            weight.used = self.now;
        }
    }

    /// A frame starts: the use counter moves on.
    pub(crate) fn tick(&mut self) {
        self.now += 1;
    }

    /// The use counter when `id` was last asked for.
    pub(crate) fn used(&self, id: Identity) -> Option<u64> {
        self.images.get(&id).map(|weight| weight.used)
    }

    /// The bytes the terminal may hold for the images in the ledger, each
    /// id once, also those it may have lost. The loading bands are not
    /// counted.
    #[cfg(test)]
    pub(crate) fn bytes(&self) -> usize {
        self.images.values().map(|weight| weight.bytes).sum()
    }

    /// The ids to let go of so that the terminal holds no more than `budget`
    /// bytes once `extra` more are sent: while the total is over, those not
    /// near, the ones asked for longest ago first, and then, only if the
    /// near ones alone are over, those near, again the oldest first. Never
    /// one in view, never one the last frame asked for, and none that no
    /// still, frame or inset of boxes holds. What waits to be
    /// deleted is not counted.
    pub(crate) fn over(&self, budget: usize, extra: usize, marks: &Kept) -> Vec<Identity> {
        let waiting = |id: &Identity| self.unused.contains(id);
        let total = extra
            + (self.images.iter())
                .filter(|(id, _)| !waiting(id))
                .map(|(_, weight)| weight.bytes)
                .sum::<usize>();
        let candidates = (self.images.keys().copied())
            .filter_map(|id| {
                let used = self.used(id)?;
                // The frame before this one has its images on the screen.
                let last = used + 1 >= self.now;
                let free = !waiting(&id) && !marks.view.contains(&id) && !last;
                (free && self.holds(id)).then(|| Candidate {
                    key: id,
                    bytes: self.images[&id].bytes as u64,
                    used,
                    near: marks.near.contains(&id),
                    tie: id.value(),
                })
            })
            .collect();
        budget::over(total as u64, budget as u64, candidates)
    }

    /// Lets go of `ids`: no still, frame or box holds them any more, and they
    /// go to the unused, to be deleted from the terminal.
    pub(crate) fn let_go(&mut self, ids: &[Identity]) {
        self.stills.retain(|_, held| !ids.contains(&held.id));
        self.frames.retain(|_, held| !ids.contains(&held.id));
        self.boxes.retain(|_, held| !ids.contains(&held.id));
        self.unuse(ids);
    }

    /// The terminal deleted `id`, and is not asked about it: its size and age
    /// are forgotten, unless a still, a frame or a box holds it, or it waits
    /// to be deleted or is replaced through tmux, in which case the terminal
    /// still has it.
    pub(crate) fn forget(&mut self, id: Identity) {
        self.doubts.retain(|doubt| doubt.id != id);
        let waiting = self.unused.contains(&id) || self.replaced.iter().any(|&(old, _)| old == id);
        if !waiting && !self.holds(id) {
            self.images.remove(&id);
        }
    }

    /// Every image the terminal may hold for `placement`: its still, its
    /// frames, such as those of an animation kiri plays or the inset
    /// of a picture in a part of a page, and the insets of the boxes
    /// over it. Whether they were sent or are current does not matter.
    pub(crate) fn ids_of<'a>(
        &'a self,
        placement: &'a Placement,
    ) -> impl Iterator<Item = Identity> + 'a {
        let frames = (self.frames.iter())
            .filter(move |((at, _, _), _)| at == placement)
            .map(|(_, held)| held);
        let boxes = (self.boxes.iter())
            .filter(move |((at, _), _)| at == placement)
            .map(|(_, held)| held);
        self.still(placement)
            .into_iter()
            .chain(frames)
            .chain(boxes)
            .map(|held| held.id)
    }

    /// The still image held for `placement`.
    pub(crate) fn still(&self, placement: &Placement) -> Option<&Held> {
        self.stills.get(placement)
    }

    /// Holds `held` for `placement`, giving back what it held before.
    pub(crate) fn put_still(&mut self, placement: Placement, held: Held) -> Option<Held> {
        self.shown_again(held.id);
        self.stills.insert(placement, held)
    }

    /// `id` is shown again: it is no longer one replaced.
    fn shown_again(&mut self, id: Identity) {
        self.replaced.retain(|&(old, _)| old != id);
        self.deleted.retain(|&old| old != id);
    }

    /// Notes the image `old` replaced through tmux, to be deleted once the
    /// cells written over it are on the screen.
    pub(crate) fn replace(&mut self, old: Identity) {
        self.shown_again(old);
        self.replaced.push((old, false));
    }

    /// Whether an image was replaced since tmux was last asked where the
    /// cursor is: it is about to be asked, after the cells of the frame.
    pub(crate) fn ask_about_cells(&mut self) -> bool {
        let mut asks = false;
        for (_, asked) in &mut self.replaced {
            asks |= !std::mem::replace(asked, true);
        }
        asks
    }

    /// tmux has answered every question where the cursor is, so it has taken
    /// in the cells written before the last of them: the images replaced by
    /// then, which nothing shows, to delete now. One replaced since stays.
    pub(crate) fn cells_taken(&mut self) -> Vec<Identity> {
        let mut due = Vec::new();
        self.replaced.retain(|&(old, asked)| {
            if asked {
                due.push(old);
            }
            !asked
        });
        due.retain(|&old| !self.holds(old) && !self.unused.contains(&old));
        self.deleted.extend(&due);
        due
    }

    /// The images to delete once more, now that tmux passes on what is
    /// written.
    pub(crate) fn take_deleted(&mut self) -> Vec<Identity> {
        std::mem::take(&mut self.deleted)
    }

    /// kitty answered a check of `id`. Whether it holds `id` or not, `id` is
    /// then no longer for the pane coming back to send again: one it does not
    /// hold is sent again at once. The rule: the first answer to a check
    /// asked after the last send settles it, and one to a check before the
    /// send does not. An answer does not tell its check, so after one that
    /// was lost each later send may cost one more check, until the sends and
    /// checks of the image have rested [`LOST`](crate::present::keys::LOST).
    pub(crate) fn answered(&mut self, id: Identity) {
        // One answer to a query: another check of `id` still has its own to
        // come. The oldest, as the terminal answers in order.
        if let Some(at) = self.owed.iter().position(|&(asked, _)| asked == id) {
            self.owed.remove(at);
        }
        let Some(at) = self.doubts.iter().position(|doubt| doubt.id == id) else {
            return;
        };
        let doubt = &mut self.doubts[at];
        if doubt.stale > 0 {
            doubt.stale -= 1;
        } else if doubt.question.was_asked() {
            self.doubts.remove(at);
        }
    }

    /// The screen is drawn anew: every image replaced goes to the unused.
    fn release(&mut self) {
        let olds: Vec<Identity> = self.replaced.drain(..).map(|(old, _)| old).collect();
        self.unuse(&olds);
    }

    /// The placements that have a still image.
    pub(crate) fn still_placements(&self) -> impl Iterator<Item = &Placement> {
        self.stills.keys()
    }

    /// The placement whose still image is `id` at `cell`.
    pub(crate) fn placement_of(&self, id: Identity, cell: (u16, u16)) -> Option<Placement> {
        (self.stills.iter())
            .find(|(_, held)| held.id == id && held.cell == cell)
            .map(|(placement, _)| placement.clone())
    }

    /// The frame image held at `at`.
    pub(crate) fn frame(&self, at: &(Placement, ImageKey, usize)) -> Option<&Held> {
        self.frames.get(at)
    }

    /// Holds `held` at `at`, giving back what it held before.
    pub(crate) fn put_frame(
        &mut self,
        at: (Placement, ImageKey, usize),
        held: Held,
    ) -> Option<Held> {
        self.shown_again(held.id);
        self.frames.insert(at, held)
    }

    /// The inset held for the boxes of a placement and a band of it.
    pub(crate) fn boxes(&self, at: &(Placement, u16)) -> Option<&Held> {
        self.boxes.get(at)
    }

    /// Holds `held` as that inset, giving back what it held before.
    pub(crate) fn put_boxes(&mut self, at: (Placement, u16), held: Held) -> Option<Held> {
        self.shown_again(held.id);
        self.boxes.insert(at, held)
    }

    /// The ids sent with `picture`'s frames, each once, in the order of
    /// the ids, so that what is written does not depend on the map.
    pub(crate) fn driven(&self, picture: &ImageKey) -> Vec<Identity> {
        let mut ids = Vec::new();
        for ((_, key, index), held) in &self.frames {
            if *index == DRIVEN && key == picture && held.sent && !ids.contains(&held.id) {
                ids.push(held.id);
            }
        }
        ids.sort_by_key(|id| id.value());
        ids
    }

    /// Everything held for a placement.
    fn all(&self) -> impl Iterator<Item = &Held> {
        (self.stills.values())
            .chain(self.frames.values())
            .chain(self.boxes.values())
    }

    /// [`Ledger::all`], to change.
    fn all_mut(&mut self) -> impl Iterator<Item = &mut Held> {
        (self.stills.values_mut())
            .chain(self.frames.values_mut())
            .chain(self.boxes.values_mut())
    }

    /// Whether some still, frame or box has `id`.
    pub(crate) fn holds(&self, id: Identity) -> bool {
        self.all().any(|held| held.id == id)
    }

    /// Whether some still, frame or box has `id` and it was sent.
    pub(crate) fn holds_sent(&self, id: Identity) -> bool {
        self.all().any(|held| held.id == id && held.sent)
    }

    /// Every still, box and frame kiri plays with `id` is sent. The parts
    /// sent with a picture's frames, under [`DRIVEN`], are not: what was
    /// sent is one image, and they are set sent by the encoder when it
    /// puts them here, before their frames are written. A write that fails
    /// on the way is undone by [`Ledger::lost`].
    pub(crate) fn mark_sent(&mut self, id: Identity) {
        let stills = (self.stills.values_mut()).chain(self.boxes.values_mut());
        let frames = (self.frames.iter_mut())
            .filter(|((_, _, index), _)| *index != DRIVEN)
            .map(|(_, held)| held);
        for held in stills.chain(frames).filter(|held| held.id == id) {
            held.sent = true;
        }
    }

    /// Keeps the stills, frames, boxes and bands of the placements `moves`
    /// moves into and of `bands` at `cell`, those of a part of a page laid out
    /// again under the part's new placement; the ids nothing holds any more
    /// go to the unused, and so do the images replaced: a fallback, as the
    /// answer that would release them may never come, and the next frame
    /// does not always draw every row.
    pub(crate) fn keep(&mut self, moves: &Moves<'_>, bands: &HashSet<u16>, cell: (u16, u16)) {
        let placed = moves.placed;
        self.bands.retain(|&(columns, band_cell), &mut id| {
            let kept = band_cell == cell && bands.contains(&columns);
            if !kept {
                self.unused.push(id);
            }
            kept
        });
        // A part of a page laid out again keeps what the terminal holds of it.
        let stills = moves.carry_placed(&mut self.stills);
        let frames = moves.carry(
            &mut self.frames,
            |(placement, _, _)| placement,
            |(_, picture, frame), to| (to.clone(), picture.clone(), *frame),
        );
        let (mut gone, mut idle) = (Vec::new(), Vec::new());
        let mut keep = |held: &Held, kept: bool| {
            if !kept {
                gone.push(held.id);
                if held.sent && held.cell == cell {
                    idle.push((held.id, held.states));
                }
            }
            kept
        };
        for held in stills.iter().chain(&frames) {
            keep(held, false);
        }
        self.stills
            .retain(|placement, held| keep(held, held.cell == cell && placed.contains(placement)));
        self.frames.retain(|(placement, _, _), held| {
            keep(held, held.cell == cell && placed.contains(placement))
        });
        self.boxes.retain(|(placement, _), held| {
            keep(held, held.cell == cell && placed.contains(placement))
        });
        self.unuse(&gone);
        for (id, states) in idle {
            if self.unused.contains(&id) {
                self.idle.entry(id).or_insert(states);
            }
        }
        self.release();
    }

    /// The ids [`Ledger::keep`] let go, which the terminal is to delete:
    /// not one that a still, a frame or a box holds again, as one the frame drawn
    /// since has sent.
    pub(crate) fn take_unused(&mut self) -> Vec<Identity> {
        self.idle.clear();
        let mut ids = std::mem::take(&mut self.unused);
        ids.retain(|&id| !self.holds(id));
        ids
    }

    /// Whether the terminal holds `id`, drawn with the states `states`, as
    /// sent, though it waits among the unused: then it is taken out of them,
    /// for the frame that shows it again, which neither deletes nor sends
    /// it.
    pub(crate) fn take_back(&mut self, id: Identity, states: u64) -> bool {
        if self.idle.get(&id) != Some(&states) {
            return false;
        }
        self.idle.remove(&id);
        self.unused.retain(|&unused| unused != id);
        true
    }

    /// Puts back among the unused the `ids` whose deletion did not get to the
    /// terminal, except those something holds again.
    pub(crate) fn unuse(&mut self, ids: &[Identity]) {
        for &id in ids {
            if !self.holds(id) && !self.unused.contains(&id) {
                self.unused.push(id);
            }
        }
    }

    /// Everything held, bands and images replaced included, to delete:
    /// each id once.
    pub(crate) fn drain(&mut self) -> Vec<Identity> {
        self.idle.clear();
        self.doubts.clear();
        self.release();
        self.unused.append(&mut self.deleted);
        self.unused.extend(self.bands.drain().map(|(_, id)| id));
        self.images.clear();
        let frames = self.frames.drain().map(|(_, held)| held);
        let frames = frames.chain(self.boxes.drain().map(|(_, held)| held));
        for held in self.stills.drain().map(|(_, held)| held).chain(frames) {
            if !self.unused.contains(&held.id) {
                self.unused.push(held.id);
            }
        }
        std::mem::take(&mut self.unused)
    }

    /// The pixels of the images may have changed: each is scaled again
    /// when it is next shown.
    pub(crate) fn changed(&mut self) {
        for held in self.all_mut() {
            held.checked = false;
        }
    }

    /// The terminal may have lost the images it was sent: each is sent
    /// again when it is next shown. The next frame is drawn whole, so the
    /// images replaced go then; an answer for them may never come.
    pub(crate) fn lost(&mut self) {
        for held in self.all_mut() {
            held.sent = false;
        }
        self.idle.clear();
        self.again.clear();
        self.doubts.clear();
        self.release();
    }

    /// The terminal may have lost the images `ids`; the images replaced
    /// go with the next frame, as with [`Ledger::lost`].
    fn lost_some(&mut self, ids: &[Identity]) {
        self.release();
        for held in self.all_mut().filter(|held| ids.contains(&held.id)) {
            held.sent = false;
        }
        self.idle.retain(|id, _| !ids.contains(id));
        self.again.retain(|id, _| !ids.contains(id));
    }

    /// The terminal may have lost the image `id`: each still, frame and box
    /// with it is sent again when it is next shown. Unlike
    /// [`Ledger::lost_some`], its tries so far still count.
    pub(crate) fn unsent(&mut self, id: Identity) {
        for held in self.all_mut().filter(|held| held.id == id) {
            held.sent = false;
        }
        self.idle.remove(&id);
    }

    /// Notes `id` sent over `cells`, to ask whether it came when
    /// `through_tmux`.
    pub(crate) fn sending(&mut self, id: Identity, cells: Cells, through_tmux: bool) {
        if !through_tmux {
            return;
        }
        self.doubts.retain(|doubt| doubt.id != id);
        self.doubts.push(Doubt {
            id,
            cells,
            sent: true,
            stale: self.owed_for(id),
            question: Question::default(),
        });
        self.sent_lately = true;
    }

    /// Whether an image was sent through tmux since this was last asked.
    pub(crate) fn take_sent_lately(&mut self) -> bool {
        std::mem::take(&mut self.sent_lately)
    }

    /// Takes the images sent through tmux, for a caller that asks about them
    /// and waits for the answers itself, as print mode does.
    pub(crate) fn take_sent(&mut self) -> Vec<(Identity, Cells)> {
        (self.doubts.drain(..))
            .map(|doubt| (doubt.id, doubt.cells))
            .collect()
    }

    /// The reader is at rest with `view` on the screen: kitty is to be asked
    /// about these images too, and no longer about those of an earlier view
    /// that nothing was sent of.
    pub(crate) fn ask_about_view(&mut self, view: &[(Identity, Cells)]) {
        (self.doubts).retain(|doubt| doubt.sent || view.iter().any(|&(id, _)| id == doubt.id));
        for &(id, cells) in view {
            match (self.doubts.iter_mut()).find(|doubt| doubt.id == id) {
                Some(doubt) => doubt.question.renew(),
                None => self.doubts.push(Doubt {
                    id,
                    cells,
                    sent: false,
                    stale: 0,
                    question: Question::default(),
                }),
            }
        }
    }

    /// The images kitty is to be asked about at `now`, with their cells.
    pub(crate) fn to_ask(&self, now: Instant) -> Vec<(Identity, Cells)> {
        (self.doubts.iter())
            .filter(|doubt| doubt.question.is_due(now))
            .map(|doubt| (doubt.id, doubt.cells))
            .collect()
    }

    /// The reader is at the pane: an image left alone is asked about again.
    pub(crate) fn ask_anew(&mut self) {
        for doubt in &mut self.doubts {
            doubt.question.forget_times();
        }
    }

    /// What kitty has not answered at `now`.
    pub(crate) fn unanswered(&self, now: Instant) -> Unanswered {
        Unanswered::of(self.doubts.iter().map(|doubt| &doubt.question), now)
    }

    /// Notes that tmux shows the pane again after hiding it: the images
    /// sent that kitty has not confirmed, cut when the pane went or sent
    /// while it was hidden, asked about or not, are lost, as
    /// [`Ledger::lost_some`] says, and are no longer waited for; they are
    /// noted anew when they are sent again. Whether any was lost; nothing
    /// changes when none was.
    pub(crate) fn lose_away(&mut self) -> bool {
        let lost = self.unconfirmed();
        self.doubts.clear();
        if lost.is_empty() {
            return false;
        }
        self.lost_some(&lost);
        true
    }

    /// The images sent through tmux that kitty has not yet answered for,
    /// which [`Ledger::lose_away`] would take for lost.
    pub(crate) fn unconfirmed(&self) -> Vec<Identity> {
        (self.doubts.iter())
            .filter(|doubt| doubt.sent)
            .map(|doubt| doubt.id)
            .collect()
    }

    /// Notes that a query whether the terminal holds `id` was written at
    /// `now`: its answer is owed.
    pub(crate) fn asked(&mut self, id: Identity, now: Instant) {
        self.owed.retain(|&(_, asked)| may_arrive(asked, now));
        let owed = self.owed_for(id);
        for doubt in (self.doubts.iter_mut()).filter(|doubt| doubt.id == id) {
            doubt.stale = doubt.stale.min(owed);
            doubt.question.ask(now);
        }
        self.owed.push((id, now));
    }

    /// How many answers about `id` are owed.
    fn owed_for(&self, id: Identity) -> usize {
        self.owed.iter().filter(|&&(owed, _)| owed == id).count()
    }

    /// Whether an answer to a check may still arrive at `now`. The rule: an
    /// answer is owed from its query until it is read or
    /// [`LOST`](crate::present::keys::LOST) has gone by, one for each query.
    /// Images taken for lost change nothing, as the pane can come back before
    /// the answers do.
    pub(crate) fn owes_answers(&self, now: Instant) -> bool {
        (self.owed.iter()).any(|&(_, asked)| may_arrive(asked, now))
    }

    /// The terminal answered that it holds `id`: its tries start anew.
    pub(crate) fn held_by_terminal(&mut self, id: Identity) {
        self.again.remove(&id);
    }

    /// Whether `id` may be sent again for being lost: it has had fewer
    /// than [`AGAIN`] tries.
    pub(crate) fn may_try_again(&self, id: Identity) -> bool {
        self.again.get(&id).is_none_or(|&tries| tries < AGAIN)
    }

    /// Whether `id` may be sent again for being lost (fewer than
    /// [`AGAIN`] tries), counting this one when it may.
    pub(crate) fn try_again(&mut self, id: Identity) -> bool {
        if !self.may_try_again(id) {
            return false;
        }
        *self.again.entry(id).or_default() += 1;
        true
    }

    /// The band of `columns` at `cell`, which is on the screen from now
    /// until it is next cleared, if the terminal holds it.
    pub(crate) fn band(&mut self, columns: u16, cell: (u16, u16)) -> Option<Identity> {
        self.shown.insert((columns, cell));
        self.bands.get(&(columns, cell)).copied()
    }

    /// Holds `id` as the band of `columns` at `cell`.
    pub(crate) fn put_band(&mut self, columns: u16, cell: (u16, u16), id: Identity) {
        self.bands.insert((columns, cell), id);
    }

    /// The screen was cleared: no band is on it, and the terminal no
    /// longer holds the bands.
    pub(crate) fn cleared(&mut self) {
        self.shown.clear();
        self.bands.clear();
    }

    /// Whether a band is on the screen.
    pub(crate) fn has_bands(&self) -> bool {
        !self.shown.is_empty()
    }
}

/// The placements of a layout, and those of its parts of pages by the part
/// on any page ([`ReadingKey::without_page`]): what is kept for a part of a
/// page laid out again with a new id moves to the part's new placement,
/// where its pixels are the same.
///
/// [`ReadingKey::without_page`]: crate::typeset::images::ReadingKey::without_page
pub(crate) struct Moves<'a> {
    placed: &'a HashSet<&'a Placement>,
    parts: HashMap<Placement, &'a Placement>,
}

/// `placement` with the page of its part left out; `None` for what is not
/// a part of a page.
fn without_page(placement: &Placement) -> Option<Placement> {
    let key = placement.key.reading()?.without_page();
    Some(Placement {
        key: PlacedKey::Reading(key),
        ..placement.clone()
    })
}

impl<'a> Moves<'a> {
    /// The moves into the layout that places `placed`.
    pub(crate) fn new(placed: &'a HashSet<&'a Placement>) -> Self {
        let parts = (placed.iter())
            .filter_map(|&placement| Some((without_page(placement)?, placement)))
            .collect();
        Moves { placed, parts }
    }

    /// The placement of the layout that shows the part `placement` showed,
    /// when the layout does not place `placement` itself.
    fn to(&self, placement: &Placement) -> Option<&'a Placement> {
        if self.placed.contains(placement) {
            return None;
        }
        self.parts.get(&without_page(placement)?).copied()
    }

    /// Moves what `map` keeps under a placement to the placement that shows
    /// its part in the layout, as [`Moves::to`] gives it. `placement` gives
    /// a key's placement, and `with` the key with another. What a move
    /// would put where something is kept already is not moved: it is given
    /// back.
    pub(crate) fn carry<K: Clone + Eq + Hash, V>(
        &self,
        map: &mut HashMap<K, V>,
        placement: impl Fn(&K) -> &Placement,
        with: impl Fn(&K, &Placement) -> K,
    ) -> Vec<V> {
        let moving: Vec<(K, &Placement)> = (map.keys())
            .filter_map(|key| Some((key.clone(), self.to(placement(key))?)))
            .collect();
        let mut left = Vec::new();
        for (key, to) in moving {
            let Some(value) = map.remove(&key) else {
                continue;
            };
            let moved = with(&key, to);
            match map.contains_key(&moved) {
                true => left.push(value),
                false => {
                    map.insert(moved, value);
                }
            }
        }
        left
    }

    /// [`Moves::carry`] for a map by placement.
    pub(crate) fn carry_placed<V>(&self, map: &mut HashMap<Placement, V>) -> Vec<V> {
        self.carry(map, |placement| placement, |_, to| to.clone())
    }

    /// [`Moves::carry`] for a map by placement and picture.
    pub(crate) fn carry_pictures<V>(&self, map: &mut HashMap<(Placement, ImageKey), V>) -> Vec<V> {
        let with =
            |(_, picture): &(Placement, ImageKey), to: &Placement| (to.clone(), picture.clone());
        self.carry(map, |(placement, _)| placement, with)
    }
}

#[cfg(test)]
mod tests;

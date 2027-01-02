//! The encoder's side of a terminal that holds its images: what is deleted when
//! no longer shown, sent again when lost, and answered.
//!
//! Sending, deleting and checking go through the held part of the adapter
//! contract (`crate::present::adapter::Held`); the ledger keeps what the
//! terminal holds, and this file moves it there and back.

use std::io::{self, Write};
use std::time::Instant;

use super::{Encoder, Scaled, frame_of, held_of};
use crate::present::adapter::{Adapter, Cells, Identity};
use crate::present::question::Unanswered;
use crate::typeset::caps::Capabilities;
use crate::typeset::images::Images;
use crate::typeset::images::size::cell_size;
use crate::typeset::style::Line;

impl Encoder {
    /// Deletes from the terminal the images [`Encoder::keep_views`] let go
    /// that the frame drawn since [`Encoder::start_frame`] did not take
    /// back, and past the budget those it did not draw. Its sends are
    /// written after this: the terminal has the room before they come.
    pub fn delete_unused(&mut self, out: &mut impl Write) -> io::Result<()> {
        // Past the budget, images go that the frame does not draw, even
        // through tmux: they are not on the screen, so there is no cell to
        // wait for.
        let kept = std::mem::take(&mut self.kept);
        self.boxed_page = None;
        if let Some(budget) = self.budget {
            let over = self.ledger.over(budget, 0, &kept);
            self.ledger.let_go(&over);
        }
        let ids = self.ledger.take_unused();
        self.delete(&ids, out)
    }

    /// Deletes `ids`, which nothing holds, from the terminal: those a write
    /// that fails does not delete are put back among the unused.
    fn delete(&mut self, ids: &[Identity], out: &mut impl Write) -> io::Result<()> {
        for (at, id) in ids.iter().enumerate() {
            if let Err(error) = held_of(&mut self.adapter)?.delete(*id, out) {
                self.ledger.unuse(&ids[at..]);
                return Err(error);
            }
            self.ledger.forget(*id);
            self.waits.deleted(*id);
        }
        Ok(())
    }

    /// Tells the encoder that kitty answered the check of image `id`.
    pub fn answered(&mut self, id: Identity) {
        self.ledger.answered(id);
    }

    /// Whether tmux is to be asked where the cursor is after the frame just
    /// written, as images were replaced: its answer lets them go
    /// ([`Encoder::cells_taken`]).
    pub fn ask_about_cells(&mut self) -> bool {
        self.ledger.ask_about_cells()
    }

    /// Tells the encoder that tmux answered where the cursor is, and owes no
    /// later answer: it has taken in the cells of the frames before, and the
    /// images they replaced are deleted now.
    pub fn cells_taken(&mut self, out: &mut impl Write) -> io::Result<()> {
        let ids = self.ledger.cells_taken();
        self.delete(&ids, out)
    }

    /// Asks the terminal at `now` whether it holds image `id`, which covers
    /// `cells`; where the adapter writes a query, its answer is owed.
    pub(crate) fn check(
        &mut self,
        id: Identity,
        cells: Cells,
        now: Instant,
        out: &mut impl Write,
    ) -> io::Result<()> {
        if held_of(&mut self.adapter)?.check(id, cells, out)? {
            self.ledger.asked(id, now);
        }
        Ok(())
    }

    /// Whether an answer to a check of an image may still arrive at `now`.
    pub fn owes_answers(&self, now: Instant) -> bool {
        self.ledger.owes_answers(now)
    }

    /// Tells the encoder that kitty answered it holds image `id`: the
    /// tries to send it again for being lost start anew, so the cap of
    /// [`AGAIN`] means failures in a row.
    pub fn held_by_terminal(&mut self, id: Identity) {
        self.ledger.held_by_terminal(id);
    }

    /// Tells the encoder that the pixels in the images it is given may
    /// have changed, as after a reload: each image is scaled again when it
    /// is next shown, and sent again only when that gives another id. The
    /// stills prepared off the loop are let go, and those that failed or were
    /// refused for room may be prepared again.
    pub fn changed(&mut self) {
        self.ready.clear();
        self.forget_failed();
        self.ledger.changed();
    }

    /// Whether an image was sent through tmux since this was last asked.
    pub fn take_sent_lately(&mut self) -> bool {
        self.ledger.take_sent_lately()
    }

    /// The reader is at rest with `lines` on the screen, behind tmux: the
    /// terminal is to be asked about the images they show too.
    pub fn ask_about_view(&mut self, lines: &[Line], images: &Images, caps: &Capabilities) {
        let view = self.in_view(lines, images, caps);
        self.ledger.ask_about_view(&view);
    }

    /// The reader is at the pane: the images left alone, as the terminal
    /// did not answer about them, are asked about again.
    pub fn ask_anew(&mut self) {
        self.ledger.ask_anew();
    }

    /// Whether there is an image behind tmux to ask the terminal about at
    /// `now`.
    pub fn has_to_ask(&self, now: Instant) -> bool {
        !self.ledger.to_ask(now).is_empty()
    }

    /// What the terminal has not answered at `now` about the images behind
    /// tmux.
    pub(crate) fn unanswered(&self, now: Instant) -> Unanswered {
        self.ledger.unanswered(now)
    }

    /// Asks the terminal at `now` about the images behind tmux that wait for
    /// it: those sent, as tmux drops output for a client that cannot keep up,
    /// and those of the view at rest. tmux passes on what is written now, so
    /// the images replaced whose delete it may have dropped go first.
    pub fn ask_waiting(&mut self, now: Instant, out: &mut impl Write) -> io::Result<()> {
        for id in self.ledger.take_deleted() {
            held_of(&mut self.adapter)?.delete(id, out)?;
        }
        for (id, cells) in self.ledger.to_ask(now) {
            self.check(id, cells, now, out)?;
        }
        Ok(())
    }

    /// The images sent through tmux since this was last asked, with the
    /// cells they were sent for, for a caller that asks about them and waits
    /// for the answers itself, as print mode does. Empty without tmux.
    pub fn take_sent(&mut self) -> Vec<(Identity, Cells)> {
        self.ledger.take_sent()
    }

    /// Sends image `id` again, from `images`, on a terminal with `caps`,
    /// as the terminal answered it does not hold it: a transmission only,
    /// as its placeholders are on the screen. A frame or an inset is sent
    /// by the next draw that shows it: whether one is needed for that, as
    /// the frame may not have changed. Nothing when no placement shows the
    /// image any more, or after [`AGAIN`] tries.
    pub fn send_again(
        &mut self,
        id: Identity,
        images: &Images,
        caps: &Capabilities,
        out: &mut impl Write,
    ) -> io::Result<bool> {
        if !self.ledger.may_try_again(id) {
            return Ok(false);
        }
        let cell = cell_size(caps);
        let placement = self.ledger.placement_of(id, cell);
        if placement.is_none() && self.ledger.holds(id) {
            // A frame, or an inset: the next draw that shows it sends it.
            let again = self.ledger.try_again(id);
            if again {
                self.ledger.unsent(id);
            }
            return Ok(again);
        }
        // Pixels that are gone, or that changed since, are no longer the
        // image's: the next frame sends what it shows.
        let scaled = placement.and_then(|placement| {
            Scaled::new(
                &placement,
                images,
                (&self.pages, &self.overlays),
                cell,
                self.sending.image_run,
                frame_of(&placement, caps),
                &self.still_marks(&placement),
            )
            .ok()
        });
        let Some(scaled) = scaled.filter(|scaled| scaled.id == id) else {
            return Ok(false);
        };
        if !self.ledger.try_again(id) {
            return Ok(false);
        }
        let maker = self.adapter.preparing_still();
        let scaled = scaled.prepared(maker.as_deref(), self.sending.effort)?;
        self.sending(&scaled, caps);
        scaled.send(held_of(&mut self.adapter)?, out, self.sending.effort)?;
        Ok(false)
    }

    /// Sends `scaled` to `out` and marks every still, frame and box with its id
    /// as sent: another placement of the same image has it sent too.
    pub(super) fn send_marked(
        &mut self,
        scaled: &Scaled,
        caps: &Capabilities,
        out: &mut impl Write,
    ) -> io::Result<()> {
        self.ledger.mark_sent(scaled.id);
        self.sending(scaled, caps);
        scaled.send(held_of(&mut self.adapter)?, out, self.sending.effort)
    }

    /// Notes that `scaled` is sent to a terminal with `caps`, to check
    /// that it came when it goes through tmux.
    pub(super) fn sending(&mut self, scaled: &Scaled, caps: &Capabilities) {
        self.ledger
            .sending(scaled.id, scaled.cells, caps.carrier.wraps_graphics);
    }

    /// Tells the encoder that the terminal may have lost the images it was
    /// sent, as tmux drops what goes to a pane that is not shown: each is
    /// sent again when it is next shown.
    pub fn lost(&mut self) {
        self.ledger.lost();
        self.waits.lost_all();
    }

    /// Tells the encoder that tmux shows the pane again after hiding it: the
    /// images it may have dropped, those not yet confirmed, are sent again
    /// when they are next shown, as [`Encoder::lost`] does for all of them.
    /// Whether there were any.
    pub fn lost_away(&mut self) -> bool {
        self.waits.lost(&self.ledger.unconfirmed());
        self.ledger.lose_away()
    }

    /// Deletes from the terminal every image it holds, as when the pager
    /// quits.
    pub fn delete_all(&mut self, out: &mut impl Write) -> io::Result<()> {
        self.start_frame();
        self.waits.lost_all();
        for id in self.ledger.drain() {
            held_of(&mut self.adapter)?.delete(id, out)?;
        }
        Ok(())
    }

    /// Lets go of every image as the pager quits: a terminal that holds
    /// images, as its adapter says, has them deleted, and one that holds
    /// none has nothing to delete, so what is kept is only let go.
    pub fn close(&mut self, out: &mut impl Write) -> io::Result<()> {
        if !self.adapter.holds_images() {
            self.discard_all();
            return Ok(());
        }
        self.delete_all(out)
    }
}

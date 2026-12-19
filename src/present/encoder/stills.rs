//! The stills prepared off the loop, as the encoder lists, takes and lets go of
//! them: a draw sends a placement's still as it was prepared.
//!
//! A placement near the view that shows a loaded raster picture as an image of
//! its own, which the terminal does not hold, is listed as a `StillJob`
//! (`src/typeset/images/build.rs`); the loads prepare it on the CPU lane
//! (`src/load/stills.rs`) and hand back a `ReadyStill`. The encoder keeps it
//! by placement until a draw shows the placement, and sends it then if it is
//! made from what the placement shows now, by its `Signature`; otherwise the
//! draw makes the still on the loop, as it always did. A still is let go once
//! it is sent, when its placement was sent before it came, is no longer near
//! the view or shows another picture, and when the pixels may have changed.
//!
//! The waiting stills hold no more than [`STILL_SHARE`] bytes of payload
//! together, which the pager counts in the budget of pictures
//! ([`Encoder::ready_bytes`]). With the share full no more are listed, and
//! their placements are drawn on the loop; one that comes over the share lets
//! go of the stills farthest from the view first.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use super::{Encoder, Scaled, canvas, cells_of_size, frame_of};
use crate::present::adapter::{Adapter, Identity, PrepareStill, PreparedStill};
use crate::present::ledger::{DEFAULT_IMAGE_BUDGET_MB, MEGABYTE};
use crate::typeset::caps::Capabilities;
use crate::typeset::images::build::{Signature, StillJob};
use crate::typeset::images::size::{Placement, Shows, cell_size};
use crate::typeset::images::{Images, PlacedKey, Source};
use crate::typeset::placements::walk;
use crate::typeset::style::Line;

/// A still prepared off the loop for a placement, what it was made from,
/// and its id.
#[derive(Debug)]
pub struct ReadyStill {
    pub place: Placement,
    pub signature: Signature,
    pub id: Identity,
    pub still: PreparedStill,
}

/// The most bytes of payload the stills prepared off the loop may hold
/// together: an eighth of the default budget of pictures, 256 MB, in the
/// budget's megabytes. A cap, not a reservation: the budget counts only what
/// is held, so without stills the decoded pictures keep all of it.
pub const STILL_SHARE: u64 = DEFAULT_IMAGE_BUDGET_MB * MEGABYTE as u64 / 8;

/// Which stills the share has refused, and where the placements lie.
#[derive(Debug, Default)]
pub(super) struct Share {
    /// The placements near the view at the last listing, the nearest first.
    near: Vec<Placement>,
    /// The placements whose still was let go because the share was full:
    /// not listed again until a still leaves and makes room.
    refused: HashSet<Placement>,
}

/// What the stills prepared off the loop have come to for the placements
/// that wait for them.
#[derive(Debug, Default)]
pub(super) struct Waits {
    /// The placements whose still failed off the loop: drawn on the loop, and
    /// not listed again while they stay near the view and the pixels stay as
    /// they are.
    failed: HashSet<Placement>,
}

impl ReadyStill {
    /// The bytes it holds.
    fn bytes(&self) -> u64 {
        self.still.payload.len() as u64
    }
}

impl Encoder {
    /// The bytes of the stills prepared off the loop that wait for a draw,
    /// which the budget of pictures counts.
    pub fn ready_bytes(&self) -> u64 {
        self.ready.values().map(ReadyStill::bytes).sum()
    }

    /// Lets go of the waiting stills, the farthest from the view first, until
    /// they hold no more than [`STILL_SHARE`].
    fn trim_share(&mut self) {
        while self.ready_bytes() > STILL_SHARE {
            let far = |place: &Placement| {
                (self.share.near.iter())
                    .position(|near| near == place)
                    .unwrap_or(usize::MAX)
            };
            let Some(farthest) = self.ready.keys().max_by_key(|place| far(place)).cloned() else {
                return;
            };
            self.ready.remove(&farthest);
            self.share.refused.insert(farthest);
        }
    }

    /// What makes a still ready to send off the loop, for an adapter that
    /// has it.
    pub fn preparing_still(&self) -> Option<Arc<dyn PrepareStill>> {
        self.adapter.preparing_still()
    }

    /// The stills to prepare off the loop for the placements of `lines`, of
    /// which `visible` are in view: one for each placement of a whole line
    /// that shows a loaded raster picture as an image of its own, that the
    /// terminal does not hold and that has no still waiting. A still waiting
    /// whose placement is not listed, or is listed anew, is let go. The
    /// list names every still wanted, those under way too, so that the
    /// loads stop the others.
    pub fn still_jobs(
        &mut self,
        lines: &[Line],
        visible: Range<usize>,
        images: &Images,
        caps: &Capabilities,
    ) -> Vec<(Placement, StillJob)> {
        if self.adapter.preparing_still().is_none() {
            self.ready.clear();
            return Vec::new();
        }
        let mut wanted = Vec::new();
        let (mut waiting, mut near) = (HashSet::new(), Vec::new());
        for placed in walk(lines, visible) {
            // An embed in a line of text is drawn on the loop.
            let placement = placed.placement;
            if placed.row.is_none() || self.held(placement, images, caps).is_some() {
                continue;
            }
            let Some(job) = self.still_job(placement, images, caps) else {
                continue;
            };
            near.push(placement.clone());
            match self.ready.get(placement) {
                Some(ready) if ready.signature == job.signature() => {
                    waiting.insert(placement.clone());
                }
                _ => wanted.push((placement.clone(), job)),
            }
        }
        let waited = self.ready.len();
        self.ready.retain(|place, _| waiting.contains(place));
        if self.ready.len() < waited {
            // Room came when a still left.
            self.share.refused.clear();
        }
        self.share.refused.retain(|place| near.contains(place));
        self.waits.failed.retain(|place| near.contains(place));
        self.share.near = near;
        self.trim_share();
        // With the share full, none is listed, and its placement is drawn on
        // the loop.
        if self.ready_bytes() >= STILL_SHARE {
            return Vec::new();
        }
        let (refused, failed) = (&self.share.refused, &self.waits.failed);
        wanted.retain(|(place, _)| !refused.contains(place) && !failed.contains(place));
        wanted
    }

    /// Tells that the still of `place` failed off the loop: the placement is
    /// drawn on the loop, and its still is not listed again until it leaves
    /// the near lines or the pixels may have changed.
    pub fn still_failed(&mut self, place: Placement) {
        self.waits.failed.insert(place);
    }

    /// Forgets the stills that failed, as the pixels may have changed.
    pub(super) fn forget_failed(&mut self) {
        self.waits.failed.clear();
    }

    /// Takes `ready`, a still that came from off the loop, to send when its
    /// placement is drawn; it is let go when the terminal already holds the
    /// placement, or when it is not made from what the placement shows now.
    pub fn take_ready(&mut self, ready: ReadyStill, images: &Images, caps: &Capabilities) {
        let place = &ready.place;
        if self.held(place, images, caps).is_some() {
            return;
        }
        let now = self
            .still_job(place, images, caps)
            .map(|job| job.signature());
        if now.as_ref() == Some(&ready.signature) {
            self.ready.insert(place.clone(), ready);
            self.trim_share();
        }
    }

    /// How many stills prepared off the loop wait for a draw.
    #[cfg(test)]
    pub fn ready_stills(&self) -> usize {
        self.ready.len()
    }

    /// The still prepared off the loop for `placement`, when it is made from
    /// what `placement` shows now: taken, and let go either way.
    pub(super) fn take_prepared(
        &mut self,
        placement: &Placement,
        images: &Images,
        caps: &Capabilities,
    ) -> Option<Scaled> {
        let ready = self.ready.remove(placement)?;
        // Room came when a still left.
        self.share.refused.clear();
        let job = self.still_job(placement, images, caps)?;
        (ready.signature == job.signature()).then(|| {
            let cells = cells_of_size(placement.size);
            Scaled::prepared_off_the_loop(ready.id, cells, ready.still)
        })
    }

    /// What the still of `placement` is made from, from `images`, when it is
    /// one that is prepared off the loop: a loaded raster picture shown as an
    /// image of its own, with no mark of an animation on it.
    fn still_job(
        &self,
        placement: &Placement,
        images: &Images,
        caps: &Capabilities,
    ) -> Option<StillJob> {
        let PlacedKey::Image(key) = &placement.key else {
            return None;
        };
        if placement.shows != Shows::Image || !self.states_in(placement, images).is_empty() {
            return None;
        }
        let Some(Ok(Source::Raster(picture))) = images.get(key) else {
            return None;
        };
        let (size, cell) = (placement.size, cell_size(caps));
        Some(StillJob {
            picture: Arc::clone(picture),
            size: (size.width, size.height),
            at: (i64::from(placement.at.0), i64::from(placement.at.1)),
            canvas: canvas(size, cell),
            selected: frame_of(placement, caps),
            cell,
            run: self.sending.image_run,
            effort: self.sending.effort,
        })
    }
}

#[cfg(test)]
mod tests;

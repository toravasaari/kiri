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

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use super::{Encoder, Scaled, canvas, cells_of_size, frame_of};
use crate::present::adapter::{Adapter, Identity, PrepareStill, PreparedStill};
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

impl Encoder {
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
        let mut jobs = Vec::new();
        let mut waiting = HashSet::new();
        for placed in walk(lines, visible) {
            // An embed in a line of text is drawn on the loop.
            let placement = placed.placement;
            if placed.row.is_none() || self.held(placement, images, caps).is_some() {
                continue;
            }
            let Some(job) = self.still_job(placement, images, caps) else {
                continue;
            };
            match self.ready.get(placement) {
                Some(ready) if ready.signature == job.signature() => {
                    waiting.insert(placement.clone());
                }
                _ => jobs.push((placement.clone(), job)),
            }
        }
        self.ready.retain(|place, _| waiting.contains(place));
        jobs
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

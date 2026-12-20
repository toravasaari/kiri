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
//! The waiting stills hold no more than [`still_share`] bytes of payload
//! together, which the pager counts in the budget of pictures
//! ([`Encoder::ready_bytes`]). With the share full no more are listed, and
//! their placements are drawn on the loop; one that comes over the share lets
//! go of the stills farthest from the view first, and is listed again only
//! when its size fits the room a still leaves.
//!
//! A picture's first showing waits for its still: a placement in view whose
//! still is listed and under way, of a picture for whose key the terminal
//! holds nothing now, is drawn as empty cells, and the loop draws it again
//! once its still has come or failed ([`Encoder::waits_for_still`]). What the
//! terminal holds by picture key is kept here, in step with what is sent,
//! deleted and lost; a resize or a selection of a picture shown finds it held
//! and is drawn on the loop at once.
//!
//! The ledger does not keep this record: it keys its stills by placement and
//! its frames by placement, picture and frame number, and it finds a picture's
//! ids only among its animation frames, so it has no lookup of a picture's
//! stills by key. A resize's take-back needs the ids the ledger keeps, and the
//! test `a_picture_whose_resized_still_the_budget_deleted_waits_as_a_first_showing`
//! pins what a deleted still of a resized picture leaves behind. Six call sites
//! keep the record in step: `terminal_holds` adds an id; `let_go` and `delete`
//! (`held.rs`) remove a deleted one; `lost_away` (`held.rs`) removes the ids
//! that may be lost; `lost` and `delete_all` (`held.rs`) clear it.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use super::{Encoder, Scaled, canvas, cells_of_size, frame_of};
use crate::base::budget::{self, Candidate};
use crate::present::adapter::{Adapter, Identity, PrepareStill, PreparedStill};
use crate::present::ledger::{DEFAULT_IMAGE_BUDGET_MB, MEGABYTE};
use crate::typeset::caps::Capabilities;
use crate::typeset::images::build::{Signature, StillJob};
use crate::typeset::images::size::{Placement, Shows, cell_size};
use crate::typeset::images::{ImageKey, Images, PlacedKey, Source};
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
/// together, for a budget of pictures of `budget` bytes: 32 MB, and never
/// more than an eighth of the budget, which makes 32 MB at the default
/// 256 MB. A cap, not a reservation: the budget counts only what is held, so
/// without stills the decoded pictures keep all of it.
pub fn still_share(budget: u64) -> u64 {
    (32 * MEGABYTE as u64).min(budget / 8)
}

/// Which stills the share has refused, and where the placements lie.
#[derive(Debug)]
pub(super) struct Share {
    /// The most bytes the waiting stills may hold ([`still_share`]).
    limit: u64,
    /// The placements near the view at the last listing, the nearest first.
    near: Vec<Placement>,
    /// The placements whose still was let go because the share was full, with
    /// the bytes it held: not listed again until it fits in the room left.
    refused: HashMap<Placement, u64>,
}

impl Default for Share {
    fn default() -> Self {
        Self {
            limit: still_share(DEFAULT_IMAGE_BUDGET_MB * MEGABYTE as u64),
            near: Vec::new(),
            refused: HashMap::new(),
        }
    }
}

/// What the stills prepared off the loop have come to for the placements
/// that wait for them.
#[derive(Debug, Default)]
pub(super) struct Waits {
    /// The placements whose still was listed at the last listing and has not
    /// come since: under way off the loop.
    listed: HashSet<Placement>,
    /// The placements whose still failed off the loop: drawn on the loop, and
    /// not listed again while they stay near the view and the pixels stay as
    /// they are.
    failed: HashSet<Placement>,
    /// The ids of the stills the terminal holds for each picture, by its key:
    /// sent and neither deleted nor lost since.
    held: HashMap<ImageKey, HashSet<Identity>>,
    /// Whether a placement waited for its still in the frame drawn last.
    waited: bool,
}

impl Waits {
    /// The terminal holds `id` for the picture `key`.
    pub(super) fn hold(&mut self, key: &ImageKey, id: Identity) {
        self.held.entry(key.clone()).or_default().insert(id);
    }

    /// The terminal deleted `id`.
    pub(super) fn deleted(&mut self, id: Identity) {
        self.lost(&[id]);
    }

    /// The terminal may have lost `ids`.
    pub(super) fn lost(&mut self, ids: &[Identity]) {
        self.held.retain(|_, held| {
            held.retain(|id| !ids.contains(id));
            !held.is_empty()
        });
    }

    /// The terminal may have lost every image, or deleted them.
    pub(super) fn lost_all(&mut self) {
        self.held.clear();
    }

    /// A frame starts: no placement has waited in it yet.
    pub(super) fn start_frame(&mut self) {
        self.waited = false;
    }
}

impl ReadyStill {
    /// The bytes it holds.
    fn bytes(&self) -> u64 {
        self.still.payload.len() as u64
    }
}

impl Encoder {
    /// Sets the budget of pictures, in bytes, that the share of the waiting
    /// stills is counted from ([`still_share`]).
    pub fn set_image_budget(&mut self, bytes: u64) {
        self.share.limit = still_share(bytes);
    }

    /// The bytes of the stills prepared off the loop that wait for a draw,
    /// which the budget of pictures counts.
    pub fn ready_bytes(&self) -> u64 {
        self.ready.values().map(ReadyStill::bytes).sum()
    }

    /// Lets go of the waiting stills, the farthest from the view first, until
    /// they hold no more than [`still_share`].
    fn trim_share(&mut self) {
        let near = &self.share.near;
        let candidates = (self.ready.iter().enumerate())
            .map(|(tie, (place, ready))| Candidate {
                key: place.clone(),
                bytes: ready.bytes(),
                // The nearest has the largest number; one not near has 0.
                used: near
                    .iter()
                    .position(|other| other == place)
                    .map_or(0, |pos| (near.len() - pos) as u64),
                near: false,
                tie: tie as u32,
            })
            .collect();
        for place in budget::over(self.ready_bytes(), self.share.limit, candidates) {
            let bytes = self.ready.remove(&place).map_or(0, |ready| ready.bytes());
            self.share.refused.insert(place, bytes);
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
            self.waits.listed.clear();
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
        self.ready.retain(|place, _| waiting.contains(place));
        self.share.refused.retain(|place, _| near.contains(place));
        self.waits.failed.retain(|place| near.contains(place));
        self.share.near = near;
        self.trim_share();
        // With the share full, none is listed, and its placement is drawn on
        // the loop.
        if self.ready_bytes() >= self.share.limit {
            self.waits.listed.clear();
            return Vec::new();
        }
        // A refused still is listed again when it fits the room left.
        let room = self.share.limit - self.ready_bytes();
        let (refused, failed) = (&self.share.refused, &self.waits.failed);
        let fits = |place: &Placement| refused.get(place).is_none_or(|bytes| *bytes <= room);
        wanted.retain(|(place, _)| fits(place) && !failed.contains(place));
        self.waits.listed = wanted.iter().map(|(place, _)| place.clone()).collect();
        wanted
    }

    /// Tells that the still of `place` failed off the loop: the placement is
    /// drawn on the loop, and its still is not listed again until it leaves
    /// the near lines or the pixels may have changed.
    pub fn still_failed(&mut self, place: Placement) {
        self.waits.listed.remove(&place);
        self.waits.failed.insert(place);
    }

    /// Whether `placement`, which a row in view shows, waits for its still
    /// instead of being drawn: it is listed and under way off the loop, and
    /// the terminal holds nothing for that picture's key now, which makes
    /// this its first showing. Its cells are then written empty. A listed
    /// placement shows a loaded raster picture, as [`Encoder::still_jobs`]
    /// lists no other and runs at the start of each draw, with the pictures
    /// the draw writes. One whose still is not under way, such as one the
    /// share refused, one that failed, or any when kiri prints without the
    /// pager, is drawn on the loop.
    pub fn waits_for_still(&mut self, placement: &Placement) -> bool {
        let PlacedKey::Image(key) = &placement.key else {
            return false;
        };
        let waits = self.waits.listed.contains(placement)
            && !self.ready.contains_key(placement)
            && !self.waits.held.contains_key(key);
        self.waits.waited |= waits;
        waits
    }

    /// Whether a placement in view waited for its still in the frame drawn
    /// last, so that the loop looks for the still within a frame.
    pub fn waited(&self) -> bool {
        self.waits.waited
    }

    /// Notes that the terminal holds `id` as the still of `placement`, for
    /// the picture it shows.
    pub(super) fn terminal_holds(&mut self, placement: &Placement, id: Identity) {
        if let PlacedKey::Image(key) = &placement.key {
            self.waits.hold(key, id);
        }
    }

    /// Forgets the stills that failed and the sizes of those refused, as the
    /// pixels may have changed.
    pub(super) fn forget_failed(&mut self) {
        self.waits.failed.clear();
        self.share.refused.clear();
    }

    /// Takes `ready`, a still that came from off the loop, to send when its
    /// placement is drawn; it is let go when the terminal already holds the
    /// placement, or when it is not made from what the placement shows now.
    pub fn take_ready(&mut self, ready: ReadyStill, images: &Images, caps: &Capabilities) {
        let place = &ready.place;
        // It is no longer under way, whether it is taken or not.
        self.waits.listed.remove(place);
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

//! Documents that come for files of the stream while the pager shows it, as
//! the pages of a PDF that had not opened when the pager did: when they are
//! taken in.
//!
//! What came waits here until the loop takes it in ([`State::take_arrivals`]),
//! all of it in one round, which lays only those files out again. The rule:
//!
//! - It waits while a view is open over the stream, for the way back.
//! - It waits while a key does: the loop takes it in only when a read that
//!   does not wait gives no key.
//! - After a round that took some in, the next ones wait for [`GAP`], or for
//!   [`TIMES`] times as long as that round took, whichever is longer. So
//!   files that come one after the other take no more than a tenth of the
//!   time, however long the stream is, and the keys the rest.
//!
//! What a file that is replaced does to the reader's place is in `replaced.rs`.

use std::time::{Duration, Instant};

use crate::session::replaced::Replaced;
use crate::session::state::State;

/// The least time between a round that took files in and the next one.
pub(crate) const GAP: Duration = Duration::from_millis(200);

/// How many times as long as a round that took files in the next one waits.
const TIMES: u32 = 10;

/// The files that came and are not taken in yet, and when they may be.
#[derive(Debug, Default)]
pub(crate) struct Arrivals {
    came: Vec<Replaced>,
    /// When the round that takes files in began, until it waits for keys.
    began: Option<Instant>,
    /// When the next ones may be taken in, once some were.
    due: Option<Instant>,
}

impl Arrivals {
    /// `files` show other documents from now on.
    pub(crate) fn came(&mut self, files: impl IntoIterator<Item = Replaced>) {
        self.came.extend(files);
    }

    /// The pager waits for keys at `now`: a round that took files in has shown
    /// them.
    pub(crate) fn shown(&mut self, now: Instant) {
        if let Some(began) = self.began.take() {
            let took = now.saturating_duration_since(began);
            self.due = Some(now + GAP.max(took * TIMES));
        }
    }
}

impl State {
    /// How long after `now` the files that came may be taken in; `None` when
    /// none came, and while a view is open over the stream.
    pub(crate) fn arrivals_left(&self, now: Instant) -> Option<Duration> {
        if self.arrivals.came.is_empty() || self.deck.document().is_some() {
            return None;
        }
        let due = self.arrivals.due;
        Some(due.map_or(Duration::ZERO, |due| due.saturating_duration_since(now)))
    }

    /// The files that came, all of them, for the round that begins at `now`;
    /// none when they are to wait.
    pub(crate) fn take_arrivals(&mut self, now: Instant) -> Vec<Replaced> {
        if self.arrivals_left(now) != Some(Duration::ZERO) {
            return Vec::new();
        }
        self.arrivals.began = Some(now);
        std::mem::take(&mut self.arrivals.came)
    }
}

#[cfg(test)]
mod tests;

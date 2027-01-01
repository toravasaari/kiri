//! When the reader has rested, and what the terminal is then asked about:
//! the images of the view after a move, and behind tmux those sent since.
//!
//! It keeps times only. Which images there are to ask about is the ledger's
//! (`src/present/ledger.rs`), and the loop asks (`src/pager/away.rs`).

use std::time::{Duration, Instant};

use crate::session::state::REST;

/// The rest of the reader.
#[derive(Debug, Default)]
pub(crate) struct Rest {
    /// When the reader has rested for [`REST`], if something is to be asked
    /// then.
    due: Option<Instant>,
    /// Whether the view moved since it was last asked about.
    moved: bool,
}

impl Rest {
    /// The view moved at `now`, or is another one: it is asked about
    /// [`REST`] later, unless something moves it before.
    pub(crate) fn moved(&mut self, now: Instant) {
        self.due = Some(now + REST);
        self.moved = true;
    }

    /// Something else is to be asked at the next rest, such as about an
    /// image sent: one that runs is not put off, or an animation that sends
    /// its frames would put it off for as long as it does.
    pub(crate) fn start(&mut self, now: Instant) {
        self.due.get_or_insert(now + REST);
    }

    /// Whether the rest time has come at `now`, which it does only once, and
    /// then whether the view is to be asked about.
    pub(crate) fn take(&mut self, now: Instant) -> Option<bool> {
        self.due.take_if(|due| now >= *due)?;
        Some(std::mem::take(&mut self.moved))
    }

    /// How long is left at `now` until the rest time comes.
    pub(crate) fn left(&self, now: Instant) -> Option<Duration> {
        self.due.map(|due| due.saturating_duration_since(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_move_puts_off_a_rest_that_runs() {
        let now = Instant::now();
        let after = |millis| now + Duration::from_millis(millis);
        let mut rest = Rest::default();
        rest.start(now);
        rest.start(after(200));
        assert_eq!(rest.take(after(299)), None);
        // Nothing moved: the view is not asked about.
        assert_eq!(rest.take(after(300)), Some(false));
        assert_eq!(rest.take(after(301)), None, "once");
        rest.start(after(400));
        rest.moved(after(500));
        rest.start(after(600));
        assert_eq!(rest.take(after(799)), None);
        assert_eq!(rest.take(after(800)), Some(true));
    }
}

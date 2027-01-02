//! When the reader has rested, and what the terminal is then asked about.
//!
//! That is the images of the view after a move, and behind tmux those sent
//! since and the size of the cells when tmux does not know it. This file keeps
//! times, and whether the reader is at the pane. Which images there are to ask
//! about is the ledger's (`src/present/ledger.rs`), and the loop asks
//! (`src/pager/away.rs`).

use std::time::{Duration, Instant};

use crate::present::question::{Question, Unanswered};
use crate::session::state::REST;

/// The rest of the reader.
#[derive(Debug, Default)]
pub(crate) struct Rest {
    /// When the reader has rested for [`REST`], if something is to be asked
    /// then.
    due: Option<Instant>,
    /// Whether the view moved since it was last asked about.
    moved: bool,
    /// What the terminal had not answered when it was last asked, behind
    /// tmux: a key typed starts the rest for what waits, and time does for
    /// what is lost.
    unanswered: Unanswered,
    /// Whether a key was typed or the focus came back since
    /// [`Rest::take_at_pane`] last asked.
    at_pane: bool,
    /// Whether the focus went, and neither it nor a key came since. It is
    /// kept apart from `State::focus` (`src/session/state.rs`) on purpose: a
    /// key typed ends this, but must not make that one "in", or the next
    /// focus coming back would not look for the images lost meanwhile.
    away: bool,
    /// The question to the terminal about the size of its cells behind tmux,
    /// until it is answered: it is what may have to be asked again. The
    /// decoder's `cells` (`src/present/keys.rs`) counts the answers on their
    /// way instead, also those to earlier questions.
    cells: Option<Question>,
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

    /// The focus came back at `now`, or went.
    pub(crate) fn focus(&mut self, back: bool, now: Instant) {
        self.away = !back;
        if back {
            self.at_pane = true;
            self.moved(now);
        }
    }

    /// A key was typed in the pane at `now`: it has the focus, whatever was
    /// reported. Without `focus-events` tmux reports only what its overlays
    /// do, and a popup that picks another pane leaves no focus coming back.
    pub(crate) fn typed(&mut self, now: Instant) {
        self.away = false;
        self.at_pane = true;
        if self.unanswered.waits {
            self.start(now);
        }
    }

    /// Where the focus is is not known any more, as after the terminal was
    /// given away.
    pub(crate) fn forget_focus(&mut self) {
        self.away = false;
    }

    /// Whether the focus is known to be elsewhere.
    pub(crate) fn is_away(&self) -> bool {
        self.away
    }

    /// Whether a key was typed or the focus came back since this was last
    /// asked: what was left alone is then asked again.
    pub(crate) fn take_at_pane(&mut self) -> bool {
        let at_pane = std::mem::take(&mut self.at_pane);
        if at_pane && let Some(cells) = &mut self.cells {
            cells.forget_times();
        }
        at_pane
    }

    /// The size of the cells may have changed at `now`: the terminal is to be
    /// asked, at the next rest unless it is before.
    pub(crate) fn want_cells(&mut self, now: Instant) {
        self.cells = Some(Question::default());
        self.start(now);
    }

    /// Whether the size of the cells is to be asked at `now`.
    pub(crate) fn wants_cells(&self, now: Instant) -> bool {
        self.cells.is_some_and(|cells| cells.is_due(now))
    }

    /// The terminal was asked for the size of its cells at `now`.
    pub(crate) fn asked_cells(&mut self, now: Instant) {
        if let Some(cells) = &mut self.cells {
            cells.ask(now);
        }
    }

    /// tmux knows the size of the cells.
    pub(crate) fn told_cells(&mut self) {
        self.cells = None;
    }

    /// The terminal answered what the size of its cells is, and `owes` another
    /// such answer or not. A question that was not asked yet, or whose answer
    /// is still owed, stays: this one is to a question before it.
    pub(crate) fn answered_cells(&mut self, owes: bool) {
        self.cells.take_if(|cells| cells.was_asked() && !owes);
    }

    /// The terminal was asked at `now`, or could not be, and `images` is what
    /// it has not answered about those.
    pub(crate) fn asked(&mut self, images: Unanswered, now: Instant) {
        self.unanswered = images.and(Unanswered::of(self.cells.iter(), now));
    }

    /// The time is `now`: an answer that is lost by then starts the rest.
    pub(crate) fn tick(&mut self, now: Instant) {
        if self.unanswered.lapse.take_if(|at| now > *at).is_some() {
            self.start(now);
        }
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

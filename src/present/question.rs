//! When a question to the terminal behind tmux is asked, and asked again: its
//! answer may never come, and it may have to wait until it can be asked.
//!
//! What is asked about is the ledger's (`src/present/ledger.rs`), and when the
//! reader has rested is `src/session/rest.rs`'s.

use std::time::Instant;

use crate::present::keys::{LOST, may_arrive};

/// How many times an image is sent again at most for being lost, and how many
/// times the terminal is asked a question that it does not answer.
pub const AGAIN: u8 = 3;

/// A question to the terminal behind tmux, which may have to wait until it
/// can be asked, and whose answer may never come: tmux swallows a question in
/// copy mode and under its command prompt, and the answer under a menu. It
/// then waits again, up to [`AGAIN`] times.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Question {
    /// When it was last asked.
    asked: Option<Instant>,
    /// Whether it is to be asked anew though an answer may still arrive.
    anew: bool,
    /// How many times it was asked since something last told that the reader
    /// is at the pane.
    times: u8,
}

impl Question {
    /// Whether it was ever asked: an answer that comes is then its own.
    pub(crate) fn was_asked(&self) -> bool {
        self.asked.is_some()
    }

    /// Whether it waits at `now`: it was not asked yet, or is to be asked
    /// anew, or its answer is lost.
    pub(crate) fn waits(&self, now: Instant) -> bool {
        self.anew || (self.asked).is_none_or(|asked| !may_arrive(asked, now))
    }

    /// Whether it is to be asked at `now`, and not left alone for the
    /// answers that never came.
    pub(crate) fn is_due(&self, now: Instant) -> bool {
        self.waits(now) && self.times < AGAIN
    }

    /// It is to be asked again, as the answer may be another one by now.
    pub(crate) fn renew(&mut self) {
        self.anew = true;
    }

    /// The reader is at the pane: it may be asked as many times as at first.
    pub(crate) fn forget_times(&mut self) {
        self.times = 0;
    }

    /// It was asked at `now`.
    pub(crate) fn ask(&mut self, now: Instant) {
        self.asked = Some(now);
        self.anew = false;
        self.times = self.times.saturating_add(1);
    }

    /// When its answer is lost, unless it waits at `now` already.
    fn lapses(&self, now: Instant) -> Option<Instant> {
        self.asked
            .filter(|_| !self.waits(now))
            .map(|asked| asked + LOST)
    }
}

/// What the terminal has not answered of some questions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Unanswered {
    /// Whether one waits to be asked, or was left alone.
    pub(crate) waits: bool,
    /// When the first of the answers on their way is lost.
    pub(crate) lapse: Option<Instant>,
}

impl Unanswered {
    /// What of `questions` is not answered at `now`.
    pub(crate) fn of<'a>(questions: impl Iterator<Item = &'a Question>, now: Instant) -> Self {
        questions.fold(Self::default(), |all, question| {
            all.and(Self {
                waits: question.waits(now),
                lapse: question.lapses(now),
            })
        })
    }

    /// What of these questions and `others` is not answered.
    pub(crate) fn and(self, others: Self) -> Self {
        Self {
            waits: self.waits || others.waits,
            lapse: match (self.lapse, others.lapse) {
                (Some(one), Some(other)) => Some(one.min(other)),
                (one, other) => one.or(other),
            },
        }
    }
}

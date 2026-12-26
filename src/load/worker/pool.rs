//! The pool of a run's workers: the places, of which each worker that lives
//! holds one, the idle workers, and the requests that wait for one.
//!
//! The handles of a run share the pool, each through a [`Seat`]. A request
//! takes a worker out of it, and the handle puts the worker back when the
//! request is done, so no handle touches the worker of another while it works.
//! The rule:
//!
//! 1. No more than [`MOST_ALIVE`] workers hold a place. A place is held from
//!    before its worker starts until its process is reaped, however it ends.
//! 2. A request takes the idle worker of its own handle, or else a free place,
//!    or else the place of the worker that has been idle the longest, which is
//!    ended for it. So none waits while a worker is idle or a place is free,
//!    but for those that go before it.
//! 3. Of the requests that wait, only the first in [`Rank`] takes anything, of
//!    the same rank the one that came first: a place that is freed goes to it.
//! 4. No worker that works on a wanted page is ended for a place. One whose
//!    page was stopped, and has run over a while, is ended when a wanted page
//!    waits here ([`Seat::holds_up_a_page`]).
//!
//! What frees a place or puts a worker back wakes the first in rank. A stop
//! and a reload wake nothing, so a request that waits also looks again every
//! [`SLICE`]. An end wakes the handle's own request ([`Seat::wake`]).
//!
//! No worker is ended with the pool locked: ending one waits for its process,
//! and gives back its place, which takes the lock.

use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};
use std::time::Duration;

use super::running::Running;
use crate::base::lock::lock;

/// The workers of a run that live at once, at most.
pub(crate) const MOST_ALIVE: usize = 4;

/// How long a request waits before it looks again at whether it is still to be
/// done and how far it is in the order.
const SLICE: Duration = Duration::from_millis(50);

/// How soon a request that waits is to have a place: the least goes first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Rank {
    /// A page, by its place in the order of the loads, the last when it has
    /// none.
    Page(usize),
    /// An open, by the number of its file.
    Open(usize),
    /// A slice of an outline.
    Outline,
}

/// The pool of a run. A clone is the same pool.
#[derive(Clone, Default)]
pub(crate) struct WorkerPool(Arc<Mutex<Places>>);

#[cfg(test)]
impl WorkerPool {
    /// How many requests wait for a worker or a place.
    pub(super) fn waiting(&self) -> usize {
        lock(&self.0).waiting.len()
    }
}

/// The places and who waits for one.
#[derive(Default)]
struct Places {
    /// The places held, by idle workers and by those at work.
    held: usize,
    /// The idle workers, each with the number of its seat, the one put back
    /// longest ago first. A seat has one at most.
    idle: Vec<(u64, Running)>,
    /// One at most for a seat.
    waiting: Vec<Waiter>,
    /// The number of the next seat, and of the next to wait.
    next: u64,
}

/// A request that waits.
struct Waiter {
    seat: u64,
    rank: Rank,
    /// Less than that of those that came after it.
    came: u64,
    /// Told when it is the first in rank and there is something to take.
    woken: Arc<Condvar>,
}

/// What a look at the places gave.
enum Look {
    /// The idle worker of the seat's own.
    Own(Running),
    /// A place that was free.
    Free,
    /// The worker of another seat, to be ended for its place.
    Other(Running),
    /// Nothing, and there is nothing to wait for: the seat has no worker, and
    /// the request may not start one.
    Refused,
    /// Nothing yet.
    Wait,
}

/// What a request took.
pub(super) enum Took {
    /// The worker its handle put back.
    Own(Box<Running>),
    /// A place for a new worker.
    Place(Place),
    /// Nothing: it is no longer to be done, or it may start no worker and its
    /// handle has none.
    Nothing,
}

/// A place for one worker, given back when it is dropped.
pub(super) struct Place(Weak<Mutex<Places>>);

impl Drop for Place {
    fn drop(&mut self) {
        // The pool may have ended before its last worker.
        if let Some(places) = self.0.upgrade() {
            let mut places = lock(&places);
            places.held -= 1;
            places.wake();
        }
    }
}

impl Places {
    /// The first in rank of those that wait.
    fn first(&self) -> Option<&Waiter> {
        (self.waiting.iter()).min_by_key(|waiter| (waiter.rank, waiter.came))
    }

    /// Whether there is anything to take.
    fn any(&self) -> bool {
        self.held < MOST_ALIVE || !self.idle.is_empty()
    }

    /// Wakes the first in rank when there is something to take: called after
    /// every change of what there is, of who waits and of their ranks.
    fn wake(&self) {
        if self.any()
            && let Some(first) = self.first()
        {
            first.woken.notify_one();
        }
    }

    /// The idle worker of `seat`, taken out.
    fn own(&mut self, seat: u64) -> Option<Running> {
        let at = self.idle.iter().position(|(of, _)| *of == seat)?;
        Some(self.idle.remove(at).1)
    }

    /// Looks for a worker or a place for the request of `seat`, of the rank
    /// `rank` now, which may start a worker if `new`. It waits, to be told by
    /// `woken`, only after [`Look::Wait`].
    fn look(&mut self, seat: u64, rank: Rank, new: bool, woken: &Arc<Condvar>) -> Look {
        match self.waiting.iter_mut().find(|waiter| waiter.seat == seat) {
            Some(waiter) => waiter.rank = rank,
            None => {
                let came = self.number();
                self.waiting.push(Waiter {
                    seat,
                    rank,
                    came,
                    woken: Arc::clone(woken),
                });
            }
        }
        let first = self.first().is_some_and(|waiter| waiter.seat == seat);
        let look = if !new && !self.idle.iter().any(|(of, _)| *of == seat) {
            Look::Refused
        } else if !first || !self.any() {
            Look::Wait
        } else if let Some(own) = self.own(seat) {
            Look::Own(own)
        } else if self.held < MOST_ALIVE {
            self.held += 1;
            Look::Free
        } else {
            Look::Other(self.idle.remove(0).1)
        };
        match look {
            // Its rank may have changed, and another be the first now.
            Look::Wait if first => {}
            Look::Wait => self.wake(),
            _ => self.leave(seat),
        }
        look
    }

    /// The request of `seat` waits no more.
    fn leave(&mut self, seat: u64) {
        self.waiting.retain(|waiter| waiter.seat != seat);
        self.wake();
    }

    /// A number that was not given before.
    fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
}

impl WorkerPool {
    /// The seat of a handle whose document is the file numbered `file` of the
    /// run, by which its opens are ranked. Each call gives another seat.
    pub(crate) fn seat(&self, file: usize) -> Seat {
        Seat {
            number: lock(&self.0).number(),
            places: Arc::clone(&self.0),
            file,
        }
    }
}

/// A handle's own part in the pool. The handle takes its idle worker out
/// before it ends ([`Seat::end_idle`]).
pub(crate) struct Seat {
    places: Arc<Mutex<Places>>,
    number: u64,
    file: usize,
}

impl Seat {
    /// The rank of an open of this seat's document.
    pub(super) fn open(&self) -> Rank {
        Rank::Open(self.file)
    }

    /// Takes this seat's idle worker, or a place for a new one if `new`, and
    /// waits for its turn by `rank`, asked at each look. What waits gives up
    /// once it is `over`.
    pub(super) fn take(&self, new: bool, rank: impl Fn() -> Rank, over: impl Fn() -> bool) -> Took {
        self.take_looking(new, rank, over, SLICE)
    }

    /// [`Seat::take`], looking again after `slice`.
    fn take_looking(
        &self,
        new: bool,
        rank: impl Fn() -> Rank,
        over: impl Fn() -> bool,
        slice: Duration,
    ) -> Took {
        let woken = Arc::default();
        loop {
            // Asked with the pool not locked, since both may take other locks.
            let now = rank();
            let mut places = lock(&self.places);
            let look = places.look(self.number, now, new, &woken);
            if matches!(look, Look::Wait) {
                let waited = woken.wait_timeout(places, slice);
                drop(waited.unwrap_or_else(PoisonError::into_inner));
                if over() {
                    lock(&self.places).leave(self.number);
                    return Took::Nothing;
                }
                continue;
            }
            drop(places);
            return match look {
                Look::Own(own) => Took::Own(Box::new(own)),
                Look::Free => Took::Place(Place(Arc::downgrade(&self.places))),
                Look::Other(other) => Took::Place(other.into_place()),
                Look::Refused | Look::Wait => Took::Nothing,
            };
        }
    }

    /// Puts back `running`, this seat's, which is idle from now on.
    pub(super) fn put_back(&self, running: Running) {
        let mut places = lock(&self.places);
        places.idle.push((self.number, running));
        places.wake();
    }

    /// Ends this seat's idle worker, unless there is none or it is one to
    /// `keep`.
    pub(super) fn end_idle(&self, keep: impl Fn(&Running) -> bool) {
        let ended = {
            let mut places = lock(&self.places);
            let own = places.idle.iter().find(|(of, _)| *of == self.number);
            match own.is_some_and(|(_, running)| !keep(running)) {
                true => places.own(self.number),
                false => None,
            }
        };
        drop(ended);
    }

    /// Whether a page that is wanted waits for a place and only a worker at
    /// work can give it one.
    pub(super) fn holds_up_a_page(&self) -> bool {
        let places = lock(&self.places);
        let page = |waiter: &Waiter| matches!(waiter.rank, Rank::Page(_));
        !places.any() && places.waiting.iter().any(page)
    }

    /// Wakes this seat's request that waits, to look at whether it is over.
    pub(super) fn wake(&self) {
        let places = lock(&self.places);
        if let Some(waiter) = (places.waiting.iter()).find(|waiter| waiter.seat == self.number) {
            waiter.woken.notify_one();
        }
    }
}

#[cfg(test)]
mod tests;

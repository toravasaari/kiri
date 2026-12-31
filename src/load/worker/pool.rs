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
//!    or an open waits here, and no more of them than pages and opens wait
//!    ([`Seat::gives_way`]). An open counts because its document is not shown
//!    before it; a slice of an outline and the texts of pages do not. A worker
//!    that reads texts gives way in the same way, stopped or not, and sooner.
//!
//! A handle does one request at a time, so the pages behind the one it is at
//! wait in its own queue. The first of them that has a place in the order of
//! the loads counts here as well: a handle that has such a page and no worker
//! at work is among those that wait, and it stops waiting only when it takes a
//! worker or a place, or ends. So:
//!
//! - It waits by the page's rank from before its worker is put back or its
//!   place is freed ([`Places::queue`]).
//! - When its request gives up or is refused, the page waits in its stead, with
//!   no moment between ([`Places::pass_on`]).
//! - It leaves when its queue is empty, which it finds with the queue locked,
//!   so that no page comes in between ([`Seat::rest`]).
//!
//! Not counted are a queued page that has no place in that order, and a page
//! that is tried once more after its worker ended: they wait from when they
//! ask. A page that comes to the queue, or gets another place in the order,
//! while the request before it waits counts from the next look of that one.
//!
//! The lock of a handle's queue is taken before that of the pool, never with
//! the pool locked.
//!
//! What frees a place or puts a worker back wakes the first in rank. A stop
//! and a reload wake nothing, so a request that waits also looks again every
//! [`SLICE`]. An end wakes the handle's own request ([`Seat::wake`]).
//!
//! No worker is ended with the pool locked: ending one waits for its process,
//! and gives back its place, which takes the lock.

use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError, Weak};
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
    /// The texts of pages.
    Text,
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

    /// The ranks of the requests that wait, as each was at its last look.
    pub(super) fn ranks(&self) -> Vec<Rank> {
        (lock(&self.0).waiting.iter())
            .map(|waiter| waiter.rank)
            .collect()
    }

    /// Whether there is a worker or a place to take.
    pub(super) fn any(&self) -> bool {
        lock(&self.0).any()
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
    /// The seats whose worker is being ended for a page or an open that waits,
    /// until its place is given back.
    ending: Vec<u64>,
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

/// The place in the order of the loads of the first page in a handle's queue,
/// `None` when no page there has one. It is asked with the pool not locked.
type Queue = Box<dyn Fn() -> Option<usize> + Send + Sync>;

/// The handle that a seat or a place is of.
struct Owner {
    number: u64,
    /// Set once the handle has its queue.
    queue: OnceLock<Queue>,
}

impl Owner {
    /// The rank of the first page in the handle's queue.
    fn queued(&self) -> Option<Rank> {
        self.queue.get().and_then(|queue| queue()).map(Rank::Page)
    }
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
pub(super) struct Place {
    places: Weak<Mutex<Places>>,
    owner: Arc<Owner>,
}

impl Drop for Place {
    fn drop(&mut self) {
        // The pool may have ended before its last worker.
        if let Some(places) = self.places.upgrade() {
            let queued = self.owner.queued();
            let mut places = lock(&places);
            places.held -= 1;
            places.ending.retain(|seat| *seat != self.owner.number);
            places.queue(self.owner.number, queued);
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

    /// Has the request that `seat` is to make next wait from now on, by the
    /// rank `queued`, unless it has none or one of the seat waits already.
    fn queue(&mut self, seat: u64, queued: Option<Rank>) {
        if let Some(rank) = queued
            && !self.waiting.iter().any(|waiter| waiter.seat == seat)
        {
            self.wait(seat, rank, Arc::default());
        }
    }

    /// Has the request of `seat` wait, after those of its rank.
    fn wait(&mut self, seat: u64, rank: Rank, woken: Arc<Condvar>) {
        let came = self.number();
        self.waiting.push(Waiter {
            seat,
            rank,
            came,
            woken,
        });
    }

    /// Looks for a worker or a place for the request of `seat`, of the rank
    /// `own` now with the page `queued` behind it, which may start a worker if
    /// `new`. It waits, to be told by `woken`, only after [`Look::Wait`].
    fn look(
        &mut self,
        seat: u64,
        (own, queued): (Rank, Option<Rank>),
        new: bool,
        woken: &Arc<Condvar>,
    ) -> Look {
        // The page waits behind the request.
        let rank = queued.map_or(own, |queued| own.min(queued));
        match self.waiting.iter_mut().find(|waiter| waiter.seat == seat) {
            Some(waiter) => {
                waiter.rank = rank;
                waiter.woken = Arc::clone(woken);
            }
            None => self.wait(seat, rank, Arc::clone(woken)),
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
            // The page that is `queued` behind it is to wait on.
            Look::Refused => self.pass_on(seat, queued),
            Look::Own(_) | Look::Free | Look::Other(_) => self.pass_on(seat, None),
        }
        look
    }

    /// The request of `seat` waits no more, and the page `queued` behind it
    /// does from now on, if there is one.
    fn pass_on(&mut self, seat: u64, queued: Option<Rank>) {
        self.waiting.retain(|waiter| waiter.seat != seat);
        self.queue(seat, queued);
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
            places: Arc::clone(&self.0),
            owner: Arc::new(Owner {
                number: lock(&self.0).number(),
                queue: OnceLock::new(),
            }),
            file,
        }
    }
}

/// A handle's own part in the pool. The handle takes its idle worker out
/// before it ends ([`Seat::end`]).
pub struct Seat {
    places: Arc<Mutex<Places>>,
    owner: Arc<Owner>,
    file: usize,
}

impl Seat {
    /// Has `queue` find the first page in the handle's queue from now on.
    pub(super) fn ask_queue(&self, queue: impl Fn() -> Option<usize> + Send + Sync + 'static) {
        let _ = self.owner.queue.set(Box::new(queue));
    }

    /// The rank of an open of this seat's document.
    pub(super) fn open(&self) -> Rank {
        Rank::Open(self.file)
    }

    /// Takes this seat's idle worker, or a place for a new one if `new`, and
    /// waits for its turn by `rank`, asked at each look, or that of the first
    /// page in the handle's queue if that is before it. What waits gives up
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
            let ranks = (rank(), self.owner.queued());
            let mut places = lock(&self.places);
            let look = places.look(self.owner.number, ranks, new, &woken);
            if matches!(look, Look::Wait) {
                let waited = woken.wait_timeout(places, slice);
                drop(waited.unwrap_or_else(PoisonError::into_inner));
                if over() {
                    self.give_up();
                    return Took::Nothing;
                }
                continue;
            }
            drop(places);
            return match look {
                Look::Own(own) => Took::Own(Box::new(own)),
                Look::Free => Took::Place(self.place()),
                Look::Other(other) => {
                    let mut place = other.into_place();
                    place.owner = Arc::clone(&self.owner);
                    Took::Place(place)
                }
                Look::Refused | Look::Wait => Took::Nothing,
            };
        }
    }

    /// A place of this seat's, already counted.
    fn place(&self) -> Place {
        Place {
            places: Arc::downgrade(&self.places),
            owner: Arc::clone(&self.owner),
        }
    }

    /// Puts back `running`, this seat's, which is idle from now on.
    pub(super) fn put_back(&self, running: Running) {
        let queued = self.owner.queued();
        let mut places = lock(&self.places);
        places.idle.push((self.owner.number, running));
        places.queue(self.owner.number, queued);
        places.wake();
    }

    /// Has the request of the rank `own` that the handle is about to make wait
    /// from now on, so that a worker it ends before it leaves its place to it.
    pub(super) fn queue(&self, own: Rank) {
        let rank = self.owner.queued().map_or(own, |queued| own.min(queued));
        lock(&self.places).queue(self.owner.number, Some(rank));
    }

    /// The handle's request that waits gives up.
    fn give_up(&self) {
        let queued = self.owner.queued();
        lock(&self.places).pass_on(self.owner.number, queued);
    }

    /// The handle has nothing to do, and no request of its waits: called with
    /// its queue locked and empty.
    pub(super) fn rest(&self) {
        lock(&self.places).pass_on(self.owner.number, None);
    }

    /// The handle ends, and its idle worker with it.
    pub(super) fn end(&self) {
        self.end_idle(|_| false);
        self.rest();
    }

    /// Ends this seat's idle worker, unless there is none or it is one to
    /// `keep`.
    pub(super) fn end_idle(&self, keep: impl Fn(&Running) -> bool) {
        let ended = {
            let mut places = lock(&self.places);
            let own = places.idle.iter().find(|(of, _)| *of == self.owner.number);
            match own.is_some_and(|(_, running)| !keep(running)) {
                true => places.own(self.owner.number),
                false => None,
            }
        };
        drop(ended);
    }

    /// Whether this seat's worker, at work on a page that was stopped or on
    /// texts, is to be ended for a page that is wanted, or an open, that waits:
    /// no other place is free or about to be. The caller then ends it, which is
    /// counted from now on, so that no more workers end than pages and opens
    /// wait.
    pub(super) fn gives_way(&self) -> bool {
        let mut places = lock(&self.places);
        let number = self.owner.number;
        if places.ending.contains(&number) {
            return true;
        }
        let counts = |waiter: &&Waiter| matches!(waiter.rank, Rank::Page(_) | Rank::Open(_));
        let waiting = places.waiting.iter().filter(counts).count();
        let gives = !places.any() && waiting > places.ending.len();
        if gives {
            places.ending.push(number);
        }
        gives
    }

    /// Wakes this seat's request that waits, to look at whether it is over.
    pub(super) fn wake(&self) {
        let places = lock(&self.places);
        if let Some(waiter) =
            (places.waiting.iter()).find(|waiter| waiter.seat == self.owner.number)
        {
            waiter.woken.notify_one();
        }
    }
}

#[cfg(test)]
mod tests;

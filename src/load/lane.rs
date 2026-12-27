//! The CPU lane: the work that takes the processor and waits for no file or
//! program, such as the frames of an animated picture and the stills prepared
//! ahead. It runs on a small pool of threads beside the loads' own, which wait
//! for files and programs. The loads' threads are not held up by it, nor it by
//! them.
//!
//! The work is cut into pieces, and each piece goes back to the lane before
//! the next, so that a build that the loads prefer does not wait behind a
//! long one for more than a piece. What waits runs in the order the loads
//! prefer ([`Order`], which the runner's `prefer` tells), and by when it came
//! among the pictures of the same place in it. A task that is no picture's may
//! go before them all (`Task::ahead`), as the open of a PDF does in the queue
//! of its worker's handle, or after them all (`Task::behind`), as the reading
//! of its text does there.
//!
//! The pool has at most two threads. The work is done a piece of frames at
//! a time (`typeset::images::build::Build`), each piece's frames prepared
//! after they are built when the adapter slices ahead (`Prepare`), the
//! pictures in the order the loads prefer (`Order` of `order.rs`, which the
//! queue and the lane both read); a stopped task is dropped unstarted, as
//! the queue drops a stopped job. The queue gives the lane its tasks
//! through the `Runner`'s `work` (`Task::frames` is the building of a
//! picture's frames; `src/load/stills.rs` makes a still's task with
//! `Task::new`).

use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use image::RgbaImage;

use crate::base::lock::lock;
use crate::load::order::{Order, rank, take_first};
use crate::load::threads::{spawn_thread, start_threads};
use crate::present::adapter::{Prepare, Slices};
use crate::typeset::images::ImageKey;
use crate::typeset::images::build::{Build, FramesJob, Piece};

/// How many threads the lane works on at most.
pub(crate) const THREADS: usize = 2;

/// What a piece of work came to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// There is more to do: the work goes back to wait for its turn.
    More,
    /// The work is done, or gave up.
    Done,
}

/// What a piece of a build made: its frames, and the slices the adapter
/// prepared of their rows, which come together, so that what is installed
/// is whole.
#[derive(Debug, PartialEq, Default)]
pub(crate) struct Handover {
    pub frames: Vec<RgbaImage>,
    /// The slices of the frames from the first on, as many as the adapter
    /// wanted prepared; none for an adapter that prepares nothing.
    pub slices: Vec<Slices>,
}

impl From<Vec<RgbaImage>> for Handover {
    fn from(frames: Vec<RgbaImage>) -> Self {
        Self {
            frames,
            slices: Vec::new(),
        }
    }
}

/// What the building of a picture's frames hands over.
#[derive(Debug, PartialEq)]
pub(crate) enum Handed {
    /// What a piece made; more are to come.
    More(Handover),
    /// What the last piece made, which may be no frames: the build is
    /// done.
    Last(Handover),
    /// The frames will not come: they would take too much, or the build
    /// was stopped or failed.
    Failed,
}

/// When the work of a task has its turn: the least goes first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Turn {
    /// Before every picture, whatever the order says.
    Ahead,
    /// By the order of the pictures.
    Ordered,
    /// After every picture, also one that has no place in the order.
    Behind,
}

/// Work for the lane, done a piece at a time, for the picture `picture`.
pub(crate) struct Task {
    picture: ImageKey,
    stop: Arc<AtomicBool>,
    turn: Turn,
    /// Whether its owner said that it is pressing ([`Task::pressing`]).
    presses: bool,
    piece: Box<dyn FnMut() -> Step + Send>,
}

impl std::fmt::Debug for Task {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "work for {:?}", self.picture)
    }
}

impl Task {
    /// Work that `piece` does a piece of at each call, until it says it is
    /// done, as long as `stop` is not set.
    pub(crate) fn new(
        picture: ImageKey,
        stop: Arc<AtomicBool>,
        piece: impl FnMut() -> Step + Send + 'static,
    ) -> Self {
        Task {
            picture,
            stop,
            turn: Turn::Ordered,
            presses: false,
            piece: Box::new(piece),
        }
    }

    /// This task, to go before every one that is not ahead too.
    pub(crate) fn ahead(self) -> Self {
        Task {
            turn: Turn::Ahead,
            ..self
        }
    }

    /// This task, to go after every one that is not behind too.
    pub(crate) fn behind(self) -> Self {
        Task {
            turn: Turn::Behind,
            ..self
        }
    }

    /// This task, seen by [`Waits::pressing`](consumer::Waits::pressing)
    /// while it waits. It changes nothing in the order.
    pub(crate) fn pressing(self) -> Self {
        Task {
            presses: true,
            ..self
        }
    }

    /// The building of the frames of `job` for `picture`, which gives
    /// `hand` the frames a piece at a time, as each is done. With `ahead`,
    /// each piece's frames are prepared on the same thread, after they are
    /// built and before they are handed over, so that the slices come
    /// with the frames.
    pub(crate) fn frames(
        picture: ImageKey,
        stop: Arc<AtomicBool>,
        job: FramesJob,
        ahead: Option<Arc<dyn Prepare>>,
        mut hand: impl FnMut(Handed) + Send + 'static,
    ) -> Self {
        let mut build = Build::new(job);
        let flag = Arc::clone(&stop);
        // What the frames before a piece came to, as the adapter keeps only
        // so much, and whether it still wants frames prepared.
        let (mut spent, mut wanted) = (0usize, ahead.is_some());
        Task::new(picture, stop, move || {
            // A piece that panics fails this build alone, as a load that
            // panics fails alone: the frames do not come, and the thread
            // goes on with the next.
            let piece = crate::panics::catch(|| {
                let piece = build.as_mut().map(|build| build.piece(&flag))?;
                let (Piece::More(frames) | Piece::Done(frames)) = &piece else {
                    return Some((piece, Vec::new()));
                };
                let mut slices = Vec::new();
                for frame in frames.iter() {
                    if !wanted {
                        break;
                    }
                    // The slices of an unfinished piece are not handed over.
                    if flag.load(Ordering::SeqCst) {
                        return Some((Piece::Stopped, Vec::new()));
                    }
                    let prepared = ahead.as_ref().and_then(|ahead| ahead.prepare(frame, spent));
                    match prepared {
                        Some(made) => {
                            spent += made.weight();
                            slices.push(made);
                        }
                        None => wanted = false,
                    }
                }
                // Stopped while the last frame was prepared: the piece is
                // not whole.
                if flag.load(Ordering::SeqCst) && !slices.is_empty() {
                    return Some((Piece::Stopped, Vec::new()));
                }
                Some((piece, slices))
            });
            match piece {
                Ok(Some((Piece::More(frames), slices))) => {
                    hand(Handed::More(Handover { frames, slices }));
                    return Step::More;
                }
                Ok(Some((Piece::Done(frames), slices))) => {
                    hand(Handed::Last(Handover { frames, slices }));
                }
                Ok(Some((Piece::Stopped, _)) | None) | Err(_) => hand(Handed::Failed),
            }
            Step::Done
        })
    }

    /// Whether it was stopped.
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// Does a piece of it here, unless it was stopped: for a test that
    /// runs the builds a piece at a time.
    #[cfg(test)]
    pub(crate) fn step(&mut self) -> Step {
        match self.stopped() {
            true => Step::Done,
            false => (self.piece)(),
        }
    }

    /// Does it all here, piece after piece, unless it was stopped: for a
    /// runner without threads.
    pub(crate) fn finish(mut self) {
        while !self.stopped() && (self.piece)() == Step::More {}
    }
}

/// The threads that do the work, and the work that waits for them.
#[derive(Debug)]
pub(crate) struct Lane {
    shared: Arc<Mutex<Waiting>>,
    threads: usize,
    /// The order of the images that the loads prefer, which what waits goes
    /// in.
    pub(super) order: Order,
}

/// The work that waits, and how many threads are at it.
#[derive(Debug, Default)]
struct Waiting {
    /// Each with the number it came with.
    tasks: Vec<(u64, Task)>,
    next: u64,
    /// The threads that have not found it empty.
    workers: usize,
    /// Told when a task comes, for a consumer that waits for one.
    arrived: Arc<Condvar>,
}

impl Lane {
    /// A lane of at most `threads` threads, whose work goes in the order
    /// `order` tells.
    pub(crate) fn new(threads: usize, order: Order) -> Self {
        Lane {
            shared: Arc::default(),
            threads,
            order,
        }
    }

    /// Has `task` done, on a thread of the lane's, or here when no thread
    /// can be had: a build that never came would leave the picture waiting
    /// for ever.
    pub(crate) fn add(&self, task: Task) {
        self.add_with(task, spawn_thread);
    }

    /// [`Lane::add`], with `spawn` making the threads.
    fn add_with(&self, task: Task, spawn: impl FnMut(Box<dyn FnOnce() + Send>) -> io::Result<()>) {
        let start = {
            let mut waiting = lock(&self.shared);
            let number = waiting.next;
            waiting.next += 1;
            waiting.tasks.push((number, task));
            let start = waiting.workers < self.threads;
            waiting.workers += usize::from(start);
            waiting.arrived.notify_all();
            start
        };
        if start {
            let state = (Arc::clone(&self.shared), self.order.clone());
            start_threads(1, &state, |(shared, order)| work(shared, order), spawn);
        }
    }

    /// Does the work that waits on the thread that calls this, as a thread
    /// of the lane does, without waiting for one.
    #[cfg(test)]
    pub(crate) fn work_here(&self) {
        lock(&self.shared).workers += 1;
        work(&self.shared, &self.order);
    }
}

/// A thread of the lane that is counted among those at work: when it ends
/// by anything but finding the work empty, such as a piece that panics
/// without being caught, it is not counted any more, so that the lane can
/// start another thread in its place.
struct Counted<'a> {
    shared: &'a Mutex<Waiting>,
    counted: bool,
}

impl Drop for Counted<'_> {
    fn drop(&mut self) {
        if self.counted {
            let mut waiting = lock(self.shared);
            waiting.workers = waiting.workers.saturating_sub(1);
        }
    }
}

/// Puts `task`, which has more to do, back to wait with its `number`, and
/// wakes a consumer that waits for work.
fn put_back(shared: &Mutex<Waiting>, number: u64, task: Task) {
    let mut waiting = lock(shared);
    waiting.tasks.push((number, task));
    waiting.arrived.notify_all();
}

/// Does the pieces of the work that waits, in the order `order` tells,
/// until none is left that was not stopped.
fn work(shared: &Mutex<Waiting>, order: &Order) {
    let mut thread = Counted {
        shared,
        counted: true,
    };
    while let Some((number, mut task)) = next(shared, order) {
        if (task.piece)() == Step::More {
            put_back(shared, number, task);
        }
    }
    // `next` found it empty, and no longer counted this thread.
    thread.counted = false;
}

/// The work to do a piece of next: what goes ahead, and then the first in the
/// order `order` tells, of the same place the one that came first. The work
/// that was stopped is dropped unstarted. `None` when none is left, which this
/// thread is then no longer counted among the lane's.
fn next(shared: &Mutex<Waiting>, order: &Order) -> Option<(u64, Task)> {
    let first = order.get();
    let mut waiting = lock(shared);
    let taken = take(&mut waiting.tasks, &first);
    if taken.is_none() {
        waiting.workers -= 1;
    }
    taken
}

/// What [`next`] takes of `tasks`, by the order `first`: shared with the
/// consumer that waits for work.
fn take(tasks: &mut Vec<(u64, Task)>, first: &HashMap<ImageKey, usize>) -> Option<(u64, Task)> {
    let stopped = |(_, task): &(u64, Task)| task.stopped();
    let place =
        |_, (number, task): &(u64, Task)| Some((task.turn, rank(first, &task.picture), *number));
    take_first(tasks, stopped, place)
}

pub(crate) mod consumer;
#[cfg(test)]
mod tests;

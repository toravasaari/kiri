//! A second consumer of the lane's queue: one thread that lives as long as
//! its owner and waits while the queue is empty, where a thread of the lane
//! ends. It takes from the same `Waiting` by the same `Order`, and drops a
//! stopped task unstarted, as the lane's threads do. Its thread is started
//! by its owner, and is not counted among the lane's.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use super::{Lane, Step, Task, Waiting, lock, put_back, take};
use crate::load::order::Order;
use crate::typeset::images::ImageKey;

/// The end of a consumer: dropping it tells the consumer to end, after the
/// task it is at.
#[derive(Debug)]
pub(crate) struct Ender {
    shared: Arc<Mutex<Waiting>>,
    ended: Arc<AtomicBool>,
}

impl Drop for Ender {
    fn drop(&mut self) {
        // Under the lock, so that a consumer between looking and waiting
        // does not miss it.
        let waiting = lock(&self.shared);
        self.ended.store(true, Ordering::SeqCst);
        waiting.arrived.notify_all();
    }
}

/// What takes the tasks of a lane, blocking while there are none.
#[derive(Debug)]
pub(crate) struct Consumer {
    shared: Arc<Mutex<Waiting>>,
    order: Order,
    ended: Arc<AtomicBool>,
}

/// What waits in a lane's queue and was not stopped, which the owner of a
/// consumer asks while a task is at work.
#[derive(Debug, Clone)]
pub(crate) struct Waits(Arc<Mutex<Waiting>>);

impl Waits {
    /// Whether one waits now.
    pub(crate) fn any(&self) -> bool {
        lock(&self.0).tasks.iter().any(|(_, task)| !task.stopped())
    }

    /// The least place in the order `first` of the pictures whose tasks wait
    /// now, `None` when none of them has one.
    pub(crate) fn first(&self, first: &HashMap<ImageKey, usize>) -> Option<usize> {
        let waiting = lock(&self.0);
        let tasks = (waiting.tasks.iter()).filter(|(_, task)| !task.stopped());
        tasks
            .filter_map(|(_, task)| first.get(&task.picture).copied())
            .min()
    }
}

impl Lane {
    /// What waits in this lane's queue, to ask while a task is at work.
    pub(crate) fn waits(&self) -> Waits {
        Waits(Arc::clone(&self.shared))
    }

    /// A consumer of this lane's queue, and the end that stops it. Its
    /// thread is the owner's to start, by `run`.
    pub(crate) fn consumer(&self) -> (Consumer, Ender) {
        let ended = Arc::<AtomicBool>::default();
        let consumer = Consumer {
            shared: Arc::clone(&self.shared),
            order: self.order.clone(),
            ended: Arc::clone(&ended),
        };
        let ender = Ender {
            shared: Arc::clone(&self.shared),
            ended,
        };
        (consumer, ender)
    }
}

impl Consumer {
    /// Does the tasks as they come, a piece at a time as the lane does,
    /// until told to end; what waits then stays. A task whose piece panics
    /// is dropped. `rests` is called, with the queue not locked, each time the
    /// thread finds nothing to do and is about to wait.
    pub(crate) fn run(&self, rests: impl Fn()) {
        let next = || {
            self.ready().or_else(|| {
                rests();
                self.next()
            })
        };
        while let Some((number, mut task)) = next() {
            // A lane thread that meets a piece that panics ends, and `Counted`
            // lets the lane start another. This thread is the owner's and
            // must live: it drops the task whose piece panicked and goes on.
            let Ok(step) = crate::panics::catch(|| (task.piece)()) else {
                continue;
            };
            if step == Step::More {
                put_back(&self.shared, number, task);
            }
        }
    }

    /// The task to do a piece of next if one waits now, and it was not told to
    /// end.
    fn ready(&self) -> Option<(u64, Task)> {
        let mut waiting = lock(&self.shared);
        match self.ended.load(Ordering::SeqCst) {
            true => None,
            false => take(&mut waiting.tasks, &self.order.get()),
        }
    }

    /// The task to do a piece of next, as the lane's `next` tells it, waiting
    /// while there is none. `None` when told to end.
    fn next(&self) -> Option<(u64, Task)> {
        let mut waiting = lock(&self.shared);
        loop {
            if self.ended.load(Ordering::SeqCst) {
                return None;
            }
            let first = self.order.get();
            if let Some(taken) = take(&mut waiting.tasks, &first) {
                return Some(taken);
            }
            let arrived = Arc::clone(&waiting.arrived);
            waiting = arrived.wait(waiting).unwrap_or_else(|e| e.into_inner());
        }
    }
}

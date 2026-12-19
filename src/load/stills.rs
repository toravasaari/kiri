//! The stills prepared off the loop: a raster picture near the view laid on its
//! canvas, given its id and made ready to send on the CPU lane.
//!
//! The encoder lists what to prepare (`src/present/encoder/stills.rs`), as a
//! `StillJob` for each placement (`src/typeset/images/build.rs`); `Stills`
//! keeps which are under way, by placement, starts those listed anew and stops
//! those no longer listed, apart from the frames' builds of `builds.rs`. The
//! piece on the lane lays the picture on its canvas, gives it its `Identity`,
//! and has the adapter's `PrepareStill` make it ready to send; what comes is a
//! `ReadyStill`, which a stopped or replaced task never gives.

use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};

use crate::load::lane::{Step, Task};
use crate::load::runner::Runner;
use crate::present::adapter::{Cells, Identity, PrepareStill};
use crate::present::encoder::ReadyStill;
use crate::typeset::images::build::{Signature, StillJob};
use crate::typeset::images::size::Placement;

/// The stills being prepared, by placement, and what has come of them.
#[derive(Debug)]
pub(super) struct Stills {
    running: HashMap<Placement, Running>,
    /// The number of the last still started.
    next: u64,
    sender: Sender<Came>,
    receiver: Receiver<Came>,
}

/// A still being prepared.
#[derive(Debug)]
struct Running {
    /// Its number, which tells it from an earlier still of the placement.
    id: u64,
    stop: Arc<AtomicBool>,
    signature: Signature,
}

/// What came of a still under way.
#[derive(Debug)]
pub enum Still {
    /// It was prepared.
    Ready(ReadyStill),
    /// It will not come, though it was not stopped: the placement is drawn
    /// on the loop.
    Failed(Placement),
}

/// What the lane's task of a still came to, with the number of the task:
/// the still, or `None` when it failed.
#[derive(Debug)]
struct Came {
    id: u64,
    place: Placement,
    ready: Option<ReadyStill>,
}

/// The failure that a still's task owes when it ends without its still:
/// sent as it is dropped, unless it was paid with the still or the task was
/// stopped, when nobody waits for it.
struct Owed {
    id: u64,
    place: Option<Placement>,
    stop: Arc<AtomicBool>,
    sender: Sender<Came>,
}

impl Owed {
    /// Sends `ready`, the still, in place of the failure.
    fn pay(&mut self, ready: ReadyStill) {
        if let Some(place) = self.place.take() {
            let (id, ready) = (self.id, Some(ready));
            let _ = self.sender.send(Came { id, place, ready });
        }
    }
}

impl Drop for Owed {
    fn drop(&mut self) {
        if let Some(place) = self.place.take()
            && !self.stop.load(Ordering::SeqCst)
        {
            let _ = (self.sender).send(Came {
                id: self.id,
                place,
                ready: None,
            });
        }
    }
}

impl Default for Stills {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Stills {
            running: HashMap::new(),
            next: 0,
            sender,
            receiver,
        }
    }
}

impl Stills {
    /// Has the stills `jobs` prepared by `maker`, which `runner` does on the
    /// CPU lane: a job under way of the same signature carries on, and those
    /// under way that `jobs` does not name stop. Without a maker none is.
    pub(super) fn want(
        &mut self,
        jobs: Vec<(Placement, StillJob)>,
        maker: Option<Arc<dyn PrepareStill>>,
        runner: &mut dyn Runner,
    ) {
        let Some(maker) = maker else {
            self.stop_all();
            return;
        };
        let jobs: Vec<(Placement, StillJob, Signature)> = (jobs.into_iter())
            .map(|(place, job)| {
                let signature = job.signature();
                (place, job, signature)
            })
            .collect();
        let named: HashSet<&Placement> = jobs.iter().map(|(place, _, _)| place).collect();
        self.running.retain(|place, running| {
            let kept = named.contains(place);
            if !kept {
                running.stop.store(true, Ordering::SeqCst);
            }
            kept
        });
        for (place, job, signature) in jobs {
            if (self.running.get(&place)).is_some_and(|running| running.signature == signature) {
                continue;
            }
            if let Some(running) = self.running.remove(&place) {
                running.stop.store(true, Ordering::SeqCst);
            }
            self.next += 1;
            let (id, stop) = (self.next, Arc::new(AtomicBool::new(false)));
            let running = Running {
                id,
                stop: Arc::clone(&stop),
                signature,
            };
            self.running.insert(place.clone(), running);
            let task = task(
                id,
                place,
                job,
                Arc::clone(&maker),
                stop,
                self.sender.clone(),
            );
            if let Some(task) = task {
                runner.work(task);
            }
        }
    }

    /// Stops every still under way.
    pub(super) fn stop_all(&mut self) {
        for (_, running) in self.running.drain() {
            running.stop.store(true, Ordering::SeqCst);
        }
    }

    /// What came of the stills since the last call, each once: prepared or
    /// failed. Those that were stopped or replaced are left out.
    pub(super) fn poll(&mut self) -> Vec<Still> {
        let mut came = Vec::new();
        for Came { id, place, ready } in self.receiver.try_iter() {
            if (self.running.get(&place)).is_some_and(|running| running.id == id) {
                self.running.remove(&place);
                came.push(match ready {
                    Some(ready) => Still::Ready(ready),
                    None => Still::Failed(place),
                });
            }
        }
        came
    }

    /// How many stills are under way.
    #[cfg(test)]
    pub(super) fn running(&self) -> usize {
        self.running.len()
    }
}

/// The lane's task that prepares the still `job` for `place` with `maker`
/// and sends it on `sender` with its number `id`, unless `stop` is set by
/// then; `None` for a placement of no picture of its own. It holds the
/// picture's pixels until it is done or dropped unstarted. Unless stopped,
/// it sends that it failed when it ends without the still, run or not.
fn task(
    id: u64,
    place: Placement,
    job: StillJob,
    maker: Arc<dyn PrepareStill>,
    stop: Arc<AtomicBool>,
    sender: Sender<Came>,
) -> Option<Task> {
    let picture = place.key.image()?.clone();
    let flag = Arc::clone(&stop);
    let mut owed = Owed {
        id,
        place: Some(place.clone()),
        stop: Arc::clone(&stop),
        sender,
    };
    let mut job = Some(job);
    Some(Task::new(picture, stop, move || {
        let Some(job) = job.take() else {
            return Step::Done;
        };
        // A piece that panics fails this still alone: the draw makes it.
        let made = crate::panics::catch(|| prepared(&place, &job, maker.as_ref(), &flag));
        if let Ok(Ok(Some(ready))) = made
            && !flag.load(Ordering::SeqCst)
        {
            owed.pay(ready);
        }
        Step::Done
    }))
}

/// The still `job` for `place`, laid on its canvas, with its id, made ready
/// to send by `maker`; `None` when `stop` was set before it was made ready.
fn prepared(
    place: &Placement,
    job: &StillJob,
    maker: &dyn PrepareStill,
    stop: &AtomicBool,
) -> io::Result<Option<ReadyStill>> {
    let canvas = job.laid();
    if stop.load(Ordering::SeqCst) {
        return Ok(None);
    }
    let (width, height) = canvas.dimensions();
    let cells = Cells {
        columns: place.size.columns,
        rows: place.size.rows,
    };
    let id = Identity::of(canvas.as_raw(), width, height, cells, job.run);
    let still = maker.prepare(&canvas, job.effort)?;
    Ok(Some(ReadyStill {
        place: place.clone(),
        signature: job.signature(),
        id,
        still,
    }))
}

#[cfg(test)]
mod tests;

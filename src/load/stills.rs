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

/// A still that the lane prepared, with the number of its task.
#[derive(Debug)]
struct Came {
    id: u64,
    ready: ReadyStill,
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

    /// The stills prepared since the last call, each once; those that were
    /// stopped or replaced are left out.
    pub(super) fn poll(&mut self) -> Vec<ReadyStill> {
        let mut ready = Vec::new();
        for came in self.receiver.try_iter() {
            let place = &came.ready.place;
            if (self.running.get(place)).is_some_and(|running| running.id == came.id) {
                self.running.remove(place);
                ready.push(came.ready);
            }
        }
        ready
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
/// picture's pixels until it is done or dropped unstarted.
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
            let _ = sender.send(Came { id, ready });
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

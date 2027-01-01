//! The loads in the background: the document shows at once, and each
//! image comes as it is ready. `Loads::reconcile` is the one way to start
//! and stop them, for every entry point of `src/images/pipeline.rs`: a load
//! that is no longer wanted stops, and one that still is carries on. The
//! `Runner` of `runner.rs` runs what starts, and the jobs are in `jobs.rs`.
//!
//! `Loads` is what the pager polls. It starts and stops the loads through
//! one call, `reconcile`, given the images wanted (`Wanted`: kept, missing,
//! or to load again, with their `Job`), whose order in the list is the order
//! they load in; `want` is what the pager calls with a version's jobs, and
//! which of them `src/session/loading.rs` says are kept or missing. What
//! came is given as `Arrived`, with the look of the file it was read from;
//! `wait_by` waits until one comes or a deadline passes, so that a wait
//! without keys wakes when a load does rather than after a fixed sleep. Each
//! load has a stop flag and a number, so that the result of a load that was
//! stopped or replaced is dropped.
//!
//! Work whose result is no image, such as a PDF's open, goes apart from the
//! images: `ask` starts it under an `ImageKey::Answer`, `poll_answers` gives
//! what it answered, and `forget` and `halt` stop it. Wanting images starts
//! and stops none of it.
//!
//! The loads start through the `Runner` of `runner.rs`. The builds of an
//! animated picture's frames are kept in a `Builds` of `builds.rs`, which
//! `build`, `poll_builds` and `cancel_build` pass on to; the loop takes the
//! result as part of `Msg::Loads`. The stills prepared ahead of their showing
//! are kept apart, in a `Stills` of `stills.rs`, which `want_stills` and
//! `poll_stills` pass on to.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
#[cfg(test)]
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

#[cfg(test)]
use crate::diagrams::{Renderer, Request};
use crate::images::{ImageError, ImageKey};
use crate::load::builds::{Builds, Delivery, Finished, Fresh};
use crate::load::jobs::Answer;
#[cfg(test)]
use crate::load::jobs::Ask;
pub use crate::load::jobs::Job;
pub use crate::load::jobs::Loaded;
use crate::load::runner::{Done, Queued, Runner, Threads};
use crate::load::stills::{Still, Stills};
#[cfg(test)]
use crate::load::testing::Arrival;
use crate::present::adapter::{Prepare, PrepareStill};
use crate::session::loading::Need;
use crate::session::look::Look;
use crate::typeset::images::build::{FramesJob, StillJob};
use crate::typeset::images::size::Placement;

/// The images loading in the background, and what has come of them.
/// Dropping it stops the loads, as [`Loads::halt`] does, without waiting
/// for their programs.
#[derive(Debug)]
pub struct Loads {
    sender: Sender<Done>,
    receiver: Receiver<Done>,
    /// The loads under way, by the key of their image.
    running: HashMap<ImageKey, Running>,
    /// The number of the next load.
    next: u64,
    /// What runs the loads started: threads, or as a test's script says.
    runner: Box<dyn Runner>,
    /// How many loads of each kind have come since none of that kind was
    /// loading, and of how many ([`Kind`]).
    tallies: [Tally; 2],
    /// How many loads of any kind have come since none was loading, and of
    /// how many: what [`Loads::progress`] says, which never goes back while
    /// a load runs.
    overall: Tally,
    /// What [`Loads::wait_by`] took from the channel, for [`Loads::poll`].
    pending: Vec<Done>,
    /// The builds of the frames of animated pictures.
    pub(super) builds: Builds,
    /// The stills prepared ahead of their showing.
    stills: Stills,
    /// The work that is no image under way, by its key: apart from
    /// `running`, which reconciling the images starts and stops.
    asked: HashMap<ImageKey, Asked>,
    /// The answers that came, for [`Loads::poll_answers`].
    answered: Vec<Answered>,
    /// Whether [`Loads::want`] leaves the loads as they are: the window is
    /// being resized, and the pages of a PDF wait for it to rest.
    held: bool,
}

/// Work that is no image, under way.
#[derive(Debug)]
struct Asked {
    /// Its number, which tells it from earlier work under the same key.
    id: u64,
    stop: Arc<AtomicBool>,
}

/// A load under way.
#[derive(Debug)]
struct Running {
    /// Its number, which tells it from an earlier load of the same image.
    id: u64,
    stop: Arc<AtomicBool>,
    kind: Kind,
}

/// What a load does, as the loads count them apart: the status line's
/// count of images rendering leaves out the measures, which the wait
/// before the pager counts too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// It reads the size of a picture, with no pixel decoded.
    Measure,
    /// It decodes a picture, or draws a diagram or a heading.
    Render,
}

impl Kind {
    /// The kind of `job`'s load.
    fn of(job: &Job) -> Kind {
        match job.measures() {
            true => Kind::Measure,
            false => Kind::Render,
        }
    }

    /// Its place among the tallies.
    fn at(self) -> usize {
        self as usize
    }
}

/// How many loads of a kind have come, and of how many.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Tally {
    done: usize,
    total: usize,
}

/// An image that came, as [`Loads::poll`] gives it.
#[derive(Debug)]
pub struct Arrived {
    pub key: ImageKey,
    pub image: Result<Loaded, ImageError>,
    /// How its file looked when it was read; `None` for what reads no
    /// file. Nothing reads it yet: a later step compares it.
    #[cfg_attr(
        kiri_dead_code,
        expect(dead_code, reason = "written by the loader, read only by tests")
    )]
    pub look: Option<Look>,
}

/// What work that is no image came to, as [`Loads::poll_answers`] gives it.
#[derive(Debug)]
pub struct Answered {
    pub key: ImageKey,
    pub answer: Result<Answer, ImageError>,
}

/// An image wanted, as [`Loads::reconcile`] takes it.
pub(crate) enum Wanted {
    /// Wanted, with nothing to start: a load of it under way carries on.
    Kept(ImageKey),
    /// To load, unless a load of it is under way, which carries on.
    Missing(Job),
    /// To load anew: a load of it under way stops, and what it brings is
    /// dropped.
    Again(Job),
}

impl Wanted {
    /// The key of the image.
    fn key(&self) -> &ImageKey {
        match self {
            Wanted::Kept(key) => key,
            Wanted::Missing(job) | Wanted::Again(job) => &job.key,
        }
    }
}

/// `wanted` with only the last entry of each key, each at its own place: a
/// later entry wins over an earlier one, as a newer job of a key wins over
/// a load of it under way.
fn last_per_key(wanted: Vec<Wanted>) -> Vec<Wanted> {
    let mut seen = HashSet::new();
    let mut last: Vec<Wanted> = wanted
        .into_iter()
        .rev()
        .filter(|entry| seen.insert(entry.key().clone()))
        .collect();
    last.reverse();
    last
}

/// How long stopping waits at most for the programs to end: they get
/// SIGINT and half a second before they are killed.
pub const STOPPING: Duration = Duration::from_secs(5);

impl Default for Loads {
    fn default() -> Self {
        Self::new()
    }
}

impl Loads {
    /// No loads, to run on threads.
    pub fn new() -> Self {
        Self::with(Box::<Threads>::default())
    }

    /// No loads, to run as `runner` says.
    pub(crate) fn with(runner: Box<dyn Runner>) -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            sender,
            receiver,
            running: HashMap::new(),
            next: 0,
            runner,
            tallies: [Tally::default(); 2],
            overall: Tally::default(),
            pending: Vec::new(),
            builds: Builds::default(),
            stills: Stills::default(),
            asked: HashMap::new(),
            answered: Vec::new(),
            held: false,
        }
    }

    /// Has [`Loads::want`] leave the loads as they are while `held`: those
    /// under way go on, and none starts or stops.
    pub fn hold(&mut self, held: bool) {
        self.held = held;
    }

    /// Starts building the frames of `picture`: `jobs` are each the frames
    /// for a place it is shown at. A build of it that is under way gives way.
    /// Without jobs, the build comes to nothing at once.
    #[cfg(test)]
    pub fn build(&mut self, picture: ImageKey, jobs: Vec<(Placement, FramesJob)>) {
        self.build_as(picture, jobs, Delivery::Whole, &HashMap::new());
    }

    /// `Loads::build` with the frames handed over as `delivery` says:
    /// a piece at a time for what kiri plays itself. For a place with a
    /// `Prepare` in `ahead`, each piece's frames are prepared on the build's
    /// thread, and the slices come with the frames.
    pub fn build_as(
        &mut self,
        picture: ImageKey,
        jobs: Vec<(Placement, FramesJob)>,
        delivery: Delivery,
        ahead: &HashMap<Placement, Arc<dyn Prepare>>,
    ) {
        self.builds
            .start(picture, jobs, delivery, ahead, self.runner.as_mut());
    }

    /// Stops the build of the frames of `picture`, if one is under way.
    pub fn cancel_build(&mut self, picture: &ImageKey) {
        self.builds.cancel(picture);
    }

    /// Whether the frames of `picture` are being built.
    #[cfg(test)]
    pub fn building(&self, picture: &ImageKey) -> bool {
        self.builds.contains(picture)
    }

    /// The builds that are done since the last call, each once; those that
    /// were stopped are left out.
    pub fn poll_builds(&mut self) -> Vec<Finished> {
        self.builds.poll()
    }

    /// The frames that pieces of builds made since the last call, which
    /// [`Loads::build_as`] with [`Delivery::Pieces`] hands over, and for
    /// each picture that one came of how many frames there are for all its
    /// places.
    pub fn poll_frames(&mut self) -> (Vec<Fresh>, Vec<(ImageKey, usize)>) {
        self.builds.frames()
    }

    /// Has the stills `jobs` prepared ahead of their showing by `maker`, on
    /// the CPU lane: one under way of the same job carries on, and those
    /// under way that `jobs` does not name stop, as do all without a maker.
    pub fn want_stills(
        &mut self,
        jobs: Vec<(Placement, StillJob)>,
        maker: Option<Arc<dyn PrepareStill>>,
    ) {
        self.stills.want(jobs, maker, self.runner.as_mut());
    }

    /// What came of the stills since the last call, each once: prepared,
    /// or failed. Those that were stopped or replaced are left out.
    pub fn poll_stills(&mut self) -> Vec<Still> {
        self.stills.poll()
    }

    /// How many stills are being prepared.
    #[cfg(test)]
    pub fn preparing_stills(&self) -> usize {
        self.stills.running()
    }

    /// Whether the image `key` is loading.
    pub fn loading(&self, key: &ImageKey) -> bool {
        self.running.contains_key(key)
    }

    /// The keys of the images loading.
    pub fn keys(&self) -> impl Iterator<Item = &ImageKey> {
        self.running.keys()
    }

    /// Whether nothing is loading.
    pub fn is_empty(&self) -> bool {
        self.running.is_empty()
    }

    /// Whether the size of a picture is being read.
    pub fn measuring(&self) -> bool {
        self.tallies[Kind::Measure.at()].total > 0
    }

    /// How many loads have come, of how many, the measures with the rest,
    /// counted since nothing was loading; `None` once nothing is. The wait before the pager ends with it.
    pub fn progress(&self) -> Option<(usize, usize)> {
        let Tally { done, total } = self.overall;
        (!self.running.is_empty()).then_some((done, total))
    }

    /// How many images that render have come since none was rendering, and
    /// of how many, as the status line counts them: the measures are left
    /// out. `None` once none renders.
    pub fn rendering(&self) -> Option<(usize, usize)> {
        let Tally { done, total } = self.tallies[Kind::Render.at()];
        let any = self.running.values().any(|run| run.kind == Kind::Render);
        any.then_some((done, total))
    }

    /// Counts the start of a load of `kind`.
    fn started(&mut self, kind: Kind) {
        self.tallies[kind.at()].total += 1;
        self.overall.total += 1;
    }

    /// Counts a load of `kind` stopped before it came.
    fn dropped(&mut self, kind: Kind) {
        self.tallies[kind.at()].total -= 1;
        self.overall.total -= 1;
    }

    /// Counts each kind from nothing again when none of it is loading, and
    /// all of them when nothing is.
    fn settle(&mut self) {
        if self.running.is_empty() {
            self.overall = Tally::default();
        }
        for kind in [Kind::Measure, Kind::Render] {
            if !self.running.values().any(|run| run.kind == kind) {
                self.tallies[kind.at()] = Tally::default();
            }
        }
    }

    /// Stops the load of the image `key`, if one is under way.
    fn stop_one(&mut self, key: &ImageKey) {
        if let Some(running) = self.running.remove(key) {
            running.stop.store(true, Ordering::SeqCst);
            self.dropped(running.kind);
        }
        self.settle();
    }

    /// Starts and stops the loads so that those of `wanted` are under way,
    /// and no others: the loads of the images that no entry names stop,
    /// those that are `Kept` or `Missing` and under way carry on, and those
    /// that are `Again` start anew, the one under way giving way. The new
    /// ones wait behind the jobs that wait, and everything that waits
    /// loads in the order of the list.
    ///
    /// A key is named once. Nobody relies on more: in a debug build a list
    /// that names a key twice panics, and in a release build only the last
    /// entry of the key counts, at its place; the earlier jobs are dropped
    /// unstarted.
    pub(crate) fn reconcile(&mut self, wanted: Vec<Wanted>) {
        let count = wanted.len();
        let wanted = last_per_key(wanted);
        debug_assert!(wanted.len() == count, "a reconcile list names a key twice");
        let first: HashMap<ImageKey, usize> = (wanted.iter().enumerate())
            .map(|(at, entry)| (entry.key().clone(), at))
            .collect();
        let named: HashSet<&ImageKey> = first.keys().collect();
        let mut stopped = Vec::new();
        let mut kinds = Vec::new();
        self.running.retain(|key, running| {
            let kept = named.contains(key);
            if !kept {
                stopped.push(Arc::clone(&running.stop));
                kinds.push(running.kind);
            }
            kept
        });
        kinds.into_iter().for_each(|kind| self.dropped(kind));
        self.runner.stop(&stopped);
        let mut jobs = Vec::new();
        for entry in wanted {
            match entry {
                Wanted::Kept(_) => {}
                Wanted::Missing(job) => {
                    if !self.running.contains_key(&job.key) {
                        jobs.push(job);
                    }
                }
                Wanted::Again(job) => {
                    self.stop_one(&job.key);
                    jobs.push(job);
                }
            }
        }
        self.settle();
        self.runner.prefer(first);
        self.begin(jobs);
    }

    /// Starts and stops the loads so that those of the images `wanted`
    /// names are under way: each is a place in `jobs` and what it needs.
    /// An image that is `Kept`, or `Missing` with a load of it under way,
    /// carries on; a `Missing` one with none starts, from a copy of its
    /// job, and a `Measure` one from its measuring twin
    /// ([`Job::measuring`]), so that one key never has a measure and a
    /// decode under way at once; and the loads of the images that `wanted`
    /// does not name stop. The images of `jobs` that `wanted` leaves out
    /// are not wanted.
    pub fn want(&mut self, jobs: &[Job], wanted: Vec<(usize, Need)>) {
        if self.held {
            return;
        }
        let entries = (wanted.into_iter())
            .map(|(at, need)| {
                let job = &jobs[at];
                match need {
                    _ if self.running.contains_key(&job.key) => Wanted::Kept(job.key.clone()),
                    Need::Kept => Wanted::Kept(job.key.clone()),
                    Need::Missing => Wanted::Missing(job.clone()),
                    Need::Measure => {
                        Wanted::Missing(job.measuring().unwrap_or_else(|| job.clone()))
                    }
                }
            })
            .collect();
        self.reconcile(entries);
    }

    /// `wanted`, and a `Kept` entry for every load under way that it does
    /// not name, so that reconciling stops none of them.
    pub(crate) fn adding(&self, mut wanted: Vec<Wanted>) -> Vec<Wanted> {
        let named: HashSet<&ImageKey> = wanted.iter().map(Wanted::key).collect();
        let kept: Vec<Wanted> = (self.running.keys())
            .filter(|key| !named.contains(key))
            .map(|key| Wanted::Kept(key.clone()))
            .collect();
        wanted.extend(kept);
        wanted
    }

    /// The images that have come since the last call, each once; those
    /// whose loads were stopped, or replaced by a newer one, are left out.
    pub fn poll(&mut self) -> Vec<Arrived> {
        let mut came = Vec::new();
        self.sort();
        for done in std::mem::take(&mut self.pending) {
            if self
                .running
                .get(&done.key)
                .is_some_and(|run| run.id == done.id)
            {
                let run = self
                    .running
                    .remove(&done.key)
                    .expect("the load is under way");
                self.tallies[run.kind.at()].done += 1;
                self.overall.done += 1;
                let Done {
                    key, image, look, ..
                } = done;
                came.push(Arrived { key, image, look });
            }
        }
        self.settle();
        came
    }

    /// Waits until a load comes or `deadline` passes, whichever is first;
    /// whether one came. What came stays for [`Loads::poll`], which gives it
    /// as it gives the rest; a result of a load that was stopped or replaced
    /// may wake it, and is then dropped there.
    pub fn wait_by(&mut self, deadline: Instant) -> bool {
        if !self.pending.is_empty() {
            return true;
        }
        let wait = deadline.saturating_duration_since(Instant::now());
        // The loads hold a sender themselves, so the channel does not end.
        match self.receiver.recv_timeout(wait) {
            Ok(done) => {
                self.pending.push(done);
                true
            }
            Err(_) => false,
        }
    }

    /// Stops every load, and waits for the programs outside kiri that
    /// drew to end, as they do when their time is up, but not for a
    /// renderer built into kiri, which cannot be stopped: what it draws
    /// is dropped.
    #[cfg(test)]
    pub fn stop(&mut self) {
        self.halt();
        self.wait(STOPPING);
    }

    /// Stops every load, as `Loads::stop` does, without waiting for the
    /// programs to end: [`Loads::wait`] does, such as once the pager has
    /// left its screen.
    pub fn halt(&mut self) {
        self.reconcile(Vec::new());
        self.stills.stop_all();
        let work: Vec<Arc<AtomicBool>> =
            (self.asked.drain()).map(|(_, asked)| asked.stop).collect();
        if !work.is_empty() {
            self.runner.stop(&work);
        }
        self.answered.clear();
    }

    /// Waits for the programs outside kiri that draw to end, for at most
    /// `limit`; whether they have.
    pub fn wait(&self, limit: Duration) -> bool {
        self.runner.wait(limit)
    }

    /// Gives each of `jobs` the number and the stop flag of a new load,
    /// and has the runner run them.
    fn begin(&mut self, jobs: Vec<Job>) {
        if jobs.is_empty() {
            return;
        }
        let mut queued = Vec::with_capacity(jobs.len());
        for job in jobs {
            let stop = Arc::new(AtomicBool::new(false));
            let id = self.next;
            self.next += 1;
            let kind = Kind::of(&job);
            let running = Running {
                id,
                stop: Arc::clone(&stop),
                kind,
            };
            self.running.insert(job.key.clone(), running);
            self.started(kind);
            queued.push(Queued { job, id, stop });
        }
        self.runner.run(queued, &self.sender);
    }

    /// Starts `job`, work whose result is no image ([`Job::asking`]), which
    /// the images that are wanted neither start nor stop: it answers until
    /// [`Loads::forget`] or [`Loads::halt`] stops it, or until work asked
    /// again under the same key gives way to it. What the work that gave
    /// way brings is dropped.
    pub(crate) fn ask(&mut self, job: Job) {
        let key = job.key.clone();
        self.forget(&key);
        let stop = Arc::new(AtomicBool::new(false));
        let id = self.next;
        self.next += 1;
        let asked = Asked {
            id,
            stop: Arc::clone(&stop),
        };
        self.asked.insert(key, asked);
        self.runner
            .run(vec![Queued { job, id, stop }], &self.sender);
    }

    /// The answers that came since the last call, each once; those of work
    /// that was stopped, or replaced by newer work, are left out.
    pub fn poll_answers(&mut self) -> Vec<Answered> {
        self.sort();
        std::mem::take(&mut self.answered)
    }

    /// Whether the work `key` is under way: asked, and not yet answered.
    #[cfg(test)]
    pub fn asking(&self, key: &ImageKey) -> bool {
        self.asked.contains_key(key)
    }

    /// Stops the work `key`, which is no longer wanted, if it is under way:
    /// what it brings is dropped, and so is an answer that came and is not
    /// taken yet.
    pub fn forget(&mut self, key: &ImageKey) {
        self.answered.retain(|answered| answered.key != *key);
        if let Some(asked) = self.asked.remove(key) {
            self.runner.stop(&[asked.stop]);
        }
    }

    /// Takes what came from the channel: the answers of work that is under
    /// way go to `answered`, those of work that was stopped or replaced are
    /// dropped, and the loads of images wait in `pending` for
    /// [`Loads::poll`], in the order they came.
    fn sort(&mut self) {
        let mut dones = std::mem::take(&mut self.pending);
        dones.extend(self.receiver.try_iter());
        for done in dones {
            if !matches!(done.key, ImageKey::Answer { .. }) {
                self.pending.push(done);
                continue;
            }
            if self
                .asked
                .get(&done.key)
                .is_some_and(|asked| asked.id == done.id)
            {
                self.asked.remove(&done.key);
                let answer = match done.image {
                    Ok(Loaded::Answer(answer)) => Ok(answer),
                    Ok(_) => Err(ImageError::Corrupt("the work gave a picture".to_owned())),
                    Err(error) => Err(error),
                };
                self.answered.push(Answered {
                    key: done.key,
                    answer,
                });
            }
        }
    }

    /// Takes the image `key` as loading, to come when the test says.
    #[cfg(test)]
    pub(crate) fn expect(&mut self, key: impl Into<ImageKey>) -> Arrival {
        let key = key.into();
        self.stop_one(&key);
        let id = self.next;
        self.next += 1;
        let stop = Arc::new(AtomicBool::new(false));
        let running = Running {
            id,
            stop: Arc::clone(&stop),
            kind: Kind::Render,
        };
        self.running.insert(key.clone(), running);
        self.started(Kind::Render);
        Arrival {
            sender: self.sender.clone(),
            id,
            key,
            stop,
            measures: false,
        }
    }
}

impl Drop for Loads {
    /// Stops the loads without waiting for their programs: a caller that
    /// is to wait for them calls [`Loads::wait`] first.
    fn drop(&mut self) {
        self.halt();
    }
}

#[cfg(test)]
mod tests;

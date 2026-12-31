//! The runner of the loads: where the jobs that `Loads::reconcile` starts
//! run. A `Runner` runs them on threads (`Threads`: the jobs wait in a queue
//! that the threads take from, with the programs outside kiri limited) or as
//! a test's script says, and has the builds of frames done by the CPU lane.
//!
//! The `Runner` trait is what `Loads` starts the jobs through; it also stops
//! them together, tells the order they are preferred in, waits for the
//! programs and has a task done on the CPU lane. `Threads` is its one real
//! runner, with the jobs waiting in a `Queue`, the threads that load them
//! and the places of the programs outside kiri that draw (`Programs`, at
//! most four at once). The jobs given to it are `Queued`, with the number
//! and stop flag of their load, and what they come to is a `Done`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

use crate::base::lock::lock;
use crate::images::{ImageError, ImageKey, Source};
use crate::load::jobs::{Job, Loaded, What, crashed, load};
use crate::load::lane::{Lane, THREADS, Task};
use crate::load::order::{Order, rank, take_first};
use crate::load::threads::{spawn_thread, start_threads};
use crate::load::worker::failure::Failure;
use crate::load::worker::handle::Handle;
use crate::load::worker::protocol::FILE_CHANGED;
use crate::session::look::Look;

/// A load that has come.
#[derive(Debug)]
pub(crate) struct Done {
    pub(super) id: u64,
    pub(super) key: ImageKey,
    pub(super) image: Result<Loaded, ImageError>,
    /// How the file it was read from looked then, if one was read.
    pub(super) look: Option<Look>,
}

/// Where the loads that [`Loads::reconcile`] starts run: on threads of
/// their own ([`Threads`]), or as a test's script says.
pub(crate) trait Runner: std::fmt::Debug {
    /// Runs `jobs`, newly started, each sending what it came to on `done`
    /// unless its stop flag is set by then.
    fn run(&mut self, jobs: Vec<Queued>, done: &Sender<Done>);
    /// Sets the stop flags `flags`, those of the loads that are stopped
    /// together: no job that waits starts between one flag set and the
    /// next.
    fn stop(&mut self, flags: &[Arc<AtomicBool>]) {
        for flag in flags {
            flag.store(true, Ordering::SeqCst);
        }
    }
    /// Runs the waiting jobs that `first` names before the others, in its
    /// order; the others in the order they waited. Told before the jobs
    /// that are run next, so that those wait in that order too.
    fn prefer(&mut self, first: HashMap<ImageKey, usize>);
    /// Waits for the programs outside kiri to end, for at most `limit`;
    /// whether they have.
    fn wait(&self, limit: Duration) -> bool;
    /// Has `task`, which builds frames or prepares a still, done on the CPU
    /// lane's threads, or at once when the runner has none.
    fn work(&mut self, task: Task) {
        task.finish();
    }
}

/// Runs the loads on threads of their own: the jobs wait in a queue that
/// the threads take from, with the programs outside kiri drawing for them
/// limited.
#[derive(Debug)]
pub(super) struct Threads {
    /// The jobs waiting, of every reload, and the programs outside kiri
    /// drawing for them.
    queue: Arc<Queue>,
    /// Whether builds of frames run where they are started, for a test that
    /// has no time to wait for a thread.
    inline: bool,
    /// Builds of frames kept to be run when a test says.
    held: Option<Held>,
    /// The threads that build frames, apart from those that load.
    lane: Lane,
    /// The handles of the workers that draw pages for the loads, which
    /// follow their order.
    handles: Vec<Weak<Handle>>,
}

impl Default for Threads {
    fn default() -> Self {
        // The loads and the lane go in the one order the runner is told.
        let order = Order::default();
        Threads {
            queue: Arc::new(Queue {
                order: order.clone(),
                ..Queue::default()
            }),
            inline: false,
            held: None,
            lane: Lane::new(THREADS, order),
            handles: Vec::new(),
        }
    }
}

/// Builds of frames that a test holds back, and runs when it says.
#[derive(Debug, Clone, Default)]
pub(crate) struct Held(Arc<Mutex<Vec<Task>>>);

#[cfg(test)]
impl Held {
    /// Runs the builds held, in the order they came, each piece after piece
    /// to its end.
    pub(crate) fn release(&self) {
        let tasks = std::mem::take(&mut *lock(&self.0));
        for task in tasks {
            task.finish();
        }
    }

    /// Runs one piece of each build held, in the order they came; those
    /// that have more to do stay held.
    pub(crate) fn step(&self) {
        let tasks = std::mem::take(&mut *lock(&self.0));
        let mut left = Vec::new();
        for mut task in tasks {
            if task.step() == crate::load::lane::Step::More {
                left.push(task);
            }
        }
        lock(&self.0).extend(left);
    }

    /// Holds `task` until it is released.
    pub(crate) fn hold(&self, task: Task) {
        lock(&self.0).push(task);
    }

    /// Drops the builds held without running them, as a lane that loses
    /// them would.
    pub(crate) fn drop_all(&self) {
        drop(std::mem::take(&mut *lock(&self.0)));
    }

    /// How many builds are held.
    pub(crate) fn len(&self) -> usize {
        lock(&self.0).len()
    }
}

/// The jobs waiting to load, of every reload, which the threads take
/// one at a time.
#[derive(Debug, Default)]
struct Queue {
    waiting: Mutex<Waiting>,
    programs: Programs,
    /// Which images go first, by their place in the order.
    order: Order,
}

/// The jobs waiting, in the order they were started.
#[derive(Debug, Default)]
struct Waiting {
    jobs: Vec<Queued>,
}

/// A job waiting, with the number and the stop flag of its load.
pub(crate) struct Queued {
    pub(super) job: Job,
    pub(super) id: u64,
    pub(super) stop: Arc<AtomicBool>,
}

impl std::fmt::Debug for Queued {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Queued")
            .field("job", &self.job)
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// How many programs draw diagrams at once.
pub const AT_ONCE: usize = 4;

/// The programs outside kiri that draw for the loads: at most
/// [`AT_ONCE`] at a time, however many
/// reloads started loads, as each one may be a browser.
#[derive(Debug, Default)]
struct Programs {
    running: Mutex<usize>,
    changed: Condvar,
}

impl Programs {
    /// Waits until no program runs, for at most `limit`; whether none
    /// does.
    fn wait_for_none(&self, limit: Duration) -> bool {
        let start = Instant::now();
        let mut running = lock(&self.running);
        while *running > 0 {
            let Some(left) = limit.checked_sub(start.elapsed()) else {
                return false;
            };
            let wait = self.changed.wait_timeout(running, left);
            running = wait.unwrap_or_else(|e| e.into_inner()).0;
        }
        true
    }
}

/// A program's place among [`Programs`], given back when it is dropped.
struct Place<'a>(&'a Programs);

impl Drop for Place<'_> {
    fn drop(&mut self) {
        *lock(&self.0.running) -= 1;
        self.0.changed.notify_all();
    }
}

impl Runner for Threads {
    fn run(&mut self, jobs: Vec<Queued>, done: &Sender<Done>) {
        // A page is drawn by the worker of its document: its handle has a
        // thread of its own to wait for it, and a thread of the loads, or a
        // place of a program, would only stand by.
        let (pages, jobs): (Vec<_>, Vec<_>) =
            (jobs.into_iter()).partition(|queued| matches!(queued.job.compute, What::Page(_)));
        for queued in pages {
            self.page(queued, done);
        }
        // As many threads as programs may draw at once, and one more for
        // the jobs that need none while they do.
        let programs = jobs.iter().filter(|queued| queued.job.program).count();
        let threads = programs.min(AT_ONCE) + usize::from(programs < jobs.len());
        let mut waiting = lock(&self.queue.waiting);
        waiting.jobs.extend(jobs);
        drop(waiting);
        self.spawn(threads, done);
    }

    fn prefer(&mut self, first: HashMap<ImageKey, usize>) {
        self.queue.order.set(first);
        let order = self.queue.order.get();
        self.handles.retain(|handle| match handle.upgrade() {
            Some(handle) => {
                handle.follow(Arc::clone(&order));
                true
            }
            None => false,
        });
    }

    fn wait(&self, limit: Duration) -> bool {
        self.queue.programs.wait_for_none(limit)
    }

    fn stop(&mut self, flags: &[Arc<AtomicBool>]) {
        self.queue.stop(flags, || {});
    }

    fn work(&mut self, task: Task) {
        if let Some(held) = &self.held {
            lock(&held.0).push(task);
        } else if self.inline {
            task.finish();
        } else {
            self.lane.add(task);
        }
    }
}

#[cfg(test)]
impl Threads {
    /// Threads that run builds of frames where they are started.
    pub(super) fn inline() -> Self {
        Threads {
            inline: true,
            ..Threads::default()
        }
    }

    /// Threads that keep builds of frames in `held`, to run when a test
    /// says.
    pub(super) fn holding(held: Held) -> Self {
        Threads {
            held: Some(held),
            ..Threads::default()
        }
    }
}

impl Threads {
    /// Has the worker of `queued`'s document draw its page, which then
    /// comes on `done`, unless it was stopped by then.
    pub(super) fn page(&mut self, queued: Queued, done: &Sender<Done>) {
        let Queued { job, id, stop } = queued;
        let What::Page(page) = job.compute else {
            unreachable!("only a page goes to a worker");
        };
        let Some(worker) = job.context.workers.get(job.key.document()) else {
            let error = ImageError::Page("no worker draws this page".to_owned());
            let _ = done.send(Done {
                id,
                key: job.key,
                image: Err(error),
                look: None,
            });
            return;
        };
        // The handle's requests go in the order the loads prefer, as those
        // of the queue and the lane do.
        let weak = worker.downgrade();
        if !self.handles.iter().any(|handle| handle.ptr_eq(&weak)) {
            self.handles.push(weak);
        }
        worker.follow(self.queue.order.get());
        let among_files = job.context.workers.are_among_files();
        let (sender, key, flag) = (done.clone(), job.key.clone(), Arc::clone(&stop));
        worker.page(job.key, page, stop, move |page| {
            // What was stopped is dropped, as the queue drops it.
            if flag.load(Ordering::SeqCst) {
                return;
            }
            let image = match page {
                Ok(drawn) => Ok(Loaded::Page {
                    picture: Source::Raster(Arc::new(drawn.image)),
                    links: drawn.links,
                }),
                Err(Failure::Stopped) => return,
                Err(why @ (Failure::Cpu | Failure::Heap | Failure::Slow)) => {
                    Err(ImageError::PageLimit(why.to_string()))
                }
                // Among files nothing is read again, so no reload is offered.
                Err(Failure::Changed) if among_files => {
                    Err(ImageError::Page(FILE_CHANGED.to_owned()))
                }
                Err(why) => Err(ImageError::Page(why.to_string())),
            };
            // Nobody to take it once the loads are dropped.
            let _ = sender.send(Done {
                id,
                key,
                image,
                look: None,
            });
        });
    }

    /// Starts `threads` threads to load the jobs waiting, which send what
    /// they come to on `done`. Without a thread of its own, the work is done
    /// here, as it would be without loading in the background; none is asked
    /// for when nothing new waits.
    fn spawn(&mut self, threads: usize, done: &Sender<Done>) {
        let state = (Arc::clone(&self.queue), done.clone());
        start_threads(
            threads,
            &state,
            |(queue, sender)| queue.work(sender),
            spawn_thread,
        );
    }
}

impl Queue {
    /// Sets the stop flags `flags`, calling `between` after each, with the
    /// jobs that wait held: a thread that is freed by the first flag finds
    /// the others set when it looks for its next job. Without it a job
    /// that was stopped with the rest could be taken between two flags and
    /// start.
    fn stop(&self, flags: &[Arc<AtomicBool>], mut between: impl FnMut()) {
        let _waiting = lock(&self.waiting);
        for flag in flags {
            flag.store(true, Ordering::SeqCst);
            between();
        }
    }

    /// Loads the jobs one after another until none is left, and sends
    /// each image that is still wanted to `sender`.
    fn work(&self, sender: &Sender<Done>) {
        while let Some((queued, place)) = self.take() {
            let Queued { job, id, stop } = queued;
            // A renderer or decoder that panics fails this load alone.
            let loaded = crate::panics::catch(|| load(&job, &stop));
            drop(place);
            let (image, look) =
                loaded.unwrap_or_else(|panic| (Err(crashed(&job.compute, panic.as_ref())), None));
            if stop.load(Ordering::SeqCst) {
                continue;
            }
            let done = Done {
                id,
                key: job.key,
                image,
                look,
            };
            // Nobody to take it once the loads are dropped.
            if sender.send(done).is_err() {
                break;
            }
        }
    }

    /// The next job to load, and the place of its program among the
    /// [`Programs`] if a program draws it: the first that waits, in the
    /// order [`Runner::prefer`] told, or while no program may start, the
    /// first that needs none. Waits while every job that waits needs a
    /// program and none may start; `None` once no job that was not
    /// stopped waits.
    fn take(&self) -> Option<(Queued, Option<Place<'_>>)> {
        loop {
            let mut waiting = lock(&self.waiting);
            // Counted before the program can start, and so before it looks
            // at its stop flag: stopping sets the flag before it counts
            // the programs, and a flag set before this lock is seen here.
            let mut running = lock(&self.programs.running);
            let first = self.order.get();
            let jobs = &mut waiting.jobs;
            let room = *running < AT_ONCE;
            let stopped = |queued: &Queued| queued.stop.load(Ordering::SeqCst);
            let place = |at, queued: &Queued| {
                (room || !queued.job.program).then(|| (rank(&first, &queued.job.key), at))
            };
            if let Some(queued) = take_first(jobs, stopped, place) {
                if !queued.job.program {
                    return Some((queued, None));
                }
                *running += 1;
                return Some((queued, Some(Place(&self.programs))));
            }
            if jobs.is_empty() {
                return None;
            }
            drop(waiting);
            // Woken when a program ends; a stop, or a job that needs no
            // program, is seen within the timeout.
            let wait = (self.programs.changed).wait_timeout(running, Duration::from_millis(20));
            drop(wait);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load::testing::{Gated, diagrams};
    use std::sync::mpsc;

    #[test]
    fn a_job_that_waits_does_not_start_between_the_stop_flags_of_one_stop() {
        let gated = Gated::default();
        let (sender, _receiver) = mpsc::channel();
        let mut threads = Threads::default();
        let flags: Vec<Arc<AtomicBool>> = (0..2).map(|_| Arc::default()).collect();
        let queued = (diagrams(&gated, &["a", "b"]).into_iter().zip(&flags))
            .enumerate()
            .map(|(id, (job, stop))| Queued {
                job,
                id: id as u64,
                stop: Arc::clone(stop),
            })
            .collect();
        threads.run(queued, &sender);
        assert_eq!(gated.until(1), ["a"]);
        // The stop of `a` frees the thread, which looks for the next job as
        // soon as it can; the stop of `b` comes after it has had its time.
        let mut first = true;
        threads.queue.stop(&flags, || {
            if std::mem::take(&mut first) {
                let start = Instant::now();
                while gated.started().len() < 2 && start.elapsed() < Duration::from_millis(300) {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        });
        gated.open.store(true, Ordering::SeqCst);
        assert_eq!(gated.started(), ["a"]);
    }

    #[test]
    fn a_worker_handle_given_the_runner_s_order_follows_what_it_is_told() {
        use crate::load::worker::handle::{Handle, Rules};
        use crate::load::worker::limits::Limits;
        use crate::load::worker::protocol::Source;
        use crate::load::worker::spawn::script;

        let mut threads = Threads::default();
        let rules = Rules::of(Limits { cpu: 1, heap: 1 });
        let source = Source::Path("a.pdf".into());
        let order = threads.queue.order.clone();
        let seat = crate::load::worker::pool::WorkerPool::default().seat(0);
        let handle = Handle::start_with(source, script("exit 0"), rules, seat, order).unwrap();
        threads.prefer(HashMap::from([(ImageKey::from("p1"), 0)]));
        assert!(Arc::ptr_eq(
            &handle.order().get(),
            &threads.queue.order.get()
        ));
    }

    #[test]
    fn the_loads_and_the_lane_share_the_one_order_the_runner_is_told() {
        let mut threads = Threads::default();
        threads.prefer(HashMap::from([(ImageKey::from("a.gif"), 0)]));
        let (queue, lane) = (threads.queue.order.get(), threads.lane.order.get());
        assert!(Arc::ptr_eq(&queue, &lane));
        assert_eq!(lane.get(&ImageKey::from("a.gif")), Some(&0));
    }

    /// A worker that does `page` for a page, `$a` being its number and `$b`
    /// its width, in a handle of an order of its own, as the frontend makes it.
    fn page_worker(page: &str) -> crate::load::worker::share::Share {
        use crate::load::worker::handle::{Handle, Rules};
        use crate::load::worker::limits::Limits;
        use crate::load::worker::protocol::Source;
        use crate::load::worker::share::Share;
        use crate::load::worker::spawn::script;

        let script_text = format!(
            r#"while read -r w a b; do case $w in
                open) dd bs=1 count=$b of=/dev/null 2>/dev/null; printf 'PAGES 8 2\n1 1\n1 1\n';;
                page) {page};; esac; done"#
        );
        let rules = Rules::of(Limits {
            cpu: 1,
            heap: 1 << 30,
        });
        let source = Source::Path("a.pdf".into());
        let seat = crate::load::worker::pool::WorkerPool::default().seat(0);
        let handle =
            Handle::start_with(source, script(&script_text), rules, seat, Order::default())
                .unwrap();
        Share::new(handle)
    }

    const DRAW: &str = r#"n=$((4*a*b)); printf 'RGBA %d %d %d\n' $n $b $a; head -c $n /dev/zero"#;

    fn queued(job: Job, id: u64) -> Queued {
        Queued {
            job,
            id,
            stop: Arc::default(),
        }
    }

    #[test]
    fn a_page_job_is_drawn_by_the_handle_of_its_context() {
        let (sender, receiver) = mpsc::channel();
        let mut threads = Threads::default();
        let linked = format!(r"printf 'LINKS 21 1\n- 1 1 2 3 4 page 2 0\n'; {DRAW}");
        let worker = page_worker(&linked);
        let job = Job::page(3, 8, Some(worker.clone()));
        threads.run(vec![queued(job, 7)], &sender);
        let done = receiver.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!((done.id, done.key.to_string()), (7, "page 3".to_owned()));
        let came = match &done.image {
            Ok(Loaded::Page { picture, links }) => Some((picture.size(), links.len())),
            _ => None,
        };
        assert_eq!(came, Some(((8, 3), 1)), "{:?}", done.image);
    }

    #[test]
    fn a_page_that_fails_comes_as_an_error_that_says_why() {
        let (sender, receiver) = mpsc::channel();
        let mut threads = Threads::default();
        let worker = page_worker("printf 'ERROR 3\nbad'");
        threads.run(
            vec![queued(Job::page(1, 8, Some(worker.clone())), 1)],
            &sender,
        );
        let done = receiver.recv_timeout(Duration::from_secs(10)).unwrap();
        let error = done.image.err().map(|error| error.to_string());
        assert_eq!(error.as_deref(), Some("could not be drawn: bad"));
    }

    #[test]
    fn a_page_that_ends_in_a_limit_comes_as_a_limit_and_another_failure_does_not() {
        let told = |page: &str| {
            let (sender, receiver) = mpsc::channel();
            let mut threads = Threads::default();
            let worker = page_worker(page);
            threads.run(
                vec![queued(Job::page(1, 8, Some(worker.clone())), 1)],
                &sender,
            );
            let done = receiver.recv_timeout(Duration::from_secs(10)).unwrap();
            done.image.expect_err("a page that failed")
        };
        let cpu = told("kill -XCPU $$");
        assert!(matches!(&cpu, ImageError::PageLimit(why) if why == "too slow (CPU limit)"));
        let heap = told("echo 'memory allocation of 4096 bytes failed' >&2; kill -ABRT $$");
        assert!(matches!(&heap, ImageError::PageLimit(why) if why == "too big (memory limit)"));
        assert!(cpu.is_limit() && heap.is_limit());
        let killed = told("kill -KILL $$");
        assert!(matches!(killed, ImageError::Page(_)), "{killed:?}");
        assert!(!killed.is_limit());
    }

    #[test]
    fn a_slow_page_holds_up_neither_the_threads_of_the_loads_nor_a_place_of_a_program() {
        let (sender, receiver) = mpsc::channel();
        let mut threads = Threads::default();
        // The page is drawn once the file `go` is there, or in the end by
        // itself, so that a fault fails the test and does not hang it.
        let dir = crate::testing::Scratch::new("runner-slow-page");
        let go = dir.join("go");
        let wait = format!(
            "i=0; while [ ! -e '{}' ] && [ $i -lt 800 ]; do sleep 0.01; i=$((i+1)); done",
            go.display()
        );
        let worker = page_worker(&format!("{wait}; {DRAW}"));
        let page = queued(Job::page(1, 8, Some(worker.clone())), 1);
        let gated = Gated::default();
        gated.open.store(true, Ordering::SeqCst);
        let diagram = diagrams(&gated, &["a"]).remove(0);
        // The page is first in the queue, and waits.
        threads.run(vec![page, queued(diagram, 2)], &sender);
        let first = receiver.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(
            first.key.to_string(),
            "mermaid block",
            "the diagram comes first"
        );
        let running = *threads.queue.programs.running.lock().unwrap();
        assert_eq!(running, 0, "a page holds no place of a program");
        std::fs::write(&go, "").unwrap();
        let second = receiver.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(second.key.to_string(), "page 1");
    }

    #[test]
    #[ignore = "slow"]
    fn a_page_that_was_stopped_is_not_told() {
        let (sender, receiver) = mpsc::channel();
        let mut threads = Threads::default();
        let worker = page_worker(&format!("sleep 1; {DRAW}"));
        let page = queued(Job::page(1, 8, Some(worker.clone())), 1);
        page.stop.store(true, Ordering::SeqCst);
        threads.run(vec![page], &sender);
        let told = receiver.recv_timeout(Duration::from_millis(1500));
        assert!(told.is_err(), "{told:?}");
    }

    #[test]
    fn the_handle_of_a_page_follows_the_order_the_runner_is_told() {
        let (sender, _receiver) = mpsc::channel();
        let mut threads = Threads::default();
        // A handle of an order of its own, as the frontend makes it.
        let worker = page_worker(DRAW);
        threads.queue.order.set(HashMap::new());
        threads.run(
            vec![queued(Job::page(1, 8, Some(worker.clone())), 1)],
            &sender,
        );
        threads.prefer(HashMap::from([(ImageKey::from("p1"), 0)]));
        let handle_order = worker.order().get();
        assert_eq!(handle_order.get(&ImageKey::from("p1")), Some(&0));
    }
}

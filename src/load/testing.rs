//! The test doubles of the loads, which the tests of other modules use too: a
//! runner that only notes the jobs (`Expecting`) and the loads it brings
//! (`Arrival`), a renderer that waits (`Gated`), threads that hold or run
//! builds at once, and the constructors of jobs and loads that use them.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::diagrams::{FormulaColors, Renderer, Request};
use crate::images::{ImageError, ImageKey, Source};
use crate::load::jobs::{Context, Fetch, Job, Loaded, What};
use crate::load::lane::Task;
use crate::load::loads::{Loads, STOPPING, Wanted};
use crate::load::runner::{Done, Held, Queued, Runner, Threads};
use crate::load::url::Fetched;
use crate::typeset::fonts::Fonts;
use crate::typeset::images::Measured;
use crate::typeset::images::decode::pixel_bytes;
use crate::typeset::theme::Paper;
use image::ImageFormat;

impl Job {
    /// The job of the image file `url`, relative to a directory that does
    /// not exist, so that it fails to load at once, as a reload builds it
    /// with a plain context.
    pub(crate) fn file(url: &str) -> Job {
        Job::image(url, std::path::Path::new("/nonexistent"))
    }

    /// A job that must never run: the loads it is given to are run by an
    /// [`Expecting`] runner, which only notes it.
    pub(crate) fn named(key: impl Into<ImageKey>) -> Job {
        Job {
            key: key.into(),
            fetch: None,
            compute: What::Decode,
            program: false,
            in_text: false,
            context: Arc::new(context(crate::diagrams::NoRenderer)),
        }
    }

    /// The job of the image file at `path`, read by its path.
    pub(crate) fn path(path: &std::path::Path) -> Job {
        Job {
            key: path.to_string_lossy().as_ref().into(),
            fetch: Some(Fetch::Path {
                path: path.to_path_buf(),
            }),
            compute: What::Decode,
            program: false,
            in_text: false,
            context: Arc::new(context(crate::diagrams::NoRenderer)),
        }
    }

    /// The job of page `number` of a PDF, drawn `width` pixels wide by the
    /// worker of `worker`, keyed as the planner keys it.
    pub(crate) fn page(
        number: usize,
        width: u32,
        worker: Option<crate::load::worker::share::Share>,
    ) -> Job {
        let page = crate::load::worker::handle::Page {
            number,
            width,
            tallest: 65532,
        };
        Job {
            key: ImageKey::Page {
                document: 0,
                number,
                width,
            },
            fetch: None,
            compute: What::Page(page),
            program: false,
            in_text: false,
            context: Arc::new(Context {
                workers: (worker.into_iter().map(|worker| (0, worker))).collect(),
                ..context(crate::diagrams::NoRenderer)
            }),
        }
    }

    /// What the job of a page comes to, drawn by its worker
    /// ([`Queued::drawn_by_the_worker`]).
    pub(crate) fn drawn_by_its_worker(self) -> Result<Loaded, ImageError> {
        let (id, stop) = (0, Default::default());
        Queued {
            job: self,
            id,
            stop,
        }
        .drawn_by_the_worker()
    }

    /// The job of the image at `url`, relative to `base`.
    pub(crate) fn image(url: &str, base: &std::path::Path) -> Job {
        Job {
            key: url.into(),
            fetch: Some(Fetch::Url {
                url: url.to_owned(),
                base: base.to_path_buf(),
            }),
            compute: What::Decode,
            program: false,
            in_text: false,
            context: Arc::new(context(crate::diagrams::NoRenderer)),
        }
    }
}

/// Draws each diagram once `open` is set, or ends when its load is
/// stopped, and notes the source of each one it starts on.
#[derive(Clone, Default)]
pub(crate) struct Gated {
    pub(crate) started: Arc<Mutex<Vec<String>>>,
    pub(crate) open: Arc<AtomicBool>,
}

impl Gated {
    /// The jobs of the Mermaid diagrams `names`, each of one line, which
    /// this draws one at a time as no program does, keyed as diagrams drawn
    /// as `look` says are.
    pub(crate) fn jobs(&self, names: &[&str], look: u64) -> Vec<Job> {
        let context = Arc::new(context(self.clone()));
        (names.iter())
            .map(|name| {
                let job = diagram(name, false, &context);
                let key = job.key.with_look(look);
                Job { key, ..job }
            })
            .collect()
    }

    /// The sources of the diagrams started, in the order they were.
    pub(crate) fn started(&self) -> Vec<String> {
        self.started.lock().unwrap().clone()
    }

    /// Waits until `count` diagrams have started, for at most ten
    /// seconds; the sources of those that have.
    pub(crate) fn until(&self, count: usize) -> Vec<String> {
        crate::testing::comes_true(|| self.started().len() >= count);
        self.started()
    }
}

impl Renderer for Gated {
    fn draws(&self, _: &str) -> bool {
        true
    }

    fn render(
        &self,
        request: &Request,
    ) -> Result<crate::diagrams::Drawn, crate::diagrams::DiagramError> {
        let stop = request.stop.expect("a stop flag");
        self.started
            .lock()
            .unwrap()
            .push(request.source.trim().to_owned());
        while !self.open.load(Ordering::SeqCst) && !stop.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        Err("drawn".into())
    }
}

/// A job for the diagram `source`, which a program draws or not, loaded as
/// `context` says.
pub(super) fn diagram(source: &str, program: bool, context: &Arc<Context>) -> Job {
    let source = format!("{source}\n");
    Job {
        key: ImageKey::rendered("mermaid", &source),
        fetch: None,
        compute: What::Diagram {
            language: "mermaid".to_owned(),
            source,
            line: 1,
            by_line: true,
        },
        program,
        in_text: false,
        context: Arc::clone(context),
    }
}

/// The jobs of the diagrams `names`, which `gated` draws one at a
/// time as no program draws them.
pub(super) fn diagrams(gated: &Gated, names: &[&str]) -> Vec<Job> {
    let context = Arc::new(context(gated.clone()));
    names
        .iter()
        .map(|name| diagram(name, false, &context))
        .collect()
}

/// What loading with `renderer` needs.
pub(super) fn context(renderer: impl Renderer + Send + Sync + 'static) -> Context {
    Context {
        renderer: Box::new(renderer),
        theme: Paper::Light,
        formula: FormulaColors::default(),
        panel: true,
        largest: None,
        max_file_size: crate::images::DEFAULT_MAX_FILE_SIZE,
        animated: false,
        fonts: Arc::new(Fonts::none()),
        workers: Default::default(),
    }
}

impl Queued {
    /// The key of the image the job loads.
    pub(crate) fn key(&self) -> &ImageKey {
        &self.job.key
    }

    /// The image file the job reads, and the directory a relative path is
    /// read from.
    pub(crate) fn fetches(&self) -> Option<(&str, &std::path::Path)> {
        match self.job.fetch.as_ref()? {
            Fetch::Url { url, base } => Some((url.as_str(), base.as_path())),
            Fetch::Path { path } => Some((path.to_str()?, std::path::Path::new(""))),
        }
    }

    /// Whether the job measures its picture rather than decoding it.
    pub(crate) fn measures(&self) -> bool {
        self.job.measures()
    }

    /// Whether the job is work that is no image ([`What::Ask`]).
    pub(crate) fn asks(&self) -> bool {
        matches!(self.job.compute, What::Ask(_))
    }

    /// What work that is no image comes to, run here and now, as a thread
    /// of the loads would run it.
    pub(crate) fn asked(&self) -> Result<Loaded, ImageError> {
        super::jobs::compute(&self.job.context, &self.job.compute, None, &self.stop)
    }

    /// Whether the job reads an image file by its path.
    pub(crate) fn reads_a_path(&self) -> bool {
        matches!(self.job.fetch, Some(Fetch::Path { .. }))
    }

    /// What the job comes to when the file it reads holds `bytes`: computed
    /// as the real load does, a size for a measure, pixels for a decode.
    pub(crate) fn computed(&self, bytes: Vec<u8>) -> Result<Loaded, ImageError> {
        let named = match self.job.fetch.as_ref() {
            Some(Fetch::Path { path }) => ImageFormat::from_path(path).ok(),
            _ => None,
        };
        let fetched = Fetched {
            bytes,
            named,
            look: None,
        };
        super::jobs::compute(
            &self.job.context,
            &self.job.compute,
            Some(fetched),
            &self.stop,
        )
    }

    /// The page the job asks its document's worker for, waited for here and
    /// now, as a thread of the loads would ask it.
    pub(crate) fn drawn_by_the_worker(self) -> Result<Loaded, ImageError> {
        let (sender, receiver) = std::sync::mpsc::channel();
        Threads::default().page(self, &sender);
        let done = receiver.recv_timeout(Duration::from_secs(10));
        done.expect("the worker answers").image
    }

    /// The load as a test's script brings it, to come on `done`.
    pub(crate) fn arrival(&self, done: &Sender<Done>) -> Arrival {
        Arrival {
            sender: done.clone(),
            id: self.id,
            key: self.job.key.clone(),
            stop: Arc::clone(&self.stop),
            measures: self.job.measures(),
        }
    }
}

/// An image a test has loading, which comes when it says.
#[derive(Debug)]
pub(crate) struct Arrival {
    pub(super) sender: Sender<Done>,
    pub(super) id: u64,
    pub(super) key: ImageKey,
    pub(super) stop: Arc<AtomicBool>,
    /// Whether the load measures its picture rather than decoding it.
    pub(super) measures: bool,
}

impl Arrival {
    /// The key of the image the load is of.
    pub(crate) fn key(&self) -> &ImageKey {
        &self.key
    }

    /// Whether the load was stopped.
    pub(crate) fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// Whether the load measures its picture rather than decoding it.
    pub(crate) fn measures(&self) -> bool {
        self.measures
    }

    /// The image comes as `image`: for a load that measures, the size of
    /// `image` comes, as a measure of its file would give it.
    pub(crate) fn come(self, image: Result<Source, ImageError>) {
        let measures = self.measures;
        self.come_as(image.map(|source| match measures {
            true => Loaded::Size(measured(&source)),
            false => Loaded::Pixels(source),
        }));
    }

    /// The load comes to `image`: pixels, or a size.
    pub(crate) fn come_as(self, image: Result<Loaded, ImageError>) {
        let done = Done {
            id: self.id,
            key: self.key,
            image,
            look: None,
        };
        self.sender.send(done).expect("the loads to take it");
    }
}

/// What measuring the file of `source` gives: its size and unit, and the
/// bytes of one frame of its pixels, or its file's for an SVG.
pub(crate) fn measured(source: &Source) -> Measured {
    let bytes = match source {
        Source::Svg(_) => source.bytes(),
        _ => pixel_bytes(source.size()),
    };
    Measured {
        size: source.size(),
        unit: source.unit(),
        bytes,
        print: None,
    }
}

/// A runner that runs nothing and notes each job it is given, in the
/// order it is given them, as an `Arrival` that a test brings to come when
/// it says. The lane's work is done at once, or held in the [`Held`] it
/// has.
#[derive(Debug, Default, Clone)]
pub(crate) struct Expecting(
    pub(crate) std::rc::Rc<std::cell::RefCell<Vec<(ImageKey, Arrival)>>>,
    Option<Held>,
);

impl Expecting {
    /// A runner that notes its jobs as [`Expecting`] does, and holds the
    /// lane's work until the [`Held`] that comes with it releases it.
    pub(crate) fn holding_lane() -> (Self, Held) {
        let held = Held::default();
        (Self(Default::default(), Some(held.clone())), held)
    }

    /// The first load noted that has not been taken, with its key.
    pub(crate) fn take(&self) -> (ImageKey, Arrival) {
        self.0.borrow_mut().remove(0)
    }
}

impl Runner for Expecting {
    fn run(&mut self, jobs: Vec<Queued>, done: &Sender<Done>) {
        let mut noted = self.0.borrow_mut();
        noted.extend(
            jobs.iter()
                .map(|queued| (queued.key().clone(), queued.arrival(done))),
        );
    }

    fn prefer(&mut self, _: HashMap<ImageKey, usize>) {}

    fn wait(&self, _: Duration) -> bool {
        true
    }

    fn work(&mut self, task: Task) {
        match &self.1 {
            Some(held) => held.hold(task),
            None => task.finish(),
        }
    }
}

impl Loads {
    /// No loads, to run on threads, with the builds of frames run where they
    /// are started: a test cannot wait for a thread.
    pub(crate) fn inline_builds() -> Self {
        Self::with(Box::new(Threads::inline()))
    }

    /// No loads, to run on threads, with the builds of frames held back until
    /// the [`Held`] that comes with them releases them.
    pub(crate) fn held_builds() -> (Self, Held) {
        let held = Held::default();
        (Self::with(Box::new(Threads::holding(held.clone()))), held)
    }

    /// Has a program draw the diagram `key`, which ends when `ending` says
    /// once it is told to stop, and draws nothing; it draws when this
    /// returns.
    pub(crate) fn program(&mut self, key: ImageKey, ending: Ending) {
        let job = Job {
            key: key.clone(),
            fetch: None,
            compute: What::Diagram {
                language: "mermaid".to_owned(),
                source: "slow\n".to_owned(),
                line: 1,
                by_line: true,
            },
            program: true,
            in_text: false,
            context: Arc::new(context(Slow(ending))),
        };
        self.reconcile(self.adding(vec![Wanted::Again(job)]));
        let start = Instant::now();
        while self.wait(Duration::ZERO) && start.elapsed() < STOPPING {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Loads the diagrams `names`, each a Mermaid diagram of one line,
    /// with `gated`, one at a time, as no program draws them, keyed as
    /// diagrams drawn as `look` says are.
    pub(crate) fn gated(&mut self, names: &[&str], gated: &Gated, look: u64) {
        let jobs = gated.jobs(names, look).into_iter().map(Wanted::Again);
        self.reconcile(self.adding(jobs.collect()));
    }
}

/// When a program of [`Loads::program`], told to stop, ends: once the test
/// lets it, as a program given time to close does, or by itself after four
/// fifths of [`STOPPING`], 4 s, so that a wait for it in vain ends and is
/// seen. A program found still running therefore shows that nothing waited
/// that long for it, as kiri's wait of `STOPPING` would have; a shorter wait
/// it does not show.
#[derive(Clone, Default)]
pub(crate) struct Ending {
    may: Arc<AtomicBool>,
    ended: Arc<AtomicBool>,
}

impl Ending {
    /// An end that waits for nothing.
    pub(crate) fn at_once() -> Self {
        let ending = Self::default();
        ending.let_end();
        ending
    }

    /// Lets the program end.
    pub(crate) fn let_end(&self) {
        self.may.store(true, Ordering::SeqCst);
    }

    /// Whether the program has ended.
    pub(crate) fn ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }
}

/// Draws until it is told to stop, and ends as its [`Ending`] says.
struct Slow(Ending);

impl Renderer for Slow {
    fn draws(&self, _: &str) -> bool {
        true
    }

    fn render(
        &self,
        request: &Request,
    ) -> Result<crate::diagrams::Drawn, crate::diagrams::DiagramError> {
        let stop = request.stop.expect("a stop flag");
        while !stop.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let told = Instant::now();
        while !self.0.may.load(Ordering::SeqCst) && told.elapsed() < STOPPING * 4 / 5 {
            std::thread::sleep(Duration::from_millis(5));
        }
        // It is not over at once, so that a caller that does not wait for it
        // returns before it is.
        std::thread::sleep(Duration::from_millis(50));
        self.0.ended.store(true, Ordering::SeqCst);
        Err("stopped".into())
    }
}

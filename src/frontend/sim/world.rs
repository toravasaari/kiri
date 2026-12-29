//! The simulated disk and the virtual world: the files, the loads and the clock the script moves.

use super::ran::Ran;
use crate::frontend::Failure;
use crate::images::{ImageError, ImageKey, Source};
use crate::load::jobs::Loaded;
use crate::load::runner::{Done, Queued, Runner};
use crate::present::seen::Seen;
use crate::session::look::Look;
use crate::term::WindowSize;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// What a file looks like to `stat`, as the virtual clock saw it.
#[derive(Clone)]
pub(super) struct Stored {
    pub(super) bytes: Vec<u8>,
    /// When it was last written, since the start.
    pub(super) written: Duration,
}

/// The files of a simulated disk, by path.
#[derive(Default)]
pub(super) struct Disk {
    pub(super) files: BTreeMap<String, Stored>,
    /// The paths in `files` that are not regular files, such as standard
    /// input: they can be looked at and read, and `is_file` says no.
    pub(super) devices: std::collections::BTreeSet<String>,
}

/// The error text of a file that is not there, as the operating system
/// words it.
pub(super) const NO_SUCH_FILE: &str = "No such file or directory (os error 2)";

impl Disk {
    /// Whether `path` is a directory: a file is inside it.
    pub(super) fn is_dir(&self, path: &str) -> bool {
        let inside = format!("{}/", path.trim_end_matches('/'));
        self.files.keys().any(|name| name.starts_with(&inside))
    }

    /// How `path` looks: a file by its time and length, a directory, which
    /// is not a regular file, as one that has no time and is empty.
    pub(super) fn look(&self, path: &str) -> Result<Look, String> {
        if !self.files.contains_key(path) && self.is_dir(path) {
            return Ok(Look {
                modified: None,
                length: 0,
            });
        }
        let file = self
            .files
            .get(path)
            .ok_or_else(|| NO_SUCH_FILE.to_owned())?;
        Ok(Look {
            modified: Some(SystemTime::UNIX_EPOCH + file.written),
            length: file.bytes.len() as u64,
        })
    }

    pub(super) fn has(&self, path: &str) -> bool {
        self.files.contains_key(path) && !self.devices.contains(path)
    }

    pub(super) fn read(&self, path: &str) -> Result<String, String> {
        let file = self
            .files
            .get(path)
            .ok_or_else(|| NO_SUCH_FILE.to_owned())?;
        Ok(String::from_utf8_lossy(&file.bytes).into_owned())
    }

    pub(super) fn bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        let file = self
            .files
            .get(path)
            .ok_or_else(|| NO_SUCH_FILE.to_owned())?;
        Ok(file.bytes.clone())
    }
}

/// Which of the two streams of the process a write went to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stream {
    Out,
    Err,
}

/// Everything written to standard output and standard error, in the order
/// it was written: the only record of both. Behind a lock and not a
/// `RefCell`: the platform's standard error is `Send`.
#[derive(Default)]
pub(super) struct Log(Mutex<Vec<(Stream, Vec<u8>)>>);

impl Log {
    /// Records `bytes` written to `stream`, joined to the write before it
    /// when that went to the same stream.
    pub(super) fn write(&self, stream: Stream, bytes: &[u8]) {
        let mut log = self.0.lock().expect("no panic holds it");
        match log.last_mut() {
            Some((last, joined)) if *last == stream => joined.extend_from_slice(bytes),
            _ => log.push((stream, bytes.to_vec())),
        }
    }

    /// How many bytes `stream` has had so far.
    pub(super) fn written(&self, stream: Stream) -> usize {
        let log = self.0.lock().expect("no panic holds it");
        (log.iter())
            .filter(|(of, _)| *of == stream)
            .map(|(_, bytes)| bytes.len())
            .sum()
    }

    fn take(&self) -> Vec<(Stream, Vec<u8>)> {
        std::mem::take(&mut *self.0.lock().expect("no panic holds it"))
    }
}

/// What happens at a time of the script.
pub(super) enum Act {
    /// These bytes are typed.
    Keys(Vec<u8>),
    /// A file is written, which makes it newer.
    Write(String, String),
    /// A file is written and keeps its modification time, as a tool that
    /// sets the time back does.
    WriteKeepingTime(String, String),
    /// A file is removed.
    Remove(String),
    /// A file is moved over another, as an editor saves.
    Rename(String, String),
    /// The window is resized.
    Resize(u16, u16),
}

/// What the script and the virtual world share with the reload and the
/// terminal: the disk, the clock and the images on their way.
pub(super) struct World {
    pub(super) start: Instant,
    pub(super) elapsed: Cell<Duration>,
    pub(super) disk: RefCell<Disk>,
    /// The images on their way: when each comes, and as what.
    pub(super) coming: RefCell<Vec<Coming>>,
    /// What each load that starts comes to, as the script says.
    pub(super) loading: RefCell<Script>,
    /// How long the measures of some images take, by their keys; the others
    /// come at once.
    pub(super) measuring: RefCell<HashMap<ImageKey, Duration>>,
    /// The images that measure well and fail to decode, by their keys, with
    /// the failure.
    pub(super) breaking: RefCell<HashMap<ImageKey, ImageError>>,
    /// Whether the pages of a PDF are asked of its worker.
    pub(super) pages_by_worker: Cell<bool>,
    /// How long a slice of the outline that the pager asks for is on its way.
    pub(super) slices_take: Cell<Duration>,
    /// What was written to the terminal and to standard error, in order:
    /// the screen and standard output are one stream, as they are on a
    /// terminal.
    pub(super) log: Arc<Log>,
    /// Each file opened for reading, by its path, with how much had been
    /// written to the terminal when it was opened.
    pub(super) opened: RefCell<Vec<(String, usize)>>,
    /// How many files had been opened at each time the run set a handler
    /// for the signals or the pager's screen caught them.
    pub(super) caught: RefCell<Vec<usize>>,
    /// Each image file that a load started to read, with the directory its
    /// relative path is read from.
    pub(super) fetched: RefCell<Vec<(String, PathBuf)>>,
    /// Each page of a PDF the worker was asked to draw, as the key the
    /// planner gave it, with the time on the virtual clock then.
    pub(super) requested: RefCell<Vec<(ImageKey, Duration)>>,
    /// The key of each load that was stopped before its time came.
    pub(super) stopped: RefCell<Vec<ImageKey>>,
    /// What each frame showed, as the scene meant it.
    pub(super) seen: RefCell<Vec<Seen>>,
    /// The window's size now.
    pub(super) size: Cell<WindowSize>,
    /// How long each read of keys was asked to wait.
    pub(super) waits: RefCell<Vec<Duration>>,
    /// When the screen was left, on the real clock.
    pub(super) left: Cell<Option<Instant>>,
    /// How much had been written to standard error when the screen was
    /// left.
    pub(super) told_before_leaving: Cell<Option<usize>>,
    /// How long the terminal takes to answer a query; `None` when it never
    /// answers.
    pub(super) answering: Cell<Option<Duration>>,
    /// The size of a cell that it answers with; `None` when it does not
    /// answer that query.
    pub(super) cell: Cell<Option<(u16, u16)>>,
    /// The end of what was written to it that may be the start of a query.
    pub(super) unheard: RefCell<Vec<u8>>,
    /// One query for the cursor's position, by its place among them from 0,
    /// whose answer goes wrong as the script says.
    pub(super) mangled: Cell<Option<(usize, Mangle)>>,
    /// How many queries for the cursor's position were asked.
    pub(super) asked: Cell<usize>,
    /// When each answer on its way comes, in order, with its bytes: a whole
    /// answer, or a piece of one that was cut.
    pub(super) answers: RefCell<VecDeque<(Duration, Vec<u8>)>>,
    /// How many queries were asked that are never answered, or answered
    /// only in pieces.
    pub(super) unanswered: Cell<usize>,
    /// How many answers were on their way when the screen was left.
    pub(super) answers_left: Cell<usize>,
    /// Where each write to the terminal starts in what was written to it,
    /// with the time then.
    pub(super) written_at: RefCell<Vec<(usize, Duration)>>,
}

/// How the answer to one query for the cursor's position goes wrong.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Mangle {
    /// It never comes.
    Lost,
    /// It comes in two pieces, the second this long after the first.
    Cut(Duration),
}

impl World {
    /// A world with `disk`, in a window of `columns` × `rows` cells.
    pub(super) fn new(disk: Disk, columns: u16, rows: u16) -> Self {
        World {
            start: Instant::now(),
            elapsed: Cell::new(Duration::ZERO),
            disk: RefCell::new(disk),
            coming: RefCell::new(Vec::new()),
            loading: RefCell::new(Script::new()),
            measuring: RefCell::new(HashMap::new()),
            breaking: RefCell::new(HashMap::new()),
            pages_by_worker: Cell::new(false),
            slices_take: Cell::new(Duration::ZERO),
            log: Arc::default(),
            seen: RefCell::new(Vec::new()),
            opened: RefCell::new(Vec::new()),
            caught: RefCell::new(Vec::new()),
            fetched: RefCell::new(Vec::new()),
            requested: RefCell::new(Vec::new()),
            stopped: RefCell::new(Vec::new()),
            size: Cell::new(WindowSize {
                columns,
                rows,
                width: 0,
                height: 0,
            }),
            waits: RefCell::new(Vec::new()),
            left: Cell::new(None),
            told_before_leaving: Cell::new(None),
            answering: Cell::new(Some(Duration::ZERO)),
            cell: Cell::new(None),
            unheard: RefCell::new(Vec::new()),
            mangled: Cell::new(None),
            asked: Cell::new(0),
            answers: RefCell::new(VecDeque::new()),
            unanswered: Cell::new(0),
            answers_left: Cell::new(0),
            written_at: RefCell::new(Vec::new()),
        }
    }

    /// The next load of the image `key` comes after `after`, as `image`.
    pub(super) fn will_load(
        &self,
        key: ImageKey,
        after: Duration,
        image: Result<Source, ImageError>,
    ) {
        (self.loading.borrow_mut().entry(key).or_default()).push_back((after, image));
    }

    /// Has each measure of the image at `url` come `after` it started.
    pub(super) fn will_measure(&self, url: &str, after: Duration) {
        self.measuring
            .borrow_mut()
            .insert(ImageKey::from(url), after);
    }

    /// The image at `url` measures well and fails to decode with `error`.
    pub(super) fn will_fail_to_decode(&self, url: &str, error: ImageError) {
        self.breaking
            .borrow_mut()
            .insert(ImageKey::from(url), error);
    }

    /// The terminal answers queries after `answering`, or never with `None`,
    /// the one for its cells with `cell`, and with the query for the
    /// cursor's position that `mangled` names gone wrong.
    pub(super) fn answer_as(
        &self,
        answering: Option<Duration>,
        cell: Option<(u16, u16)>,
        mangled: Option<(usize, Mangle)>,
    ) {
        self.answering.set(answering);
        self.cell.set(cell);
        self.mangled.set(mangled);
    }

    /// How many answers are on their way; one that was cut counts by its
    /// last piece.
    pub(super) fn answers_owed(&self) -> usize {
        (self.answers.borrow().iter())
            .filter(|(_, bytes)| matches!(bytes.last(), Some(b'R' | b't' | b'\\')))
            .count()
    }

    /// The clock moves on to `at`, if that is later, and the images due by
    /// then come.
    pub(super) fn arrive(&self, at: Duration) {
        self.elapsed.set(self.elapsed.get().max(at));
        let due: Vec<Coming> = {
            let mut coming = self.coming.borrow_mut();
            let (due, later) = std::mem::take(&mut *coming)
                .into_iter()
                .partition(|coming| coming.at <= at);
            *coming = later;
            due
        };
        for coming in due {
            if coming.arrival.stopped() {
                (self.stopped.borrow_mut()).push(coming.arrival.key().clone());
            }
            coming.arrival.come_as(coming.image);
        }
    }

    /// Lets the clock run for `most` or until an image comes, which it
    /// does as it passes its time.
    pub(super) fn pass(&self, most: Duration) {
        let end = self.elapsed.get() + most;
        let next = (self.coming.borrow().iter()).map(|coming| coming.at).min();
        match next.filter(|at| *at <= end) {
            Some(at) => self.arrive(at),
            None => self.elapsed.set(end),
        }
    }

    /// What a run came to.
    pub(super) fn ran(&self, reloads: usize, result: Option<Result<(), Failure>>) -> Ran {
        let before_leaving = self.told_before_leaving.get();
        let log = self.log.take();
        let of = |stream| {
            let bytes = (log.iter().filter(|(at, _)| *at == stream))
                .flat_map(|(_, bytes)| bytes.iter().copied());
            String::from_utf8(bytes.collect()).expect("kiri writes UTF-8")
        };
        Ran {
            out: of(Stream::Out),
            err: of(Stream::Err),
            log,
            seen: self.seen.take(),
            opened: self.opened.take(),
            caught: self.caught.take(),
            fetched: self.fetched.take(),
            requested: self.requested.take(),
            stopped: self.stopped.take(),
            waits: self.waits.take(),
            elapsed: self.elapsed.get(),
            reloads,
            result,
            before_leaving,
            answers_left: self.answers_left.get(),
            written_at: self.written_at.take(),
        }
    }
}

pub(super) struct Coming {
    pub(super) at: Duration,
    pub(super) arrival: crate::load::testing::Arrival,
    pub(super) image: Result<Loaded, ImageError>,
}

/// What the script says a load of an image comes to, one for each time the
/// image starts loading: after how long, and as what.
pub(super) type Script = HashMap<ImageKey, VecDeque<(Duration, Result<Source, ImageError>)>>;

/// Runs the loads as the script says: each comes on the virtual clock, in
/// [`World::coming`], and one the script says nothing of never comes. A
/// measure comes at once unless `will_measure` says otherwise, and takes a
/// load of the script only when it fails; a decode of an image that
/// `will_fail_to_decode` names fails with its error. The
/// script is by the url of an image, whatever the document it is in, and by
/// the document for a page of a PDF.
pub(super) struct SimRunner {
    pub(super) world: Rc<World>,
}

impl std::fmt::Debug for SimRunner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SimRunner").finish_non_exhaustive()
    }
}

impl Runner for SimRunner {
    fn run(&mut self, jobs: Vec<Queued>, done: &std::sync::mpsc::Sender<Done>) {
        for queued in jobs {
            // Work that is no image runs here and now, on the real clock, as
            // the fake worker of a PDF answers it; its answer comes at once,
            // or for a slice of the outline as late as the script says.
            if queued.asks() {
                let takes = match crate::frontend::pdf::is_outline(queued.key()) {
                    true => self.world.slices_take.get(),
                    false => Duration::ZERO,
                };
                let at = self.world.elapsed.get() + takes;
                let arrival = queued.arrival(done);
                let image = queued.asked();
                (self.world.coming.borrow_mut()).push(Coming { at, arrival, image });
                continue;
            }
            if matches!(queued.key(), ImageKey::Page { .. }) {
                let page = (queued.key().clone(), self.world.elapsed.get());
                self.world.requested.borrow_mut().push(page);
                if self.world.pages_by_worker.get() {
                    let (at, arrival) = (self.world.elapsed.get(), queued.arrival(done));
                    let image = queued.drawn_by_the_worker();
                    (self.world.coming.borrow_mut()).push(Coming { at, arrival, image });
                    continue;
                }
            }
            if let Some((url, base)) = queued.fetches() {
                let fetched = (url.to_owned(), base.to_path_buf());
                self.world.fetched.borrow_mut().push(fetched);
            }
            let key = match queued.key() {
                key @ ImageKey::Page { .. } => key.clone(),
                key => key.clone().in_document(0),
            };
            let mut loading = self.world.loading.borrow_mut();
            let script = loading.get_mut(&key);
            // A measure comes at once, or as late as `will_measure` said, as
            // what the next load the script has for the image would give:
            // its size, leaving that load for the decode that follows, or
            // its failure, taking it, as no decode follows a failure.
            let measuring = self.world.measuring.borrow().get(&key).copied();
            let measure = measuring.unwrap_or(Duration::ZERO);
            let next = match (queued.measures(), script) {
                (true, Some(script)) => match script.front() {
                    Some((_, Ok(source))) => Some((measure, Ok(source.clone()))),
                    Some(_) => script.pop_front().map(|(_, failed)| (measure, failed)),
                    None => None,
                },
                (_, script) => (script.and_then(VecDeque::pop_front)).map(|(after, image)| {
                    match self.world.breaking.borrow().get(&key) {
                        Some(error) if image.is_ok() => (after, Err(error.clone())),
                        _ => (after, image),
                    }
                }),
            };
            // An image file that the script says nothing of is read from the
            // disk of the run, as the real load reads it.
            let unscripted = next.is_none() && queued.reads_a_path();
            drop(loading);
            if unscripted {
                let (path, _) = queued.fetches().expect("a path to read");
                let written = self.world.log.written(Stream::Out);
                (self.world.opened.borrow_mut()).push((path.to_owned(), written));
                let bytes = self.world.disk.borrow().bytes(path);
                let image = match bytes {
                    Ok(bytes) => queued.computed(bytes),
                    Err(_) => Err(ImageError::Missing(path.into())),
                };
                let at = self.world.elapsed.get();
                let arrival = queued.arrival(done);
                (self.world.coming.borrow_mut()).push(Coming { at, arrival, image });
                continue;
            }
            let Some((after, image)) = next else {
                continue;
            };
            let image = image.map(|source| match queued.measures() {
                true => Loaded::Size(crate::load::testing::measured(&source)),
                false => Loaded::Pixels(source),
            });
            let at = self.world.elapsed.get() + after;
            let arrival = queued.arrival(done);
            self.world
                .coming
                .borrow_mut()
                .push(Coming { at, arrival, image });
        }
    }

    fn prefer(&mut self, _: HashMap<ImageKey, usize>) {}

    /// No program draws.
    fn wait(&self, _: Duration) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load::jobs::Job;
    use crate::load::loads::Loads;
    use crate::session::loading::Need;

    #[test]
    fn a_page_takes_the_script_of_its_own_document() {
        let world = Rc::new(World::new(Disk::default(), 40, 10));
        let picture = |side| Ok(Source::Raster(image::RgbaImage::new(side, side).into()));
        let page = |document| Job::page(1, 8, None).key.in_document(document);
        world.will_load(page(0), Duration::ZERO, picture(1));
        world.will_load(page(1), Duration::ZERO, picture(2));
        let mut loads = Loads::with(Box::new(SimRunner {
            world: Rc::clone(&world),
        }));
        let mut job = Job::page(1, 8, None);
        job.key = page(1);
        loads.want(&[job], vec![(0, Need::Missing)]);
        let coming = world.coming.borrow();
        let size = match coming.first().map(|coming| &coming.image) {
            Some(Ok(Loaded::Pixels(source))) => Some(source.size()),
            _ => None,
        };
        assert_eq!(size, Some((2, 2)));
    }
}

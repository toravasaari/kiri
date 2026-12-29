//! The pager's handle of the worker of one document: its queue of requests,
//! asked one at a time, and a new worker when one ends, up to a limit.
//!
//! The requests wait in a lane's queue (`src/load/lane.rs`) that no thread
//! of the lane takes from: the handle's own thread is its second consumer,
//! which lives as long as the handle, takes an open that waits before any
//! page, then the page the view wants first (`Order`), and drops one that
//! was stopped before it starts. Each request's owner is told once what came
//! of it, an answer or why not, even when the request was dropped or its
//! work panicked.
//!
//! Between requests the worker is idle in the pool of the run (`pool.rs`),
//! which may end it for another document; the next request then starts a new
//! one, and no failure is counted. A request may have to wait there for a
//! place for its worker.
//!
//! An open may bring the first slice of the document's outline with it
//! ([`Handle::open_with_outline`]); later ones are asked as pages are, behind
//! those the view wants. A slice that ends its worker counts as a page that
//! does, and is not asked again.
//!
//! The texts of pages go behind all else, and give way to a page or an open
//! ([`Handle::text`], `handle/text.rs`).
//!
//! The handle keeps the regions whose text its pages lack for want of a font,
//! for a warning about the document.
//!
//! A new worker opens the document before its first page. The owner says
//! which open's pages it shows ([`Handle::adopt`]), and those are the
//! baseline: a page is drawn only by a worker that opened the same pages of
//! the same file, and one whose new worker finds others, or no file, tells
//! that the file changed. An open that the owner never showed, because it
//! failed, a newer one took its place or it has no pages, leaves the baseline
//! before. The worker is ended, and the next request starts a new one unless
//! the limit below holds, when it ends by itself, passes the time a request
//! may take, says what the protocol does not allow, or has drawn pages and
//! read texts past the mark; and when the request at work is no longer wanted,
//! has run over a while, and a wanted one waits, here or in the pool. A page
//! whose worker ends at its heap limit or is killed (SIGKILL or SIGTERM) after
//! drawing other pages is asked once more of a new worker, once in all.
//!
//! No new worker starts once a request was told that the file changed, nor
//! once the opens, pages and outline slices whose worker ended (`Ends`) reach,
//! all together, `MOST_ENDED` and one more for each `PAGES_PER_END` pages
//! drawn: a hostile document cannot keep kiri starting workers. Each request
//! is then told at once, until a reload starts the counts again; a worker
//! that lives still answers a change of the file itself. The workers that end
//! over texts have a limit of their own, so that a search never stops the
//! drawing.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::client::{hear, tell};
use super::failure::{Failure, How, failure};
use super::limits::Limits;
use super::pool::{Place, Rank, Seat, Took};
use super::protocol::{Answer, Drawn, Expect, FileIdentity, Request, Size, Source};
use super::running::{Group, Running};
use super::spawn::{self, Spawn};
use crate::base::lock::lock;
use crate::child::Asked;
use crate::load::lane::consumer::{Ender, Waits};
use crate::load::lane::{Lane, Step, Task};
use crate::load::order::{Order, rank};
use crate::typeset::fonts::Region;
use crate::typeset::images::ImageKey;
use crate::typeset::images::bookmarks::Bookmarks;
use crate::typeset::images::page_links::LinkTarget;

/// How long the handle waits for an answer before it looks again at
/// whether the request is still to be waited for.
const SLICE: Duration = Duration::from_millis(50);

/// The pages a worker draws may come to the heap limit divided by this, in
/// bytes of pixels, before a new worker takes its place: a constant
/// fraction, since the worker's own heap is not read (see [`Rules::mark`]).
const MARK: usize = 2;

/// The workers of a document that may end before no new one starts, when
/// it has drawn no page.
const MOST_ENDED: usize = 5;

/// The pages a document draws for each worker more that may end.
const PAGES_PER_END: usize = 4;

/// The pages whose text a document gives for each worker more that may end
/// over its texts: more than for a page drawn, since they are read by
/// themselves, to the end of the document, and a page at fault ends two
/// workers, one that read it among others and one that read it alone. So a
/// document with one such page in fifty is read to its end, however long it is,
/// and one of 100,000 pages can start no more than some 5,000 workers.
const TEXTS_PER_END: usize = 20;

/// The times and the mark a handle keeps its workers to.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Rules {
    /// The most time kiri runs for a new worker's open.
    pub open: Duration,
    /// The most time kiri runs for a page.
    pub page: Duration,
    /// The most time kiri runs for a slice of the outline. The worker
    /// ends one by itself in half a second and reads the names of the
    /// document's destinations in at most two more, so one that takes longer
    /// is in a call into hayro that has no end in sight, and the pages wait
    /// behind it.
    pub outline: Duration,
    /// The most time kiri runs for the texts of one answer. The worker
    /// ends them by itself in [`TEXT_SLICE`](super::protocol::TEXT_SLICE) but
    /// for the last page, and of 12,789 pages none took over 34 ms, nor did
    /// one made to be slow take over 160 ms: this leaves room for a computer
    /// many times slower, and for the fonts of the system, which are looked
    /// for once.
    pub text: Duration,
    /// How long the texts of pages are waited for when a page or an open waits
    /// behind them, of their document or of another that has no place for its
    /// worker. They are nobody's to wait for, so they need not be stopped first,
    /// as an unwanted page is.
    pub slow_text: Duration,
    /// How long a page that is no longer wanted is waited for when a wanted one
    /// waits behind it, of its document or of another that has no place for its
    /// worker, or when the open of another waits for a place. Ending it early
    /// costs the next one a new worker, about 3 ms to start, and its open, 0.15
    /// ms in the median of 501 files and 16 ms at most, while the unwanted page
    /// may take up to the CPU limit.
    pub unwanted: Duration,
    /// The bytes of pixels a worker may draw, and of what the texts it reads
    /// count for ([`LEFT_BY_TEXT`](text::LEFT_BY_TEXT),
    /// [`LEFT_BY_PAGE`](text::LEFT_BY_PAGE)), before a new one takes its
    /// place: an estimate of what drawing leaves in its heap, from the page
    /// sizes, since the worker does not report its heap. It is cautious: a
    /// worker held 4 to 30 MB after 300 pages, and 80 MB at most, when that
    /// was measured.
    pub mark: usize,
}

impl Rules {
    /// The rules for a worker of `limits`: 10 s for an open, 30 s for a
    /// page, 3 s for a slice of the outline and for one of texts, 1 s for an
    /// unwanted page, 100 ms for texts that a page waits for, and the mark at
    /// half its heap limit.
    pub(crate) fn of(limits: Limits) -> Rules {
        Rules {
            open: Duration::from_secs(10),
            page: Duration::from_secs(30),
            outline: Duration::from_secs(3),
            text: Duration::from_secs(3),
            slow_text: Duration::from_millis(100),
            unwanted: Duration::from_secs(1),
            mark: limits.heap / MARK,
        }
    }
}

/// A page to draw.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Page {
    /// Its number, the first being 1.
    pub number: usize,
    /// Its width in pixels.
    pub width: u32,
    /// The most pixels tall it may be.
    pub tallest: u32,
}

/// A slice of the outline to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Slice {
    /// The entry it starts from, the first being 0.
    pub from: usize,
    /// How long the worker reads, about.
    pub most: Duration,
}

/// The pages of a document, as the open of its worker answered.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Pages {
    /// The size of each.
    pub sizes: Vec<Size>,
    /// The identity of the file the worker mapped, when the document came
    /// from a file: a worker that opens it again and reports another one
    /// found the file changed.
    pub file: Option<FileIdentity>,
}

/// The handle of the worker of one document. Dropping it ends its thread
/// and kills its worker; a request still waiting is told it was stopped.
/// The drop waits for the thread to end, up to a slice of its wait for an
/// answer and longer when a reply is slow, so the last owner must not be
/// dropped on the view's thread.
pub struct Handle {
    lane: Lane,
    shared: Arc<Shared>,
    ender: Option<Ender>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Handle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Handle").finish_non_exhaustive()
    }
}

/// What the handle's thread and its owner share.
struct Shared {
    spawn: Spawn,
    rules: Rules,
    /// The open request of the document, as each new worker is sent it.
    open: Vec<u8>,
    /// The file of the document, which can be read again; `None` for one
    /// that came on standard input, which cannot.
    path: Option<PathBuf>,
    /// What waits in the queue.
    waits: Waits,
    /// The order the queue goes in.
    order: Order,
    /// The handle's part in the pool of the run's workers, which keeps its
    /// worker while it is idle.
    seat: Seat,
    /// Set when the handle ends: the request at work is given up.
    closing: Arc<AtomicBool>,
    /// Set by a reload: the request at work is given up, the worker ended,
    /// and the next open has a worker of its own.
    renew: AtomicBool,
    /// The process group of the worker started last, so that the owner can
    /// kill it at once.
    group: Mutex<Group>,
    /// What only the handle's thread changes.
    state: Mutex<State>,
    /// The regions whose text the pages drawn of the baseline lack. It has a
    /// lock of its own, not that of `state`, which is held while a page is
    /// drawn, so that asking never waits for one.
    missing: Mutex<BTreeSet<Region>>,
}

/// The requests whose worker ended, counted by what they asked for.
#[derive(Default)]
struct Ends {
    open: usize,
    page: usize,
    outline: usize,
    text: usize,
}

impl Ends {
    /// The count of the requests for `what` whose worker ended.
    fn count(&mut self, what: For) -> &mut usize {
        match what {
            For::Open => &mut self.open,
            For::Page(_) => &mut self.page,
            For::Outline => &mut self.outline,
            For::Text => &mut self.text,
        }
    }

    /// Those that count against the drawing of the document: the opens, the
    /// pages and the slices of the outline, under one limit.
    fn drawing(&self) -> usize {
        self.open
            .saturating_add(self.page)
            .saturating_add(self.outline)
    }
}

/// The pages the owner shows, and what came of the requests since they were
/// read: a reload starts it all again but the pages, which stay until the
/// owner shows others.
#[derive(Default)]
struct State {
    /// The pages the owner shows, `None` before it shows any.
    baseline: Option<Pages>,
    /// Whether the document was reloaded and no open has succeeded since: the
    /// next one has a worker of its own.
    reloaded: bool,
    /// The requests whose worker ended.
    ends: Ends,
    /// The pages drawn.
    drawn_pages: usize,
    /// The pages whose text was read.
    texts_read: usize,
    /// Whether texts are asked for a page at a time, to find the page at which
    /// a worker ended, until one ends its worker alone.
    one_by_one: bool,
    /// Whether a request was told that the file is not the baseline's.
    changed: bool,
}

impl State {
    /// Starts again for a reload.
    fn reload(&mut self) {
        *self = State {
            baseline: self.baseline.take(),
            reloaded: true,
            ..State::default()
        };
    }

    /// Whether a worker that opened `pages` may draw for the owner: they are
    /// those it shows, or it shows none yet.
    fn shows(&self, pages: &Pages) -> bool {
        self.baseline.as_ref().is_none_or(|shown| shown == pages)
    }

    /// Whether the document's workers have ended too many times for the
    /// pages it drew, so that no new worker starts.
    fn at_limit(&self) -> bool {
        self.ends.drawing() >= MOST_ENDED + self.drawn_pages / PAGES_PER_END
    }

    /// Whether no more texts are read: the workers have ended too many times
    /// over them, or over the drawing, where even one that lives is kept for
    /// the pages.
    fn no_texts(&self) -> bool {
        self.at_limit() || self.ends.text >= MOST_ENDED + self.texts_read / TEXTS_PER_END
    }

    /// Notes what came of the page that is the picture `key`.
    fn note_page(&mut self, key: &ImageKey, page: &Result<Drawn, Failed>) {
        match page {
            Ok(_) => self.drawn_pages = self.drawn_pages.saturating_add(1),
            Err(failed) => self.note_failure(For::Page(key), failed),
        }
    }

    /// Notes a request for `what` that `failed`: an end when its worker did
    /// not live, unless it was stopped or not tried; a changed file instead of
    /// an end, whichever way it was found.
    fn note_failure(&mut self, what: For, failed: &Failed) {
        match failed.why {
            Failure::Stopped | Failure::NotTried => {}
            Failure::Changed => self.changed = true,
            _ if !failed.lived => {
                let count = self.ends.count(what);
                *count = count.saturating_add(1);
            }
            _ => {}
        }
    }
}

/// A request that failed, and whether its worker lived, which was then put
/// back: a worker that answers with an error does.
struct Failed {
    why: Failure,
    lived: bool,
}

impl From<Failure> for Failed {
    /// A failure that left no worker, or for which none started.
    fn from(why: Failure) -> Failed {
        Failed { why, lived: false }
    }
}

impl Failed {
    /// An error that the worker answered, in `line`.
    fn answered(line: String) -> Failed {
        Failed {
            why: failure(How::Answered(line)),
            lived: true,
        }
    }
}

/// What a worker is wanted for. The first slice of the outline has none of
/// these: it is read by the worker of the open just before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum For<'a> {
    /// To tell the pages of the document.
    Open,
    /// To draw the page that is this picture.
    Page(&'a ImageKey),
    /// To read a later slice of the outline.
    Outline,
    /// To read the texts of pages.
    Text,
}

impl Handle {
    /// The handle of the worker of the document in `source`, kiri itself
    /// started with `limits`, which has `seat` in the pool of the run's
    /// workers and whose requests go in the order `order`.
    pub(crate) fn start(
        source: Source,
        limits: Limits,
        seat: Seat,
        order: Order,
    ) -> std::io::Result<Handle> {
        Handle::start_spawning(source, limits, seat, order, spawn::kiri)
    }

    /// [`Handle::start`] with the spawn made by `make` from the limits.
    fn start_spawning(
        source: Source,
        limits: Limits,
        seat: Seat,
        order: Order,
        make: impl FnOnce(Limits) -> Spawn,
    ) -> std::io::Result<Handle> {
        let rules = Rules::of(limits);
        let spawn = make(limits);
        Handle::start_with(source, spawn, rules, seat, order)
    }

    /// The handle of the worker of the document in `source`, the workers
    /// started by `spawn` and kept to `rules`. No worker starts until the
    /// first request.
    pub(crate) fn start_with(
        source: Source,
        spawn: Spawn,
        rules: Rules,
        seat: Seat,
        order: Order,
    ) -> std::io::Result<Handle> {
        let path = match &source {
            Source::Path(path) => Some(path.clone()),
            Source::Bytes(_) => None,
        };
        let lane = Lane::new(0, order);
        let (consumer, ender) = lane.consumer();
        let (waits, first) = (lane.waits(), lane.order.clone());
        seat.ask_queue(move || waits.first(&first.get()));
        let shared = Arc::new(Shared {
            spawn,
            rules,
            open: Request::Open(source).to_bytes(),
            path,
            waits: lane.waits(),
            order: lane.order.clone(),
            seat,
            closing: Arc::default(),
            renew: AtomicBool::new(false),
            group: Mutex::default(),
            state: Mutex::default(),
            missing: Mutex::default(),
        });
        let ending = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("worker handle".into())
            .spawn(move || {
                consumer.run(|| ending.seat.rest());
                // Its worker ends with it.
                ending.seat.end();
            })?;
        Ok(Handle {
            lane,
            shared,
            ender: Some(ender),
            thread: Some(thread),
        })
    }

    /// Asks for the pages of the document: those a worker has opened, or
    /// those a new worker opens. They draw no page until the owner shows them
    /// ([`Handle::adopt`]). `reply` is told once, on the handle's
    /// thread, and must not ask this handle anything: a request stopped
    /// before it starts is dropped with the queue locked, and its reply
    /// told then, so a reply is a channel send.
    pub(crate) fn open(&self, reply: impl FnOnce(Result<Pages, Failure>) + Send + 'static) {
        // An open has no picture of its own. It goes first: after a reload
        // the pages that wait are of the version before.
        let key = ImageKey::from(String::new());
        let task = self.asking(key, Arc::default(), reply, |shared, _| shared.opened());
        self.lane.add(task.ahead().pressing());
    }

    /// [`Handle::open`], and then the first slice of the outline from the
    /// worker that opened the document, read for `most`. The two are one
    /// request to the handle: nothing comes between them that could end that
    /// worker, whose pages the owner does not show yet. `outline` is told
    /// after `reply`, also when the open failed.
    pub(crate) fn open_with_outline(
        &self,
        most: Duration,
        reply: impl FnOnce(Result<Pages, Failure>) + Send + 'static,
        outline: impl FnOnce(Result<Bookmarks, Failure>) + Send + 'static,
    ) {
        let key = ImageKey::from(String::new());
        let stop = Arc::default();
        let mut reply = self.reply(&stop, reply);
        let task = self.asking(key, stop, outline, move |shared, _| {
            let opened = shared.open_worker();
            let pages = opened.as_ref().map(|running| running.pages.clone());
            reply.send(pages.map_err(Failure::clone));
            // Not put back in between, where another could end it.
            shared.first_outline(opened?, most)
        });
        self.lane.add(task.ahead().pressing());
    }

    /// Asks for `slice` of the outline, unless `stop` is set before it is
    /// done. `key` has no place in the order of the loads, so the pages that
    /// the view wants go first. `reply` is told as that of [`Handle::page`].
    pub(crate) fn outline(
        &self,
        key: ImageKey,
        slice: Slice,
        stop: Arc<AtomicBool>,
        reply: impl FnOnce(Result<Bookmarks, Failure>) + Send + 'static,
    ) {
        let task = self.asking(key, stop, reply, move |shared, stop| {
            shared.outline(slice, stop)
        });
        self.lane.add(task);
    }

    /// Asks for `page`, the picture `key`, unless `stop` is set before it
    /// is done. `reply` is told once, on the handle's thread, and must not
    /// ask this handle anything: the page, or why there is none, which is
    /// [`Failure::Stopped`] when it was stopped. A request stopped before
    /// it starts is dropped with the queue locked, and its reply told then,
    /// so a reply is a channel send.
    pub(crate) fn page(
        &self,
        key: ImageKey,
        page: Page,
        stop: Arc<AtomicBool>,
        reply: impl FnOnce(Result<Drawn, Failure>) + Send + 'static,
    ) {
        let picture = key.clone();
        let task = self.asking(key, stop, reply, move |shared, stop| {
            shared.page(&picture, page, stop)
        });
        self.lane.add(task.pressing());
    }

    /// Has the requests go in `first`, the order of the loads that ask for
    /// them, from the next look at it on.
    pub(crate) fn follow(&self, first: Arc<HashMap<ImageKey, usize>>) {
        self.lane.order.share(first);
    }

    /// Reads the document again, for a file that changed: the request at
    /// work is given up and its worker ended; a worker at no request ends
    /// at the next request, keeping the old file mapped until then. The next
    /// [`Handle::open`] tells the pages of the new version; until the owner
    /// shows them ([`Handle::adopt`]) a page is one of the version before, or
    /// is told that the file changed. The pages asked before are the owner's
    /// to stop, before this, so that none of them starts ahead of that open.
    /// `false`, and nothing done, for a document from standard input, which
    /// cannot be read again.
    pub(crate) fn reload(&self) -> bool {
        let reloadable = self.shared.path.is_some();
        if reloadable {
            self.shared.renew.store(true, Ordering::SeqCst);
        }
        reloadable
    }

    /// Notes that the owner shows `pages` from now on, which an open answered:
    /// a page asked for after this is of their version, or is told that the
    /// file changed. The regions that the pages shown before lacked are
    /// forgotten. It does not wait for the request at work.
    pub(crate) fn adopt(&self, pages: Pages) {
        lock(&self.shared.missing).clear();
        // Through the queue, since the state is locked while a request is at
        // work, and ahead, before the pages asked for after it.
        let key = ImageKey::from(String::new());
        let adopting = move |shared: &Shared, _: &AtomicBool| {
            let mut state = lock(&shared.state);
            (state.baseline, state.changed) = (Some(pages), false);
            Ok(())
        };
        let task = self.asking(key, Arc::default(), |_| {}, adopting);
        self.lane.add(task.ahead());
    }

    /// The task that does the request `work` as the picture `key`, unless
    /// `stop` is set, and tells `reply` what came of it. What waits holds
    /// the handle weakly: the queue is the handle's, and would otherwise
    /// keep it, and itself, for ever.
    fn asking<T: 'static>(
        &self,
        key: ImageKey,
        stop: Arc<AtomicBool>,
        reply: impl FnOnce(Result<T, Failure>) + Send + 'static,
        work: impl FnOnce(&Shared, &AtomicBool) -> Result<T, Failure> + Send + 'static,
    ) -> Task {
        let mut reply = self.reply(&stop, reply);
        let shared = Arc::downgrade(&self.shared);
        let (flag, mut work) = (Arc::clone(&stop), Some(work));
        Task::new(key, stop, move || {
            if let (Some(work), Some(shared)) = (work.take(), shared.upgrade()) {
                let done = work(&shared, &flag);
                reply.send(done);
            }
            Step::Done
        })
    }

    /// `reply` to a request that `stop` stops, to be told once.
    fn reply<T>(
        &self,
        stop: &Arc<AtomicBool>,
        reply: impl FnOnce(Result<T, Failure>) + Send + 'static,
    ) -> Reply<T> {
        Reply {
            reply: Some(Box::new(reply)),
            stop: Arc::clone(stop),
            closing: Arc::clone(&self.shared.closing),
        }
    }
}

impl Handle {
    /// The regions whose text is left out of the pages drawn so far, for
    /// want of a font. It does not wait for the page at work.
    /// [`Handle::adopt`] forgets them; a reload that fails does not.
    pub(crate) fn missing_fonts(&self) -> BTreeSet<Region> {
        lock(&self.shared.missing).clone()
    }
}

#[cfg(test)]
impl Handle {
    /// The order its requests go in.
    pub(crate) fn order(&self) -> Order {
        self.lane.order.clone()
    }

    /// Whether a reload is asked and the handle's thread has not yet taken it.
    pub(crate) fn reload_asked(&self) -> bool {
        self.shared.renew.load(Ordering::SeqCst)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.shared.closing.store(true, Ordering::SeqCst);
        // Killed now, so that a request at work ends at once.
        lock(&self.shared.group).kill();
        self.shared.seat.wake();
        drop(self.ender.take());
        let thread = self.thread.take();
        // The last owner may be a reply on the handle's own thread.
        if let Some(thread) =
            thread.filter(|thread| thread.thread().id() != std::thread::current().id())
        {
            let _ = thread.join();
        }
    }
}

/// What an owner is told of a request.
type Told<T> = Box<dyn FnOnce(Result<T, Failure>) + Send>;

/// The owner's reply to a request, told once: by the request, or when it is
/// dropped without being done, which a request that panicked is.
struct Reply<T> {
    reply: Option<Told<T>>,
    stop: Arc<AtomicBool>,
    /// The handle's `closing`.
    closing: Arc<AtomicBool>,
}

impl<T> Reply<T> {
    fn send(&mut self, result: Result<T, Failure>) {
        if let Some(reply) = self.reply.take() {
            reply(result);
        }
    }
}

impl<T> Drop for Reply<T> {
    fn drop(&mut self) {
        let stopped = self.stop.load(Ordering::SeqCst) || self.closing.load(Ordering::SeqCst);
        let why = match stopped {
            true => Failure::Stopped,
            false => Failure::Undrawn("kiri's handle of the worker failed".into()),
        };
        self.send(Err(why));
    }
}

/// Whether `stop` is there and set.
fn is_set(stop: Option<&AtomicBool>) -> bool {
    stop.is_some_and(|stop| stop.load(Ordering::SeqCst))
}

/// Whether a request that failed with `why` is made once more, in a new worker,
/// whose failure is final (`retried`): when the worker had drawn or read pages
/// before (`drew`). What they left in the heap may be what passed its limit, and
/// a kill may have come while it was idle, after [`Shared::worker`] found it
/// alive.
fn tries_again(why: &Failure, drew: bool, retried: bool) -> bool {
    drew && !retried && matches!(why, Failure::Heap | Failure::Killed(_))
}

impl Shared {
    /// The pages of the document, as a worker opened it.
    fn opened(&self) -> Result<Pages, Failure> {
        let running = self.open_worker()?;
        let pages = running.pages.clone();
        self.seat.put_back(running);
        Ok(pages)
    }

    /// The worker that has opened the document, for an open.
    fn open_worker(&self) -> Result<Running, Failure> {
        self.noted_worker(&mut lock(&self.state), For::Open, None)
    }

    /// [`Shared::worker`], with the failure noted in `state` when there is
    /// none to have.
    fn noted_worker(
        &self,
        state: &mut State,
        what: For,
        stop: Option<&AtomicBool>,
    ) -> Result<Running, Failure> {
        self.worker(state, what, stop).map_err(|why| {
            let failed = Failed::from(why);
            state.note_failure(what, &failed);
            failed.why
        })
    }

    /// The first slice of the outline, read for `most` by `running`, which
    /// has just opened the document.
    fn first_outline(&self, running: Running, most: Duration) -> Result<Bookmarks, Failure> {
        let mut state = lock(&self.state);
        self.read_outline(&mut state, running, Slice { from: 0, most }, None)
    }

    /// `slice` of the outline, unless `stop` is set and the rules give it up.
    fn outline(&self, slice: Slice, stop: &AtomicBool) -> Result<Bookmarks, Failure> {
        let mut state = lock(&self.state);
        let running = self.noted_worker(&mut state, For::Outline, Some(stop))?;
        self.read_outline(&mut state, running, slice, Some(stop))
    }

    /// `slice` of the outline as `running` reads it. The worker is put back
    /// when it lives, and what came of the slice is noted in `state`.
    /// There is no second try: a slice that ended a worker would end the
    /// next one.
    fn read_outline(
        &self,
        state: &mut State,
        running: Running,
        Slice { from, most }: Slice,
        stop: Option<&AtomicBool>,
    ) -> Result<Bookmarks, Failure> {
        let request = Request::Outline { from, most };
        // A slice has no page, so nothing is too tall for it.
        let (bytes, expect) = (request.to_bytes(), request.expect(0));
        let asked = self.request(running, &bytes, expect, self.rules.outline, &|ran| {
            self.gives_way(stop, ran)
        });
        let read = (asked.map_err(Failed::from)).and_then(|(running, answer)| match answer {
            Answer::Outline(mut read) => {
                // An entry of a page the document does not have goes nowhere.
                let pages = running.pages.sizes.len();
                for entry in &mut read.entries {
                    entry.page = entry.page.filter(|&page| page < pages);
                }
                self.seat.put_back(running);
                Ok(read)
            }
            Answer::Error(line) => {
                self.seat.put_back(running);
                Err(Failed::answered(line))
            }
            // The answer is refused as soon as its header is in.
            Answer::Pages { .. } | Answer::Page(_) | Answer::Text(_) => {
                let why = "no outline in answer to an outline".into();
                Err(failure(How::Refused(why)).into())
            }
        });
        if let Err(failed) = &read {
            state.note_failure(For::Outline, failed);
        }
        read.map_err(|failed| failed.why)
    }

    /// `page` drawn, the picture `key`, unless `stop` is set and the rules
    /// give it up.
    fn page(&self, key: &ImageKey, page: Page, stop: &AtomicBool) -> Result<Drawn, Failure> {
        let mut state = lock(&self.state);
        let drawn = self.draw(&mut state, key, page, stop);
        state.note_page(key, &drawn);
        drawn.map_err(|failed| failed.why)
    }

    /// [`Shared::page`], with what came of it not yet noted.
    fn draw(
        &self,
        state: &mut State,
        key: &ImageKey,
        page: Page,
        stop: &AtomicBool,
    ) -> Result<Drawn, Failed> {
        let request = Request::Page {
            page: page.number,
            width: page.width,
        };
        let (bytes, expect) = (request.to_bytes(), request.expect(page.tallest));
        let mut retried = false;
        loop {
            let running = self.worker(state, For::Page(key), Some(stop))?;
            let drew = running.drew;
            match self.request(running, &bytes, expect, self.rules.page, &|ran| {
                self.gives_way(Some(stop), ran)
            }) {
                Ok((running, Answer::Page(mut page))) => {
                    // The regions are the handle's to keep; the links go with
                    // the picture.
                    lock(&self.missing).extend(std::mem::take(&mut page.missing));
                    // A link to a page the document does not have is none.
                    let pages = running.pages.sizes.len();
                    (page.links)
                        .retain(|link| !matches!(link.target, LinkTarget::Page(to) if to > pages));
                    self.used(running, page.image.as_raw().len());
                    return Ok(page);
                }
                Ok((running, Answer::Error(line))) => {
                    self.seat.put_back(running);
                    return Err(Failed::answered(line));
                }
                // The answer is refused as soon as its header is in.
                Ok((_, Answer::Pages { .. } | Answer::Outline(_) | Answer::Text(_))) => {
                    return Err(failure(How::Refused("no page in answer to a page".into())).into());
                }
                Err(why) if tries_again(&why, drew, retried) => retried = true,
                Err(why) => return Err(why.into()),
            }
        }
    }

    /// Puts back `running`, which has drawn a page or read texts that left some
    /// `bytes` in its heap; past the mark it is ended instead, and the next
    /// request starts a new one.
    fn used(&self, mut running: Running, bytes: usize) {
        running.drew = true;
        running.drawn = running.drawn.saturating_add(bytes);
        if running.drawn < self.rules.mark {
            self.seat.put_back(running);
        }
    }

    /// The worker to ask `what` of: the idle one of the handle, or a new one
    /// that has opened the document when there is none or it has ended. A
    /// reload ends the idle one, and a page ends one of a version the owner
    /// does not show. An open may be answered by a worker of a version not
    /// shown: an open before it may have used up its reload. The new one must
    /// find what the owner shows, or the file changed, unless it is for an
    /// open after a reload. No new one starts for a page of a file found
    /// changed, nor for a document at its limit, whose texts get no idle one
    /// either. Texts that wait are given up for a page or an open. When the
    /// pool has none to give, the request waits for its turn, and is given up
    /// when `stop` is set meanwhile.
    fn worker(
        &self,
        state: &mut State,
        what: For,
        stop: Option<&AtomicBool>,
    ) -> Result<Running, Failure> {
        let renewed = self.renew.swap(false, Ordering::SeqCst);
        if renewed {
            state.reload();
        }
        if what == For::Text && !state.changed && state.no_texts() {
            return Err(Failure::NotTried);
        }
        // The first open after a reload has a worker of its own: one that a
        // page started since then may have opened the file before it changed.
        let open = what == For::Open;
        let anew = state.reloaded && open;
        self.seat.queue(self.rank(what));
        // One that ended while idle, killed by the system, say, would
        // tell its end against the next request.
        (self.seat).end_idle(|running| {
            !renewed && !anew && !running.ended() && (open || state.shows(&running.pages))
        });
        let refused = match () {
            () if self.closing.load(Ordering::SeqCst) => Some(Failure::Stopped),
            () if state.changed && !anew => Some(Failure::Changed),
            () if state.at_limit() => Some(Failure::NotTried),
            () => None,
        };
        let pressed = || what == For::Text && self.waits.pressing();
        let over = || self.given_up() || is_set(stop) || pressed();
        let taken = (self.seat).take(refused.is_none(), || self.rank(what), over);
        let place = match taken {
            Took::Own(running) => return Ok(*running),
            Took::Place(place) => place,
            Took::Nothing => return Err(refused.unwrap_or(Failure::Stopped)),
        };
        match self.start(place, what, stop) {
            Ok(running) if anew => {
                state.reloaded = false;
                Ok(running)
            }
            Ok(running) if state.shows(&running.pages) => Ok(running),
            Ok(_) => Err(Failure::Changed),
            Err(Failure::Stopped) => Err(Failure::Stopped),
            Err(_) if !anew && self.file_differs(state) => Err(Failure::Changed),
            Err(why) => Err(why),
        }
    }

    /// The rank of a request for `what` among those that wait for a worker.
    fn rank(&self, what: For) -> Rank {
        match what {
            For::Open => self.seat.open(),
            For::Page(key) => Rank::Page(rank(&self.order.get(), key)),
            For::Outline => Rank::Outline,
            For::Text => Rank::Text,
        }
    }

    /// Whether the document's file is not the one whose pages the owner shows,
    /// or is not there: asked when a worker could not open it.
    fn file_differs(&self, state: &State) -> bool {
        let shown = state.baseline.as_ref().and_then(|pages| pages.file);
        let (Some(path), Some(file)) = (&self.path, shown) else {
            return false;
        };
        std::fs::metadata(path).map_or(true, |stat| FileIdentity::of(&stat) != file)
    }

    /// A new worker in `place` that has opened the document. Its open is given
    /// up once `stop` is set, or for texts, only for a page of another
    /// document: what waits in the handle's own queue needs the open too.
    fn start(
        &self,
        place: Place,
        what: For,
        stop: Option<&AtomicBool>,
    ) -> Result<Running, Failure> {
        let living = (self.spawn)().map_err(|error| {
            let why = format!("the worker cannot start: {error}");
            failure(How::Failed(std::io::Error::new(error.kind(), why)))
        })?;
        let running = Running::new(living, place);
        *lock(&self.group) = running.group();
        let (mut running, answer) = self.request(
            running,
            &self.open,
            Expect::Pages,
            self.rules.open,
            &|ran| {
                let given_up = match what {
                    For::Text => ran >= self.rules.slow_text,
                    _ => ran >= self.rules.unwanted && is_set(stop),
                };
                given_up && self.seat.gives_way()
            },
        )?;
        match answer {
            Answer::Pages { sizes, file } => {
                running.pages = Pages { sizes, file };
                Ok(running)
            }
            Answer::Error(line) => Err(failure(How::Answered(line))),
            Answer::Page(_) | Answer::Outline(_) | Answer::Text(_) => Err(failure(How::Refused(
                "no pages in answer to an open".into(),
            ))),
        }
    }

    /// Sends `request` to `running` and waits for its answer, as `expect`
    /// allows, at most `limit`, a slice at a time. It is given up when the
    /// handle ends or a reload is asked for, and when it `gives_way` after
    /// the time it has run. The time counted is the time kiri ran: between
    /// two checks at most twice a slice is counted, so a stop of kiri, while
    /// the worker waits with its answer half written, is not. Whatever fails
    /// ends the worker.
    fn request(
        &self,
        mut running: Running,
        request: &[u8],
        expect: Expect,
        limit: Duration,
        gives_way: &dyn Fn(Duration) -> bool,
    ) -> Result<(Running, Answer), Failure> {
        let mut ran = Duration::ZERO;
        let mut mark = Instant::now();
        // What it said of earlier requests is dropped, so that what it
        // says of this one, such as the line of a heap abort, has room.
        running.living().take_said();
        if let Err(asked) = tell(running.living(), request, limit) {
            return Err(self.failed(running, asked));
        }
        // The send counts whole, as the clock did: a request that is sent
        // slowly, a whole PDF through standard input, is not cut short.
        ran += mark.elapsed();
        mark = Instant::now();
        loop {
            let heard = hear(running.living(), expect, SLICE);
            // Each turn of the loop counts the time since the last count, as
            // far as it is at most two slices: a longer gap is a stop of kiri.
            ran += mark.elapsed().min(2 * SLICE);
            mark = Instant::now();
            match heard {
                Ok(answer) => return Ok((running, answer)),
                Err(Asked::TimedOut) => {
                    if self.given_up() || gives_way(ran) {
                        running.kill();
                        return Err(Failure::Stopped);
                    }
                    if ran >= limit {
                        running.kill();
                        return Err(failure(How::TimedOut));
                    }
                }
                Err(asked) => return Err(self.failed(running, asked)),
            }
        }
    }

    /// Whether a request that `ran` so long gives way to one that waits: it is
    /// over the rules' `unwanted`, `stop` is set, and one that is wanted waits
    /// in the queue, or a page or the open of another document for a place,
    /// which is asked first, since the pool counts the workers that end for
    /// one.
    fn gives_way(&self, stop: Option<&AtomicBool>, ran: Duration) -> bool {
        let unwanted = ran >= self.rules.unwanted && is_set(stop);
        unwanted && (self.seat.gives_way() || self.waits.any())
    }

    /// Whether the request at work is given up for the handle's sake.
    fn given_up(&self) -> bool {
        self.closing.load(Ordering::SeqCst) || self.renew.load(Ordering::SeqCst)
    }

    /// Why a request failed as `asked`, once the worker is ended.
    fn failed(&self, running: Running, asked: Asked) -> Failure {
        let how = match asked {
            // Killed by the handle, not by what it did.
            _ if self.given_up() => {
                running.kill();
                return Failure::Stopped;
            }
            Asked::Closed => return failure(running.end()),
            Asked::TimedOut => How::TimedOut,
            Asked::Refused(why) => How::Refused(why),
            Asked::TooMuch => How::Refused("more output than any answer".into()),
            Asked::Failed(error) => How::Failed(error),
        };
        running.kill();
        failure(how)
    }
}

mod text;
pub(crate) use text::Texts;

#[cfg(test)]
mod tests;

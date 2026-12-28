//! The frontends' loading of a document's images and diagrams, and the
//! reloading of its file for the pager. Images load through the queue of
//! `src/load/loads.rs` before the pager opens, in the foreground, while the
//! reader waits, and on threads while the pager shows, and in the
//! background when the pager finds images it does not hold, which its
//! planner (`src/frontend/pager.rs`) tells it a document wants. The waits
//! before the pager share one loop. A reread, the job the session describes
//! for a source with a file, looks at the file, reads it again, brings the
//! images up to date for it, and tells how the file looked before it was
//! read, which the session keeps, so that following compares later looks
//! with it.
//!
//! The wait before the pager is `load_parts`, `wait_or_skip` and
//! `finish_loading`, and the progress line of `src/term/progress.rs`
//! follows it. `Pause` is what a wait waits with, for the loads and, on a
//! terminal, for Space and Enter; the platform gives it. `PlatformFiles`
//! runs the session's `Reread` job but starts no load: the loads are the
//! queue's. The frontends call all of these.
//!
//! [`Guard`] is the one owner of Ctrl-C and the other signals that would
//! end kiri, from the first load until the pager's screen catches them.
//!
//! What does not belong here is the choice of what to show and when, which
//! `route.rs` makes from the settings, and the state of a session. The
//! functions here do the I/O and run the programs that draw diagrams; they
//! take the settings and the terminal's capabilities as input.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::config::Settings;
use crate::images::{
    Arrived, Format, ImageError, ImageKey, Images, Loaded, Loading, Loads, Part, Placeholder,
    Source, Stamps, reload_in_background,
};
use crate::load::jobs::Ask;
use crate::load::watch::{Reloaded, SourceFiles};
use crate::load::worker::failure::one_line;
use crate::load::worker::workers::PdfWorkers;
use crate::session::loading::Need;
use crate::session::look::Look;
use crate::session::page_texts::{Texts, TextsCame, Unread};
use crate::session::plan;
use crate::session::settings::Paging;
use crate::session::sources::Reread;
use crate::term::progress::{DELAY, Step, until_over};
use crate::term::{Interrupt, WaitKeys};
use crate::typeset::caps::Capabilities;
use crate::typeset::driver::Content;
use crate::typeset::images::Measured as MeasuredImage;
use crate::typeset::images::bookmarks::Bookmarks;
use crate::typeset::images::size::PageRoom;
use crate::typeset::input::Input;
use crate::typeset::inputs::Inputs;
use crate::typeset::model::Document;

use super::adjusted::Adjusted;
use super::open::{finish_text, parse_options};
use super::pdf::late::Pdfs;
use super::pdf::slices::{self, UnderWay};
use super::pdf::{self, Reopened};
use super::route::Context;
use super::{Failure, Platform};

/// The rows an image or diagram that has not loaded yet counts as, to
/// tell whether a document is longer than the window before it loads.
pub(crate) const ROWS_UNLOADED: u16 = 3;

/// Whether `content`, whose `parts` are to load their images in the
/// background, surely goes to the pager with `settings`: always with
/// paging `always`; with paging on `auto`, when it is longer than the
/// window, laid out with `inputs` as far as the window and each image of
/// `parts` counted at [`ROWS_UNLOADED`] rows, which then stand in for them
/// in `inputs` until they start loading. A PDF that has not opened yet, when
/// `pdf_waits`, counts as longer than any window.
pub(crate) fn surely_paged(
    context: &Context,
    content: crate::typeset::driver::Content,
    (parts, pdf_waits): (&[Part], bool),
    settings: &Settings,
    adjusted: Adjusted,
    inputs: &mut Inputs,
) -> bool {
    let longer = plan::surely_paged(adjusted.paging, || {
        let loading = loading(context, settings, adjusted, &inputs.caps);
        for key in crate::images::planned_keys(parts, &loading) {
            inputs.images.wait(key, Placeholder::Rows(ROWS_UNLOADED));
        }
        let height = context
            .platform
            .window()
            .and_then(|window| window.height_in_rows());
        // Without a window height `auto` pages nothing, whatever the rows.
        if height.is_none() {
            return plan::Measured { rows: 0, height };
        }
        if pdf_waits {
            let rows = usize::MAX;
            return plan::Measured { rows, height };
        }
        // Only whether the rows pass the window's height decides, which the
        // layout up to the window tells as the whole layout would.
        let laid = super::pager::first_layout(content, inputs, (Paging::Auto, height));
        let rows = laid.height(&inputs.caps);
        plan::Measured { rows, height }
    });
    if !longer {
        inputs.images.take_placeholders();
    }
    longer
}

/// Who catches the signals that would end kiri, Ctrl-C (SIGINT), Ctrl-\
/// (SIGQUIT), SIGTERM and SIGHUP, before the pager's screen catches them:
/// the one place that decides it, for a whole run.
///
/// - Nobody while no program outside kiri draws and no wait reads keys:
///   they end kiri at once.
/// - An [`Interrupt`] while kiri waits for loads that a program draws, or
///   reads Space and Enter with Ctrl-C still a signal: a signal stops the
///   loads and their programs, within `STOPPING`, and kiri then ends by it.
/// - The same `Interrupt` released once nothing kiri must stop runs, so a
///   signal ends kiri at once again; it keeps its handlers, without which
///   the signals would do nothing while the documents are printed.
/// - Held, not released, while the loads the reader skipped go on into the
///   pager, and while a PDF is still opening ([`Guard::hold`]), whatever other
///   wait ends meanwhile: its worker is kiri's to end.
/// - Gone once the pager's screen catches the signals ([`Guard::caught`]),
///   before its terminal is raw, handing it a signal that came while held;
///   in raw mode Ctrl-C is the key `\x03`, which quits, and `term::Screen`
///   ends kiri by a signal from elsewhere once the terminal is restored.
#[derive(Debug, Default)]
pub(crate) struct Guard {
    interrupt: Option<Interrupt>,
    held: bool,
}

impl Guard {
    /// Catches the signals from now on, for a wait, with the `new` handlers
    /// that the platform's [`Platform::interrupt`] gave: anew, so that a
    /// guard released by an earlier load catches them again. The new
    /// handlers are set before the old ones go, so that no signal falls
    /// between; with none given, or when the old ones caught a signal that
    /// nobody has looked at, the old ones stay.
    pub(super) fn catch(&mut self, new: Option<Interrupt>) {
        if new.is_some() && self.signal().is_none() {
            self.interrupt = new;
        }
    }

    /// Whether something that runs beside the waits, such as the open of a PDF
    /// that the pager does not wait for, is kiri's to end: while it is, no wait
    /// lets go of the signals.
    pub(super) fn hold(&mut self, held: bool) {
        self.held = held;
    }

    /// The signal that came, if one did.
    pub(super) fn signal(&self) -> Option<i32> {
        self.interrupt.as_ref().and_then(Interrupt::signal)
    }

    /// Makes the signals end kiri at once again, keeping the handlers, unless
    /// the guard is held ([`Guard::hold`]); the signal that came before, if one
    /// did.
    pub(super) fn release(&self) -> Option<i32> {
        match self.held {
            true => self.signal(),
            false => self.interrupt.as_ref().and_then(Interrupt::release),
        }
    }

    /// Stops `loads` and waits at most `STOPPING` for their programs, makes
    /// the signals end kiri again, and gives the failure of `signal`.
    fn stop(&self, loads: &mut Loads, signal: i32) -> Failure {
        loads.halt();
        loads.wait(crate::images::STOPPING);
        Failure::Signal(self.release().unwrap_or(signal))
    }

    /// The failure of `signal`, which came while a wait went on that has
    /// nothing of its own to stop: the signals end kiri again.
    pub(super) fn stopped(&self, signal: i32) -> Failure {
        Failure::Signal(self.release().unwrap_or(signal))
    }

    /// The pager's screen catches the signals now; the guard goes, and a
    /// signal it caught meanwhile, as while the pager laid the document
    /// out, goes on to the screen, which then ends kiri by it.
    pub(crate) fn caught(&mut self) {
        if let Some(interrupt) = self.interrupt.take() {
            interrupt.hand_on();
        }
    }
}

/// What a wait of [`wait`] waits with: for a load of the loads to come, or
/// with keys, for the reader too. The platform gives it
/// ([`Platform::pause`]), so that a test's wait runs on its virtual clock.
pub trait Pause {
    /// Waits at most `most` for a load of `loads` to come, which then stays
    /// for [`Loads::poll`], or with keys for the reader; whether the reader
    /// pressed Space or Enter. Other keys go unheeded.
    fn until(&mut self, loads: &mut Loads, most: Duration) -> bool;

    /// How long the wait goes on before its progress line shows.
    fn delay(&self) -> Duration {
        DELAY
    }
}

/// The wait of a run on a terminal: for the loads, on the clock of the
/// process.
struct Waiting;

impl Pause for Waiting {
    fn until(&mut self, loads: &mut Loads, most: Duration) -> bool {
        loads.wait_by(Instant::now() + most);
        false
    }
}

/// The wait for the loads and for Space or Enter, as long as the
/// controlling terminal reads keys; it sets it back as it was when dropped.
struct Reading(WaitKeys);

impl Pause for Reading {
    fn until(&mut self, _: &mut Loads, most: Duration) -> bool {
        self.0.skip(most)
    }
}

/// The pause a process has, for [`Platform::pause`]: with `keys`, the one
/// that reads Space and Enter, `None` without a terminal to read them from.
pub(super) fn pausing(keys: bool) -> Option<Box<dyn Pause>> {
    match keys {
        true => Some(Box::new(Reading(WaitKeys::open()?))),
        false => Some(Box::new(Waiting)),
    }
}

/// The pause of a wait for loads alone: the platform's, or the process's
/// own should it have none.
pub(crate) fn waiting(platform: &dyn Platform) -> Box<dyn Pause + '_> {
    (platform.pause(false)).unwrap_or_else(|| Box::new(Waiting))
}

/// What the progress line counts while [`wait`] waits.
enum Line {
    /// Nothing is shown, as the wait finishes what the reader skipped.
    Quiet,
    /// The diagrams among the loads, by key: the line of the images
    /// loaded first, which counts only them.
    Diagrams(HashSet<ImageKey>),
    /// Every load, with the hint, while the pause may skip the rest.
    Skippable,
}

/// How a [`wait`] ended.
enum Over {
    /// Nothing loads any more.
    Done,
    /// The reader pressed Space or Enter; the rest loads on.
    Skipped,
    /// A signal came; the loads are not stopped yet.
    Signal(i32),
}

/// Waits with `pause` for what `loads` load, giving each image to `came` as
/// it comes, until nothing loads, `signal` tells of one, or with
/// [`Line::Skippable`] the reader presses Space or Enter. The line is
/// wiped before it returns; it shows after `delay`. `wait` stops nothing
/// itself, and the caller owns the pause: it drops it, so that a terminal
/// that was read for keys is as it was, before it stops the loads on a
/// signal.
fn wait(
    (out, delay): (impl Write, Duration),
    pause: &mut dyn Pause,
    loads: &mut Loads,
    mut came: impl FnMut(ImageKey, Result<Loaded, ImageError>),
    line: Line,
    signal: impl Fn() -> Option<i32>,
) -> Over {
    let hint = matches!(line, Line::Skippable);
    let mut over = Over::Done;
    let mut diagrams = 0;
    let step = |most: Duration| {
        // The first look waits for nothing, as the loads may be over
        // already; what comes while the pause reads a key stays in the
        // loads.
        if !most.is_zero() && pause.until(loads, most) {
            over = Over::Skipped;
            return Step::Skipped;
        }
        for Arrived { key, image, .. } in loads.poll() {
            if let Line::Diagrams(keys) = &line {
                diagrams += usize::from(keys.contains(&key));
            }
            came(key, image);
        }
        if let Some(signal) = signal() {
            over = Over::Signal(signal);
            return Step::Over;
        }
        match (loads.progress(), &line) {
            (None, _) => Step::Over,
            (Some((done, total)), Line::Skippable) => Step::Working(done, total),
            (Some(_), Line::Diagrams(keys)) => Step::Working(diagrams, keys.len()),
            (Some(_), Line::Quiet) => Step::Working(0, 0),
        }
    };
    until_over(out, delay, hint, step);
    over
}

/// Loads the images of `parts` into `inputs` while the reader waits for
/// the pager, with the progress line on standard error, a terminal, and
/// the hint that Space opens the pager now: until they have all come, or
/// until the reader presses Space or Enter, which leaves the rest loading
/// in the background, for the loads then under way. Other keys go
/// unheeded. Ctrl-C, SIGTERM, SIGHUP and Ctrl-\ stop the programs
/// meanwhile, as when the images load first, and are then the failure.
/// `guard` catches them, and is held when the reader skipped, for the
/// pager's screen to take over. `None` without a terminal to read keys
/// from, or without the line to tell of them, standard error not being
/// a terminal, where nothing has started, unless a signal came as the
/// wait looked for the terminal, which is then the failure.
pub(crate) fn wait_or_skip(
    context: &Context,
    parts: &[Part],
    settings: &Settings,
    adjusted: Adjusted,
    inputs: &mut Inputs,
    guard: &mut Guard,
) -> Option<Result<Option<Loads>, Failure>> {
    if !context.platform.stderr_is_terminal() {
        return None;
    }
    let platform = context.platform;
    // Caught before the reader of keys turns echo off, so that no signal
    // ends kiri and leaves the terminal so.
    guard.catch(platform.interrupt());
    let Some(mut pause) = platform.pause(true) else {
        // Nothing has started: the signals end kiri at once again.
        return guard.release().map(|signal| Err(Failure::Signal(signal)));
    };
    let mut loads = platform.loads();
    let loading = loading(context, settings, adjusted, &inputs.caps);
    crate::images::load_in_background(parts, &loading, &mut inputs.images, &mut loads);
    let images = &mut inputs.images;
    let came = |key, image| Loaded::record(images, key, image, false);
    let out = (platform.stderr(), pause.delay());
    let over = wait(out, &mut *pause, &mut loads, came, Line::Skippable, || {
        guard.signal()
    });
    // The terminal as it was, before the pager or the shell takes it.
    drop(pause);
    Some(match over {
        Over::Signal(signal) => Err(guard.stop(&mut loads, signal)),
        // A signal that came in the read that skipped is not lost.
        Over::Skipped => match guard.signal() {
            Some(signal) => Err(guard.stop(&mut loads, signal)),
            None => Ok(Some(loads)),
        },
        Over::Done => match guard.release() {
            Some(signal) => Err(Failure::Signal(signal)),
            None => Ok(None),
        },
    })
}

/// Waits for what `loads` load to come into `images`, and gives what
/// came. A signal that `guard` caught meanwhile stops them, and is the
/// failure; once they have come, the signals end kiri again.
pub(crate) fn finish_loading(
    pause: &mut dyn Pause,
    mut loads: Loads,
    images: &mut Images,
    guard: &mut Guard,
) -> Result<Images, Failure> {
    let mut came = Images::new();
    let over = wait(
        (std::io::sink(), DELAY),
        pause,
        &mut loads,
        |key, image| {
            Loaded::record(images, key.clone(), image.clone(), false);
            Loaded::record(&mut came, key, image, false);
        },
        Line::Quiet,
        || guard.signal(),
    );
    match over {
        Over::Signal(signal) => Err(guard.stop(&mut loads, signal)),
        Over::Skipped | Over::Done => match guard.release() {
            Some(signal) => Err(Failure::Signal(signal)),
            None => Ok(came),
        },
    }
}

/// The images of the documents in `parts`, loaded through the queue as
/// the pager's loads are, whatever the settings say about images, in the
/// order of the documents. When programs draw any of their diagrams,
/// `guard` catches Ctrl-C, SIGTERM, SIGHUP and Ctrl-\, which stop them
/// meanwhile and are then the failure; it is released when they have
/// come. A terminal tells how far the diagrams have got.
pub(crate) fn load_parts(
    context: &Context,
    parts: &[Part],
    settings: &Settings,
    adjusted: Adjusted,
    caps: &Capabilities,
    guard: &mut Guard,
) -> Result<Images, Failure> {
    let choices = (settings, adjusted, caps);
    load_parts_of(context, parts, choices, None, guard, |_| true)
}

/// [`load_parts`] for the pictures of `parts` that `noted` has only the
/// size of, as the wait before the pager leaves the pictures that may be
/// let go of: a document printed after it gets their pixels.
pub(crate) fn decode_noted(
    context: &Context,
    parts: &[Part],
    (settings, adjusted, caps): (&Settings, Adjusted, &Capabilities),
    guard: &mut Guard,
    noted: &Images,
) -> Result<Images, Failure> {
    let only = |key: &ImageKey| noted.is_evicted(key);
    load_parts_of(
        context,
        parts,
        (settings, adjusted, caps),
        None,
        guard,
        only,
    )
}

/// [`load_parts`] for the images of `parts` whose keys are `wanted`, and
/// the pages of a PDF among them when `pdf` gives the room they are shown
/// in and the worker that draws them, as the pager's planner does. A
/// signal that `guard` catches stops the wait, and is the failure, also
/// when the caller caught the signals itself, as the page loop of a printed
/// PDF does. The guard is left held, for the caller to release, unless a
/// job runs a program: the call then catches the signals itself and releases
/// the guard at its end, whether the caller had caught them or not. Page
/// jobs run no program, so the page loop's guard stays held.
pub(super) fn load_parts_of(
    context: &Context,
    parts: &[Part],
    (settings, adjusted, caps): (&Settings, Adjusted, &Capabilities),
    pdf: Option<(PageRoom, PdfWorkers)>,
    guard: &mut Guard,
    wanted: impl Fn(&ImageKey) -> bool,
) -> Result<Images, Failure> {
    let loading = loading(context, settings, adjusted, caps);
    let loading = match pdf {
        Some((room, workers)) => loading.with_pdf(room, workers),
        None => loading,
    };
    let mut jobs = crate::images::jobs(parts, &loading);
    jobs.retain(|job| wanted(&job.key));
    if jobs.is_empty() {
        return Ok(Images::new());
    }
    // Only while a program draws one of the documents' diagrams: they
    // otherwise end kiri at once, as without diagrams.
    let platform = context.platform;
    let programs = jobs.iter().any(|job| job.program);
    if programs {
        guard.catch(platform.interrupt());
    }
    let mut loads = platform.loads();
    loads.want(
        &jobs,
        (0..jobs.len()).map(|at| (at, Need::Missing)).collect(),
    );
    // Drawing diagrams can take seconds with an external program; a
    // terminal tells how far it has got.
    let diagrams = (jobs.iter().filter(|job| job.draws_diagram())).map(|job| job.key.clone());
    let out: Box<dyn Write + Send + '_> = match platform.stderr_is_terminal() {
        true => platform.stderr(),
        false => Box::new(std::io::sink()),
    };
    let mut pause = waiting(platform);
    let mut came = HashMap::new();
    let over = wait(
        (out, pause.delay()),
        &mut *pause,
        &mut loads,
        |key, image| {
            came.insert(key, image);
        },
        Line::Diagrams(diagrams.collect()),
        || guard.signal(),
    );
    if let Over::Signal(signal) = over {
        return Err(guard.stop(&mut loads, signal));
    }
    if programs && let Some(signal) = guard.release() {
        return Err(Failure::Signal(signal));
    }
    // In the order of the documents, as they were planned and not as they
    // came.
    let mut images = Images::new();
    for job in jobs {
        match came.remove(&job.key) {
            // A page of a PDF has its links, which go in with its picture.
            Some(page @ Ok(Loaded::Page { .. })) => {
                Loaded::record(&mut images, job.key, page, false);
            }
            Some(image) => images.insert(job.key, Loaded::into_pixels(image)),
            None => {}
        }
    }
    Ok(images)
}

/// What loading images needs to know, for a window with `caps`.
pub(crate) fn loading<'a>(
    context: &'a Context,
    settings: &'a Settings,
    adjusted: Adjusted,
    caps: &Capabilities,
) -> Loading<'a> {
    Loading {
        env: context.platform.environment(),
        settings,
        diagrams: adjusted.diagrams,
        max_file_size: context.max_file_size,
        theme: crate::typeset::theme::Paper::for_page(caps.dark_background),
        formula: crate::typeset::images::formula_colors(&settings.theme, caps),
        largest: Some(crate::typeset::images::size::largest(caps)),
        playback: caps.playback,
        fonts: Arc::clone(&context.fonts),
        headings: crate::typeset::inputs::heading_look(
            settings.headings,
            !settings.images.shown(),
            &settings.theme,
            caps,
            crate::typeset::inputs::marking_for(settings.hidden_characters, settings.bidi, caps),
        ),
        pdf: None,
    }
}

/// `document`, from `file` or not, whose images are looked for beside the
/// file, as a part whose images are loaded, those in running text too. The
/// keys of its images carry `number`.
pub(crate) fn part<'a>(document: &'a Document, file: Option<&'a Path>, number: usize) -> Part<'a> {
    Part {
        document,
        number,
        base: file.and_then(Path::parent).unwrap_or(Path::new("")),
        by_line: file.is_some(),
        inline_images: true,
    }
}

/// The parts `planned` asks the images of: those of the base view, which
/// `base` gives for its content, and for any other view each document by
/// its own file ([`parts_of_view`]).
pub(crate) fn planned_parts<'a>(
    planned: crate::pager::Planned<'a>,
    base: impl FnOnce(Content<'a>) -> Vec<Part<'a>>,
) -> Vec<Part<'a>> {
    let crate::pager::Planned {
        content,
        first,
        paths,
    } = planned;
    match first {
        0 => base(content),
        first => parts_of_view(content, first, paths),
    }
}

/// The documents of `content`, which a view that was opened shows, as
/// parts: the keys of the first one's images carry `first` and those of the
/// others the numbers after it, and each has the images beside its own file
/// in `paths`.
pub(crate) fn parts_of_view<'a>(
    content: Content<'a>,
    first: usize,
    paths: Vec<Option<&'a Path>>,
) -> Vec<Part<'a>> {
    let documents = crate::session::edition::documents(content);
    (documents.into_iter().zip(paths).enumerate())
        .map(|(at, (document, path))| part(document, path, first + at))
        .collect()
}

/// Waits for the programs that drew `loads`, stopped, to end, with a line
/// on standard error, a terminal, while that takes more than a second.
pub(crate) fn close_programs(platform: &dyn Platform, loads: &Loads) {
    let limit = crate::images::STOPPING;
    let wait = |most| loads.wait(most);
    if !platform.stderr_is_terminal() {
        wait(limit);
        return;
    }
    let text = "kiri: closing background programs…";
    let second = std::time::Duration::from_secs(1);
    crate::term::progress::while_waiting(platform.stderr(), second, limit, text, wait);
}

/// The files behind the pager's sources, which it reads again and looks at:
/// the documents are read again and the images brought up to date for them;
/// the pager loads the ones it does not have.
pub(crate) struct PlatformFiles<'a> {
    pub(crate) context: &'a Context<'a>,
    pub(crate) settings: &'a Settings,
    /// What the run adjusted of them for its files.
    pub(crate) adjusted: Adjusted,
    /// When the files behind the images were last changed.
    pub(crate) stamps: Stamps,
    /// The PDFs that are shown: their workers, which a reread opens again, and
    /// the opens that come while the pager shows the rest.
    pub(crate) pdfs: &'a Pdfs,
    /// How the file of each PDF looked when its reread began, while the open
    /// of the reread waits, by the number of its document.
    pub(crate) opening: BTreeMap<usize, Option<Look>>,
    /// The opens of PDFs read again that have come, and how each file looked
    /// when its reread began, until [`SourceFiles::answered`] takes them.
    pub(crate) opened: BTreeMap<usize, (Option<Look>, Reopened)>,
    /// Where the slice of an outline that the pager asked for is: `None` for
    /// one that could not be read.
    pub(crate) outline: UnderWay<Option<Bookmarks>>,
    /// Where the texts of pages that the pager asked for are.
    pub(crate) texts: UnderWay<TextsCame>,
}

impl SourceFiles for PlatformFiles<'_> {
    fn look(&mut self, path: &Path) -> Result<Look, String> {
        self.context.platform.look(path)
    }

    fn reread(
        &mut self,
        job: &Reread,
        shown: Option<&Document>,
        images: &mut Images,
        loads: &mut Loads,
        caps: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        let (path, input) = (job.path.as_path(), job.input);
        if input == Input::Pdf {
            return self.reread_pdf(job, loads, caps);
        }
        self.read((path, input, job.document), shown, images, loads, caps)
    }

    fn answer_came(&mut self, loads: &mut Loads) -> bool {
        self.sort_answers(loads);
        !self.opened.is_empty()
    }

    fn files_came(&mut self) -> Vec<(usize, Document)> {
        self.pdfs.came(self.context.platform)
    }

    fn read_outline(&mut self, document: usize, from: usize, loads: &mut Loads) {
        // A slice at a time, of one document.
        if !self.outline.is_free() {
            return;
        }
        let Some(worker) = self.pdfs.workers().get(document).cloned() else {
            return;
        };
        let ask = slices::reading_outline(worker, document, from);
        self.ask_worker(pdf::outline_key(document), ask, loads);
        self.outline = UnderWay::Asked(document);
    }

    fn outline_came(&mut self, loads: &mut Loads) -> Option<(usize, Option<Bookmarks>)> {
        self.sort_answers(loads);
        self.outline.take()
    }

    fn read_texts(&mut self, texts: Texts, loads: &mut Loads) {
        // A slice at a time, of one document.
        if !self.texts.is_free() {
            return;
        }
        let document = texts.file;
        self.texts = UnderWay::Asked(document);
        let Some(worker) = self.pdfs.workers().get(document).cloned() else {
            let why = "no worker to read them".to_owned();
            let (from, read) = (texts.from, Err(Unread::Lost(why)));
            self.texts.came(document, TextsCame { from, read });
            return;
        };
        let ask = slices::reading_texts(worker, texts);
        self.ask_worker(pdf::text_key(document), ask, loads);
    }

    fn texts_came(&mut self, loads: &mut Loads) -> Option<(usize, TextsCame)> {
        self.sort_answers(loads);
        self.texts.take()
    }

    fn answered(
        &mut self,
        job: &Reread,
        _: Option<&Document>,
        images: &mut Images,
        loads: &mut Loads,
        _: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        let Some((look, opened)) = self.opened.remove(&job.document) else {
            return (None, Reloaded::Failed("no reread is waiting".to_owned()));
        };
        let opened = opened.and_then(|(pages, outline)| {
            let mut document = pdf::pages_document(&pages)?;
            document.outline = Some(outline);
            Ok((document, pages))
        });
        let (document, pages) = match opened {
            Ok(opened) => opened,
            Err(why) => return (look, Reloaded::Failed(why)),
        };
        // Only now: an open that failed, was dropped or has no pages leaves
        // the pages shown, and the worker draws those or none.
        if let Some(worker) = self.pdfs.workers().get(job.document) {
            worker.adopt(pages);
        }
        // Whatever the old version's pages were, the new version draws its own.
        crate::images::reload_pages(job.document, images, loads);
        (look, Reloaded::Document(document))
    }

    fn open(
        &mut self,
        path: &Path,
        input: Input,
        document: usize,
        images: &mut Images,
        loads: &mut Loads,
        caps: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        self.read((path, input, document), None, images, loads, caps)
    }

    fn images(&self, document: usize) -> Vec<(PathBuf, Option<Look>)> {
        self.stamps.files(document)
    }

    fn forget(&mut self, document: usize) {
        self.stamps.forget(document);
    }
}

impl PlatformFiles<'_> {
    /// Has `loads` run `ask`, which has the worker of a PDF bring something
    /// that is no picture, under `key`.
    fn ask_worker(&self, key: ImageKey, ask: Ask, loads: &mut Loads) {
        // The work shows nothing, so what the terminal can do is all one.
        let caps = Capabilities::plain(80);
        let loading = loading(self.context, self.settings, self.adjusted, &caps);
        loads.ask(crate::images::asking(key, ask, &loading));
    }

    /// Takes what the worker of a PDF answered since the last look at it: the
    /// open of a reread, a slice of the outline or the texts of pages, each of
    /// which waits for the pager to ask for it.
    fn sort_answers(&mut self, loads: &mut Loads) {
        // Work that crashed may quote the PDF, and the status line shows it.
        let reason = |error: ImageError| one_line(&error.to_string());
        for answered in loads.poll_answers() {
            let document = answered.key.document();
            if pdf::is_open(&answered.key) {
                let opened = match answered.answer {
                    Ok(answer) => (answer.get::<Reopened>().cloned())
                        .unwrap_or_else(|| Err("the worker gave no open".to_owned())),
                    Err(error) => Err(reason(error)),
                };
                // The open of a reread that a newer one took the place of is
                // nobody's.
                if let Some(look) = self.opening.remove(&document) {
                    self.opened.insert(document, (look, opened));
                }
            } else if pdf::is_outline(&answered.key) {
                let read = answered.answer.ok();
                let read = read.and_then(|answer| answer.get::<Bookmarks>().cloned());
                self.outline.came(document, read);
            } else if pdf::is_text(&answered.key) {
                let came = match answered.answer {
                    Ok(answer) => (answer.get::<TextsCame>().cloned())
                        .ok_or_else(|| "the worker gave no texts".to_owned()),
                    Err(error) => Err(reason(error)),
                };
                // Work that was stopped gives an answer, so an error is that of
                // work that crashed, which would crash again.
                let came = came.unwrap_or_else(|why| TextsCame {
                    from: 0,
                    read: Err(Unread::Lost(why)),
                });
                self.texts.came(document, came);
            }
        }
    }

    /// Reads the PDF of `job` again: its worker is ended and opens the file
    /// anew through the handle, which the loads ask for and answer later
    /// ([`Reloaded::Pending`]); the pages shown stay until it does.
    fn reread_pdf(
        &mut self,
        job: &Reread,
        loads: &mut Loads,
        caps: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        // Before the file is read, so that a change meanwhile counts.
        let read = self.look(&job.path).ok();
        let Some(worker) = self.pdfs.workers().get(job.document).cloned() else {
            return (
                read,
                Reloaded::Failed("no worker to open it again".to_owned()),
            );
        };
        // The pages asked before are the owner's to stop, before the reload,
        // so that the worker's handle starts none of them ahead of the open.
        crate::images::stop_pages(job.document, loads);
        // A slice of the version before is no part of the new outline, and its
        // texts are of other pages.
        loads.forget(&pdf::outline_key(job.document));
        self.outline.forget(job.document);
        loads.forget(&pdf::text_key(job.document));
        self.texts.forget(job.document);
        if !worker.reload() {
            let why = "a PDF from standard input cannot be read again";
            return (read, Reloaded::Failed(why.to_owned()));
        }
        let loading = loading(self.context, self.settings, self.adjusted, caps);
        let document = job.document;
        let job = crate::images::asking(pdf::open_key(document), pdf::reopening(worker), &loading);
        loads.ask(job);
        // Only the newest reread is answered.
        self.opened.clear();
        self.opening.clear();
        self.opening.insert(document, read);
        (read, Reloaded::Pending)
    }

    /// Reads the file at `path` as `input`, the document numbered
    /// `number`, which was read as `shown` before, if it was:
    /// [`SourceFiles::reread`] and [`SourceFiles::open`] do this.
    fn read(
        &mut self,
        (path, input, number): (&Path, Input, usize),
        shown: Option<&Document>,
        images: &mut Images,
        loads: &mut Loads,
        caps: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        // Before the file is read, so that a change meanwhile counts.
        let read = self.look(path).ok();
        // A PDF is not read as text, and is opened from the command line.
        if input == Input::Pdf {
            let why = "a PDF is opened only from the command line";
            return (read, Reloaded::Failed(why.to_owned()));
        }
        // The status line names the file already, so the reasons do not.
        let source = match read_text(self.context.platform, path) {
            Ok(source) => source,
            Err(error) => return (read, Reloaded::Failed(error)),
        };
        let mut warnings = Vec::new();
        let warn = |warning| warnings.push(warning);
        // A CSV that only grew at its end is parsed on from the rows it had.
        let grown = shown.and_then(|shown| input.parse_grown(shown, &source, path));
        let read_as = grown.unwrap_or_else(|| {
            let (options, style) = parse_options(self.settings);
            input.parse(&source, path, &options, style, warn)
        });
        let document = match read_as {
            Ok(document) => document,
            Err(error) => return (read, Reloaded::Failed(without_path(error, path))),
        };
        if crate::session::loading::images_wanted(self.settings.images, caps) {
            let parts = [part(&document, Some(path), number)];
            let loading = loading(self.context, self.settings, self.adjusted, caps);
            let platform = self.context.platform;
            let look = |path: &Path| platform.look(path);
            reload_in_background(&parts, &loading, images, &mut self.stamps, &look, loads);
        }
        let reloaded = match warnings.is_empty() {
            true => Reloaded::Document(document),
            false => Reloaded::Warned(document, warnings),
        };
        (read, reloaded)
    }
}

/// The text of the regular file at `path`, read whole; why it cannot be read
/// otherwise. Pipes and devices are refused before they are opened, as for
/// images (`src/load/url.rs`): to open a pipe waits for a writer, and a device
/// may never end.
fn read_text(platform: &dyn Platform, path: &Path) -> Result<String, String> {
    if platform.look(path).is_ok() && !platform.is_file(path) {
        return Err("not a regular file".to_owned());
    }
    let mut file = platform.open(path).map_err(|error| error.to_string())?;
    finish_text(Vec::new(), &mut file)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "not UTF-8 text".to_owned())
}

/// `error` without the `path: ` it starts with, if it does.
pub(crate) fn without_path(error: String, path: &Path) -> String {
    let prefix = format!("{}: ", path.display());
    match error.strip_prefix(&prefix) {
        Some(reason) => reason.to_owned(),
        None => error,
    }
}

/// Why an image file, or the pages of a PDF, cannot be shown where the
/// output draws no pictures: a pipe, or a terminal that draws none.
pub(crate) const CANNOT_SHOW_IMAGES: &str = "the terminal cannot show images";

/// The image file `path`, in `format`, read from `reader` up to the size
/// limit, for a terminal with `caps`, which must draw images.
pub(crate) fn read_image_file(
    context: &Context,
    caps: &Capabilities,
    path: &Path,
    format: Format,
    reader: impl Read,
) -> Result<Source, String> {
    if !caps.draws_images() {
        return Err(format!("{}: {CANNOT_SHOW_IMAGES}", path.display()));
    }
    let max_file_size = context.max_file_size;
    let animated = context.animated && caps.playback != crate::typeset::caps::Playback::None;
    crate::typeset::images::read_image_as(
        reader,
        path,
        format,
        max_file_size,
        &context.fonts,
        animated,
    )
    .map_err(|error| file_error(path, &error))
}

/// Why the image file at `path` cannot be shown, `error`, as it is told:
/// beginning with the path, unless the error names the file already.
pub(crate) fn file_error(path: &Path, error: &ImageError) -> String {
    match error.names_file() {
        true => error.to_string(),
        false => format!("{}: {error}", path.display()),
    }
}

/// What the image file at `path`, in `format`, read from `reader` up to the
/// size limit, measures: its natural size, its unit and the bytes it takes
/// decoded, as `read_image_file` would give them but with no pixel decoded;
/// why it cannot be read otherwise.
pub(crate) fn measure_image_file(
    context: &Context,
    path: &Path,
    format: Format,
    reader: impl Read,
) -> Result<MeasuredImage, ImageError> {
    crate::typeset::images::read_size_as(
        reader,
        path,
        format,
        context.max_file_size,
        &context.fonts,
    )
}

#[cfg(test)]
mod tests;

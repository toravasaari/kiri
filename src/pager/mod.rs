//! The interactive pager: the document on a screen of its own, scrolled
//! with keys.
//!
//! This is the platform's side of the pager: the loop. It waits for what
//! comes in, such as keys, the answer of a poll or a reload's result, hands
//! it to the state engine's step (`src/session/step.rs`) as a message, and
//! carries out the effects the step asks for: it reads the terminal,
//! draws, polls the document, the loads and the window, reads the
//! document again and makes the layout again.
//!
//! A decision does not go in here, nor a new key, overlay or piece of
//! state of a feature: what a message asks for is decided in the step.
//! File, network or program access the pager reaches only through the
//! traits and handles it is given.
//!
//! Features and keys are in the state engine (`src/session/`), and bytes
//! for the terminal in the terminal layer (`src/present/`).
//!
//! `run` takes the `Loads` of the reloads' images from its caller. The
//! `Driver` lays the document out again and again, keeping its layouts in
//! `layouts.rs` and making each ready to show with the functions of
//! `ready.rs`, which do no I/O; `show` and `carry` wait for a message, step
//! the pager and do what its effects say; `Tools::close` does what ends a
//! layout. The I/O goes through the `SourceFiles` (in `src/load/watch.rs`),
//! `Planner`, `Loads` and `Terminal` it is given.
//!
//! `Origin::plan` asks the frontend's planner for the jobs of the images
//! the shown content wants, again only when the document is read again,
//! reading mode turns on or off, or the cells change. `Origin::want` gives
//! them to `Loads::want` after each layout, in the order `loading::wanted`
//! and `loading::nearest` say, and at each poll to tell the order again.
//! `carry` answers `Effect::PollWatches` with `watching::poll`, which asks
//! the session, the `SourceFiles` and the theme's files for their watches
//! and the `Watcher` in `Origin` for the looks due, and `Effect::CheckSettings`
//! with `watching::check_settings`, which resolves the settings again.
//!
//! `Effect::Reload` ends a layout: `Driver::round` builds the `Reread` job
//! from the session and `Tools::reread` runs it at once through
//! `SourceFiles`, in the loop and not in `Loads`. The result carries the
//! look the file was fetched at, and the session takes the next version of
//! the source (`Session::reload`) or, when the file could not be read, only
//! the look (`Session::looked`). The decisions, what a key, a poll, a
//! resize, a load or a reload's result asks for, are in
//! `src/session/step.rs`.

use std::cell::RefCell;
use std::io::{self, Write};
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use self::idle::{Again, Before};
use self::layouts::{Layouts, Views};
use self::ready::Ready;
use crate::config::ImageMemory;
use crate::images::{Arrived, ImageKey, Job, Loads};
use crate::load::watch::{Reloaded, SourceFiles, Watcher};
use crate::present::adapter::{Facts, Sending};
use crate::present::encoder::Encoder;
use crate::present::ledger::{DEFAULT_IMAGE_BUDGET_MB, DEFAULT_IMAGE_MEMORY_MB};
use crate::present::output::{Page, Writer};
use crate::present::presenter::Presenter;
use crate::present::{cell_query, clipboard};
use crate::session::eviction::{self, Copies, Note};
use crate::session::follow::Turn;
use crate::session::settings::{PagerSettings, SearchCase};
use crate::session::sources::{Reread, SourceId, ViewId};
use crate::session::state::State;
use crate::session::step::{Effect, Msg, Pager, Reply, Resized, Run, step};
use crate::session::{loading, look::Look, sources::Session};
use crate::term::{Screen, WindowSize};
use crate::typeset::caps::Capabilities;
use crate::typeset::caps::PaneView;
use crate::typeset::driver::Content;
use crate::typeset::images::size::cell_size;
use crate::typeset::inputs::Inputs;
use crate::typeset::laid::Laid;
use crate::typeset::model::Document;
use crate::typeset::reading::engine::{PictureCache, PictureKey, Reading};
use crate::typeset::style::Line;

/// The terminal the pager shows a document on.
pub trait Terminal: Write {
    /// The size of the window now.
    fn size(&self) -> Option<WindowSize>;
    /// The bytes of the keys pressed, waiting at most `timeout` for the
    /// first; empty when none came.
    fn read(&mut self, timeout: Duration) -> io::Result<Vec<u8>>;
    /// Whether tmux told, since the last time it was asked, that the pane
    /// may have moved or lost its pictures; only a screen behind tmux with
    /// hooks set tells.
    fn moved(&mut self) -> bool {
        false
    }
    /// The time now.
    fn now(&self) -> Instant {
        Instant::now()
    }
    /// Told what a frame shows before it is written; only tests use it.
    fn drew(&mut self, _: &crate::present::scene::Scene<'_>, _: &dyn Fn(&Line) -> u8) {}
    /// Told what the store of pictures holds once a frame is drawn, and
    /// what reading mode's copies are, called only when it is wanted; only
    /// tests use it.
    fn holds(&mut self, _: &crate::images::Images, _: &dyn Fn() -> Copies) {}
}

impl<W: Write> Terminal for Screen<W> {
    fn size(&self) -> Option<WindowSize> {
        Screen::size(self)
    }

    fn read(&mut self, timeout: Duration) -> io::Result<Vec<u8>> {
        Screen::read(self, timeout)
    }

    fn moved(&mut self) -> bool {
        Screen::moved(self)
    }
}

/// What the pager is told besides the document.
pub struct Options<'a> {
    /// The columns the document is laid out in, when the window's are not
    /// to decide.
    pub width: Option<u16>,
    /// What the reader's settings ask of the pager's state.
    pub pager: PagerSettings,
    /// The files behind the session's sources, which the pager reads again
    /// and looks at; `None` when no source has one.
    pub files: Option<&'a mut dyn SourceFiles>,
    /// The warnings about the document as first read, which the pager
    /// tells as it does those of a reload.
    pub warnings: Vec<crate::typeset::diagnostic::Diagnostic>,
    /// The reading mode that `M` turns on, when the document is shown
    /// without it; `M` turns reading mode off when it is on.
    pub reading: Option<Reading>,
    /// What the images of the content shown are, which the pager loads in
    /// the background: nothing is wanted without it.
    pub planner: Option<Planner<'a>>,
    /// The most bytes of images the terminal may hold, as the encoder's
    /// budget counts them, from the reader's `image_memory` setting.
    pub image_memory: usize,
    /// The most bytes of decoded pictures kiri keeps: past it the pager lets
    /// go of those far from the view and reads them again when they come
    /// near.
    pub image_budget: usize,
    /// What the pager's encoder sends by: the sending half of the profile
    /// that goes with the capabilities in the inputs.
    pub sending: Sending,
    /// Resolves the settings again; `None` when the settings are not
    /// watched.
    pub settings: Option<SettingsCheck<'a>>,
    /// Asks tmux for the place of the pane again (`Effect::AskPlace`); `None`
    /// when there is nothing to ask. The answer is `None` when tmux does not
    /// tell, and the place known stays.
    pub place: Option<PaneAsk<'a>>,
}

/// What asks for the place of kiri's pane again: `term::tmux::place`, which
/// the frontend gives the environment.
pub type PaneAsk<'a> = Box<dyn Fn() -> Option<PaneView> + 'a>;

/// What a planner plans for: the content of a view, the number the keys
/// of its first document's images carry, and the file each document was
/// read from.
pub struct Planned<'a> {
    pub content: Content<'a>,
    pub first: usize,
    pub paths: Vec<Option<&'a Path>>,
}

/// The jobs of the images `planned` wants, shown on a terminal with the
/// caps given, with reading mode on or not, in the order of the documents.
/// The pager asks for them again when the document is read again, when
/// reading mode turns on or off and when the cells change, and loads
/// those it does not hold, the ones nearest the view first.
pub type Planner<'a> = Box<dyn FnMut(Planned<'_>, &Capabilities, bool) -> Vec<Job> + 'a>;

impl Options<'_> {
    /// A window's width to decide the layout, searches that treat case as
    /// `case` says, and no files to read again.
    pub fn new(case: SearchCase) -> Self {
        Options {
            width: None,
            pager: PagerSettings::new(case),
            files: None,
            warnings: Vec::new(),
            reading: None,
            planner: None,
            image_memory: ImageMemory::<false>(DEFAULT_IMAGE_MEMORY_MB).bytes(),
            image_budget: ImageMemory::<true>(DEFAULT_IMAGE_BUDGET_MB).bytes(),
            sending: Sending::default(),
            settings: None,
            place: None,
        }
    }
}

/// Shows `content` on `terminal` until the reader quits, laid out with
/// `inputs` for the window's size, or `options.width` columns when it is
/// given.
/// The status line names a lone document and each of several files after
/// their sources in `session`, which is given back as it ended. `laid_out`,
/// when given, is `content` laid out with `inputs` as they are now, used
/// unless the window calls for another. `session` must have a source for
/// each file of `content`, or one at least for a document.
/// A search treats case as `options.pager.case` says.
/// The images the planner wants, and the loads the caller hands over in
/// `loads`, load there; `q` stops them without waiting for their programs:
/// the caller waits for them once the pager has left its screen.
pub fn run(
    content: Content,
    laid_out: Option<Laid>,
    session: Session,
    inputs: &mut Inputs,
    options: Options,
    loads: &mut Loads,
    terminal: &mut impl Terminal,
) -> io::Result<Session> {
    let mut driver = Driver::new(content, laid_out, session, inputs, options, loads, terminal);
    while driver.round()? {}
    Ok(driver.session)
}

/// What the loop reaches to carry out effects: the terminal, the inputs of
/// the layout, the document's source and the loads.
struct Tools<'a, 'r, 'l, T> {
    inputs: &'a mut Inputs,
    terminal: &'a mut T,
    source: Origin<'r, 'l>,
    encoder: Encoder,
    /// What writes the frames, kept from one layout to the next.
    presenter: Presenter,
    /// The reading mode that `M` turns to, on or off. An exception, not a
    /// model: a key's state goes in the state engine, which sends what to
    /// set as an effect, as `B` does with `Effect::SetBackground`.
    other: Option<Reading>,
}

/// The loop: layouts of the document on top, one after the other, each
/// shown until an effect ends it.
struct Driver<'a, 'r, 'l, T> {
    tools: Tools<'a, 'r, 'l, T>,
    /// What each view shows and where it was.
    views: Views<'a>,
    /// The layouts that are still good.
    layouts: Layouts,
    state: State,
    /// The window's size as last found.
    size: Option<WindowSize>,
    /// The cells the window told last.
    window_cell: Option<(u16, u16)>,
    width: Option<u16>,
    /// The columns of the contents bar in the round that is on, none when
    /// it is not shown: what the layout's width was made without.
    bar: u16,
    session: Session,
}

/// How a layout ended.
#[derive(Default)]
struct Closed {
    quit: bool,
    /// What the layout becomes: whether the next one has the same lines,
    /// whether the document read again only grew at its end, and whether a
    /// setting that every view is laid out by changed (reading mode, wide
    /// blocks or the background).
    end: layouts::RoundEnd,
    /// The document read again, if it was.
    document: Option<Document>,
    /// The source that was read again, or tried to, and how its file
    /// looked when it was fetched: `None` when it could not be looked at.
    reread: Option<(SourceId, Option<Look>)>,
    /// A view to open over this one or to go back to, once the layout is
    /// kept.
    turn: Option<Turn>,
    /// Whether the long tables of the document are to be fitted to all
    /// their rows, once it is read again if it is.
    widths: bool,
}

impl<T: Terminal> Driver<'_, '_, '_, T> {
    /// Lays the document out and shows it until it ends; whether to go on
    /// with another layout.
    fn round(&mut self) -> io::Result<bool> {
        let (sheet, view, laid_for) = self.begin();
        let (bar, rows) = rows_of(&self.tools.inputs.caps);
        let first = (self.session.view(view)).map(|shown| shown.document(0));
        let first = first.expect("a view on the deck is open");
        let (stops, place) = (self.views.take_stops(), self.views.place_of(sheet));
        let (layouts, inputs) = (
            (&mut self.layouts, &mut self.views),
            &mut *self.tools.inputs,
        );
        let (content, mut laid) =
            ready::laid_in(layouts, &self.state, (sheet, first), inputs, (rows, &place));
        let numbers = first..first + self.session.sources_of(view).len();
        animate::plan(
            &mut self.tools,
            &mut self.state,
            (laid.lines(), numbers.clone()),
        );
        ready::banded((&mut self.state, &self.session), content, &mut laid);
        let inputs = &mut *self.tools.inputs;
        // The images the new lines do not place go with their first frame,
        // and those of the views under this one stay as they are.
        let below = self.layouts.below(sheet);
        self.tools
            .encoder
            .keep_views(laid.lines(), &below, &inputs.caps);
        let page = Page::of(&inputs.theme);
        let mut writer = Writer::new(&inputs.images, &inputs.caps, page, &mut self.tools.encoder);
        let (source, terminal) = (&mut self.tools.source, &mut *self.tools.terminal);
        animate::stop_below(stops, &mut writer, source, terminal)?;
        let now = self.tools.terminal.now();
        let session = (&mut self.state, &self.session);
        let at = (rows, place, now);
        let mut shown = ready::viewed(session, (view, content), &mut laid, inputs, at);
        let made = Ready::new((&self.state, &self.session), (view, content), inputs);
        (self.tools.source).want(&inputs.images, laid.lines(), shown.visible());
        let loading = (self.tools.source.loads.rendering())
            .map(|(done, total)| format!("[rendering: {done}/{total}]"));
        let job = self.session.reread(view);
        let (facts, started) = (writer.facts(), self.tools.source.started);
        let run = run_of(facts, job.is_some(), started, inputs);
        let cells = inputs.caps.cell_pixels;
        // The layout is shown until it ends. When its view comes to lines
        // that are only measured, those are laid out, as many, and it is
        // shown again as it is; and while no key waits, the stretches near
        // the view are coloured. Nothing else of the round is made anew.
        let (mut again, mut ticked) = (None, now);
        let mut lines_were_whole = laid.is_whole();
        let mut closed = loop {
            let window = (columns_of(self.size, &inputs.caps), bar, self.bar);
            // While the view waits for the layout, the status line says so.
            let loading = match shown.need() {
                Some(_) => Some(extend::laying_out(&laid, content)),
                None => loading.clone(),
            };
            let status = made.status(loading, &laid, inputs, window);
            let mut frame_layout = made.layout(&laid, &status, &mut shown);
            frame_layout.panel = self.layouts.open_panel(&self.state);
            if again.is_none() {
                self.state.lay_out(&frame_layout);
            }
            let mut pager = Pager::new(&mut self.state, &mut frame_layout, run.clone(), cells, now);
            let ended = show(
                &mut pager,
                (&mut writer, &mut self.tools.presenter),
                self.tools.terminal,
                (self.size, (&laid, rows), again),
                (&mut self.tools.source, &self.session),
            )?;
            let idle = match ended {
                Ended::Effects(effects) => {
                    break self.tools.close(&mut pager, effects, job.as_ref())?;
                }
                other => matches!(other, Ended::Idle),
            };
            let terminal = &*self.tools.terminal;
            let clock = (&(|| terminal.now()) as &dyn Fn() -> Instant, &mut ticked);
            let (state, laid_in) = (&mut self.state, (content, &*inputs));
            let (lines, was_whole) = ((&mut laid, &mut shown), lines_were_whole);
            again = Some(ready::inner_turn(state, lines, idle, laid_in, clock));
            // What the images left is known when the layout is whole.
            if !was_whole && laid.is_whole() {
                let images = &inputs.images;
                animate::told(images, &mut self.state, numbers.clone(), terminal.now());
            }
            lines_were_whole = laid.is_whole();
        };
        if closed.quit {
            return Ok(false);
        }
        let (views, session) = (&mut self.views, &mut self.session);
        let reread = (closed.reread, closed.widths);
        let inputs = &*self.tools.inputs;
        closed.end.grown =
            ready::read_again((views, session), sheet, closed.document, reread, inputs);
        let ended = ((&mut self.layouts, &mut self.views), sheet);
        let may_go = (self.tools.source.may_go(), self.tools.source.budget);
        ready::ended(
            ended.0,
            (ended.1, may_go),
            (laid_for, laid, shown),
            (closed.end, self.tools.inputs),
        );
        if let Some(new) = self.tools.source.window.take() {
            self.size = new;
        }
        self.turn(closed.turn);
        Ok(true)
    }
}

/// Whether the window of `caps` has a row for the status line, and the rows
/// it has for the document: the bottom row is the status line's, unless
/// the document would have no row left.
pub(crate) fn rows_of(caps: &Capabilities) -> (bool, usize) {
    let window = usize::from(caps.height.unwrap_or(DEFAULT_ROWS));
    let bar = window > 1;
    (bar, if bar { window - 1 } else { window })
}

/// The columns of a window of `size`, or without a size the window's columns
/// as last found, which the capabilities keep.
pub(crate) fn columns_of(size: Option<WindowSize>, caps: &Capabilities) -> u16 {
    size.map_or(caps.window_width, |size| size.columns)
}

/// How the pager runs: whether it `can_reload`, when it `started`, and what
/// the encoder's `adapter` facts and `inputs` say of the terminal.
pub(crate) fn run_of(adapter: Facts, can_reload: bool, started: Instant, inputs: &Inputs) -> Run {
    Run {
        can_reload,
        adapter,
        carrier: inputs.caps.carrier.clone(),
        started,
        fine_images: inputs.caps.draws_fine_images(),
    }
}

impl<T: Terminal> Tools<'_, '_, '_, T> {
    /// Carries out the effects that end the layout `pager` showed, and
    /// those that follow what they find out; `job` is what the session has
    /// to read again.
    fn close(
        &mut self,
        pager: &mut Pager,
        mut effects: Vec<Effect>,
        job: Option<&Reread>,
    ) -> io::Result<Closed> {
        let mut closed = Closed::default();
        loop {
            let mut onward = None;
            for effect in effects {
                match effect {
                    Effect::Quit => {
                        // The caller waits for the programs, once the
                        // screen is left.
                        self.source.loads.halt();
                        self.presenter.close(&mut self.encoder, self.terminal)?;
                        self.encoder.close(self.terminal)?;
                        self.terminal.flush()?;
                        animate::read_owed(pager, self.terminal);
                        closed.quit = true;
                        return Ok(closed);
                    }
                    Effect::Relayout { reuse } => {
                        closed.end.reuse = reuse;
                        return Ok(closed);
                    }
                    // The rows are the same if the view cannot be opened.
                    Effect::Turn(turn) => {
                        closed.turn = Some(turn);
                        closed.end.reuse = true;
                        return Ok(closed);
                    }
                    Effect::Widths => closed.widths = true,
                    Effect::Reload => {
                        let job = job.expect("a source to read again");
                        let (reply, now) = self.reread(pager, job, &mut closed);
                        onward = Some(step(pager, Msg::Reloaded(reply, now)));
                        break;
                    }
                    effect => {
                        let mode = ready::set_mode(&effect, self.inputs, &mut self.other);
                        closed.end.modes |= mode;
                        if !mode {
                            self.close_with(effect)?;
                        }
                    }
                }
            }
            effects = onward.expect("an effect that ends the layout");
        }
    }

    /// Carries out `effect`, one of those that end a layout, which needs
    /// nothing of the document's source.
    fn close_with(&mut self, effect: Effect) -> io::Result<()> {
        let inputs = &mut *self.inputs;
        match effect {
            Effect::SetCells(cell) => inputs.caps.cell_pixels = Some(cell),
            Effect::AskCells => {
                cell_query::ask(inputs.caps.carrier.wraps_graphics, self.terminal)?;
                self.terminal.flush()?;
            }
            // The place is kept when tmux does not tell: only a run that has
            // one asks, and it has none to lose at run time.
            Effect::AskPlace => {
                let found = self.source.place.as_ref().and_then(|ask| ask());
                inputs.caps.carrier.place =
                    found.map(|view| view.place).or(inputs.caps.carrier.place);
                self.source.hidden = found.map_or(self.source.hidden, |view| view.hidden);
            }
            _ => unreachable!("an effect that is not one of those that end a layout"),
        }
        Ok(())
    }

    /// Runs `job`, which reads the document again and brings the images up
    /// to date for it: what came of it, and when. `closed` gets the
    /// document if it was read, and the look of its file; `pager` shows
    /// the document that is replaced.
    fn reread(&mut self, pager: &Pager, job: &Reread, closed: &mut Closed) -> (Reply, Instant) {
        // The reread may change the pixels of the images.
        self.encoder.changed();
        let inputs = &mut *self.inputs;
        let files = (self.source.files.as_deref_mut()).expect("files to read the source from");
        let now = self.terminal.now();
        let before = inputs.images.take_placeholders();
        let shown = match pager.layout.shown.content {
            Content::Document(shown) => Some(shown),
            Content::Files(_) => None,
        };
        let (look, reloaded_now) = files.reread(
            job,
            shown,
            &mut inputs.images,
            self.source.loads,
            &inputs.caps,
        );
        closed.reread = Some((job.source, look));
        let replaced = inputs.images.take_replaced();
        let (document, warnings) = match reloaded_now {
            Reloaded::Document(document) => (document, Vec::new()),
            Reloaded::Warned(document, warnings) => (document, warnings),
            Reloaded::Failed(why) => {
                for (key, placeholder) in before {
                    if self.source.loads.loading(&key) {
                        inputs.images.wait(key, placeholder);
                    }
                }
                return (Reply::Failed(why), now);
            }
        };
        // What the new document wants is planned before the images that
        // load get something to stand in for them.
        let planned = Planned {
            content: Content::Document(&document),
            first: job.document,
            paths: vec![Some(job.path.as_path())],
        };
        self.source
            .plan(planned, pager.state.document().view, inputs);
        let content = pager.layout.shown.content;
        let reply = ready::reply_for(pager.state, content, &document, warnings);
        if let (
            Content::Document(old),
            Reply::Read {
                changes: Some(changes),
                ..
            },
        ) = (content, &reply)
        {
            let left = loading::Reloaded {
                old,
                new: &document,
                changes,
                before: &before,
                replaced: &replaced,
                images: &inputs.images,
                looks: &crate::typeset::images::Looks {
                    diagram_base: crate::typeset::images::diagram_look_for(
                        &inputs.theme,
                        &inputs.caps,
                        inputs.diagram_panel,
                    ),
                    fonts: inputs.fonts.clone(),
                    ..Default::default()
                },
            };
            let (images, loads) = (&inputs.images, &*self.source.loads);
            let keys = (self.source.planned.iter().map(|job| &job.key))
                .filter(|key| images.get(key).is_none() || loads.loading(key))
                .cloned();
            for (key, placeholder) in left.placeholders(keys) {
                inputs.images.wait(key, placeholder);
            }
        }
        closed.document = Some(document);
        (reply, now)
    }
}

/// The rows of a window whose size the terminal does not tell.
const DEFAULT_ROWS: u16 = 24;

/// Where the pager gets the document and its images again.
struct Origin<'r, 'l> {
    /// The files behind the sources; `None` when no source has one.
    files: Option<&'r mut dyn SourceFiles>,
    /// The images loading in the background after a reload.
    loads: &'l mut Loads,
    /// When the pager started, from when the bands below the images that
    /// load move.
    started: Instant,
    /// The loads that came, which go into the images as the next layout
    /// starts, as the images are in use until then.
    arrived: Vec<Arrived>,
    /// The size the window was found to be of, when it changed.
    window: Option<Option<WindowSize>>,
    /// When each watch of the session was last looked at.
    watcher: Watcher,
    /// What gives the jobs of the images the shown content wants.
    planner: Option<Planner<'r>>,
    /// What resolves the settings again, when they are watched.
    settings: Option<SettingsCheck<'r>>,
    /// What asks tmux for the pane's place again.
    place: Option<PaneAsk<'r>>,
    /// Whether the pane was found hidden, behind a zoomed pane: nothing is
    /// drawn until a later ask finds it shown.
    hidden: bool,
    /// Those jobs, in the order of the documents: the images that are
    /// loading or held, and no others.
    planned: Vec<Job>,
    /// The view, whether reading mode was on and the cells when `planned`
    /// was made; `None` before.
    planned_for: Option<(ViewId, bool, (u16, u16))>,
    /// The cache of reading mode's scaled copies, whichever of reading mode
    /// and the mode `M` turns to is on: it is the same cache in both.
    pictures: Option<Rc<RefCell<PictureCache>>>,
    /// The documents of the views closed whose copies a layout still held
    /// then.
    closed: Vec<usize>,
    /// The most bytes of decoded pictures and copies to keep.
    budget: u64,
    /// The pictures the view under the one on top showed when it was left,
    /// which going back to it shows: they are kept while they fit.
    return_screen: Vec<ImageKey>,
    /// The lines in view when the loads were last told what is wanted.
    wanted_at: Option<Range<usize>>,
    /// The lines in view when the store was last looked at for pictures
    /// over the budget.
    weighed_at: Option<Range<usize>>,
    /// Whether the round is to end, so that the next one lets go of the
    /// pictures over the budget, as it would when pictures came.
    lets_go: bool,
}

impl Origin<'_, '_> {
    /// Plans the images the content of `view` wants for the mode and the
    /// cells of `inputs`, which are then the images shown, in that order.
    fn plan(&mut self, planned: Planned, view: ViewId, inputs: &mut Inputs) {
        let reading = inputs.reading.is_some();
        self.planned = match self.planner.as_mut() {
            Some(plan) => plan(planned, &inputs.caps, reading),
            None => Vec::new(),
        };
        self.planned_for = Some((view, reading, cell_size(&inputs.caps)));
        inputs.images.shown = self.planned.iter().map(|job| job.key.clone()).collect();
    }

    /// Has the loads load the planned images that `images` does not hold,
    /// those nearest to the lines `visible` in `lines` first and the others
    /// in the order of the documents, and stop the others. A picture let go
    /// of is read again when it is protected, and its load stops when it is
    /// not ([`eviction::wanted`]). Called after each layout, at each poll
    /// and when the view moves, with the same rule.
    fn want(&mut self, images: &crate::images::Images, lines: &[Line], visible: Range<usize>) {
        self.want_with(images, lines, visible, &mut None);
    }

    /// [`Origin::want`], with the note of the lines in view in `note` when
    /// it was made, and kept there when it is: the walk of the lines is made
    /// once for what `moved` does.
    fn want_with(
        &mut self,
        images: &crate::images::Images,
        lines: &[Line],
        visible: Range<usize>,
        note: &mut Option<Note>,
    ) {
        debug_assert!(self.arrived.is_empty(), "the images that came go in first");
        let keys: Vec<&ImageKey> = self.planned.iter().map(|job| &job.key).collect();
        let first = loading::nearest(lines, visible.clone());
        let (budget, back) = (self.budget, &self.return_screen);
        // The pictures that may go, made once: as keys for the note, and as
        // a flag for each planned picture for `wanted`.
        let goes: Vec<bool> = self.planned.iter().map(Job::may_go).collect();
        let may_go: Vec<ImageKey> = (self.planned.iter().zip(&goes))
            .filter(|(_, go)| **go)
            .map(|(job, _)| job.key.clone())
            .collect();
        let protected = || {
            let made = || Note::of(lines, visible.clone(), may_go.clone(), (images, budget));
            let note = note.get_or_insert_with(made);
            eviction::protected(images, budget, Some(note), back)
        };
        let wanted = eviction::wanted(&keys, &goes, &first, images, protected);
        self.loads.want(&self.planned, wanted);
        self.wanted_at = Some(visible);
    }

    /// Tells the loads again what is wanted when the view has moved since
    /// they were last told and some picture was let go of, so that one that
    /// comes near is read again while the round goes on; and has the round
    /// end when the store holds more than the budget and the top has
    /// pictures to let go of ([`eviction::lets_go`]). Otherwise nothing, so
    /// that a scroll with no picture let go of or measured walks no lines.
    /// The two share the walk of the lines, which goes out from the view
    /// only as far as the budget needs ([`Note::of`]).
    fn moved(&mut self, images: &crate::images::Images, lines: &[Line], visible: Range<usize>) {
        let mut note = None;
        let told = self.wanted_at.as_ref() == Some(&visible);
        if images.has_evicted() && !told && self.arrived.is_empty() {
            self.want_with(images, lines, visible.clone(), &mut note);
        }
        if self.weighed_at.as_ref() != Some(&visible) {
            self.weighed_at = Some(visible.clone());
            // The keys are cloned in the closure, which `lets_go` calls only
            // when the store is over the budget.
            let top = || {
                let weigh = (images, self.budget);
                let made = || Note::of(lines, visible, self.may_go(), weigh);
                note.get_or_insert_with(made).clone()
            };
            let held = (images, &self.copies(self.reading_planned()));
            self.lets_go = eviction::lets_go(held, self.budget, top, &self.return_screen);
        }
    }

    /// The copies reading mode holds, as the budget weighs them; `reading`
    /// tells whether reading mode is on.
    fn copies(&self, reading: bool) -> Copies {
        let weights = (self.pictures.as_ref()).map_or(Vec::new(), |cache| cache.borrow().weights());
        Copies {
            weights,
            drawn: reading,
        }
    }

    /// Lets go of the spare copy `key`.
    fn let_go(&self, key: &PictureKey) {
        if let Some(cache) = &self.pictures {
            cache.borrow_mut().let_go(key);
        }
    }

    /// Lets go of the spare copies of the images of `document`, which is
    /// closed. The layouts that hold some of them go only after this, so the
    /// document is told again at the start of the next round
    /// ([`Origin::forget_closed`]), by which time those are spare.
    fn forget_copies(&mut self, document: usize) {
        self.closed.push(document);
        if let Some(cache) = &self.pictures {
            cache.borrow_mut().forget(document);
        }
    }

    /// Lets go of the copies of the closed documents that were held when
    /// they were closed, and are spare now. A document stays told until
    /// the cache holds no copy of it.
    fn forget_closed(&mut self) {
        let Some(cache) = &self.pictures else { return };
        if self.closed.is_empty() {
            return;
        }
        let mut cache = cache.borrow_mut();
        for document in &self.closed {
            cache.forget(*document);
        }
        let left = cache.weights();
        let held = |document: &usize| left.iter().any(|copy| copy.key.0.document() == *document);
        self.closed.retain(held);
    }

    /// Whether the mode the images were last planned for is reading mode.
    fn reading_planned(&self) -> bool {
        self.planned_for.is_some_and(|(_, reading, _)| reading)
    }

    /// The planned pictures that may be let go of, in the order of the
    /// documents.
    fn may_go(&self) -> Vec<ImageKey> {
        let may_go = self.planned.iter().filter(|job| job.may_go());
        may_go.map(|job| job.key.clone()).collect()
    }
}

/// `caps` for a window of `size`, its layout `width` columns wide when it is
/// given, and the contents bar `bar` columns wide at the window's left,
/// which is none when it is not shown. `window_cell` is the cells the
/// window told before.
fn fit(
    caps: &mut Capabilities,
    size: Option<WindowSize>,
    (width, bar): (Option<u16>, u16),
    window_cell: &mut Option<(u16, u16)>,
) {
    let Some(size) = size else {
        return;
    };
    // The bar takes its columns from the layout; `--width` limits what is
    // left. Without a bar the width given stands as it is.
    let left = size.columns.saturating_sub(bar);
    caps.width = match (width, bar) {
        (width, 0) => width.unwrap_or(size.columns),
        (width, _) => width.map_or(left, |width| width.min(left)),
    };
    caps.window_width = size.columns;
    caps.height = size.height_in_rows();
    // A new font size changes the cells, when the window tells its pixels.
    // Cells that stay the same keep the size detection found, which inside
    // tmux may be the terminal's where the window has tmux's guess.
    let cell = size.cell_pixels();
    if cell != *window_cell {
        *window_cell = cell;
        if cell.is_some() {
            caps.cell_pixels = cell;
        }
    }
}

/// How showing a layout ended.
enum Ended {
    /// With the effects that end the layout, which the caller carries out.
    Effects(Vec<Effect>),
    /// The view came to lines that are only measured: the caller lays them
    /// out and shows the layout again.
    Measured,
    /// No key waits, and the layout has work to do in the background: the
    /// caller does a piece of it and shows the layout again.
    Idle,
}

/// Shows `pager`'s layout on `terminal`, whose window is of `size`, until
/// the layout ends: it waits for a message, steps the pager with it and
/// carries out the effects, one after the other. `laid` is the layout, in a
/// window of `rows` rows for it, and `again` says that it is shown again
/// after [`Ended::Measured`] or [`Ended::Idle`], and how.
fn show(
    pager: &mut Pager,
    (writer, presenter): (&mut Writer, &mut Presenter),
    terminal: &mut impl Terminal,
    (size, (laid, rows), again): (Option<WindowSize>, (&Laid, usize), Option<Again>),
    (source, session): (&mut Origin, &Session),
) -> io::Result<Ended> {
    // After a piece of work that changed no line, the wait for keys goes
    // on where it was: no time has passed for the pager, so that keys that
    // come in pieces are not taken for whole ones.
    let mut first = match again {
        Some(Again::Wait) => Some(vec![Effect::Read]),
        Some(Again::Tick) => Some(step(pager, Msg::Input(Vec::new(), terminal.now()))),
        _ => None,
    };
    let mut msg = Msg::Shown(terminal.now());
    loop {
        let mut next = None;
        let stepped = match first.take() {
            Some(effects) => effects,
            None => step(pager, msg),
        };
        // A layout that ends is not held up by lines that are measured.
        let ends = stepped.iter().any(Effect::ends);
        let mut effects = stepped.into_iter();
        while let Some(effect) = effects.next() {
            if effect.ends() {
                return Ok(Ended::Effects(
                    std::iter::once(effect).chain(effects).collect(),
                ));
            }
            // A view that has come to lines that are only measured is not
            // drawn: they are laid out first. What the step asked of the
            // animations is still done.
            if matches!(effect, Effect::Draw(..))
                && !ends
                && ready::needs_laying(pager.layout.view, laid)
            {
                for effect in effects {
                    if let Effect::Animate(commands) = effect {
                        animate::carry(&commands, pager, writer, source, terminal)?;
                    }
                }
                return Ok(Ended::Measured);
            }
            // Before a wait for keys, the layout does what it has left to
            // do, a piece at a time, as long as no key waits.
            let top = pager.layout.view.top();
            match idle::before_wait(&effect, laid, (top, rows), terminal)? {
                Before::Carry => {}
                Before::Idle => return Ok(Ended::Idle),
                Before::Keys(msg) => {
                    next = Some(msg);
                    continue;
                }
            }
            let tools = (size, &mut *source, session);
            if let Some(reply) = carry(effect, pager, (writer, presenter), terminal, tools)? {
                next = Some(reply);
            }
        }
        msg = next.expect("an effect that asks for the next message");
    }
}

/// Carries out `effect` for `pager` on `terminal`, where the window is of
/// `size`, and gives the message it asks for, if it does.
fn carry(
    effect: Effect,
    pager: &mut Pager,
    (writer, presenter): (&mut Writer, &mut Presenter),
    terminal: &mut impl Terminal,
    (size, source, session): (Option<WindowSize>, &mut Origin, &Session),
) -> io::Result<Option<Msg>> {
    match effect {
        Effect::Read => {
            let bytes = terminal.read(pager.wait(writer.has_bands()))?;
            return Ok(Some(Msg::Input(bytes, terminal.now())));
        }
        Effect::PollWatches => return Ok(Some(watching::poll(pager, source, session))),
        Effect::CheckSettings => return Ok(Some(watching::check_settings(source))),
        Effect::PollLoads => {
            // The order moves with the view, and what is let go of and read
            // again as well.
            if !source.loads.is_empty() {
                let (lines, visible) = (pager.layout.lines, pager.layout.view.visible());
                source.want(writer.images(), lines, visible);
            }
            return Ok(Some(animate::poll(source, writer)));
        }
        Effect::PollWindow => {
            let window = terminal.size();
            let moved = terminal.moved();
            let resized = (window != size).then(|| Resized {
                known: window.is_some(),
                tells_cells: window.is_some_and(|window| window.cell_pixels().is_some()),
            });
            if resized.is_some() {
                source.window = Some(window);
            }
            let bands = writer.has_bands();
            if moved && resized.is_none() {
                return Ok(Some(Msg::Moved));
            }
            return Ok(Some(Msg::Window { resized, bands }));
        }
        // Behind a zoomed pane the pictures would land on the pane in front.
        Effect::Draw(..) if source.hidden => {}
        Effect::Draw(frame, at) => {
            if let Some(at) = at {
                writer.at(at);
            }
            animate::draw(&frame, pager, (writer, presenter), source, terminal)?;
            writer.check(terminal)?;
            terminal.flush()?;
            let (lines, visible) = (pager.layout.lines, pager.layout.view.visible());
            source.moved(writer.images(), lines, visible);
        }
        Effect::Check => {
            writer.check(terminal)?;
            terminal.flush()?;
        }
        Effect::CheckView(frame) => {
            // The lines as drawn: a part with a highlight is another image.
            writer.check_view(&frame.lines, terminal)?;
            terminal.flush()?;
        }
        Effect::Animate(commands) => animate::carry(&commands, pager, writer, source, terminal)?,
        Effect::Answered(id, held) => {
            writer.answered(id, held, terminal)?;
            terminal.flush()?;
        }
        Effect::Resend(id) => {
            writer.send_again(id, terminal)?;
            terminal.flush()?;
        }
        Effect::Nudge => {
            writer.nudge(terminal)?;
            terminal.flush()?;
        }
        Effect::Lose => presenter.lost(writer),
        Effect::LoseAway => away::lose(pager, writer, presenter),
        Effect::Copy(text) => {
            clipboard::copy(&text, writer.through_tmux(), terminal)?;
            terminal.flush()?;
        }
        _ => unreachable!("an effect that ends the layout"),
    }
    Ok(None)
}

mod animate;
mod away;
pub(crate) mod extend;
pub(crate) mod idle;
pub(crate) mod layouts;
pub(crate) mod ready;
#[cfg(test)]
mod tests;
mod watching;
pub use watching::SettingsCheck;

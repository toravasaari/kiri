//! `Harness`: the step run on Markdown source, with no terminal and no loop,
//! for the tests of what a screen shows.
//!
//! It makes a layout ready with the functions of `src/pager/ready.rs` that the
//! loop calls, steps the pager with the messages the loop would give it, and
//! answers the effects from a queue: a test says what keys come, and reads the
//! screens, as `Seen`, that the frames meant.
//!
//! A pager test belongs here when it asks what the screen shows after keys,
//! on a document of text, with the window's size changing and the reading mode
//! turning on and off, and the document being read again or a link opened.
//! It belongs on the loop, `Fake` and `run`, when it asks about bytes written,
//! images loaded, animations, or time that passes while a reader types: the
//! harness has no bytes, loads or typing time, and ignores `Animate`. It
//! panics on a picture it cannot answer for, as below, on `CheckSettings` and
//! `SetCells`, and on a file it was not given; its panic text says which.
//! `src/pager/tests/harness.rs` holds the cases that show the two agree.
//!
//! What the harness answers, effect by effect:
//!
//! - The polls get "nothing came": no watch changed, no load came, no band
//!   moves, and the files of a stream get other documents only by
//!   [`Harness::replace`]; the texts of a PDF's pages come from what the test gave
//!   to [`Harness::texts`], and a slice of its outline from
//!   [`Harness::outline_came`]; the window is the one the test sets with
//!   [`Harness::resize`].
//! - `Draw` keeps what the frame shows. A picture in it is allowed only where
//!   the frame is told drawn by an answer, kitty's direct mode, and only the
//!   pages and bands of reading mode (`ReadingKey::Page`, `ReadingKey::Band`)
//!   and the pages of a PDF (`ImageKey::Page`), whose pictures never come;
//!   they show as markers. The harness panics on any other image key, such as
//!   the formulas, diagrams (`ImageKey::diagram`) and image files
//!   (`ImageKey::from(url)`) that reading mode also puts in a scene, and on
//!   any picture where a cursor query tells a frame drawn (sixel, blocks,
//!   kitty's placed mode), which changes the state. Those tests stay on the
//!   loop.
//! - The effects that end a layout end it as the loop's `Tools::close` does,
//!   through the same functions, and a new layout is made ready.
//! - What only changes what the terminal holds, such as `Check`, `Resend` and
//!   `Animate`, is ignored.
//!
//! Idle work, the colouring of a large code block, happens only at an empty
//! read, [`Harness::idle`], as `Fake` has it at an empty entry of its queue:
//! the keys a test queues come first.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::{Effect, Lines, Msg, Pager, Resized, Run, step};
use crate::pager::idle::{self, Again};
use crate::pager::layouts::replace::take_in;
use crate::pager::layouts::{Layouts, RoundEnd, Views};
use crate::pager::ready::{self, Ready};
use crate::pager::{columns_of, rows_of, run_of};
use crate::present::adapter::{FrameSignal, Sending};
use crate::present::encoder::Encoder;
use crate::present::output;
use crate::present::seen::Seen;
use crate::session::arrivals::GAP;
use crate::session::deck::Sheet;
use crate::session::follow::Turn;
use crate::session::frame::Frame;
use crate::session::look::Look;
use crate::session::page_texts::{Texts, TextsCame};
use crate::session::replaced::Replaced;
use crate::session::settings::{PagerSettings, SearchCase};
use crate::session::sources::{Session, SourceFile, SourceId, ViewId};
use crate::session::state::State;
use crate::session::view::View;
use crate::term::WindowSize;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver::Content;
use crate::typeset::images::bookmarks::Bookmarks;
use crate::typeset::images::{ImageKey, Images, PlacedKey};
use crate::typeset::input::Input;
use crate::typeset::inputs::{FrontMatterStyle, Inputs};
use crate::typeset::laid::Laid;
use crate::typeset::model::{Document, File};
use crate::typeset::parse::parse;
use crate::typeset::reading::engine::Reading;
use crate::typeset::stretch::Tables;
use crate::typeset::theme::Theme;

/// How the lone document of a run is named.
const NAME: &str = "notes.md";

/// What reads the texts of pages in a test: what comes of those asked for,
/// `None` as long as nothing has.
pub(crate) type Reader = Box<dyn FnMut(Texts) -> Option<TextsCame>>;

/// What the test chose before the run starts.
struct Setup {
    source: String,
    document: Option<Document>,
    stream: Option<Vec<File>>,
    window: WindowSize,
    inputs: Inputs,
    other: Option<Reading>,
    settings: PagerSettings,
    files: HashMap<PathBuf, String>,
    reloadable: bool,
    texts: Option<Reader>,
}

/// A run of the pager on a document of Markdown, or one given, driven by keys.
pub(crate) struct Harness {
    setup: Option<Setup>,
    world: Option<World>,
}

impl Harness {
    /// A run on `source` in a window of `columns` × `rows`, on kitty, with
    /// the reader's defaults. Nothing is laid out until the test asks for
    /// something.
    pub(crate) fn new(source: &str, (columns, rows): (u16, u16)) -> Self {
        let window = WindowSize {
            columns,
            rows,
            width: 0,
            height: 0,
        };
        Self {
            setup: Some(Setup {
                source: source.to_owned(),
                document: None,
                stream: None,
                window,
                inputs: Inputs::new(Capabilities::kitty(columns)),
                other: None,
                settings: PagerSettings::new(SearchCase::Smart),
                files: HashMap::new(),
                reloadable: false,
                texts: None,
            }),
            world: None,
        }
    }

    /// As `self`, on `document`, such as a text file or a CSV, in place of
    /// the Markdown it began with.
    pub(crate) fn document(self, document: Document) -> Self {
        self.set_up(|setup| setup.document = Some(document))
    }

    /// As `self`, on the stream of `files` in place of the lone document, each
    /// named as it is.
    pub(crate) fn stream(self, files: Vec<File>) -> Self {
        self.set_up(|setup| setup.stream = Some(files))
    }

    /// As `self`, with the terminal's capabilities `caps`.
    pub(crate) fn caps(self, caps: Capabilities) -> Self {
        self.set_up(|setup| setup.inputs.caps = caps)
    }

    /// As `self`, with the copy icon on the code blocks that can be copied,
    /// as the pager has it with the mouse on.
    pub(crate) fn copy_icon(self) -> Self {
        self.set_up(|setup| setup.inputs.copy_icon = true)
    }

    /// As `self`, with `theme`.
    pub(crate) fn theme(self, theme: Theme) -> Self {
        self.set_up(|setup| setup.inputs.theme = theme)
    }

    /// As `self`, with front matter shown in `style`.
    pub(crate) fn front_matter(self, style: FrontMatterStyle) -> Self {
        self.set_up(|setup| setup.inputs.front_matter = style)
    }

    /// As `self`, with the settings the reader's choices make for the pager.
    pub(crate) fn settings(self, settings: PagerSettings) -> Self {
        self.set_up(|setup| setup.settings = settings)
    }

    /// As `self`, shown in reading mode.
    pub(crate) fn reading(self, reading: Reading) -> Self {
        self.set_up(|setup| setup.inputs.reading = Some(reading))
    }

    /// As `self`, with the reading mode that `M` turns on, when the document
    /// is shown without it.
    pub(crate) fn reading_on_m(self, reading: Reading) -> Self {
        self.set_up(|setup| setup.other = Some(reading))
    }

    /// As `self`, with the pictures `images`.
    pub(crate) fn images(self, images: Images) -> Self {
        self.set_up(|setup| setup.inputs.images = images)
    }

    /// As `self`, with a file `path` that a `Turn` may open, holding
    /// `source`.
    pub(crate) fn with_file(self, path: &str, source: &str) -> Self {
        self.set_up(|setup| {
            setup.files.insert(PathBuf::from(path), source.to_owned());
        })
    }

    /// As `self`, with `reader` for the texts of the pages of PDFs, which it is
    /// asked for at each poll until they come.
    pub(crate) fn texts(self, reader: Reader) -> Self {
        self.set_up(|setup| setup.texts = Some(reader))
    }

    /// As `self`, with a source to read the document from again, as `r` and
    /// following need: it gives the source the test last gave to
    /// [`Harness::edit`], or the one the run began with.
    pub(crate) fn reloadable(self) -> Self {
        self.set_up(|setup| setup.reloadable = true)
    }

    fn set_up(mut self, change: impl FnOnce(&mut Setup)) -> Self {
        let setup = self
            .setup
            .as_mut()
            .expect("the settings come before the run");
        change(setup);
        self
    }

    /// What the next reload of the document reads, in place of what it read
    /// before.
    pub(crate) fn edit(&mut self, source: &str) -> &mut Self {
        self.world().edited = Some(source.to_owned());
        self
    }

    /// The reader's next read gives `bytes`: the step takes them, and the
    /// effects they lead to are carried out until the pager waits for keys
    /// again. An empty read is also what lets idle work start; see
    /// [`Harness::idle`].
    pub(crate) fn keys(&mut self, bytes: &[u8]) -> &mut Self {
        let world = self.world();
        assert!(!world.quit, "the run is over: the pager quit");
        // As the loop has it before a wait, only when no key waits.
        let files = match bytes.is_empty() {
            true => world.state.take_arrivals(world.clock),
            false => Vec::new(),
        };
        world.replaced.clone_from(&files);
        let ended = world.show(match files.is_empty() {
            true => Entry::Keys(bytes.to_vec()),
            false => Entry::Came(files),
        });
        world.settle(ended);
        self
    }

    /// An empty read: when the layout has colouring left to do in the
    /// background, a piece of it is done and the layout is shown again;
    /// otherwise the wait runs out, as a poll's does.
    pub(crate) fn idle(&mut self) -> &mut Self {
        self.keys(b"")
    }

    /// Files of the stream get other documents while the pager waits for keys:
    /// they came, long after any before them, and an empty read takes them in.
    pub(crate) fn replace(&mut self, files: Vec<Replaced>) -> &mut Self {
        self.pass(GAP).came(files).idle();
        assert_eq!(self.arrivals_left(), None, "they are taken in");
        self
    }

    /// Documents come for `files` of the stream, as a poll of the loads finds
    /// them: an empty read takes them in once they are due.
    pub(crate) fn came(&mut self, files: Vec<Replaced>) -> &mut Self {
        self.world().state.arrivals.came(files);
        self
    }

    /// A slice of the outline of file `file` comes: the next poll of the
    /// loads finds it, with what else came.
    pub(crate) fn outline_came(&mut self, file: usize, slice: Bookmarks) -> &mut Self {
        self.world().slices.outline = Some((file, slice));
        self
    }

    /// The document alone was read again as `document`, as a PDF that is
    /// followed is: the next poll finds the answer. The run is one that is
    /// [`Harness::reloadable`].
    pub(crate) fn reread(&mut self, document: Document) -> &mut Self {
        let slices = &mut self.world().slices;
        slices.reread = Some(document);
        // The texts on their way are those of the version before.
        slices.asked = None;
        self
    }

    /// How long the files that came have to wait still, `None` when none waits
    /// or a view is open over the stream.
    pub(crate) fn arrivals_left(&mut self) -> Option<Duration> {
        let world = self.world();
        world.state.arrivals_left(world.clock)
    }

    /// The time on the pager's clock.
    pub(crate) fn now(&mut self) -> Instant {
        self.world().clock
    }

    /// `time` goes by in which the pager does nothing.
    pub(crate) fn pass(&mut self, time: Duration) -> &mut Self {
        self.world().clock += time;
        self
    }

    /// Empty reads until the view has what it waited for: the reader of a
    /// `G` or a jump past the laid lines who presses nothing while the layout
    /// goes on, a piece at a time.
    pub(crate) fn waited_out(&mut self) -> &mut Self {
        for _ in 0..100_000 {
            if self.view().need().is_none() {
                return self;
            }
            self.idle();
        }
        panic!("the view still waits for the layout");
    }

    /// The window becomes `columns` × `rows`: the pager finds out at its
    /// next read.
    pub(crate) fn resize(&mut self, columns: u16, rows: u16) -> &mut Self {
        let world = self.world();
        world.pending_window = Some(WindowSize {
            columns,
            rows,
            ..world.window
        });
        self
    }

    /// The last frame drawn, with the lines it was drawn from.
    pub(crate) fn frame(&mut self) -> Rc<Frame> {
        Rc::clone(self.world().shown.as_ref().expect("a frame"))
    }

    /// The screen each frame drawn showed, in order.
    pub(crate) fn seen(&mut self) -> &[Seen] {
        &self.world().seen
    }

    /// The state engine's state as it is.
    pub(crate) fn state(&mut self) -> &State {
        &self.world().state
    }

    /// The layout as it is: how much of the document is laid out.
    pub(crate) fn laid(&mut self) -> &Laid {
        &self.world().laid
    }

    /// The view of the layout as it is.
    pub(crate) fn view(&mut self) -> &View {
        self.world().view.as_ref().expect("a view on the layout")
    }

    /// The kinds of the effects the step gave, in order, with those that
    /// were ignored too.
    pub(crate) fn effects(&mut self) -> &[&'static str] {
        &self.world().effects
    }

    /// What was put on the clipboard, in order.
    pub(crate) fn copied(&mut self) -> &[String] {
        &self.world().copied
    }

    /// Whether the pager quit.
    pub(crate) fn quit(&mut self) -> bool {
        self.world().quit
    }

    /// The run, started when it is asked for.
    fn world(&mut self) -> &mut World {
        if let Some(setup) = self.setup.take() {
            let mut world = World::start(setup);
            let ended = world.begin_round();
            world.settle(ended);
            self.world = Some(world);
        }
        self.world.as_mut().expect("the run started")
    }
}

/// How the layout's showing is entered.
enum Entry {
    /// A layout just made, or one shown again after work in the layout, as
    /// `show` is in the loop.
    Fresh(Option<Again>),
    /// The pager had waited for keys, and gets `bytes`.
    Keys(Vec<u8>),
    /// The pager had waited for keys, none came, and it takes in documents
    /// that came for these files.
    Came(Vec<Replaced>),
}

impl Entry {
    /// The time of the turn it starts: that of the `round`, or of the last
    /// `turn` when the pager had waited.
    fn time(&self, round: Instant, turn: Instant) -> Instant {
        match self {
            Self::Fresh(_) => round,
            Self::Keys(_) | Self::Came(_) => turn,
        }
    }
}

/// How showing a layout ended.
enum Ended {
    /// The pager waits for keys.
    Waiting,
    /// The view came to lines that are only measured.
    Measured,
    /// No key waits and the layout has work to do in the background.
    Idle,
    /// An effect ended the layout.
    Closed(Box<Closed>),
}

/// How a layout ended.
struct Closed {
    quit: bool,
    end: RoundEnd,
    document: Option<Document>,
    reread: Option<(SourceId, Option<Look>)>,
    turn: Option<Turn>,
    widths: bool,
}

/// What the polls find of the PDFs.
#[derive(Default)]
struct Slices {
    /// What reads the texts of pages.
    reader: Option<Reader>,
    /// The texts that are on their way.
    asked: Option<Texts>,
    /// A slice of the outline of a file, for the next poll.
    outline: Option<(usize, Bookmarks)>,
    /// The document alone read again, for the next poll.
    reread: Option<Document>,
}

/// Everything a run keeps: what the loop's `Driver` and its tools keep,
/// and what a terminal would hold.
struct World {
    // The state engine's and the loop's own.
    state: State,
    session: Session,
    views: Views<'static>,
    layouts: Layouts,
    inputs: Inputs,
    other: Option<Reading>,
    files: HashMap<PathBuf, String>,
    /// The files that show other documents from the next round on.
    replaced: Vec<Replaced>,
    slices: Slices,
    source: String,
    edited: Option<String>,
    facts: crate::present::adapter::Facts,
    // The window, as the terminal has it and as the pager last found it.
    window: WindowSize,
    pending_window: Option<WindowSize>,
    size: Option<WindowSize>,
    told_window: bool,
    window_cell: Option<(u16, u16)>,
    bar: u16,
    clock: Instant,
    started: Instant,
    // The layout shown.
    sheet: Sheet,
    view_id: ViewId,
    laid_for: Capabilities,
    laid: Laid,
    view: Option<View>,
    rows: usize,
    has_bar: bool,
    run: Run,
    cells: Option<(u16, u16)>,
    shown: Option<Rc<Frame>>,
    round_at: Instant,
    turn_at: Instant,
    ticked: Instant,
    quit: bool,
    // What a test reads.
    seen: Vec<Seen>,
    effects: Vec<&'static str>,
    copied: Vec<String>,
}

impl World {
    /// The run as the loop's `Driver::new` sets it up.
    fn start(setup: Setup) -> Self {
        let Setup {
            source,
            document,
            stream,
            window,
            mut inputs,
            other,
            settings,
            files,
            reloadable,
            texts,
        } = setup;
        let now = Instant::now();
        let names = |files: &Vec<File>| files.iter().map(|file| file.name.clone()).collect();
        let mut session = Session::new(stream.as_ref().map_or(vec![NAME.to_owned()], names));
        if reloadable {
            let (path, input, look) = (NAME.into(), Input::Markdown, None);
            session.read_from(session.sources()[0].id(), SourceFile { path, input, look });
        }
        let base = session.base().id();
        let reads = session.reread(base).is_some();
        let state = ready::state_for(
            &settings,
            &mut inputs,
            (other.as_ref(), Vec::new(), reads),
            now,
        );
        let facts = Encoder::with(Sending::default(), &inputs.caps).facts();
        // The stream is lent for the run, as the frontend lends it.
        let lent: &'static [File] = Box::leak(stream.unwrap_or_default().into_boxed_slice());
        let mut views = Views::starting_with(Content::Files(lent), Tables::default());
        if lent.is_empty() {
            views.read(Sheet::Base, document.unwrap_or_else(|| parse(&source)));
        }
        let other = other.filter(|_| inputs.reading.is_none());
        let run = run_of(facts, (reads, false), now, &inputs);
        Self {
            state,
            session,
            views,
            layouts: Layouts::default(),
            laid_for: inputs.caps.clone(),
            inputs,
            other,
            files,
            replaced: Vec::new(),
            slices: Slices {
                reader: texts,
                ..Slices::default()
            },
            source,
            edited: None,
            facts,
            window,
            pending_window: None,
            size: Some(window),
            told_window: false,
            window_cell: window.cell_pixels(),
            bar: 0,
            clock: now,
            started: now,
            sheet: Sheet::Base,
            view_id: base,
            laid: Laid::default(),
            view: None,
            rows: 0,
            has_bar: false,
            run,
            cells: None,
            shown: None,
            round_at: now,
            turn_at: now,
            ticked: now,
            quit: false,
            seen: Vec::new(),
            effects: Vec::new(),
            copied: Vec::new(),
        }
    }

    /// A round starts as the loop's `Driver::begin` and `Driver::round` do,
    /// up to the first showing of the layout.
    fn begin_round(&mut self) -> Ended {
        let replaced = std::mem::take(&mut self.replaced);
        if !replaced.is_empty() {
            // As a PDF read again has it.
            let gone = |texts: &Texts| replaced.iter().any(|new| new.file == texts.file);
            self.slices.asked = self.slices.asked.filter(|texts| !gone(texts));
            let top = self.state.deck.document_sheet();
            let kept = (&mut self.layouts, &mut self.views, &mut self.session);
            take_in(replaced, top, kept);
        }
        let (sheet, view_id) = ready::top(&self.state, &self.session);
        let content = self.views.content(sheet);
        let caps = (&mut self.inputs.caps, &mut self.window_cell);
        let at = (self.size, None);
        self.bar = ready::window_fitted((&mut self.state, &self.session), content, at, caps);
        self.laid_for = self.inputs.caps.clone();
        let (has_bar, rows) = rows_of(&self.inputs.caps);
        let shown = self.session.view(view_id).map(|shown| shown.document(0));
        let first = shown.expect("a view on the deck is open");
        let doc = self.state.document_mut();
        doc.scale_place(content, &self.inputs, first);
        let _stops = self.views.take_stops();
        let place = self.views.place_of(sheet);
        let layouts = (&mut self.layouts, &mut self.views);
        let (content, mut laid) = ready::laid_in(
            layouts,
            &self.state,
            (sheet, first),
            &mut self.inputs,
            (rows, &place),
        );
        ready::banded((&mut self.state, &self.session), content, &mut laid);
        let at = (rows, place, self.clock);
        let state = (&mut self.state, &self.session);
        let view = ready::viewed(state, (view_id, content), &mut laid, &self.inputs, at);
        self.cells = self.inputs.caps.cell_pixels;
        // As the loop has it, a view can be read again when it has a file.
        let reads = self.session.reread(view_id).is_some();
        self.run = run_of(self.facts, (reads, false), self.started, &self.inputs);
        self.laid = laid;
        self.view = Some(view);
        (self.sheet, self.view_id, self.rows, self.has_bar) = (sheet, view_id, rows, has_bar);
        (self.round_at, self.ticked, self.shown) = (self.clock, self.clock, None);
        self.show(Entry::Fresh(None))
    }

    /// Goes on from how a layout's showing ended, until the pager waits for
    /// keys or quits.
    fn settle(&mut self, mut ended: Ended) {
        loop {
            ended = match ended {
                Ended::Waiting => return self.state.arrivals.shown(self.clock),
                Ended::Measured | Ended::Idle => {
                    let idle = matches!(ended, Ended::Idle);
                    let again = self.inner_turn(idle);
                    self.show(Entry::Fresh(Some(again)))
                }
                Ended::Closed(closed) => {
                    let closed = *closed;
                    if closed.quit {
                        self.quit = true;
                        return;
                    }
                    self.end_round(closed);
                    self.begin_round()
                }
            };
        }
    }

    /// The layout's lines are laid out, or a piece of its work is done, and
    /// the layout is shown again, as the loop's round does.
    fn inner_turn(&mut self, idle: bool) -> Again {
        let content = self.views.content(self.sheet);
        let clock = self.clock;
        let ticked = &mut self.ticked;
        let now = move || clock;
        let state = &mut self.state;
        let at = (content, &self.inputs);
        let view = self.view.as_mut().expect("a view on the layout");
        ready::inner_turn(state, (&mut self.laid, view), idle, at, (&now, ticked))
    }

    /// The layout ended as `closed` says: what it left is taken in, and the
    /// layout is kept or let go.
    fn end_round(&mut self, mut closed: Closed) {
        let sheet = self.sheet;
        let (views, session) = (&mut self.views, &mut self.session);
        let reread = (closed.reread.take(), closed.widths);
        let document = closed.document.take();
        closed.end.grown =
            ready::read_again((views, session), sheet, document, reread, &self.inputs);
        let laid = std::mem::take(&mut self.laid);
        let view = self.view.take().expect("a view on the layout");
        let kept = (self.laid_for.clone(), laid, view);
        let layouts = (&mut self.layouts, &mut self.views);
        // The harness loads no pictures, so none may go.
        ready::ended(
            layouts,
            (sheet, (Vec::new(), 0, Default::default())),
            kept,
            (closed.end, &self.inputs),
        );
        if std::mem::take(&mut self.told_window) {
            self.size = Some(self.window);
        }
        if let Some(turn) = closed.turn {
            self.turn(turn);
        }
    }

    /// Does the turn a layout ended with, between layouts, as the loop's
    /// `Driver::turn` does: opens the file a link names over the view on top,
    /// from the files the test gave, or goes back to a view below.
    fn turn(&mut self, turn: Turn) {
        match turn {
            Turn::Open(opening) => {
                let result = self.open_view(&opening.path);
                self.state.opened(*opening, result);
            }
            Turn::Back(back) => {
                let ahead = ready::ahead_of(&self.session, back.left);
                self.back_to_view(back.view);
                self.state.went_back(ahead);
                self.state.returned(back.place);
            }
        }
    }

    /// Opens the file at `path` as a view of its own over the document on
    /// top.
    fn open_view(&mut self, path: &Path) -> Result<ViewId, String> {
        let text = self.files.get(path).unwrap_or_else(|| {
            panic!(
                "the harness has no file {}: give it one with with_file(), as it opens only those",
                path.display()
            )
        });
        let input = Input::Markdown;
        let file = SourceFile {
            path: path.to_path_buf(),
            input,
            look: None,
        };
        let view = self.session.open(path.display().to_string(), file);
        let id = self
            .session
            .sources_of(view)
            .first()
            .map(|source| source.id());
        if let Some(id) = id {
            self.session.looked(id, None);
        }
        self.views.read(Sheet::View(view), parse(text));
        let _stops = self.state.push_view(view, Vec::new(), self.clock);
        Ok(view)
    }

    /// Goes back to `view`, which is on the deck, closing the views over it.
    fn back_to_view(&mut self, view: ViewId) {
        for gone in self.state.back_to(view) {
            let Some(shown) = self.session.view(gone) else {
                continue;
            };
            let number = shown.document(0);
            self.layouts.drop_layout(Sheet::View(gone));
            self.inputs.images.forget(number);
            self.session.close(gone);
        }
    }
}

impl World {
    /// What reading the view on top again reads: the file a test gave for a
    /// view opened from a link, and for the document the source it began
    /// with, or the last one given to [`Harness::edit`].
    fn text_to_reload(&self) -> String {
        if self.sheet == Sheet::Base {
            return (self.edited.as_deref().unwrap_or(&self.source)).to_owned();
        }
        let job = self.session.reread(self.view_id);
        let path = job.map(|job| job.path);
        let file = path.as_ref().and_then(|path| self.files.get(path));
        file.expect("the view's file is one given with with_file(), as a view opens only those")
            .clone()
    }

    /// Shows the layout, as the loop's `show` does, until the pager waits for
    /// keys or the layout ends: the pager is made again for it, with the
    /// frame it last drew when it comes back from a wait.
    fn show(&mut self, entry: Entry) -> Ended {
        let text = self.text_to_reload();
        let Self {
            state,
            session,
            views,
            layouts,
            inputs,
            other,
            laid,
            view,
            shown,
            effects,
            seen,
            copied,
            clock,
            turn_at,
            window,
            told_window,
            slices,
            ..
        } = self;
        let content = views.content(self.sheet);
        let made = Ready::new((&*state, &*session), (self.view_id, content), inputs);
        let at = (columns_of(self.size, &inputs.caps), self.has_bar, self.bar);
        let waiting = laying_note(&entry, view.as_ref(), (laid, content));
        let status = made.status(waiting, laid, inputs, at);
        let mut layout = made.layout(laid, &status, view.as_mut().expect("a view on the layout"));
        layout.panel = layouts.open_panel(state);
        if matches!(entry, Entry::Fresh(None)) {
            state.lay_out(&layout);
        }
        let now = entry.time(self.round_at, *turn_at);
        let mut pager = Pager::new(state, &mut layout, self.run.clone(), self.cells, now);
        let top = pager.layout.view.top();
        if !matches!(entry, Entry::Fresh(_)) {
            pager.shown = shown.take();
        }
        let (mut first, mut msg) = match entry {
            Entry::Fresh(again) => fresh_start(&mut pager, again, *clock),
            Entry::Came(files) => (None, Some(Msg::Replaced(files))),
            Entry::Keys(bytes) => {
                let probing = idle::pending(laid, (top, self.rows));
                match (probing, bytes.is_empty()) {
                    // No key waits and there is work to do.
                    (true, true) => return Ended::Idle,
                    // The probe of a read that does not wait: it gave keys.
                    (true, false) => {}
                    (false, _) => *clock += pager.wait(false, false),
                }
                if let Some(size) = self.pending_window.take() {
                    *window = size;
                }
                (None, Some(Msg::Input(bytes, *clock)))
            }
        };
        let mut answers = Answers {
            seen,
            copied,
            slices,
            window,
            told_window,
            size: self.size,
            run: &self.run,
        };
        loop {
            let stepped = match first.take() {
                Some(stepped) => stepped,
                None => step(&mut pager, msg.take().expect("a message to step with")),
            };
            // A layout that ends is not held up by lines that are measured.
            let ends = stepped.iter().any(Effect::ends);
            let mut next = None;
            let mut stepped = stepped.into_iter();
            while let Some(effect) = stepped.next() {
                effects.push(effect.kind());
                if effect.ends() {
                    let all = std::iter::once(effect).chain(stepped).collect();
                    let tools = Tools {
                        inputs: &mut *inputs,
                        other: &mut *other,
                        session,
                        read: (&text, answers.slices.reread.take()),
                        view_id: self.view_id,
                        now: *clock,
                    };
                    return Ended::Closed(Box::new(tools.close(&mut pager, all)));
                }
                if matches!(effect, Effect::Draw(..))
                    && !ends
                    && ready::needs_laying(&*pager.layout.view, laid)
                {
                    return Ended::Measured;
                }
                if matches!(effect, Effect::Read) {
                    *shown = pager.shown.take();
                    *turn_at = pager.now();
                    return Ended::Waiting;
                }
                next = answers.answer(effect, &mut pager, &inputs.caps).or(next);
            }
            msg = Some(next.expect("an effect that asks for the next message"));
        }
    }
}

/// What the status line says while the view waits for the layout. As the
/// loop has it, the status is made when the layout is shown again after a
/// piece of work, and not between two keys of one turn.
fn laying_note(
    entry: &Entry,
    view: Option<&View>,
    (laid, content): (&Laid, Content),
) -> Option<String> {
    let waiting = view.is_some_and(|view| view.need().is_some());
    (waiting && matches!(entry, Entry::Fresh(Some(_))))
        .then(|| crate::pager::extend::laying_out(laid, content))
}

/// How a layout that was just made, or is shown again after work in it,
/// starts: the effects of the turn the loop's `show` takes first, if it
/// takes one, and the message it steps with after them.
fn fresh_start(
    pager: &mut Pager,
    again: Option<Again>,
    now: Instant,
) -> (Option<Vec<Effect>>, Option<Msg>) {
    let first = match again {
        Some(Again::Wait) => Some(vec![Effect::Read]),
        Some(Again::Tick) => Some(step(pager, Msg::Input(Vec::new(), now))),
        _ => None,
    };
    (first, Some(Msg::Shown(now)))
}

/// What answers the effects of a layout that do not end it.
struct Answers<'a> {
    seen: &'a mut Vec<Seen>,
    copied: &'a mut Vec<String>,
    slices: &'a mut Slices,
    window: &'a mut WindowSize,
    told_window: &'a mut bool,
    /// The window's size as the pager last found it.
    size: Option<WindowSize>,
    run: &'a Run,
}

impl Answers<'_> {
    /// Gives the state the outline and the texts that came and has the texts
    /// it wants next read, as the loop's `poll_answer` does.
    fn poll_slices(&mut self, pager: &mut Pager) {
        let Slices {
            reader,
            asked,
            outline,
            reread: _,
        } = &mut *self.slices;
        if let Some((file, slice)) = outline.take() {
            pager.state.outline_came(file, Some(slice));
        }
        let Some(read) = reader else {
            return;
        };
        if let Some(texts) = *asked
            && let Some(came) = read(texts)
        {
            *asked = None;
            pager.state.texts_came(texts.file, came);
        }
        let wanted = pager.state.read_on(pager.layout);
        *asked = asked.or(wanted);
    }

    /// Carries out `effect`, which does not end the layout, and gives the
    /// message it asks for, if it asks for one.
    fn answer(&mut self, effect: Effect, pager: &mut Pager, caps: &Capabilities) -> Option<Msg> {
        match effect {
            Effect::PollWatches => Some(Msg::Changed(Vec::new())),
            Effect::PollLoads if self.slices.reread.is_some() => Some(Msg::Answered),
            Effect::PollLoads => {
                self.poll_slices(pager);
                Some(Msg::Loads {
                    came: false,
                    built: Vec::new(),
                    there: Vec::new(),
                    stills: false,
                })
            }
            Effect::PollWindow => {
                let window = *self.window;
                let resized = (Some(window) != self.size).then(|| Resized {
                    known: true,
                    tells_cells: window.cell_pixels().is_some(),
                });
                *self.told_window |= resized.is_some();
                Some(Msg::Window {
                    resized,
                    bands: false,
                })
            }
            Effect::Draw(frame, _) => {
                picture_check(&frame, self.run);
                let scene = frame.scene(pager.layout.view.rows(), pager.layout.window());
                self.seen
                    .push(Seen::of(&scene, |line| output::rows(line, caps)));
                None
            }
            Effect::Copy(text) => {
                self.copied.push(text);
                None
            }
            // What changes only what the terminal holds.
            Effect::CheckSent
            | Effect::CheckView(_)
            | Effect::Answered(..)
            | Effect::CellsTaken
            | Effect::Resend(_)
            | Effect::Nudge
            | Effect::Lose
            | Effect::LoseAway
            | Effect::Animate(_) => None,
            Effect::CheckSettings => panic!(
                "the harness does not answer Effect::CheckSettings: settings that are watched stay on the loop"
            ),
            other => unreachable!("{} ends the layout or waits", other.kind()),
        }
    }
}

/// What the loop's `Tools` carry out of the effects that end a layout.
struct Tools<'a> {
    inputs: &'a mut Inputs,
    other: &'a mut Option<Reading>,
    session: &'a Session,
    /// What the file the document is read from holds now, or the document
    /// that was read from it already.
    read: (&'a str, Option<Document>),
    view_id: ViewId,
    now: Instant,
}

impl Tools<'_> {
    /// Carries out the effects that end the layout `pager` showed, and those
    /// that follow what they find out, as the loop's `Tools::close` does.
    fn close(mut self, pager: &mut Pager, mut effects: Vec<Effect>) -> Closed {
        let mut closed = Closed {
            quit: false,
            end: RoundEnd::default(),
            document: None,
            reread: None,
            turn: None,
            widths: false,
        };
        loop {
            let mut onward = None;
            for effect in effects {
                match effect {
                    Effect::Quit => {
                        closed.quit = true;
                        return closed;
                    }
                    Effect::Relayout { lines } => {
                        closed.end.lines = lines;
                        return closed;
                    }
                    Effect::Turn(turn) => {
                        closed.turn = Some(turn);
                        closed.end.lines = Lines::Same;
                        return closed;
                    }
                    Effect::Lend(_) => {
                        panic!("the harness has no terminal to give away: a lend stays on the loop")
                    }
                    Effect::Widths => closed.widths = true,
                    Effect::Reload { .. } => {
                        onward = Some(self.reload(pager, &mut closed));
                        break;
                    }
                    // What the terminal would be asked or told.
                    Effect::AskCells | Effect::AskPlace => {}
                    Effect::SetCells(_) => panic!(
                        "the harness does not do Effect::SetCells: a terminal's answer about its cells stays on the loop"
                    ),
                    effect => {
                        let mode = ready::set_mode(&effect, self.inputs, self.other);
                        assert!(
                            mode,
                            "{} is not an effect that ends a layout",
                            effect.kind()
                        );
                        closed.end.modes = true;
                    }
                }
            }
            effects = onward.expect("an effect that ends the layout");
        }
    }

    /// Reads the document again, from the source the test gave, and has the
    /// step take it.
    fn reload(&mut self, pager: &mut Pager, closed: &mut Closed) -> Vec<Effect> {
        let job = (self.session.reread(self.view_id)).expect(
            "the harness has no source to read again: call reloadable() for the document, or open the view from a file",
        );
        let (text, read) = &mut self.read;
        let document = read.take().unwrap_or_else(|| parse(text));
        let content = pager.layout.shown.content;
        let reply = ready::reply_for(pager.state, content, &document, Vec::new());
        closed.reread = Some((job.source, None));
        closed.document = Some(document);
        step(pager, Msg::Reloaded(reply, self.now))
    }
}

/// Panics when `frame` holds a picture the harness cannot answer for.
fn picture_check(frame: &Frame, run: &Run) {
    let keys = frame.lines.iter().flat_map(|line| {
        let embeds = line.spans.iter().filter_map(|span| span.embed.as_ref());
        (line.image.as_ref().map(|image| &image.placement.key))
            .into_iter()
            .chain(embeds.map(|embed| &embed.placement.key))
    });
    for key in keys {
        assert!(
            run.adapter.signal == FrameSignal::Answer,
            "the harness does not draw pictures where a cursor query tells a frame drawn, as sixel, blocks and kitty's placed mode do: a test with a picture stays on the loop"
        );
        assert!(
            matches!(
                key,
                PlacedKey::Reading(_) | PlacedKey::Image(ImageKey::Page { .. })
            ),
            "the harness lets only the pages and bands of reading mode and a PDF's pages, which wait for their pictures, into a frame, and this is {key:?}: a test with other pictures stays on the loop"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::rust;

    #[test]
    fn each_read_of_keys_draws_a_frame_and_q_quits() {
        let source: String = (1..=30).map(|n| format!("Line {n}\n\n")).collect();
        let mut harness = Harness::new(&source, (40, 6));
        assert_eq!(
            harness.seen().len(),
            1,
            "the first frame is drawn at the start"
        );
        harness.keys(b"j");
        assert_eq!(harness.seen().len(), 2);
        assert!(harness.effects().contains(&"draw"));
        assert!(!harness.quit());
        harness.keys(b"q");
        assert!(harness.quit());
    }

    #[test]
    fn enter_on_an_external_link_copies_its_address() {
        let mut harness = Harness::new("A [first](https://one.example/) link.\n", (40, 6));
        harness.keys(b"\t").keys(b"\r");
        assert_eq!(harness.copied(), ["https://one.example/"]);
    }

    #[test]
    fn c_on_a_link_copies_its_address_as_written() {
        let mut harness = Harness::new(
            "A [first](https://one.example/) and [second](b.md) link.\n",
            (60, 6),
        );
        harness.keys(b"\t").keys(b"c");
        assert_eq!(harness.copied(), ["https://one.example/"]);
        harness.keys(b"\t").keys(b"c");
        assert_eq!(harness.copied(), ["https://one.example/", "b.md"]);
    }

    #[test]
    fn the_help_is_a_panel_the_harness_shows() {
        let mut harness = Harness::new("Text.\n", (60, 20));
        harness.keys(b"?");
        assert!(harness.state().deck.panel().is_some());
        let help = harness.seen().last().expect("a frame").text();
        assert!(help.contains("Moving"), "{help}");
    }

    #[test]
    fn idle_work_waits_for_an_empty_read() {
        let source = format!("```rust\n{}```\n", rust(3000));
        let mut harness = Harness::new(&source, (60, 8));
        let before = harness.seen().len();
        // A key comes before the work, as a queued key does on the loop.
        harness.keys(b"j");
        assert_eq!(harness.seen().len(), before + 1);
        harness.idle();
        let after_idle = harness.seen().len();
        assert_eq!(after_idle, before + 2, "the work drew the layout again");
    }

    #[test]
    #[should_panic(expected = "does not draw pictures where a cursor query")]
    fn a_picture_where_a_cursor_query_tells_a_frame_drawn_is_refused() {
        let reading = Reading::fixture();
        let caps = Capabilities {
            cell_pixels: Some((10, 20)),
            ..Capabilities::sixel(80)
        };
        Harness::new("Text.\n", (80, 10))
            .caps(caps)
            .reading(reading)
            .seen();
    }
}

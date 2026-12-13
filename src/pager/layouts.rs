//! What the loop keeps by the sheet of the deck: the layouts, and for each view
//! what it shows and where its view was. The layouts, which a reuse carries
//! from one round to the next, are for the document of each view and, laid out
//! at their own width, for the panels. Opening a view and going back to one are
//! here too, as they work on these.
//!
//! The panels' layouts are laid out at the panel's width as plain text, with
//! no scaled headings, pictures or reading mode, while the deck lists them;
//! one that the deck no longer lists is dropped at the start of a round. A
//! new reading mode, wide blocks or background drops the layouts of the
//! views below the top one as well, so that they are laid out anew when the
//! reader comes back to them. What it shows is the content lent at the
//! start, or the document a reload or an open read.
//!
//! The loop's work on the layouts is here too: `Driver::new`, `plan` (the
//! images of the view on top), `open_view` (opens a file as a view of its
//! own over the one on top, and pushes it once it is read) and
//! `back_to_view` (goes back to a view and lets go of what was held of those
//! over it: layouts, images, stamps and the session's sources).
//! `Driver::turn` calls them, between layouts, when a layout ended with
//! `Effect::Turn`: Enter on a link to a Markdown file that is not shown
//! opens a view, and Backspace goes back to one below.

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::time::Instant;

use super::{Driver, Options, Origin, Planned, Terminal, Tools, cell_size, loading, ready};
use crate::images::{Arrived, Loads, Placeholder};
use crate::load::watch::{Reloaded, Watcher};
use crate::present::encoder::{Command, Encoder};
use crate::present::presenter::Presenter;
use crate::session::commands::Topic;
use crate::session::deck::Sheet;
use crate::session::follow::{Left, Turn};
use crate::session::history::Ahead;
use crate::session::panels::{self, Panel, help};
use crate::session::sources::{Session, Source, SourceFile, ViewId};
use crate::session::state::State;
use crate::session::view::View;
use crate::typeset::caps::Capabilities;
use crate::typeset::compare;
use crate::typeset::driver::{self, Colouring, Content};
use crate::typeset::input::Input;
use crate::typeset::inputs::Inputs;
use crate::typeset::laid::Laid;
use crate::typeset::model::Document;
use crate::typeset::stretch::Tables;
use crate::typeset::style::{Line, text};

/// How many lines above and below the view the stretches of a large block
/// are laid out, when a layout is made or its view has come to lines that
/// are only measured.
const NEAR: usize = 256;

/// The lines near a view of `rows` rows whose top line is `top`: the
/// stretches of a large block that hold one of them are laid out.
pub(super) fn near(top: usize, rows: usize) -> std::ops::Range<usize> {
    top.saturating_sub(NEAR)..top.saturating_add(rows + NEAR)
}

/// The time a layout spends taking the highlighting of a large block on
/// from its top, in the background.
pub(super) const COLOUR_BUDGET: std::time::Duration = std::time::Duration::from_secs(5);

/// Goes on with `laid`, the layout of `content` with `inputs`, whose view
/// has the line `top` on top in a window of `rows` rows, with the clock
/// `now`: when the pager was `idle`, a piece of the work the layout
/// has left is done, and otherwise the view came to lines that are only
/// measured, which are laid out. The lines that changed, by stretch, if any
/// did: a line among them taller than the window is drawn at normal size, as
/// it is when the layout is made.
pub(super) fn went_on(
    laid: &mut Laid,
    idle: bool,
    (content, inputs): (Content, &Inputs),
    (top, rows): (usize, usize),
    now: &dyn Fn() -> Instant,
) -> Vec<Range<usize>> {
    let near = near(top, rows);
    let colouring = Colouring {
        budget: COLOUR_BUDGET,
        now,
    };
    let changed = match idle {
        true => laid
            .work(content, inputs, near, colouring)
            .into_iter()
            .collect(),
        false => laid.show(content, inputs, near),
    };
    for lines in &changed {
        ready::to_window(laid, lines.clone(), &inputs.caps, rows);
    }
    changed
}

/// A layout that is still good: the caps it is for and what it is laid
/// out as, whose map, once it was shown, stays good with the lines.
struct Kept {
    caps: Capabilities,
    laid: Laid,
    keeps: Keeps,
}

/// What a kept layout is for at the next round.
enum Keeps {
    /// The same lines.
    Same,
    /// The document, which a reload of follow mode found grown at its end:
    /// the layout goes on into it when what its long tables were measured
    /// to ask for, kept here as it was when it was made, still is.
    Grown(Option<Tables>),
}

/// How a round ended, for what its layout becomes: whether the next round
/// has the same lines, whether a reload of follow mode found the document
/// grown at its end, and whether a setting that every view is laid out by
/// changed.
#[derive(Default)]
pub(crate) struct RoundEnd {
    pub reuse: bool,
    pub grown: bool,
    pub modes: bool,
}

/// A panel's layout that is still good, for the caps it is for.
struct Aside {
    caps: Capabilities,
    panel: Panel,
}

/// The layouts the loop keeps: of the document of each view, by its
/// sheet, and the panels' by theirs.
#[derive(Default)]
pub(crate) struct Layouts {
    kept: HashMap<Sheet, Kept>,
    panels: HashMap<Sheet, Aside>,
}

/// Whether a layout made for `kept` is good for `now`: the same caps, but
/// for the place of tmux's pane, which no layout reads and which the pager
/// asks again whenever the pane may have moved (`Effect::AskPlace`).
fn lays_out_alike(kept: &Capabilities, now: &Capabilities) -> bool {
    let placed = |caps: &Capabilities| {
        let mut caps = caps.clone();
        caps.carrier.place = None;
        caps
    };
    match kept.carrier.place == now.carrier.place {
        true => kept == now,
        false => {
            kept.carrier.place.is_some() == now.carrier.place.is_some()
                && placed(kept) == placed(now)
        }
    }
}

impl Layouts {
    /// The layouts at the start: the document laid out beforehand for
    /// `caps`, if it was.
    pub(super) fn starting(laid_out: Option<Laid>, caps: &Capabilities) -> Self {
        let mut layouts = Self::default();
        if let Some(laid) = laid_out {
            layouts.keep(Sheet::Base, caps.clone(), laid);
        }
        layouts
    }

    /// The lines of the document of `sheet`, whose images' keys carry the
    /// numbers from `first`, for a window with `rows` for them: the layout
    /// kept when it is still good, with its map if it has one, and
    /// otherwise a new one of `content`.
    pub(crate) fn laid(
        &mut self,
        sheet: Sheet,
        content: Content,
        first: usize,
        inputs: &Inputs,
        (rows, place): (usize, &Option<View>),
    ) -> Laid {
        let top = place.as_ref().map_or(0, View::top);
        let mut laid = match self.kept.remove(&sheet) {
            Some(kept) if lays_out_alike(&kept.caps, &inputs.caps) => match kept.keeps {
                Keeps::Same => Some(kept.laid),
                // A document that grew at its end is laid out on from the
                // last stretch it had, with the inputs it was made with.
                Keeps::Grown(tables) => {
                    let mut laid = kept.laid;
                    (tables == inputs.tables && laid.grow(content, inputs)).then_some(laid)
                }
            },
            _ => None,
        }
        .unwrap_or_else(|| driver::laid_measured(content, first, inputs));
        // The stretches of a large block near the view get their lines;
        // the others are only measured.
        laid.show(content, inputs, near(top, rows));
        // A line taller than the window is drawn at normal size.
        let all = 0..laid.len();
        ready::to_window(&mut laid, all, &inputs.caps, rows);
        laid
    }

    /// Keeps the layout of the document of `sheet`, with its map, for the
    /// next round.
    pub(super) fn keep(&mut self, sheet: Sheet, caps: Capabilities, laid: Laid) {
        let keeps = Keeps::Same;
        self.kept.insert(sheet, Kept { caps, laid, keeps });
    }

    /// What the layout of the document of `sheet`, made for `caps` with
    /// `inputs`, becomes when its round ends as `end` says: kept for the
    /// next round when that has the same lines; kept to be laid out on into
    /// the document when a reload of follow mode found it grown at its end,
    /// if the next round's inputs are those; let go otherwise. Unless the
    /// lines are the same, the panels are let go, and when a setting of
    /// every view changed the layouts of the other views too
    /// ([`Layouts::drop_stale`]).
    pub(crate) fn end_round(
        &mut self,
        sheet: Sheet,
        (caps, laid): (Capabilities, Laid),
        end: RoundEnd,
        inputs: &Inputs,
    ) {
        let RoundEnd {
            reuse,
            grown,
            modes,
        } = end;
        if reuse {
            return self.keep(sheet, caps, laid);
        }
        if grown {
            let keeps = Keeps::Grown(inputs.tables.clone());
            self.kept.insert(sheet, Kept { caps, laid, keeps });
        }
        self.drop_stale(modes);
    }

    /// Forgets the layout of the document of `sheet`: images it waits for
    /// began to load, or its view was closed.
    pub(crate) fn drop_layout(&mut self, sheet: Sheet) {
        self.kept.remove(&sheet);
    }

    /// The lines of the documents under `top`, as last kept: what the
    /// terminal holds the images of while they are covered. The layout of
    /// `top` is not among them, as it is the one being made.
    pub(super) fn below(&self, top: Sheet) -> Vec<&[Line]> {
        let others = self.kept.iter().filter(|(sheet, _)| **sheet != top);
        others.map(|(_, kept)| kept.laid.lines()).collect()
    }

    /// Forgets the panels' layouts, which a new theme, background or
    /// reading mode makes out of date, and with `modes`, which says one
    /// of those changed, the layouts of the documents too: the views under
    /// the one on top are laid out anew when the reader comes back.
    pub(super) fn drop_stale(&mut self, modes: bool) {
        self.panels.clear();
        if modes {
            self.kept.clear();
        }
    }

    /// Makes the layouts of `sheets` ready: those the deck no longer lists
    /// are let go, with what `views` hold of them, and a panel that has
    /// none, or whose caps changed, is laid out at its width. A document's
    /// layout is made when its round comes, and is kept while its view is
    /// on the deck, though its caps may be out of date: it is only the
    /// terminal's ids it serves then.
    pub(crate) fn ready(
        &mut self,
        sheets: impl Iterator<Item = Sheet>,
        views: &mut Views,
        inputs: &Inputs,
    ) {
        let listed: Vec<Sheet> = sheets.collect();
        views.retain(&listed);
        self.kept.retain(|sheet, _| listed.contains(sheet));
        self.panels.retain(|sheet, _| listed.contains(sheet));
        for sheet in listed {
            if (self.panels.get(&sheet))
                .is_some_and(|aside| lays_out_alike(&aside.caps, &inputs.caps))
            {
                continue;
            }
            // Fitted to the window: `--width` sets the text column, and the
            // help is a panel over the window.
            let width = panels::width(usize::from(inputs.caps.window_width), help::fit());
            let width = u16::try_from(width).unwrap_or(u16::MAX);
            let panel = match sheet {
                Sheet::Base | Sheet::View(_) => continue,
                Sheet::Help => {
                    let look = help::Look::new(&inputs.theme, &inputs.caps);
                    let lines = help::lines(usize::from(width), &look);
                    Panel {
                        topics: topics(&lines),
                        width: usize::from(width),
                        lines,
                    }
                }
            };
            let caps = inputs.caps.clone();
            self.panels.insert(sheet, Aside { caps, panel });
        }
    }

    /// The panel `sheet` is, when it is laid out.
    pub(super) fn panel(&self, sheet: Sheet) -> Option<&Panel> {
        self.panels.get(&sheet).map(|aside| &aside.panel)
    }

    /// The panel the deck lists as open, when it is laid out.
    pub(crate) fn open_panel(&self, state: &State) -> Option<&Panel> {
        (state.deck.panel()).and_then(|open| self.panel(open.sheet))
    }
}

/// The line where each topic of the help starts: its heading, the one
/// line of text that is the heading and nothing else (the rows of
/// commands begin with their keys).
fn topics(lines: &[Line]) -> Vec<(Topic, usize)> {
    let at = |heading: &str| {
        lines
            .iter()
            .position(|line| text(&line.spans).trim() == heading)
    };
    let found = help::TOPICS
        .iter()
        .map(|&(topic, heading)| (topic, at(heading)));
    // The first heading has only the blank row that opens the help above
    // it: the help opens on that row, as it opens at its top.
    found
        .map(|(topic, line)| {
            (
                topic,
                line.map_or(0, |line| line.saturating_sub(usize::from(line == 1))),
            )
        })
        .collect()
}

/// What the status line names for `content`, which `view` shows: a lone
/// document by its source, with no files, and each of several files by
/// its source.
pub(super) fn named<'s>(
    session: &'s Session,
    view: ViewId,
    content: Content,
) -> (&'s str, Vec<&'s Source>) {
    let sources = session.sources_of(view);
    match content {
        Content::Document(_) => (sources[0].name(), Vec::new()),
        Content::Files(_) => ("", sources),
    }
}

/// The names of the views on the deck, from the base up, which the status
/// line tells as a path of bare file names; none while the deck holds the
/// base alone. The base is named by the file the link was followed in.
pub(super) fn path<'s>(session: &'s Session, state: &State) -> Vec<&'s str> {
    let base = session.base().id();
    let views = state.deck.sheets().filter_map(|sheet| match sheet {
        Sheet::Base => Some(base),
        Sheet::View(view) => Some(view),
        Sheet::Help => None,
    });
    let source = |view| {
        let sources = session.sources_of(view);
        let file = if view == base {
            state.base_file()
        } else {
            None
        };
        sources.get(file.unwrap_or(0)).or(sources.first()).copied()
    };
    let bare = |source: &'s Source| {
        let name = source.name();
        Path::new(name)
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .unwrap_or(name)
    };
    let names: Vec<&str> = views.filter_map(source).map(bare).collect();
    match names.len() {
        0 | 1 => Vec::new(),
        _ => names,
    }
}

/// What a view shows: the content lent at the start, or a document the
/// loop read, as a reload or an open.
pub(super) enum Shows<'a> {
    Lent(Content<'a>),
    Read(Document),
}

impl Shows<'_> {
    fn content(&self) -> Content<'_> {
        match self {
            Shows::Lent(content) => *content,
            Shows::Read(document) => Content::Document(document),
        }
    }
}

/// The document sheets the loop keeps besides their layouts: what each
/// shows and where its view was.
pub(crate) struct Views<'a> {
    shows: HashMap<Sheet, Shows<'a>>,
    /// What the columns of the long tables of each document asked for over
    /// all their rows, when `r` or `:w` measured them: kept through an
    /// automatic reload, which does not measure them again.
    tables: HashMap<Sheet, Tables>,
    places: HashMap<Sheet, View>,
    /// The commands that stop the animations of a view that was covered,
    /// sent once the next layout has a writer.
    stops: Vec<Command>,
}

impl<'a> Views<'a> {
    /// The views at the start: the base shows `content`, and keeps
    /// `tables`, what was measured of its long tables for the layout made
    /// before the pager.
    pub(crate) fn starting_with(content: Content<'a>, tables: Tables) -> Self {
        Views {
            shows: HashMap::from([(Sheet::Base, Shows::Lent(content))]),
            tables: HashMap::from([(Sheet::Base, tables)]),
            places: HashMap::new(),
            stops: Vec::new(),
        }
    }

    /// What the document of `sheet` shows.
    pub(crate) fn content(&self, sheet: Sheet) -> Content<'_> {
        self.shows[&sheet].content()
    }

    /// What the document of `sheet` shows, with `inputs` carrying what its
    /// long tables were measured to ask for, for the layout of its round. A
    /// long CSV that nothing is kept for, as at its first round, takes what
    /// its parse found of all its rows, and keeps it.
    pub(crate) fn lend_tables(&mut self, sheet: Sheet, inputs: &mut Inputs) -> Content<'_> {
        let content = self.shows[&sheet].content();
        let kept = self.tables.entry(sheet).or_default();
        driver::scanned(content, inputs, kept);
        inputs.tables = Some(kept.clone());
        content
    }

    /// Measures the long tables of the document of `sheet` over all their
    /// rows, with `inputs`, and keeps what they ask for.
    pub(crate) fn fit(&mut self, sheet: Sheet, inputs: &Inputs) {
        let fitted = driver::fitted(self.content(sheet), inputs);
        self.tables.insert(sheet, fitted);
    }

    /// The document of `sheet` was read again, or read for a view that
    /// opens: it shows `document` now. Whether it is the document it showed
    /// grown at its end, and the same before it, byte for byte
    /// ([`compare::grown`]).
    pub(crate) fn read(&mut self, sheet: Sheet, document: Document) -> bool {
        let grown = match self.shows.get(&sheet).map(Shows::content) {
            Some(Content::Document(old)) => compare::grown(old, &document),
            _ => false,
        };
        self.shows.insert(sheet, Shows::Read(document));
        grown
    }

    /// Where the view of `sheet` was when its round ended, taken; `None`
    /// for a sheet that has not had a round.
    pub(crate) fn place_of(&mut self, sheet: Sheet) -> Option<View> {
        self.places.remove(&sheet)
    }

    /// The view of `sheet` was at `view` when its round ended.
    pub(crate) fn left_at(&mut self, sheet: Sheet, view: View) {
        self.places.insert(sheet, view);
    }

    /// The commands that stop the animations of the view that was covered,
    /// once, as the next round sends them.
    pub(crate) fn take_stops(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.stops)
    }

    /// Lets go of what is held of the sheets that are not `listed`.
    fn retain(&mut self, listed: &[Sheet]) {
        self.shows.retain(|sheet, _| listed.contains(sheet));
        self.places.retain(|sheet, _| listed.contains(sheet));
        self.tables.retain(|sheet, _| listed.contains(sheet));
    }
}

impl<'a, 'r, 'l, T: Terminal> Driver<'a, 'r, 'l, T> {
    /// The loop at the start: `content` laid out for `inputs` as they are
    /// now, or `laid_out` when it is, shown on `terminal` as `options` say.
    /// `session` must have a source for each file of `content`, or one at
    /// least for a document.
    pub(super) fn new(
        content: Content<'a>,
        laid_out: Option<Laid>,
        session: Session,
        inputs: &'a mut Inputs,
        options: Options<'r>,
        loads: &'l mut Loads,
        terminal: &'a mut T,
    ) -> Self {
        let base = session.base().id();
        let scrolls = inputs.caps.scroll;
        session.assert_fits(base, content);
        let Options {
            width,
            pager,
            files,
            warnings,
            reading,
            planner,
            image_memory,
            sending,
            settings,
            place,
        } = options;
        assert!(
            session.reread(base).is_none() || files.is_some(),
            "a session with a file to read comes with a way to read it"
        );
        let reads = session.reread(base).is_some();
        let setup = (reading.as_ref(), warnings, reads);
        let state = ready::state_for(&pager, inputs, setup, terminal.now());
        let size = terminal.size();
        let mut encoder = Encoder::with(sending, &inputs.caps);
        encoder.set_budget(Some(image_memory));
        Driver {
            views: Views::starting_with(content, inputs.tables.clone().unwrap_or_default()),
            layouts: Layouts::starting(laid_out, &inputs.caps),
            state,
            size,
            // The cells the window told last; only a change in them replaces
            // the cell size detection found.
            window_cell: size.and_then(|size| size.cell_pixels()),
            width,
            bar: 0,
            session,
            tools: Tools {
                // The reading mode that `M` turns to, on or off.
                other: reading.filter(|_| inputs.reading.is_none()),
                inputs,
                source: Origin {
                    files,
                    loads,
                    started: terminal.now(),
                    watcher: Watcher::default(),
                    arrived: Vec::new(),
                    window: None,
                    planner,
                    settings,
                    place,
                    hidden: false,
                    planned: Vec::new(),
                    planned_for: None,
                },
                // What the terminal holds of the images, kept from one layout
                // to the next, within the budget.
                encoder,
                presenter: Presenter::scrolling(scrolls),
                terminal,
            },
        }
    }

    /// What a round starts with: the images that came go in, the window's
    /// size is taken in and the images of the document on top are planned.
    /// Gives the sheet on top, its view, and the capabilities the layout
    /// is made for.
    pub(super) fn begin(&mut self) -> (Sheet, ViewId, Capabilities) {
        // Nothing uses the images yet, so the ones that came go in now.
        for Arrived { key, image, .. } in self.tools.source.arrived.drain(..) {
            self.tools.inputs.images.came(key, image);
        }
        let (sheet, view) = self.top();
        let content = self.views.content(sheet);
        let (size, width) = (self.size, self.width);
        let caps = (&mut self.tools.inputs.caps, &mut self.window_cell);
        self.bar = ready::window_fitted(
            (&mut self.state, &self.session),
            content,
            (size, width),
            caps,
        );
        self.plan(sheet, view);
        (sheet, view, self.tools.inputs.caps.clone())
    }

    /// The sheet of the document on top, and its view.
    pub(super) fn top(&self) -> (Sheet, ViewId) {
        ready::top(&self.state, &self.session)
    }

    /// Plans the images the document on top shows, when the mode or the
    /// cells are not those it was planned for, or another view was
    /// planned last, and gives those that start loading something to
    /// stand in for them.
    pub(super) fn plan(&mut self, sheet: Sheet, view: ViewId) {
        let inputs = &mut *self.tools.inputs;
        let source = &mut self.tools.source;
        let now = (view, inputs.reading.is_some(), cell_size(&inputs.caps));
        if source.planned_for != Some(now) {
            let shown = self.session.view(view).expect("the view on top is open");
            let sources = self.session.sources_of(view);
            let planned = Planned {
                content: self.views.content(sheet),
                first: shown.document(0),
                paths: sources.iter().map(|source| source.path()).collect(),
            };
            source.plan(planned, view, inputs);
        }
        let keys = source.planned.iter().map(|job| &job.key);
        for key in loading::starting(keys, &inputs.images) {
            inputs.images.wait(key, Placeholder::Unsized);
            self.layouts.drop_layout(sheet);
        }
    }

    /// Does the turn a layout ended with, between layouts: opens the file a
    /// link names over the view on top, or goes back to a view below, and
    /// tells the state how it went.
    pub(super) fn turn(&mut self, turn: Option<Turn>) {
        match turn {
            None => {}
            Some(Turn::Open(opening)) => {
                let result = self.open_view(&opening.path, Input::Markdown);
                self.state.opened(*opening, result);
            }
            Some(Turn::Back(back)) => {
                let ahead = self.ahead_of(back.left);
                self.back_to_view(back.view);
                self.state.went_back(ahead);
                self.state.returned(back.place);
            }
        }
    }

    /// The files of the views that going back closes, with where each was
    /// left, for going forward, the one that leaves first first. Taken
    /// before the views are closed; a view with no path has nothing to
    /// open again.
    fn ahead_of(&self, left: Vec<Left>) -> Vec<Ahead> {
        let path = |view| {
            let sources = self.session.sources_of(view);
            sources.first()?.path().map(Path::to_path_buf)
        };
        (left.into_iter())
            .filter_map(|Left { view, place }| {
                Some(Ahead {
                    path: path(view)?,
                    place,
                })
            })
            .collect()
    }

    /// Opens the file at `path`, read as `input`, as a view of its own over
    /// the document on top: its name is the path as given. The view is
    /// pushed once the document is read; when it cannot be, the session
    /// has no trace of it and the reason is given.
    pub(super) fn open_view(&mut self, path: &Path, input: Input) -> Result<ViewId, String> {
        let file = SourceFile {
            path: path.to_path_buf(),
            input,
            look: None,
        };
        let view = self.session.open(path.display().to_string(), file);
        let document = (self.session.view(view)).expect("the view was just opened");
        let document = document.document(0);
        let files = self.tools.source.files.as_deref_mut();
        let Some(files) = files else {
            self.session.close(view);
            return Err("cannot be opened here".to_owned());
        };
        let inputs = &mut *self.tools.inputs;
        let loads = &mut *self.tools.source.loads;
        let (look, reloaded) = files.open(
            path,
            input,
            document,
            &mut inputs.images,
            loads,
            &inputs.caps,
        );
        let (document, warnings) = match reloaded {
            Reloaded::Document(document) => (document, Vec::new()),
            Reloaded::Warned(document, warnings) => (document, warnings),
            Reloaded::Failed(why) => {
                self.session.close(view);
                return Err(why);
            }
        };
        let sources = self.session.sources_of(view);
        if let Some(source) = sources.first() {
            let id = source.id();
            self.session.looked(id, look);
        }
        self.views.read(Sheet::View(view), document);
        let now = self.tools.terminal.now();
        let stops = self.state.push_view(view, warnings, now);
        self.views.stops.extend(stops);
        Ok(view)
    }

    /// Goes back to `view`, which is on the deck, closing the views over
    /// it: what is held of their layouts, images and files goes, and the
    /// next round lets go of what they showed.
    pub(super) fn back_to_view(&mut self, view: ViewId) {
        for gone in self.state.back_to(view) {
            let Some(shown) = self.session.view(gone) else {
                continue;
            };
            let number = shown.document(0);
            self.layouts.drop_layout(Sheet::View(gone));
            self.tools.inputs.images.forget(number);
            if let Some(files) = self.tools.source.files.as_deref_mut() {
                files.forget(number);
            }
            self.session.close(gone);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;
    use crate::typeset::reading::Fonts;
    use crate::typeset::reading::engine::Reading;
    use crate::typeset::reading::page::Wide;
    use crate::typeset::size::TextSize;
    use crate::typeset::style::Span;

    fn kitty(width: u16) -> Inputs {
        Inputs::new(Capabilities {
            cell_pixels: Some((10, 20)),
            ..Capabilities::kitty(width)
        })
    }

    fn views() -> Views<'static> {
        Views::starting_with(Content::Files(&[]), Tables::default())
    }

    fn help_lines(layouts: &Layouts) -> &[Line] {
        let panel = layouts.panel(Sheet::Help);
        &panel.expect("the help is laid out").lines
    }

    #[test]
    fn going_on_says_which_lines_it_laid_and_none_when_there_is_nothing_to_do() {
        let code: String = (0..2000).map(|n| format!("let x{n} = {n};\n")).collect();
        let document = Document::new(vec![crate::typeset::model::Block::CodeBlock {
            language: Some("rust".to_owned()),
            code: code.into(),
            whole_file: true,
        }]);
        let (content, inputs) = (Content::Document(&document), kitty(60));
        let mut laid = driver::laid_measured(content, 0, &inputs);
        let now = std::time::Instant::now;
        let (top, rows) = (1000, 20);
        let laid_now = went_on(&mut laid, false, (content, &inputs), (top, rows), &now);
        let first = laid_now
            .first()
            .expect("the stretches near the view are laid out");
        let last = laid_now.last().unwrap();
        assert!(first.start <= top && top + rows <= last.end, "{laid_now:?}");
        assert!(last.end <= laid.len(), "{laid_now:?}");
        let again = went_on(&mut laid, false, (content, &inputs), (top, rows), &now);
        assert!(again.is_empty(), "{again:?}");
    }

    #[test]
    fn going_on_after_a_jump_says_the_lines_laid_and_not_those_let_go() {
        let code: String = (0..20_000).map(|n| format!("let x{n} = {n};\n")).collect();
        let document = Document::new(vec![crate::typeset::model::Block::CodeBlock {
            language: Some("rust".to_owned()),
            code: code.into(),
            whole_file: true,
        }]);
        let (content, inputs) = (Content::Document(&document), kitty(60));
        let mut laid = driver::laid_measured(content, 0, &inputs);
        let now = std::time::Instant::now;
        went_on(&mut laid, false, (content, &inputs), (5000, 20), &now);
        // The jump lets go of the stretch at 5000 and lays out the last.
        let jumped = went_on(&mut laid, false, (content, &inputs), (19_900, 20), &now);
        let said: usize = jumped.iter().map(|lines| lines.len()).sum();
        let (first, last) = (jumped.first().unwrap(), jumped.last().unwrap());
        assert!(said * 4 < last.end - first.start, "{jumped:?}");
        // No range is the stretch at 5000 that was let go, or the lines between.
        assert!(jumped.iter().all(|lines| lines.len() < 1000), "{jumped:?}");
    }

    #[test]
    fn each_view_has_its_own_place_which_is_taken_once() {
        let mut views = Views::starting_with(Content::Files(&[]), Tables::default());
        let at = |top| View::at(vec![1; 20], 5, top);
        let other = Sheet::View(crate::session::sources::ViewId::BASE);
        views.left_at(Sheet::Base, at(3));
        views.left_at(other, at(7));
        assert_eq!(views.place_of(Sheet::Base).map(|view| view.top()), Some(3));
        assert!(views.place_of(Sheet::Base).is_none(), "taken once");
        assert_eq!(views.place_of(other).map(|view| view.top()), Some(7));
    }

    #[test]
    fn making_the_layouts_ready_lets_go_of_the_views_off_the_deck() {
        let mut views = views();
        let at = |top| View::at(vec![1; 20], 5, top);
        let gone = Sheet::View(crate::session::sources::ViewId::BASE);
        views.read(gone, crate::typeset::parse::parse("a\n"));
        views.left_at(gone, at(7));
        views.left_at(Sheet::Base, at(3));
        let mut layouts = Layouts::default();
        layouts.ready([Sheet::Base].into_iter(), &mut views, &kitty(80));
        assert!(!views.shows.contains_key(&gone));
        assert!(views.place_of(gone).is_none());
        assert!(views.shows.contains_key(&Sheet::Base));
        assert_eq!(views.place_of(Sheet::Base).map(|view| view.top()), Some(3));
    }

    #[test]
    fn the_help_is_laid_out_as_plain_text_in_any_terminal() {
        // A terminal with text sizing, pictures and reading mode.
        let mut inputs = kitty(100);
        inputs.caps.text_sizing = true;
        inputs.reading = Some(Reading {
            pictures: Default::default(),
            glyphs: Default::default(),
            fonts: Rc::new(Fonts::fixture()),
            wide: Wide::Scroll,
            snap: false,
            zoom: 100,
        });
        let mut layouts = Layouts::default();
        layouts.ready(
            [Sheet::Base, Sheet::Help].into_iter(),
            &mut views(),
            &inputs,
        );
        let lines = help_lines(&layouts);
        assert!(!lines.is_empty());
        for line in lines {
            let spans = [&line.lead[..], &line.spans[..], &line.trail[..]].concat();
            assert!(
                crate::typeset::wrap::width(&spans) <= help::fit(),
                "{line:?}"
            );
            assert!(line.image.is_none(), "{line:?}");
            assert!(spans.iter().all(|span| span.embed.is_none()), "{line:?}");
            let normal = |span: &Span| span.style.size == TextSize::NORMAL;
            assert!(spans.iter().all(normal), "{line:?}");
        }
        assert!(
            lines
                .iter()
                .any(|line| text(&line.spans).contains("Moving"))
        );
    }

    #[test]
    fn each_topic_starts_at_its_heading() {
        let mut layouts = Layouts::default();
        layouts.ready([Sheet::Help].into_iter(), &mut views(), &kitty(80));
        let panel = layouts.panel(Sheet::Help).unwrap();
        let mut at = 0;
        for (topic, heading) in help::TOPICS {
            let line = panel.line_of(topic);
            // The first topic starts on the blank row above its heading.
            let heading_line = line + usize::from(topic == Topic::Moving);
            assert_eq!(text(&panel.lines[heading_line].spans).trim(), heading);
            assert!(line >= at, "{heading}: the topics come in order");
            at = line;
        }
        assert_eq!(panel.line_of(Topic::Moving), 0);
    }

    #[test]
    fn the_panel_is_as_wide_as_the_window_allows() {
        let mut layouts = Layouts::default();
        layouts.ready([Sheet::Help].into_iter(), &mut views(), &kitty(30));
        for line in help_lines(&layouts) {
            assert!(crate::typeset::wrap::width(&line.spans) <= 25, "{line:?}");
        }
        assert_eq!(layouts.panel(Sheet::Help).unwrap().width, 25);
    }

    #[test]
    fn a_width_given_apart_from_the_window_does_not_narrow_the_help() {
        // `--width 40` in a 120-column window: the panel is as wide as the
        // help fits, not as wide as the text column.
        let mut inputs = kitty(40);
        inputs.caps.window_width = 120;
        let mut layouts = Layouts::default();
        layouts.ready([Sheet::Help].into_iter(), &mut views(), &inputs);
        assert_eq!(layouts.panel(Sheet::Help).unwrap().width, help::fit());
    }

    #[test]
    fn a_sheet_the_deck_no_longer_lists_is_dropped() {
        let inputs = kitty(80);
        let mut layouts = Layouts::default();
        layouts.ready(
            [Sheet::Base, Sheet::Help].into_iter(),
            &mut views(),
            &inputs,
        );
        assert!(layouts.panel(Sheet::Help).is_some());
        layouts.ready([Sheet::Base].into_iter(), &mut views(), &inputs);
        assert!(layouts.panel(Sheet::Help).is_none());
    }

    #[test]
    fn the_document_s_layout_stays_when_the_panels_go() {
        let inputs = kitty(80);
        let mut layouts = Layouts::starting(Some(Laid::default()), &inputs.caps);
        layouts.ready(
            [Sheet::Base, Sheet::Help].into_iter(),
            &mut views(),
            &inputs,
        );
        layouts.drop_stale(false);
        assert!(layouts.panel(Sheet::Help).is_none());
        assert!(layouts.kept.contains_key(&Sheet::Base));
        layouts.ready([Sheet::Base].into_iter(), &mut views(), &inputs);
        assert!(layouts.kept.contains_key(&Sheet::Base));
    }

    /// [`kitty`] behind tmux, in a pane at `row` of the client's screen.
    fn placed(row: u16) -> Inputs {
        use crate::typeset::caps::{Carrier, PanePlace};
        let mut inputs = kitty(80);
        inputs.caps.carrier = Carrier {
            place: Some(PanePlace { row, column: 1 }),
            ..Carrier::tmux()
        };
        inputs
    }

    #[test]
    fn a_pane_that_moved_keeps_its_layouts() {
        // No layout reads where the pane is, which the pager asks again
        // whenever the pane may have moved.
        let (before, after) = (placed(1), placed(5));
        let mut layouts = Layouts::starting(Some(Laid::default()), &before.caps);
        layouts.ready(
            [Sheet::Base, Sheet::Help].into_iter(),
            &mut views(),
            &before,
        );
        layouts.ready([Sheet::Base, Sheet::Help].into_iter(), &mut views(), &after);
        let aside = &layouts.panels[&Sheet::Help];
        assert_eq!(aside.caps.carrier.place, before.caps.carrier.place);
        let kept = &layouts.kept[&Sheet::Base];
        assert!(lays_out_alike(&kept.caps, &after.caps));
        // Anything else in the carrier is a change, and so is a place that
        // comes or goes, which decides whether sixel is drawn.
        let mut unwrapped = after.caps.clone();
        unwrapped.carrier.wraps_graphics = false;
        assert!(!lays_out_alike(&kept.caps, &unwrapped));
        let mut unplaced = after.caps.clone();
        unplaced.carrier.place = None;
        assert!(!lays_out_alike(&kept.caps, &unplaced));
    }

    #[test]
    fn the_document_laid_out_before_the_pane_moved_is_the_one_shown_after() {
        let (before, after) = (placed(1), placed(5));
        let (one, two) = (
            crate::typeset::parse::parse("One.\n"),
            crate::typeset::parse::parse("Two.\n\nThree.\n"),
        );
        let laid = driver::laid_measured(Content::Document(&one), 0, &before);
        let mut layouts = Layouts::starting(Some(laid), &before.caps);
        // Kept, the layout is taken whatever the content says now: the
        // lines of the first document come back.
        let shown = layouts.laid(Sheet::Base, Content::Document(&two), 0, &after, (10, &None));
        assert_eq!(shown.len(), 1);
    }

    #[test]
    fn a_change_of_caps_lays_the_help_out_anew() {
        let mut layouts = Layouts::default();
        layouts.ready([Sheet::Help].into_iter(), &mut views(), &kitty(80));
        let wide = help_lines(&layouts)[0].spans.clone();
        // The same caps keep the layout; another width makes a new one.
        layouts.ready([Sheet::Help].into_iter(), &mut views(), &kitty(80));
        assert_eq!(help_lines(&layouts)[0].spans, wide);
        layouts.ready([Sheet::Help].into_iter(), &mut views(), &kitty(20));
        let rows = |lines: &[Line]| {
            let width = |line: &Line| crate::typeset::wrap::width(&line.spans);
            lines.iter().map(width).max().unwrap_or(0)
        };
        assert!(rows(help_lines(&layouts)) <= 16);
    }
}

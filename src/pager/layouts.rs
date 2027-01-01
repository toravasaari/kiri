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

mod again;
pub(crate) mod replace;

use std::collections::{HashMap, HashSet};
use std::path::Path;

use again::Again;

use super::copies::Copied;
use super::extend::{self, near};
use super::{Driver, Options, Origin, Planned, Terminal, Tools, cell_size, loading, ready};
use crate::images::{Arrived, ImageKey, Loaded, Loads, Placeholder};
use crate::load::watch::{Reloaded, Watcher};
use crate::present::encoder::{Command, Encoder};
use crate::present::presenter::Presenter;
use crate::session::deck::Sheet;
use crate::session::eviction::{self, Gone, Note};
use crate::session::follow::Turn;
use crate::session::panels::{self, Panel};
use crate::session::sources::{Session, Source, SourceFile, ViewId};
use crate::session::state::{REST, State, Waiting};
use crate::session::step::Lines;
use crate::session::view::{Anchor, View};
use crate::typeset::caps::Capabilities;
use crate::typeset::compare;
use crate::typeset::driver::{self, Content};
use crate::typeset::input::Input;
use crate::typeset::inputs::{Inputs, NearPages};
use crate::typeset::laid::Laid;
use crate::typeset::model::{Document, File};
use crate::typeset::stretch::Tables;
use crate::typeset::style::Line;

/// A layout that is still good: the caps it is for and what it is laid
/// out as, whose map, once it was shown, stays good with the lines.
struct Kept {
    caps: Capabilities,
    laid: Laid,
    keeps: Keeps,
    /// The pages of a PDF it has as their rows, which the lines it goes on
    /// with are laid out by as well.
    near: Option<NearPages>,
}

/// What a kept layout is for at the next round.
enum Keeps {
    /// The same lines.
    Same,
    /// The document, which a reload of follow mode found grown at its end:
    /// the layout goes on into it when what its long tables were measured
    /// to ask for, kept here as it was when it was made, still is.
    Grown(Option<Tables>),
    /// The files of a stream that did not change, nor their pictures, the
    /// others being laid out again in place.
    Files(Again),
}

/// How a round ended, for what its layout becomes: whether the next round
/// has the same lines, new ones, or new ones for some files alone, whether a
/// reload of follow mode found the document grown at its end, and whether a
/// setting that every view is laid out by changed.
#[derive(Default)]
pub(crate) struct RoundEnd {
    pub lines: Lines,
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
    /// The bytes of the copies held when the layout of each sheet was last
    /// made new ([`eviction::drops_layout`]).
    fresh: HashMap<Sheet, u64>,
    /// The sheet whose layout was just made new and is not weighed yet.
    unweighed: Option<Sheet>,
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
            layouts.keep(Sheet::Base, (caps.clone(), None), laid);
        }
        layouts
    }

    /// The lines of the document of `sheet`, whose images' keys carry the
    /// numbers from `first`, for a window with `rows` for them: the layout
    /// kept when it is still good, with its map if it has one, and
    /// otherwise a new one of `content`. The view was at `place`, and at
    /// `anchor` when a new layout is to put it there: the layout is laid out
    /// as far as the first frame needs, and no further if it goes on while
    /// it is shown.
    pub(super) fn laid(
        &mut self,
        sheet: Sheet,
        content: Content,
        first: usize,
        inputs: &Inputs,
        (rows, place, anchor): (usize, &Option<View>, Option<&Anchor>),
    ) -> Laid {
        let top = place.as_ref().map_or(0, View::top);
        let kept = self.kept.remove(&sheet);
        let kept = kept.filter(|kept| lays_out_alike(&kept.caps, &inputs.caps));
        // Where a layout that is new, or has new lines, is to put the view,
        // which one that goes on with its lines has in them.
        let mut anchor = anchor;
        let kept = match kept {
            Some(mut kept) => match std::mem::replace(&mut kept.keeps, Keeps::Same) {
                Keeps::Same => {
                    anchor = None;
                    Some(kept.laid)
                }
                Keeps::Files(again) => {
                    let shown = (content, first);
                    again::laid_again(kept, &again, shown, inputs, (rows, anchor))
                }
                // A document that grew at its end is laid out on from the
                // last stretch it had, with the inputs it was made with.
                Keeps::Grown(tables) => {
                    let mut laid = kept.laid;
                    let grew = tables == inputs.tables && laid.grow(content, inputs);
                    anchor = anchor.filter(|_| !grew);
                    grew.then_some(laid)
                }
            },
            None => None,
        };
        if kept.is_none() {
            self.unweighed = Some(sheet);
        }
        let mut laid = kept.unwrap_or_else(|| driver::begun_measured(content, first, inputs));
        let top = extend::first_frame(&mut laid, (content, inputs), (top, rows), anchor);
        // The stretches of a large block near the view get their lines;
        // the others are only measured.
        laid.show(content, inputs, near(top, rows));
        // A line taller than the window is drawn at normal size.
        let all = 0..laid.len();
        ready::to_window(&mut laid, all, &inputs.caps, rows);
        laid
    }

    /// The terminal holds the images of the new `laid` of `sheet`, and no
    /// more those of the lines that went: the images the new lines do not place
    /// go with their first frame, and those of the views under this one stay as
    /// they are. The copies held then are noted for a layout made new.
    pub(super) fn hold_new<T>(
        &mut self,
        sheet: Sheet,
        laid: &Laid,
        tools: &mut Tools<'_, '_, '_, T>,
    ) {
        let below = self.below(sheet);
        (tools.encoder).keep_views(laid.lines(), &below, &tools.inputs.caps);
        if self.unweighed.take() == Some(sheet) {
            let held = eviction::in_use_bytes(&tools.source.copied.weigh());
            self.fresh.insert(sheet, held);
        }
    }

    /// Keeps the layout of the document of `sheet`, with its map, for the
    /// next round.
    pub(super) fn keep(
        &mut self,
        sheet: Sheet,
        (caps, near): (Capabilities, Option<NearPages>),
        laid: Laid,
    ) {
        let keeps = Keeps::Same;
        self.kept.insert(
            sheet,
            Kept {
                caps,
                laid,
                keeps,
                near,
            },
        );
    }

    /// The pages of a PDF that the layout kept for `sheet` has as their
    /// rows, when it is the one the next round goes on with: its lines are
    /// laid out by them as long as it goes on.
    pub(super) fn near_kept(&self, sheet: Sheet, caps: &Capabilities) -> Option<Option<NearPages>> {
        let kept = self.kept.get(&sheet)?;
        let same = matches!(kept.keeps, Keeps::Same) && lays_out_alike(&kept.caps, caps);
        same.then(|| kept.near.clone())
    }

    /// What the layout of the document of `sheet`, made for `caps` with
    /// `inputs`, becomes when its round ends as `end` says: kept for the
    /// next round when that has the same lines; kept to be laid out on into
    /// the document when a reload of follow mode found it grown at its end,
    /// if the next round's inputs are those; kept to have the files laid out
    /// again whose pictures changed, when nothing else did; let go otherwise.
    /// Unless the
    /// lines are the same, the panels are let go, and when a setting of
    /// every view changed the layouts of the other views too
    /// ([`Layouts::drop_stale`]).
    pub(super) fn end_round(
        &mut self,
        sheet: Sheet,
        (caps, laid): (Capabilities, Laid),
        end: RoundEnd,
        inputs: &Inputs,
    ) {
        let RoundEnd {
            lines,
            grown,
            modes,
        } = end;
        #[cfg(test)]
        driver::lines_noted(laid.len());
        let near = inputs.near_pages.clone();
        if lines == Lines::Same {
            return self.keep(sheet, (caps, near), laid);
        }
        let keeps = match lines {
            _ if grown => Some(Keeps::Grown(inputs.tables.clone())),
            Lines::Pictures => Some(Keeps::Files(Again::of(inputs))),
            _ => None,
        };
        if let Some(keeps) = keeps {
            self.kept.insert(
                sheet,
                Kept {
                    caps,
                    laid,
                    keeps,
                    near,
                },
            );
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
    pub(super) fn ready(
        &mut self,
        sheets: impl Iterator<Item = Sheet>,
        views: &mut Views,
        inputs: &Inputs,
    ) {
        let listed: Vec<Sheet> = sheets.collect();
        views.retain(&listed);
        self.kept.retain(|sheet, _| listed.contains(sheet));
        self.panels.retain(|sheet, _| listed.contains(sheet));
        self.fresh.retain(|sheet, _| listed.contains(sheet));
        for sheet in listed {
            if (self.panels.get(&sheet))
                .is_some_and(|aside| lays_out_alike(&aside.caps, &inputs.caps))
            {
                continue;
            }
            let kind = match sheet {
                Sheet::Base | Sheet::View(_) => continue,
                Sheet::Panel(kind) => kind,
            };
            let panel = panels::lines(kind, inputs.caps.window_width, &inputs.theme, &inputs.caps);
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
    let views = state.deck.views(base);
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

/// What a view shows: the content lent at the start, a document the loop
/// read, as a reload or an open, or the stream lent at the start with other
/// documents for some of its files.
pub(super) enum Shows<'a> {
    Lent(Content<'a>),
    Read(Document),
    Files(Vec<File>),
}

impl Shows<'_> {
    fn content(&self) -> Content<'_> {
        match self {
            Shows::Lent(content) => *content,
            Shows::Read(document) => Content::Document(document),
            Shows::Files(files) => Content::Files(files),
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
    /// What each view noted of its pictures when its last round on top
    /// ended, which the pictures let go of at the start of a round are
    /// chosen by: of its own, so that `place_of` taking the place leaves it.
    notes: HashMap<Sheet, Note>,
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
            notes: HashMap::new(),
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
    pub(super) fn lend_tables(&mut self, sheet: Sheet, inputs: &mut Inputs) -> Content<'_> {
        let content = self.shows[&sheet].content();
        let kept = self.tables.entry(sheet).or_default();
        driver::scanned(content, inputs, kept);
        inputs.tables = Some(kept.clone());
        content
    }

    /// Measures the long tables of the document of `sheet` over all their
    /// rows, with `inputs`, and keeps what they ask for.
    pub(super) fn fit(&mut self, sheet: Sheet, inputs: &Inputs) {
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
    pub(super) fn left_at(&mut self, sheet: Sheet, view: View) {
        self.places.insert(sheet, view);
    }

    /// The view of `sheet` noted `note` of its pictures when its round
    /// ended, in place of what it noted before.
    pub(super) fn noted(&mut self, sheet: Sheet, note: Note) {
        self.notes.insert(sheet, note);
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
        self.notes.retain(|sheet, _| listed.contains(sheet));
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
            image_budget,
            sending,
            wraps_copy,
            settings,
            place,
            missing_fonts,
            editor,
        } = options;
        assert!(
            session.reread(base).is_none() || files.is_some(),
            "a session with a file to read comes with a way to read it"
        );
        let reads = session.reread(base).is_some();
        let copied = Copied::of(inputs.reading.as_ref().or(reading.as_ref()));
        let setup = (reading.as_ref(), warnings, reads);
        let mut state = ready::state_for(&pager, inputs, setup, terminal.now());
        state.editor = editor;
        let size = terminal.size();
        let mut encoder = Encoder::with(sending, &inputs.caps);
        encoder.set_budget(Some(image_memory));
        encoder.size_still_share(image_budget as u64);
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
                    replaced: Vec::new(),
                    window: None,
                    told: None,
                    planner,
                    settings,
                    place,
                    missing_fonts,
                    hidden: false,
                    wraps_copy,
                    planned: Vec::new(),
                    planned_for: None,
                    planned_room: None,
                    copied,
                    budget: image_budget as u64,
                    prepared: 0,
                    return_screen: Vec::new(),
                    seen: Default::default(),
                    lets_go: false,
                },
                // What the terminal holds of the images, kept from one layout
                // to the next, within the budget.
                encoder,
                presenter: Presenter::scrolling(scrolls),
                terminal,
            },
        }
    }

    /// What a round starts with: the files of the stream that are replaced get
    /// their documents, the images that came go in, the window's size is taken
    /// in and the images of the document on top are planned. Gives the sheet on
    /// top, its view, the capabilities the layout is made for, and whether the
    /// run shows a PDF.
    pub(super) fn begin(&mut self) -> (Sheet, ViewId, Capabilities, bool) {
        let replaced = std::mem::take(&mut self.tools.source.replaced);
        if !replaced.is_empty() {
            let top = self.state.deck.document_sheet();
            let kept = (&mut self.layouts, &mut self.views, &mut self.session);
            replace::take_in(replaced, top, kept);
            // The new documents have images of their own.
            self.tools.source.planned_for = None;
        }
        // Nothing uses the images yet, so the ones that came go in now.
        let arrived = self.tools.source.arrived.iter();
        self.layouts.pictures_changed(arrived.map(|came| &came.key));
        let mut pages = Vec::new();
        for Arrived { key, image, .. } in self.tools.source.arrived.drain(..) {
            if matches!(key, ImageKey::Page { .. }) && image.is_ok() {
                pages.push(key.clone());
            }
            Loaded::record(&mut self.tools.inputs.images, key, image, true);
        }
        if !pages.is_empty() {
            self.tell_missing_fonts();
        }
        // A page at its new width lets go of the pictures of its other
        // widths, which nothing plans. Those of pages that have not come at it
        // go when the budget is over, before any other ([`eviction`]).
        let planned = self.tools.source.planned.iter().map(|job| &job.key);
        loading::drop_old_widths(&mut self.tools.inputs.images, &pages, planned);
        let reading = self.tools.inputs.reading.is_some();
        self.tools.source.copied.begin_round(reading);
        self.evict();
        let (sheet, view) = self.top();
        let content = self.views.content(sheet);
        let (size, width) = (self.size, self.width);
        if let Some(cell) = self.tools.source.told.take() {
            // tmux knows the cells better than the window, whose pixels may
            // be a guess.
            self.window_cell = size.and_then(|size| size.cell_pixels());
            self.tools.inputs.caps.cell_pixels = Some(cell);
        }
        let caps = (&mut self.tools.inputs.caps, &mut self.window_cell);
        self.bar = ready::window_fitted(
            (&mut self.state, &self.session),
            content,
            (size, width),
            caps,
        );
        // The window is fitted, so the pages have their new size, and nothing
        // has read the kept place yet.
        let first = (self.session.view(view)).map(|shown| shown.document(0));
        let doc = self.state.document_mut();
        doc.scale_place(content, self.tools.inputs, first.unwrap_or(0));
        self.plan(sheet, view);
        let pdf = self.session.shows_pdf(self.views.content(Sheet::Base));
        (sheet, view, self.tools.inputs.caps.clone(), pdf)
    }

    /// Tells the PDF's document, the base whatever view is on top of it, each
    /// region whose text is left out of its pages and that it does not warn
    /// of yet. A reread takes the document's warnings, so they are told again
    /// if the new pages still lack the font.
    fn tell_missing_fonts(&mut self) {
        let Some(missing) = &self.tools.source.missing_fonts else {
            return;
        };
        let now = self.tools.terminal.now();
        for warning in missing() {
            self.state.base.warn_once(warning, now);
        }
    }

    /// Lets go of the pictures past the budget, as the views noted them at
    /// the end of their last rounds on top ([`eviction::evictions`]), and
    /// of the kept layouts whose lines place one, so that those are laid out
    /// anew with a box in its place (the layout on top also for its copies,
    /// as [`eviction::drops_layout`] says); but not for a picture that reading
    /// mode's copies hold ([`eviction::by_copy`]): a layout of reading mode
    /// draws it from its copy, which the layout holds, so only its decoded
    /// pixels went. The return screen of the view under the top is told to
    /// the loads, which keep it with the rest of what is protected.
    fn evict(&mut self) {
        let deck: Vec<Sheet> = (self.state.deck.sheets())
            .filter(|sheet| !matches!(sheet, Sheet::Panel(panels::PanelKind::Help)))
            .collect();
        let notes: Vec<Option<&Note>> = deck
            .iter()
            .map(|sheet| self.views.notes.get(sheet))
            .collect();
        let under = notes.len().checked_sub(2).and_then(|under| notes[under]);
        self.tools.source.return_screen =
            under.map_or(Vec::new(), |note| note.in_view().cloned().collect());
        self.tools.source.copied.forget_closed();
        let copies = self.tools.source.copied.weigh();
        // The copies that a layout holds are not let go of, so past the budget
        // a layout of reading mode that was to have lines anew may go, so
        // that its copies can.
        let top = self.top().0;
        let can = self.tools.inputs.reading.is_some() && self.layouts.has_again(top);
        let fresh = self.layouts.fresh.get(&top).copied().unwrap_or(0);
        let planned = self.tools.source.planned.iter().map(|job| &job.key);
        let note = notes.last().copied().flatten();
        let unplanned = eviction::unplanned_pictures(&self.tools.inputs.images, planned, note);
        let source = &self.tools.source;
        let drops = can
            && eviction::drops_layout(
                fresh,
                (&self.tools.inputs.images, &copies, source.prepared),
                source.budget,
                (&notes, &unplanned),
            );
        let copies = match drops {
            true => {
                self.layouts.drop_layout(top);
                self.tools.source.copied.weigh()
            }
            false => copies,
        };
        let (images, budget) = (&mut self.tools.inputs.images, self.tools.source.budget);
        let held = (&*images, &copies, self.tools.source.prepared);
        let gone = eviction::evictions(held, budget, (&notes, &unplanned));
        if gone.is_empty() {
            return;
        }
        let mut pixels = HashSet::new();
        // Each key is removed after the loop, in one walk of the order: the
        // loop's other calls read and change only the key they are given.
        let mut forgotten = HashSet::new();
        for key in gone {
            match key {
                // A page at a width nothing plans, or a heading at a cell size
                // nothing plans, is forgotten: a plan that comes back to it
                // reads it as one never read.
                Gone::Pixels(key) if unplanned.contains(&key) => {
                    pixels.insert(key.clone());
                    forgotten.insert(key);
                }
                Gone::Pixels(key) => {
                    images.evict(&key);
                    pixels.insert(key);
                }
                Gone::Copy(key) => self.tools.source.copied.let_go(&key),
            }
        }
        images.remove_all(&forgotten);
        let removed: Vec<ImageKey> = pixels.iter().cloned().collect();
        self.layouts.pictures_changed(&removed);
        loading::restand_pages(images, &removed);
        // What is left of the copies, those let go of gone. Defensive: a copy
        // is let go of only when no layout holds it, and a layout that shows
        // a picture from a copy holds that copy, so the weights from before
        // the loop would give the same answer in every case a layout can
        // reach; no test tells the two apart.
        let copies = self.tools.source.copied.weigh();
        let held = (&*images, &copies);
        pixels.retain(|key| eviction::by_copy(held, key).is_none());
        let gone = pixels;
        for (sheet, note) in &self.views.notes {
            if note.places(&gone) {
                self.layouts.drop_unless_again(*sheet);
            }
        }
    }

    /// The sheet of the document on top, and its view.
    pub(super) fn top(&self) -> (Sheet, ViewId) {
        ready::top(&self.state, &self.session)
    }

    /// Plans the images the document on top shows, when the mode or the
    /// cells are not those it was planned for, or another view was
    /// planned last, and gives those that start loading something to
    /// stand in for them. A new plan lets go of the stand-ins of the pages at
    /// widths it does not name. When the room changed and a page has a picture
    /// of another width to stand in, the new widths are held (`settling`):
    /// the loads are told, each round, to start and stop nothing until
    /// [`REST`] after the last change of the room, whatever the reader does
    /// meanwhile. The loads are held in the same way while a reread waits for
    /// its answer. Another change of the room, with a page to stand in or not,
    /// moves that time on.
    pub(super) fn plan(&mut self, sheet: Sheet, view: ViewId) {
        let inputs = &mut *self.tools.inputs;
        let source = &mut self.tools.source;
        let now = (view, inputs.reading.is_some(), cell_size(&inputs.caps));
        // Before the plan, which notes the room it is for.
        let room_changed = source.room_changed(inputs.page_room());
        // A hold that is on ends [`REST`] after this change of the room too.
        let ends = self.tools.terminal.now() + REST;
        if room_changed && self.state.settling.is_some() {
            self.state.settling = Some(ends);
        }
        if source.planned_for != Some(now) || room_changed {
            let shown = self.session.view(view).expect("the view on top is open");
            let sources = self.session.sources_of(view);
            let planned = Planned {
                content: self.views.content(sheet),
                first: shown.document(0),
                paths: sources.iter().map(|source| source.path()).collect(),
            };
            source.plan(planned, view, inputs);
            // The widths of a drag that are passed have no use for theirs.
            let planned = source.planned.iter().map(|job| &job.key);
            loading::drop_unplanned_stand_ins(&mut inputs.images, planned);
        }
        let keys = source.planned.iter().map(|job| &job.key);
        let starting = loading::starting(keys, &inputs.images);
        for (key, stand) in loading::old_stand_ins(starting, &inputs.images) {
            self.layouts.pictures_changed([&key]);
            // A page of the same document has a picture to stand in for the
            // new width: the new widths wait for the reader to rest.
            if room_changed && stand.is_some() {
                self.state.settling = Some(ends);
            }
            inputs
                .images
                .wait(key, stand.unwrap_or(Placeholder::Unsized));
            self.layouts.drop_unless_again(sheet);
        }
        // While a reread waits, a page asked for could be drawn of the version
        // before or of the new one, whose pages are not shown yet.
        let waits = self.state.rereading != Waiting::No;
        source.loads.hold(self.state.settling.is_some() || waits);
    }

    /// Does the turn a layout ended with, between layouts: opens the file a
    /// link names over the view on top, or goes back to a view below, and
    /// tells the state how it went.
    pub(super) fn turn(&mut self, turn: Option<Turn>) {
        // A reread that waits was asked for the view that is left or covered.
        if turn.is_some() {
            self.state.rereading = Waiting::No;
        }
        match turn {
            None => {}
            Some(Turn::Open(opening)) => {
                let result = self.open_view(&opening.path, Input::Markdown);
                self.state.opened(*opening, result);
            }
            Some(Turn::Back(back)) => {
                let ahead = ready::ahead_of(&self.session, back.left);
                self.back_to_view(back.view);
                self.state.went_back(ahead);
                self.state.returned(back.place);
            }
        }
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
            // No `open` answers `Pending`: only a reread waits for its answer
            // (`pager/reread.rs`). A view is closed as a failed open is, were
            // one to.
            Reloaded::Pending => {
                self.session.close(view);
                return Err("cannot be opened here".to_owned());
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
            self.tools.source.copied.close(number);
            if let Some(files) = self.tools.source.files.as_deref_mut() {
                files.forget(number);
            }
            self.session.close(gone);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::commands::Topic;
    use crate::session::panels::{PanelKind, help};
    use crate::typeset::reading::engine::Reading;
    use crate::typeset::reading::page::Wide;
    use crate::typeset::size::TextSize;
    use crate::typeset::style::Span;
    use crate::typeset::style::text;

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
        let panel = layouts.panel(Sheet::Panel(PanelKind::Help));
        &panel.expect("the help is laid out").lines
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
            wide: Wide::Scroll,
            ..Reading::fixture()
        });
        let mut layouts = Layouts::default();
        layouts.ready(
            [Sheet::Base, Sheet::Panel(PanelKind::Help)].into_iter(),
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
        layouts.ready(
            [Sheet::Panel(PanelKind::Help)].into_iter(),
            &mut views(),
            &kitty(80),
        );
        let panel = layouts.panel(Sheet::Panel(PanelKind::Help)).unwrap();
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
        layouts.ready(
            [Sheet::Panel(PanelKind::Help)].into_iter(),
            &mut views(),
            &kitty(30),
        );
        for line in help_lines(&layouts) {
            assert!(crate::typeset::wrap::width(&line.spans) <= 25, "{line:?}");
        }
        assert_eq!(
            layouts.panel(Sheet::Panel(PanelKind::Help)).unwrap().width,
            25
        );
    }

    #[test]
    fn a_width_given_apart_from_the_window_does_not_narrow_the_help() {
        // `--width 40` in a 120-column window: the panel is as wide as the
        // help fits, not as wide as the text column.
        let mut inputs = kitty(40);
        inputs.caps.window_width = 120;
        let mut layouts = Layouts::default();
        layouts.ready(
            [Sheet::Panel(PanelKind::Help)].into_iter(),
            &mut views(),
            &inputs,
        );
        assert_eq!(
            layouts.panel(Sheet::Panel(PanelKind::Help)).unwrap().width,
            help::fit()
        );
    }

    #[test]
    fn a_sheet_the_deck_no_longer_lists_is_dropped() {
        let inputs = kitty(80);
        let mut layouts = Layouts::default();
        layouts.ready(
            [Sheet::Base, Sheet::Panel(PanelKind::Help)].into_iter(),
            &mut views(),
            &inputs,
        );
        assert!(layouts.panel(Sheet::Panel(PanelKind::Help)).is_some());
        layouts.ready([Sheet::Base].into_iter(), &mut views(), &inputs);
        assert!(layouts.panel(Sheet::Panel(PanelKind::Help)).is_none());
    }

    #[test]
    fn the_document_s_layout_stays_when_the_panels_go() {
        let inputs = kitty(80);
        let mut layouts = Layouts::starting(Some(Laid::default()), &inputs.caps);
        layouts.ready(
            [Sheet::Base, Sheet::Panel(PanelKind::Help)].into_iter(),
            &mut views(),
            &inputs,
        );
        layouts.drop_stale(false);
        assert!(layouts.panel(Sheet::Panel(PanelKind::Help)).is_none());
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
            [Sheet::Base, Sheet::Panel(PanelKind::Help)].into_iter(),
            &mut views(),
            &before,
        );
        layouts.ready(
            [Sheet::Base, Sheet::Panel(PanelKind::Help)].into_iter(),
            &mut views(),
            &after,
        );
        let aside = &layouts.panels[&Sheet::Panel(PanelKind::Help)];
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
        let shown = layouts.laid(
            Sheet::Base,
            Content::Document(&two),
            0,
            &after,
            (10, &None, None),
        );
        assert_eq!(shown.len(), 1);
    }

    #[test]
    fn a_change_of_caps_lays_the_help_out_anew() {
        let mut layouts = Layouts::default();
        layouts.ready(
            [Sheet::Panel(PanelKind::Help)].into_iter(),
            &mut views(),
            &kitty(80),
        );
        let wide = help_lines(&layouts)[0].spans.clone();
        // The same caps keep the layout; another width makes a new one.
        layouts.ready(
            [Sheet::Panel(PanelKind::Help)].into_iter(),
            &mut views(),
            &kitty(80),
        );
        assert_eq!(help_lines(&layouts)[0].spans, wide);
        layouts.ready(
            [Sheet::Panel(PanelKind::Help)].into_iter(),
            &mut views(),
            &kitty(20),
        );
        let rows = |lines: &[Line]| {
            let width = |line: &Line| crate::typeset::wrap::width(&line.spans);
            lines.iter().map(width).max().unwrap_or(0)
        };
        assert!(rows(help_lines(&layouts)) <= 16);
    }
}

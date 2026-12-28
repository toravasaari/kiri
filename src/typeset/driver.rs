//! The driver of the layout: it walks what is to be laid out, one document or
//! several files, and gives back the lines and the table of their blocks.
//!
//! What the driver walks is cut in pieces, and each piece is given to the pen
//! of the engine that lays the layout out: [`Pen`], `Cells` in `layout/mod.rs`
//! and `Pixels` in `reading/pen.rs`. The steps that go from piece to piece are
//! `progress.rs`'s, and what lays out near the view the stretches of a large
//! block that were only measured is `near.rs`'s; this file is what both stand
//! on, and the entry points.
//!
//! The layout of the blocks themselves is the cell layout engine's
//! (`src/typeset/layout/`) or reading mode's (`src/typeset/reading/`).
//!
//! The entry points are `content`, `laid`, `files`, `file` and `layout`. The
//! driver walks the pieces of a file (its blocks, the summaries of `<details>`
//! and a file's header) and gives each to the `Pen`. A pen stacks the lines
//! with a blank line between pieces; a code block of more than 128 lines in
//! the cell layout, and in the pager's a table of more than 128 rows, is
//! handed over in stretches, which join without one. The driver settles the
//! loading bands per file, and ends each file, when the notes of the pictures
//! that it did not show are dropped. `Laid::extend(until)` goes on until there
//! are `until` lines, and `driver::laid` lays out to the end in one step.
//!
//! The table of blocks is filled before anything is laid out, by a walk of each
//! document's blocks, and the pens look their blocks up in it, so a block's
//! number does not depend on how far the layout has gone.
//!
//! The methods of `Laid` that lay out (`begin`, `extend`, `begin_measured`,
//! `show`, `work`, `grow`, `measured` and `pending`) are written here, as the
//! driver's entry points are; the work of each is in `progress.rs` or
//! `near.rs`. `Laid::lay_again`, which lays files of a stream out again in
//! place, is in `in_place.rs`.

use crate::typeset::block::Blocks;
use crate::typeset::inputs::Inputs;
use crate::typeset::laid::Laid;
use crate::typeset::layout::table::Wants;
use crate::typeset::layout::{Cells, CellsSaved, Derived, texts_hidden, with_cells};
use crate::typeset::model::{Block, Document, File, Inline, Table};
use crate::typeset::near::{measured, pending, show, work};
use crate::typeset::position::{Pos, Within};
use crate::typeset::progress::{Progress, advance};
use crate::typeset::reading::engine::Reading;
use crate::typeset::stretch::{self, Stretch};
use crate::typeset::style::Line;
use crate::typeset::walk::{Place, Walk};

#[cfg(test)]
use crate::testing::Counter;

/// `document` laid out, without the table of its blocks, as [`file`] has
/// it.
#[cfg_attr(kiri_dead_code, expect(dead_code, reason = "tests/it/props_layout.rs"))]
pub fn layout(document: &Document, inputs: &Inputs) -> Vec<Line> {
    layout_numbered(document, 0, inputs)
}

/// [`layout`] of a document whose images' keys carry `number`.
pub(crate) fn layout_numbered(document: &Document, number: usize, inputs: &Inputs) -> Vec<Line> {
    document_stream(document, number, inputs, stretch::LINES).lines
}

/// `document` laid out as a lone document, with the blocks its lines come
/// from.
fn document_stream(document: &Document, first: usize, inputs: &Inputs, size: usize) -> Stream {
    stream(Content::Document(document), (first, 0), inputs, size)
}

/// `content` laid out, the keys of the images of its first document carrying
/// `first` and those of the others the numbers after it, and its files
/// numbered from `at`; a code block of more than `size` lines is cut in
/// stretches of `size` lines. The files are laid out one after another, a
/// blank line apart; the blank line has no block, as the blank lines between
/// blocks have none.
fn stream(content: Content, (first, at): (usize, usize), inputs: &Inputs, size: usize) -> Stream {
    let mut laid = begin(content, (first, at), inputs, size);
    laid.extend(content, inputs, usize::MAX);
    laid.into()
}

/// A layout of `content` with nothing laid out, its table of blocks whole,
/// the keys of its images numbered as `stream` has it.
pub(crate) fn begin(
    content: Content,
    (first, at): (usize, usize),
    inputs: &Inputs,
    size: usize,
) -> Laid {
    #[cfg(test)]
    LAYOUTS.with(Counter::bump);
    let files = match content {
        Content::Document(_) => 1,
        Content::Files(files) => files.len(),
    };
    let progress = Progress::begin(inputs, (first, at), size, first..first + files);
    Laid::stepped(table(content, at, inputs), progress)
}

impl Laid {
    /// A layout of `content` that nothing is laid out of yet: its table of
    /// blocks is whole, and [`Laid::extend`] lays the lines out.
    #[cfg_attr(kiri_dead_code, expect(dead_code, reason = "tests/it/common/steps.rs"))]
    pub fn begin(content: Content, first: usize, inputs: &Inputs) -> Self {
        begin(content, (first, 0), inputs, stretch::LINES)
    }

    /// Lays out more of `content`, which must be what the layout was begun
    /// with, with `inputs` of what it was begun with: the next pieces, from
    /// where it stopped, until there are at least `until` lines, or it is
    /// whole. The stops are between two pieces, two stretches of a code block
    /// or two pages of reading mode. Whether it is whole.
    pub fn extend(&mut self, content: Content, inputs: &Inputs, until: usize) -> bool {
        let Some((lines, blocks, progress)) = self.stepping() else {
            return true;
        };
        let before = lines.len();
        let gone = advance(progress, content, inputs, blocks, lines, until);
        // The map has the pages it was made of laid out.
        for rows in gone.into_iter().filter(|rows| rows.start < before) {
            self.changed(rows);
        }
        self.went_on();
        self.is_whole()
    }

    /// A layout of `content` that nothing is laid out of yet, like
    /// [`Laid::begin`], that only measures the stretches between the first
    /// and the last of a large code block: they get their lines, each
    /// empty, and [`Laid::show`] lays out the ones that are wanted. In
    /// reading mode it lets go of the pages it lays out but the newest, and
    /// `show` lays out again the ones that are wanted.
    pub fn begin_measured(content: Content, first: usize, inputs: &Inputs) -> Self {
        let mut laid = begin(content, (first, 0), inputs, stretch::LINES);
        if let Some((_, _, progress)) = laid.stepping() {
            progress.measures();
            progress.lets_pages_go();
        }
        laid
    }

    /// Has the pages of reading mode that are near the lines `near`, where
    /// the view is, kept laid out as the layout goes on, and not let go as
    /// the next page is made, for the steps that follow: a view that is
    /// near the end of a page needs it and the page after.
    pub fn keeps_near(&mut self, near: std::ops::Range<usize>) {
        if let Some((_, _, progress)) = self.stepping() {
            progress.keeps_near(near);
        }
    }

    /// Lays out the stretches that are only measured and hold a line of
    /// `near`, with `content` and `inputs` of what the layout was begun
    /// with, and lets go of the lines of those far from it. No line moves.
    /// The lines of each stretch that changed, in order; none when nothing
    /// did.
    pub fn show(
        &mut self,
        content: Content,
        inputs: &Inputs,
        near: std::ops::Range<usize>,
    ) -> Vec<std::ops::Range<usize>> {
        let Some((lines, blocks, progress)) = self.stepping() else {
            return Vec::new();
        };
        let changed = show(progress, content, inputs, blocks, lines, near);
        for lines in &changed {
            self.changed(lines.clone());
        }
        changed
    }

    /// The lines that are only measured, by stretch, in order.
    pub fn measured(&self) -> Vec<std::ops::Range<usize>> {
        self.progress().map(measured).unwrap_or_default()
    }

    /// Does a piece of what is left to do in the background for a layout
    /// that measures, for a view among the lines `near`: it colours the
    /// stretches near the view, lays out those a little past it, and takes
    /// the highlighting of a large block on from its top while it has time
    /// left for that. No line moves. The lines that changed, from the first
    /// to the last, if any did.
    pub fn work(
        &mut self,
        content: Content,
        inputs: &Inputs,
        near: std::ops::Range<usize>,
        colouring: Colouring,
    ) -> Option<std::ops::Range<usize>> {
        let (lines, blocks, progress) = self.stepping()?;
        let changed = work(progress, content, inputs, blocks, lines, near, colouring);
        if let Some(lines) = &changed {
            self.changed(lines.clone());
        }
        changed
    }

    /// Whether [`Laid::work`] has something left to do for a view among
    /// the lines `near`, while the time spent carrying highlighting is
    /// under `budget`.
    pub fn pending(&self, near: std::ops::Range<usize>, budget: std::time::Duration) -> bool {
        self.progress()
            .is_some_and(|progress| pending(progress, near, budget))
    }

    /// Takes the whole layout of a document of one block into one of
    /// `content`, a document that grew at the end of that block and is the
    /// same before it, byte for byte, which the caller knows: a whole file
    /// shown as text, or the table of a CSV. `inputs` are those the layout
    /// was made with. The stretches before the last of the block stay as
    /// they are, with their checkpoints and the highlighting they carry,
    /// and the layout goes on from the start of the last, which the growth
    /// may have changed, to the end. Whether it could: a layout of reading
    /// mode, one not in steps or not whole, or one whose table of blocks is
    /// not the new document's, is left as it is.
    pub fn grow(&mut self, content: Content, inputs: &Inputs) -> bool {
        let Some((_, blocks, progress)) = self.stepping() else {
            return false;
        };
        let cells = matches!(Engine::of(inputs), Engine::Cells);
        let whole = progress.is_done() && table(content, progress.first_file(), inputs) == *blocks;
        if !cells || !whole {
            return false;
        }
        let Some(line) = progress.last_stretch() else {
            return false;
        };
        self.go_back(content, line);
        self.extend(content, inputs, usize::MAX);
        true
    }
}

/// [`laid_from`], with the stretches between the first and the last of a
/// large code block only measured; see [`Laid::begin_measured`].
pub fn laid_measured(content: Content, first: usize, inputs: &Inputs) -> Laid {
    let mut laid = Laid::begin_measured(content, first, inputs);
    laid.extend(content, inputs, usize::MAX);
    laid
}

/// Whether a layout made by [`Laid::begin_measured`] and extended only in
/// part is kept as it is when it is shown: reading mode's pages are laid
/// out as the view asks. The cell layout's is laid out again, whole, by
/// whoever shows it.
pub fn lays_on_later(inputs: &Inputs) -> bool {
    matches!(Engine::of(inputs), Engine::Pixels(_))
}

/// [`laid_measured`] for a layout that goes on while it is shown: reading
/// mode's is only begun, to be laid out a page at a time as the view and the
/// idle time ask, and the cell layout's, which measures what is far from the
/// view, is laid out whole.
pub fn begun_measured(content: Content, first: usize, inputs: &Inputs) -> Laid {
    match Engine::of(inputs) {
        Engine::Pixels(_) => Laid::begin_measured(content, first, inputs),
        Engine::Cells => laid_measured(content, first, inputs),
    }
}

/// What a piece is: a block, or a part of one that the engines treat as a
/// block of its own.
#[derive(Clone, Copy)]
pub(crate) enum Shape<'a> {
    /// A block as a whole.
    Block(&'a Block),
    /// The summary of the `<details>` block; its blocks are pieces of
    /// their own.
    Summary {
        summary: &'a [Inline],
        blocks: &'a [Block],
        /// The number of the summary among the texts of the block.
        number: Option<usize>,
    },
    /// A centred wrapper that the pen lays out as its blocks, which are
    /// pieces of their own, one step deeper. The wrapper itself has no
    /// lines, only its place in the table of blocks.
    Wrapper,
    /// A block of a centred wrapper that the wrapper centres: a paragraph,
    /// a heading or a code block, as `Block::is_centred_in_wrapper` says.
    Centred(&'a Block),
    /// The header of a file, when files are shown together.
    Header(&'a str),
    /// A part of a large code block, which goes on from the part before it:
    /// the block's one entry in the table of blocks, and no blank line
    /// between the parts.
    Stretch(Stretch<'a>),
    /// A part of a long table, its rows, which go on from the part before it
    /// as a code block's stretches do.
    Rows(stretch::Rows<'a>),
}

impl Shape<'_> {
    /// Whether the piece is the first and whether the last of the parts of a
    /// large block, when it is one of them.
    pub(super) fn ends(&self) -> Option<(bool, bool)> {
        match self {
            Shape::Stretch(stretch) => Some((stretch.first, stretch.last)),
            Shape::Rows(rows) => Some((rows.first, rows.last)),
            _ => None,
        }
    }
}

/// A piece of the document: a block, or the summary of a `<details>`, or a
/// centred wrapper that the pen lays out as its blocks, or a file's header,
/// which the lines of the layout mark as their own (`Line::block`), with
/// its place in the document.
pub(crate) struct Piece<'a> {
    pub shape: Shape<'a>,
    /// The place of the piece's block in the document, as the table of
    /// blocks has it; empty for a header.
    pub path: Vec<usize>,
}

/// What an engine's pen keeps from one piece to the next, owned, so that a
/// layout that stops can go on with a pen made again.
#[derive(Debug, Clone, Default)]
pub(crate) struct Saved {
    /// What the cell layout's pen keeps.
    pub cells: CellsSaved,
    /// The run of blocks that reading mode holds: the place of its first
    /// block and how many there are. They are consecutive pieces of the
    /// walk, so the walk gives them again.
    pub held: Option<(Place, usize)>,
    /// The bottom margin of the page of the run that was laid out last,
    /// which the next goes on with.
    pub margin: Option<f32>,
    /// Whether a page of the run held was laid out, and the next page joins
    /// it.
    pub joined: bool,
    /// How many blocks reading mode hands the layout of the next page at
    /// first: about twice as many as the page before it took, so that a
    /// page laid one step after another is laid in one call as one laid in
    /// a single step is. None, as 0, is the first window.
    pub window: usize,
    /// What the next page of reading mode goes on with when the page before
    /// ended inside a code block cut in stretches: where its highlighting is,
    /// and how wide the block is.
    pub open: Option<crate::typeset::reading::page::Open>,
}

/// An engine's pen: what lays the pieces out in cells or in pixels, and
/// decides where its flow can be cut.
pub(crate) trait Pen<'d> {
    /// Lays `piece` out, and stacks what the pen decides to stack now.
    fn piece(&mut self, piece: Piece<'d>, stack: &mut Stack);
    /// Whether `piece` is held, to be laid out with the pieces after it,
    /// and so lays out nothing yet.
    fn holds(&self, _piece: &Piece<'d>) -> bool {
        false
    }
    /// Whether the pen holds pieces it has not laid out.
    fn pending(&self) -> bool {
        false
    }
    /// Cuts the flow: the pieces the pen holds are laid out and stacked, a
    /// part at a time while the stack has fewer than `until` lines. Whether
    /// the pen holds nothing now.
    fn cut(&mut self, stack: &mut Stack, until: usize) -> bool;
    /// Whether the pen lays `block` out in stretches when it is large: a code
    /// block, but not when it draws it whole, as it does a diagram, and a
    /// table, in the pager's cell layout.
    fn cuts(&self, _block: &Block) -> bool {
        false
    }
    /// [`Pen::cut`] for a layout that measures: what the pen lays out as
    /// it cuts it may stack as lines that only stand in the place of the
    /// laid ones, as many, and [`Laid::show`] lays them out when they are
    /// wanted. The default is `cut`: a pen that has nothing to measure lays
    /// out.
    fn cut_measured(&mut self, stack: &mut Stack, until: usize) -> bool {
        self.cut(stack, until)
    }
    /// Whether the pen can measure a stretch of a code block or of a table:
    /// stack lines that stand in the place of its lines, as many, without
    /// laying it out.
    fn measures(&self) -> bool {
        false
    }
    /// Stacks the lines of `piece`, a stretch that is neither the first nor
    /// the last of its block, each only measured. A pen that does not
    /// measure lays the piece out.
    fn measure(&mut self, piece: Piece<'d>, stack: &mut Stack) {
        self.piece(piece, stack);
    }
    /// Has the stretches from here on of the code block that is open
    /// between two stretches highlighted as `basis` says, when they are
    /// not highlighted from where the code before them puts it.
    fn colour(&mut self, _basis: Basis) {}
    /// Takes the highlighting of the code block that is open over `piece`,
    /// a stretch of it that is `rows` lines of the layout, without laying
    /// it out. How many lines of code it has, and how many of them a guess
    /// would colour as they are.
    fn carry(&mut self, _piece: Piece<'d>, _rows: usize) -> (usize, usize) {
        (0, 0)
    }
    /// Has the next page the pen lays out handed `window` blocks at first,
    /// as many as a page of the same blocks took before. A pen that lays out
    /// no pages ignores it.
    fn start_with(&mut self, _window: usize) {}
    /// What the pen keeps from one piece to the next.
    fn save(&self) -> Saved;
    /// Puts the pen where `saved` was, in the file `walk` is of.
    fn restore(&mut self, saved: &Saved, walk: &Walk<'d>);
}

/// Whether a drawn PDF page lies on the page before it with no blank line
/// between them: when the piece before it is a drawn page too. A page that is
/// not drawn, such as one that failed, stands apart, and so does a drawn page
/// after anything else. The layout and the printed pages both follow it.
pub(crate) fn joined(before_drawn: bool, drawn: bool) -> bool {
    before_drawn && drawn
}

/// The lines of the pieces of a file, a blank line between the pieces.
#[derive(Default)]
pub(crate) struct Stack {
    /// The lines of the pieces since the stack was last emptied.
    pub(super) lines: Vec<Line>,
    /// Whether something came before, as a piece's lines are set off by a
    /// blank line from it.
    pub(super) before: bool,
    /// Whether the piece before is a drawn PDF page, which a drawn page joins
    /// with no blank line between them (see [`joined`]).
    pub(super) page: bool,
    /// The lines of the layout before these.
    pub(super) base: usize,
    /// The pages of reading mode a cut that measures stacked, by their rows
    /// in the layout, for the steps to take.
    pub(super) pages: Vec<std::ops::Range<usize>>,
    /// The window of blocks each of those pages was laid out with, in one
    /// call, which lays it out again in one.
    pub(super) windows: Vec<usize>,
}

impl Stack {
    /// A stack on `base` lines of the layout, with something before it if
    /// `before`.
    pub(super) fn after(base: usize, before: bool, page: bool) -> Self {
        Self {
            lines: Vec::new(),
            before,
            page,
            base,
            pages: Vec::new(),
            windows: Vec::new(),
        }
    }

    /// How many lines the layout has with this stack's.
    pub(crate) fn len(&self) -> usize {
        self.base + self.lines.len()
    }

    /// Adds the lines of a piece, after a blank line if something came
    /// before. A piece without lines, such as an empty code block, gets no
    /// separator either.
    pub(crate) fn push(&mut self, lines: Vec<Line>) {
        self.add(lines, true);
    }

    /// Adds the lines of a piece that goes on from the one before it, as
    /// the next page of a run that was cut does: no blank line comes
    /// between them.
    pub(crate) fn join(&mut self, lines: Vec<Line>) {
        self.add(lines, false);
    }

    /// Adds the lines of a PDF page, drawn or not. A drawn page joins the
    /// drawn page before it, as [`joined`] says; otherwise it is set off by a
    /// blank line, as any piece is.
    pub(crate) fn page(&mut self, lines: Vec<Line>, drawn: bool) {
        let joined = joined(self.page, drawn);
        self.add(lines, !joined);
        self.page = drawn;
    }

    fn add(&mut self, lines: Vec<Line>, blank: bool) {
        self.page = false;
        if lines.is_empty() {
            return;
        }
        if blank && self.before {
            self.lines.push(Line::blank());
        }
        self.lines.extend(lines);
        self.before = true;
    }
}

/// The engine that a layout is made in.
#[derive(Clone, Copy)]
pub(super) enum Engine<'a> {
    Cells,
    Pixels(&'a Reading),
}

impl<'a> Engine<'a> {
    /// Reading mode where the terminal draws images, which its text is;
    /// the cell layout otherwise.
    pub(super) fn of(inputs: &'a Inputs) -> Self {
        match &inputs.reading {
            Some(reading) if inputs.caps.draws_fine_images() => Engine::Pixels(reading),
            _ => Engine::Cells,
        }
    }
}

/// How the lines of a stretch of a code block are highlighted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Basis {
    /// Not at all: in the theme's text colour.
    Plain,
    /// From a fresh start at the first line of the stretch.
    Guess,
    /// From where the code before the stretch puts the highlighting.
    True,
}

/// What a layout is given to take the highlighting of a large block on
/// from its top in the background: the time it may spend on that in all,
/// and the clock that measures each piece of it.
#[derive(Clone, Copy)]
pub struct Colouring<'a> {
    pub budget: std::time::Duration,
    pub now: &'a dyn Fn() -> std::time::Instant,
}

#[cfg(test)]
thread_local! {
    /// How many stretches of large blocks the layouts on this thread laid
    /// out or measured.
    static STRETCHES: Counter = const { Counter::new() };
    /// How many layouts the pager made on this thread: [`begin`] is called
    /// once for each.
    static LAYOUTS: Counter = const { Counter::new() };
    /// How many lines the layout of the round that ended last had.
    static LINES: Counter = const { Counter::new() };
}

/// Notes that a round ended with a layout of `lines` lines, in the tests.
#[cfg(test)]
pub(crate) fn lines_noted(lines: usize) {
    LINES.with(|noted| noted.set(lines));
}

/// How many lines the layout of the round that ended last had, in the tests.
#[cfg(test)]
pub(crate) fn lines_last() -> usize {
    LINES.with(Counter::get)
}

/// How many layouts were begun on this thread, in the tests.
#[cfg(test)]
pub(crate) fn layouts_begun() -> usize {
    LAYOUTS.with(Counter::get)
}

/// How many stretches of large blocks the layouts on this thread laid out
/// or measured, each time one was.
#[cfg(test)]
pub(crate) fn stretches_done() -> usize {
    STRETCHES.with(Counter::get)
}

/// Counts a stretch laid out or measured, in the tests.
pub(super) fn stretch_done() {
    #[cfg(test)]
    STRETCHES.with(Counter::bump);
}

/// What is laid out: one document, or several files one after another.
#[derive(Debug, Clone, Copy)]
pub enum Content<'a> {
    Document(&'a Document),
    Files(&'a [File]),
}

impl Content<'_> {
    /// How far into the source `pos` is, in percent of its bytes, the files
    /// of several one after another; `None` when the places of the blocks
    /// are not known. A file without places, such as an image, counts as no
    /// bytes, and a place in it is at its start; when no file has places,
    /// there is no share. Where the layout is only laid to a place, this is
    /// how far down the document that place is: the lines laid say only how
    /// far down what is laid.
    pub fn share_at(&self, pos: &Pos) -> Option<u8> {
        let documents: Vec<&Document> = match self {
            Content::Document(document) => vec![document],
            Content::Files(files) => files.iter().map(|file| &*file.document).collect(),
        };
        let sizes = (documents.iter())
            .map(|document| document.places.source_size().unwrap_or(0))
            .collect::<Vec<_>>();
        // The end of a block is as far in as its place goes.
        let offset = match pos.within {
            Within::Text { offset, .. } => offset,
            Within::End => usize::MAX,
            Within::Block | Within::Link { .. } => 0,
        };
        let inside = documents
            .get(pos.file)?
            .places
            .byte_at(&pos.path, offset)
            .unwrap_or(0);
        let down = sizes[..pos.file].iter().sum::<usize>() + inside;
        let percent = (down * 100).checked_div(sizes.iter().sum())?;
        Some(u8::try_from(percent.min(100)).unwrap_or(100))
    }
}

/// `content` laid out with `inputs`.
#[cfg(test)]
pub fn content(content: Content, inputs: &Inputs) -> Stream {
    content_from(content, 0, inputs)
}

/// `content` laid out with `inputs`, the keys of the images of its first
/// document carrying the number `first` and those of the others the
/// numbers after it. The blocks of its files are numbered from 0 all the
/// same.
#[cfg(test)]
pub fn content_from(content: Content, first: usize, inputs: &Inputs) -> Stream {
    content_cut(content, first, inputs, stretch::LINES)
}

/// [`content_from`], with the code blocks of more than `size` lines cut in
/// stretches of `size` lines.
#[cfg(test)]
pub(crate) fn content_cut(content: Content, first: usize, inputs: &Inputs, size: usize) -> Stream {
    stream(content, (first, 0), inputs, size)
}

/// `content`, as a [`Laid`].
pub fn laid(content: Content, inputs: &Inputs) -> Laid {
    laid_from(content, 0, inputs)
}

/// `content_from`, as a [`Laid`].
pub fn laid_from(content: Content, first: usize, inputs: &Inputs) -> Laid {
    let mut laid = begin(content, (first, 0), inputs, stretch::LINES);
    laid.extend(content, inputs, usize::MAX);
    laid
}

/// What the columns of each long table of `content` ask for over all its
/// rows, as [`Inputs::tables`] carries it to the layouts after it, which take
/// the widths of their columns from it: a CSV's from what its parse found of
/// its columns, with the rows it left measured again from the source as
/// texts, without making a cell; a Markdown table's cells laid out. A
/// Markdown table that its first layout fits to all its rows is left out.
/// `r` and `:w` measure so in the pager.
pub fn fitted(content: Content, inputs: &Inputs) -> stretch::Tables {
    let derived = Derived::new(inputs);
    let mut tables = stretch::Tables::default();
    for unit in units(content, 0, 0) {
        let mut blocks = Blocks::default();
        let numbers = (unit.number, unit.keys);
        with_cells(inputs, &derived, numbers, &mut blocks, |cells| {
            let mut keep = |path, wants| tables.keep(unit.number, path, wants);
            let blocks = &unit.document.blocks;
            fit_blocks(&cells, blocks, &mut Vec::new(), (&|_, _| true, &mut keep));
        });
    }
    tables
}

/// Takes into `tables` what the columns of each long CSV of `content` ask
/// for, which its parse found, where `tables` holds nothing for it, or what
/// it holds is of another number of columns: the widths a CSV opens with
/// in the pager, those of all its rows, as `:w` gives them. What `tables`
/// holds of a table stays, so that a reload of follow mode keeps it.
pub fn scanned(content: Content, inputs: &Inputs, tables: &mut stretch::Tables) {
    let derived = Derived::new(inputs);
    for unit in units(content, 0, 0) {
        let mut fitted = Vec::new();
        let mut blocks = Blocks::default();
        let numbers = (unit.number, unit.keys);
        let missing = |path: &[usize], table: &Table| {
            table.source().is_some()
                && (tables.measured(unit.number, path))
                    .is_none_or(|kept| kept.columns() != table.alignments.len())
        };
        with_cells(inputs, &derived, numbers, &mut blocks, |cells| {
            let mut keep = |path, wants| fitted.push((path, wants));
            let blocks = &unit.document.blocks;
            fit_blocks(&cells, blocks, &mut Vec::new(), (&missing, &mut keep));
        });
        for (path, wants) in fitted {
            tables.keep(unit.number, path, wants);
        }
    }
}

/// Which tables [`fit_blocks`] measures, by their place.
type Wanted<'a> = &'a dyn Fn(&[usize], &Table) -> bool;

/// What [`fit_blocks`] hands what it measured of a table to, with its place.
type Keep<'a> = &'a mut dyn FnMut(Vec<usize>, Wants);

/// Hands `keep` the place and what its columns ask for of each long table
/// among `blocks`, at `path`, that `wanted` says, and that the walk can
/// cut: one of the file's own blocks, or of a `<details>` or a centred
/// wrapper, and not one inside a quote or a list, which is laid out whole.
fn fit_blocks(
    cells: &Cells,
    blocks: &[Block],
    path: &mut Vec<usize>,
    (wanted, keep): (Wanted, Keep),
) {
    for (index, block) in blocks.iter().enumerate() {
        path.push(index);
        match block {
            Block::Table(table) if wanted(path, table) => {
                if let Some(wants) = cells.wants(table) {
                    keep(path.clone(), wants);
                }
            }
            Block::Details { blocks, .. } | Block::Centered(blocks) => {
                fit_blocks(cells, blocks, path, (wanted, keep));
            }
            _ => {}
        }
        path.pop();
    }
}

/// One file of a layout, or the lone document: what the driver lays out and
/// how its blocks and images are numbered.
pub(super) struct Unit<'a> {
    /// The name that a header shows, when files are shown together.
    pub(super) header: Option<&'a str>,
    pub(super) document: &'a Document,
    /// The number of its blocks' file.
    pub(super) number: usize,
    /// The number the keys of its images carry.
    pub(super) keys: usize,
}

/// The files of `content`, the first numbered `at` and the keys of their
/// images `first` and on from it; a lone document is file 0 and has `first`.
pub(super) fn units(content: Content<'_>, first: usize, at: usize) -> Vec<Unit<'_>> {
    match content {
        Content::Document(document) => vec![Unit {
            header: None,
            document,
            number: 0,
            keys: first,
        }],
        Content::Files(files) => (files.iter().enumerate())
            .map(|(nth, file)| Unit {
                header: Some(&file.name),
                document: &file.document,
                number: at + nth,
                keys: first + at + nth,
            })
            .collect(),
    }
}

/// The table of the blocks of `content` as the layout numbers them: the
/// header of each file when files are shown together, then every block of
/// the document, each before the blocks inside it. The files are numbered
/// from `at`, and `inputs` say which front matter is not shown.
fn table(content: Content, at: usize, inputs: &Inputs) -> Blocks {
    let mut blocks = Blocks::default();
    for unit in units(content, 0, at) {
        add_unit(&mut blocks, &unit, inputs);
    }
    blocks
}

/// Adds the blocks of `unit` to `blocks`, as [`table`] has them.
pub(super) fn add_unit(blocks: &mut Blocks, unit: &Unit, inputs: &Inputs) {
    if unit.header.is_some() {
        blocks.add(unit.number, Vec::new());
    }
    for (path, _) in unit.document.blocks() {
        blocks.add(unit.number, path);
    }
    let mut path = Vec::new();
    let shown = &unit.document.blocks;
    hide_front_matter(blocks, unit.number, shown, &mut path, inputs);
}

/// Notes in `blocks` the pieces among `document`'s blocks at `path` whose
/// texts are on no line.
fn hide_front_matter(
    blocks: &mut Blocks,
    number: usize,
    document: &[Block],
    path: &mut Vec<usize>,
    inputs: &Inputs,
) {
    for (index, block) in document.iter().enumerate() {
        path.push(index);
        if texts_hidden(inputs.front_matter, block)
            && let Some(id) = blocks.find(number, path)
        {
            blocks.hide(id);
        }
        if let Block::Details { blocks: inside, .. } | Block::Centered(inside) = block {
            hide_front_matter(blocks, number, inside, path, inputs);
        }
        path.pop();
    }
}

/// Ends the layout of `documents`: the notes of the images it did not show
/// are dropped.
pub(super) fn end(inputs: &Inputs, documents: std::ops::Range<usize>) {
    inputs.images.end_notes(documents);
}

/// Lines laid out, with the blocks they come from.
#[derive(Debug, Default)]
pub struct Stream {
    pub lines: Vec<Line>,
    /// The blocks that the lines' [`Line::block`] numbers.
    pub blocks: Blocks,
}

/// `files` laid out one after another, a blank line apart, each as
/// [`file`] lays it out. The blank line between two files has no block,
/// as the blank lines between blocks have none.
#[cfg_attr(kiri_dead_code, expect(dead_code, reason = "tests/it/render_files.rs"))]
pub fn files(files: &[File], inputs: &Inputs) -> Stream {
    files_from(files, 0, inputs, stretch::LINES)
}

/// [`files`], the keys of the images of the first file carrying `first`.
fn files_from(files: &[File], first: usize, inputs: &Inputs, size: usize) -> Stream {
    stream(Content::Files(files), (first, 0), inputs, size)
}

/// `file`, numbered `number` among the files shown together, laid out
/// under a header that names it, as the cell layout's pen draws it, and a
/// blank line. An image file below it is fitted to the window with its
/// header, however many rows a long name takes. The table of its blocks is
/// not kept, so the block numbers of its lines point into nothing;
/// [`files`] keeps the table.
pub fn file(file: &File, number: usize, inputs: &Inputs) -> Vec<Line> {
    let shown = Content::Files(std::slice::from_ref(file));
    stream(shown, (0, number), inputs, stretch::LINES).lines
}

#[cfg(test)]
mod tests;

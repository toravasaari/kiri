//! The driver of the layout: it walks what is to be laid out, one document or
//! several files, and gives back the lines and the table of their blocks.
//!
//! A layout is made in steps, which `progress.rs` takes: [`begin`] numbers the
//! blocks and lays nothing out, and `Laid::extend` lays out the next pieces
//! from where the layout stopped. What this file keeps is what the steps are
//! made of: the pieces and the `Pen` of each engine, the stack of lines, and
//! what lays out the stretches that a layout only measures.
//!
//! The layout of the blocks themselves is the cell layout engine's
//! (`src/typeset/layout/`) or reading mode's (`src/typeset/reading/`).
//!
//! The entry points are `content`, `laid`, `files`, `file` and `layout`. The
//! driver walks the pieces of a file (its blocks, the summaries of `<details>`
//! and a file's header) and gives each to the `Pen` of the engine: `Cells` in
//! `layout/mod.rs`, `Pixels` in `reading/pen.rs`. It stacks the lines with a
//! blank line between pieces; a code block of more than 128 lines in the cell
//! layout, and in the pager's a table of more than 128 rows, is handed over in
//! stretches, which join without one. It settles the loading bands per file,
//! and it ends a layout, when the pictures that reading mode did not show are
//! let go. `Laid::extend(until)` goes on until there are `until` lines, and
//! `driver::laid` lays out to the end in one step.
//!
//! The table of blocks is filled before anything is laid out, by a walk of each
//! document's blocks, and the pens look their blocks up in it, so a block's
//! number does not depend on how far the layout has gone.
//!
//! The methods of `Laid` that lay out (`begin`, `extend`, `begin_measured`,
//! `show`, `work`, `grow`, `measured` and `pending`) are written in this file
//! and call into `progress.rs`; those that lay out stretches only measured
//! are `show`, `work` and `pending`, which are in this file for now.

use crate::typeset::block::Blocks;
use crate::typeset::inputs::Inputs;
use crate::typeset::laid::Laid;
use crate::typeset::layout::table::Wants;
use crate::typeset::layout::{Cells, CellsSaved, Derived, texts_hidden, with_cells};
use crate::typeset::model::{Block, Document, File, Inline, Table};
use crate::typeset::progress::{Checkpoint, Progress, advance};
use crate::typeset::reading::engine::Reading;
use crate::typeset::stretch::{self, Stretch};
use crate::typeset::style::Line;
use crate::typeset::walk::{Place, Walk};

/// `document` laid out, without the table of its blocks, as [`file`] has
/// it.
pub fn layout(document: &Document, inputs: &Inputs) -> Vec<Line> {
    document_stream(document, 0, inputs, stretch::LINES).lines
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
    let progress = Progress::begin(inputs, (first, at), size);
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
        advance(progress, content, inputs, blocks, lines, until);
        self.went_on();
        self.is_whole()
    }

    /// A layout of `content` that nothing is laid out of yet, like
    /// [`Laid::begin`], that only measures the stretches between the first
    /// and the last of a large code block: they get their lines, each
    /// empty, and [`Laid::show`] lays out the ones that are wanted.
    pub fn begin_measured(content: Content, first: usize, inputs: &Inputs) -> Self {
        let mut laid = begin(content, (first, 0), inputs, stretch::LINES);
        if let Some((_, _, progress)) = laid.stepping() {
            progress.measures();
        }
        laid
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
    /// What the pen keeps from one piece to the next.
    fn save(&self) -> Saved;
    /// Puts the pen where `saved` was, in the file `walk` is of.
    fn restore(&mut self, saved: &Saved, walk: &Walk<'d>);
}

/// The lines of the pieces of a file, a blank line between the pieces.
#[derive(Default)]
pub(crate) struct Stack {
    /// The lines of the pieces since the stack was last emptied.
    pub(super) lines: Vec<Line>,
    /// Whether something came before, as a piece's lines are set off by a
    /// blank line from it.
    pub(super) before: bool,
    /// The lines of the layout before these.
    pub(super) base: usize,
}

impl Stack {
    /// A stack on `base` lines of the layout, with something before it if
    /// `before`.
    pub(super) fn after(base: usize, before: bool) -> Self {
        Self {
            lines: Vec::new(),
            before,
            base,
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

    fn add(&mut self, lines: Vec<Line>, blank: bool) {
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

/// A stretch of a code block after its first, in a layout that measures:
/// its lines are laid out, or only measured, as many.
#[derive(Debug)]
pub(super) struct Part {
    /// Its lines in the layout.
    pub(super) lines: std::ops::Range<usize>,
    /// The layout at its start, with the pen as it was then.
    pub(super) from: Checkpoint,
    /// Whether it is the last of its block, which is always laid out.
    pub(super) last: bool,
    /// Whether its lines are laid out.
    pub(super) laid: bool,
    /// How its lines are highlighted, when they are laid out.
    pub(super) basis: Basis,
    /// The pen at its start with the highlighting where the code before it
    /// puts it, when that is known. A block that is not highlighted always
    /// knows.
    pub(super) truth: Option<Saved>,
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
    static STRETCHES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many stretches of large blocks the layouts on this thread laid out
/// or measured, each time one was.
#[cfg(test)]
pub(crate) fn stretches_done() -> usize {
    STRETCHES.with(std::cell::Cell::get)
}

/// Counts a stretch laid out or measured, in the tests.
pub(super) fn stretch_done() {
    #[cfg(test)]
    STRETCHES.with(|done| done.set(done.get() + 1));
}

/// What lays the stretches of a layout that measures out and lets them go:
/// the layout's progress, what it is of, and its lines.
struct Parts<'a, 'c> {
    progress: &'a mut Progress,
    content: Content<'c>,
    inputs: &'a Inputs,
    blocks: &'a mut Blocks,
    lines: &'a mut [Line],
}

impl Parts<'_, '_> {
    /// Runs `with` with the pen where `from` puts it, at the piece that the
    /// stretch numbered `index` is.
    fn with_pen<T>(
        &mut self,
        index: usize,
        from: &Saved,
        with: impl FnOnce(&mut Cells, Piece) -> T,
    ) -> Option<T> {
        let progress = &*self.progress;
        let part = &progress.run.parts[index];
        let shown = units(self.content, progress.first, progress.at);
        let unit = shown.get(part.from.file)?;
        let walk = Walk::new(unit.header, &unit.document.blocks, progress.size);
        let numbers = (unit.number, unit.keys);
        with_cells(
            self.inputs,
            &progress.derived,
            numbers,
            self.blocks,
            |mut pen| {
                Pen::restore(&mut pen, from, &walk);
                let (piece, _) = walk.next(&part.from.place, |block| pen.cuts(block))?;
                Some(with(&mut pen, piece))
            },
        )
    }

    /// Lays the stretch numbered `index` out, highlighted as `basis` says,
    /// in the place of its lines, as many. A stretch whose highlighted
    /// lines are not as many as were measured is laid out without colours,
    /// which is how it was measured.
    fn lay(&mut self, index: usize, basis: Basis) {
        self.lay_as(index, basis, basis);
    }

    /// [`Parts::lay`], noting the stretch as highlighted as `noted` says:
    /// what was asked for, also when it could not be done, so that it is
    /// not asked for again.
    fn lay_as(&mut self, index: usize, basis: Basis, noted: Basis) {
        let part = &self.progress.run.parts[index];
        let from = match (basis, &part.truth) {
            (Basis::True, Some(truth)) => truth.clone(),
            _ => part.from.pen.clone(),
        };
        let (range, start) = (part.lines.clone(), part.from.lines);
        stretch_done();
        let laid = self.with_pen(index, &from, |pen, piece| {
            Pen::colour(pen, basis);
            let mut stack = Stack::after(start, true);
            Pen::piece(pen, piece, &mut stack);
            (stack.lines, Pen::save(pen))
        });
        let Some((laid, after)) = laid else {
            let part = &mut self.progress.run.parts[index];
            (part.laid, part.basis) = (true, noted);
            return;
        };
        if laid.len() != range.len() && basis != Basis::Plain {
            return self.lay_as(index, Basis::Plain, noted);
        }
        debug_assert_eq!(laid.len(), range.len(), "a stretch has the lines measured");
        let block = self.lines[range.start].block;
        let mut laid = laid.into_iter();
        for line in &mut self.lines[range] {
            // The bands of the last stretch are settled where they are.
            let loading = line.loading.take();
            *line = laid.next().unwrap_or_else(|| Line {
                block,
                inner: block,
                ..Line::blank()
            });
            line.loading = loading;
        }
        let parts = &mut self.progress.run.parts;
        (parts[index].laid, parts[index].basis) = (true, noted);
        let (end, last) = (parts[index].lines.end, parts[index].last);
        if basis == Basis::True
            && !last
            && let Some(next) = parts.get_mut(index + 1)
            && next.from.lines == end
            && next.truth.is_none()
        {
            next.truth = Some(after);
        }
    }

    /// Has the lines of the stretch numbered `index` only measured again.
    fn let_go(&mut self, index: usize) {
        let part = &self.progress.run.parts[index];
        let (range, start, from) = (part.lines.clone(), part.from.lines, part.from.pen.clone());
        stretch_done();
        let measured = self.with_pen(index, &from, |pen, piece| {
            let mut stack = Stack::after(start, true);
            Pen::measure(pen, piece, &mut stack);
            stack.lines
        });
        let Some(measured) = measured else {
            return;
        };
        debug_assert_eq!(
            measured.len(),
            range.len(),
            "a stretch is measured the same"
        );
        for (line, measured) in self.lines[range].iter_mut().zip(measured) {
            *line = measured;
        }
        self.progress.run.parts[index].laid = false;
    }

    /// How the stretch numbered `index` is best highlighted now: from what
    /// is before it when that is known, from a guess when guesses do well
    /// in this layout, and otherwise not at all.
    fn best(&self, index: usize) -> Basis {
        let run = &self.progress.run;
        match (&run.parts[index].truth, run.colours.guesses()) {
            (Some(_), _) => Basis::True,
            (None, true) => Basis::Guess,
            (None, false) => Basis::Plain,
        }
    }

    /// The stretch whose highlighting is known and can be taken on to the
    /// stretch after it, whose is not, if the time spent carrying is under
    /// `budget`.
    fn to_carry(&self, budget: std::time::Duration) -> Option<usize> {
        let run = &self.progress.run;
        if run.colours.spent >= budget {
            return None;
        }
        (run.colours.next..run.parts.len().saturating_sub(1)).find(|&index| {
            let (part, next) = (&run.parts[index], &run.parts[index + 1]);
            part.truth.is_some()
                && !part.last
                && next.truth.is_none()
                && next.from.lines == part.lines.end
        })
    }

    /// Takes the highlighting on over the stretch numbered `index`, to the
    /// stretch after it, and holds a guess against it on the way. The time
    /// it takes is measured on the clock `now`.
    fn carry(&mut self, index: usize, now: &dyn Fn() -> std::time::Instant) {
        let part = &self.progress.run.parts[index];
        let (Some(truth), rows) = (part.truth.clone(), part.lines.len()) else {
            return;
        };
        let started = now();
        let carried = self.with_pen(index, &truth, |pen, piece| {
            let compared = Pen::carry(pen, piece, rows);
            (compared, Pen::save(pen))
        });
        let run = &mut self.progress.run;
        run.colours.next = index + 1;
        let Some(((lines, equal), after)) = carried else {
            return;
        };
        run.colours.spent += now().duration_since(started);
        run.colours.lines += lines;
        run.colours.equal += equal;
        run.parts[index + 1].truth = Some(after);
    }

    /// The stretch that holds a line of `near` and is laid out with less
    /// colour than it can have now, or is only measured.
    fn to_colour(&self, near: &std::ops::Range<usize>) -> Option<(usize, Basis)> {
        let parts = &self.progress.run.parts;
        let from = parts.partition_point(|part| part.lines.end <= near.start);
        (from..parts.len())
            .take_while(|&index| parts[index].lines.start < near.end)
            .find_map(|index| {
                let best = self.best(index);
                (!parts[index].laid || parts[index].basis < best).then_some((index, best))
            })
    }
}

/// How many lines from the lines that are wanted a stretch that is laid out
/// stays so, before its lines are only measured again.
const KEPT_NEAR: usize = 2048;

/// How many lines past the lines that are wanted the stretches are laid
/// out in the background, so that a reader who reads on meets them laid
/// out and coloured.
const AHEAD: usize = 256;

/// Lays out the stretches of `lines` that are only measured and hold a line
/// of `near`, without colours when they are highlighted, which takes no
/// time: [`work`] colours them. The stretches far from `near` are only
/// measured again. No line moves: a stretch has as many lines either way.
/// The lines that changed, by stretch.
pub(crate) fn show(
    progress: &mut Progress,
    content: Content,
    inputs: &Inputs,
    blocks: &mut Blocks,
    lines: &mut [Line],
    near: std::ops::Range<usize>,
) -> Vec<std::ops::Range<usize>> {
    let mut parts = Parts {
        progress,
        content,
        inputs,
        blocks,
        lines,
    };
    let far = near.start.saturating_sub(KEPT_NEAR)..near.end.saturating_add(KEPT_NEAR);
    let mut changed = Vec::new();
    for index in 0..parts.progress.run.parts.len() {
        let part = &parts.progress.run.parts[index];
        let range = part.lines.clone();
        let holds =
            |lines: &std::ops::Range<usize>| range.start < lines.end && lines.start < range.end;
        if holds(&near) && !part.laid {
            // A block that is not highlighted is laid out as it is.
            let basis = match part.from.pen.cells.highlighted() {
                true => Basis::Plain,
                false => Basis::True,
            };
            parts.lay(index, basis);
            changed.push(range);
        } else if part.laid && !part.last && !holds(&far) {
            parts.let_go(index);
            changed.push(range);
        }
    }
    changed
}

/// Does a piece of what is left to do for the stretches of a layout that
/// measures, for a reader whose view is among the lines `near`: colours a
/// stretch near the view, or lays out and colours one a little past it, or
/// takes the highlighting on from the top over one stretch more, while
/// the layout has time left for that. The lines that changed, if any did.
pub(crate) fn work(
    progress: &mut Progress,
    content: Content,
    inputs: &Inputs,
    blocks: &mut Blocks,
    lines: &mut [Line],
    near: std::ops::Range<usize>,
    colouring: Colouring,
) -> Option<std::ops::Range<usize>> {
    let mut parts = Parts {
        progress,
        content,
        inputs,
        blocks,
        lines,
    };
    let ahead = near.start.saturating_sub(AHEAD)..near.end.saturating_add(AHEAD);
    let found = parts.to_colour(&near).or_else(|| parts.to_colour(&ahead));
    if let Some((index, basis)) = found {
        parts.lay(index, basis);
        return Some(parts.progress.run.parts[index].lines.clone());
    }
    if let Some(index) = parts.to_carry(colouring.budget) {
        parts.carry(index, colouring.now);
    }
    None
}

/// Whether [`work`] has something left to do for a view among `near`, while
/// the time spent carrying highlighting is under `budget`.
pub(crate) fn pending(
    progress: &Progress,
    near: std::ops::Range<usize>,
    budget: std::time::Duration,
) -> bool {
    let run = &progress.run;
    let ahead = near.start.saturating_sub(AHEAD)..near.end.saturating_add(AHEAD);
    let from = run
        .parts
        .partition_point(|part| part.lines.end <= ahead.start);
    let near = run.parts[from..]
        .iter()
        .take_while(|part| part.lines.start < ahead.end);
    let best = |part: &Part| match (&part.truth, run.colours.guesses()) {
        (Some(_), _) => Basis::True,
        (None, true) => Basis::Guess,
        (None, false) => Basis::Plain,
    };
    let mut to_colour = near.filter(|part| !part.laid || part.basis < best(part));
    let carries = run.colours.spent < budget
        && (run.parts[run.colours.next.min(run.parts.len())..].windows(2)).any(|pair| {
            pair[0].truth.is_some()
                && !pair[0].last
                && pair[1].truth.is_none()
                && pair[1].from.lines == pair[0].lines.end
        });
    to_colour.next().is_some() || carries
}

/// The lines of `progress`'s layout that are only measured, by stretch.
pub(crate) fn measured(progress: &Progress) -> Vec<std::ops::Range<usize>> {
    let parts = progress.run.parts.iter().filter(|part| !part.laid);
    parts.map(|part| part.lines.clone()).collect()
}

/// What is laid out: one document, or several files one after another.
#[derive(Debug, Clone, Copy)]
pub enum Content<'a> {
    Document(&'a Document),
    Files(&'a [File]),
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
        if unit.header.is_some() {
            blocks.add(unit.number, Vec::new());
        }
        for (path, _) in unit.document.blocks() {
            blocks.add(unit.number, path);
        }
        let mut path = Vec::new();
        hide_front_matter(
            &mut blocks,
            unit.number,
            &unit.document.blocks,
            &mut path,
            inputs,
        );
    }
    blocks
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

/// Ends a layout: the pictures of reading mode that it did not show are
/// let go.
pub(super) fn end(inputs: &Inputs, documents: std::ops::Range<usize>) {
    inputs.images.end_notes(documents);
    if let Some(reading) = &inputs.reading {
        reading.pictures.borrow_mut().finish();
    }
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

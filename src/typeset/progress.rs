//! A layout made in steps: what it keeps between two steps, and the steps that
//! lay out the next pieces from where it stopped.
//!
//! [`advance`] lays out the next pieces and stops again, and what the next step
//! needs of the pen and the walk is kept in a [`Checkpoint`] that owns it. The
//! steps' stops are between two pieces, between two stretches of a code block
//! and between two pages of reading mode; a layout laid out to its end in one
//! step is the one the steps give. Some checkpoints are kept, so that a layout
//! can go back to one and be laid out from there again, as when an image
//! arrives.
//!
//! What the next step needs is a `Checkpoint`: the place of the walk, the pen's
//! state, whether the file's stack has something before, and the band of the
//! last line, which waits for the line that may come below it. The pen's state
//! is, for the cell layout, its reserved rows, its text cursor and the open
//! code block with its highlighter's state, and for reading mode, its held run
//! (kept as the place of its first block and how many follow), the margin and
//! whether a page of the run is laid. Checkpoints are kept at the start of
//! every stretch of a code block, before every page of a run of reading mode,
//! and about every 512 lines. `Progress::restart(line)` goes back to the last
//! one at or before a line, so that a layout that reads an image that arrives
//! is laid out again from its stretch, not from the top.
//!
//! The pieces are the driver's (`driver.rs`), who also owns the pens' trait;
//! the stretches that a layout only measures, and lays out near the view, are
//! `near.rs`'s. So are the pages of reading mode in a layout that lets them
//! go: the steps note each page the pen lays out as a part, keep the newest
//! laid out, and let go of the one before it once its lines are settled.

use std::ops::Range;

use crate::typeset::block::Blocks;
use crate::typeset::driver::{
    Basis, Content, Engine, Pen, Piece, Saved, Stack, Unit, end, stretch_done, units,
};
use crate::typeset::images::size::cell_size;
use crate::typeset::inputs::Inputs;
use crate::typeset::layout::{Derived, with_cells};
use crate::typeset::near::{Highlight, Kind, Part, keeps, let_page_go};
use crate::typeset::position::Pos;
use crate::typeset::reading::engine::Scale;
use crate::typeset::reading::pen::{Pixels, stretch_lines};
use crate::typeset::style::{Line, Loading};
use crate::typeset::walk::{Place, Walk};
use crate::typeset::wrap::width;

/// Where a layout in steps is, owned: what [`advance`] needs to go on from
/// it, and a restart goes back to.
#[derive(Debug, Clone)]
pub(super) struct Checkpoint {
    /// The file it is in, counted from the first shown.
    pub(super) file: usize,
    /// Whether the file has begun, which is when the blank line between it
    /// and the file before is laid.
    pub(super) started: bool,
    /// The piece the walk gives next.
    pub(super) place: Place,
    /// The lines laid out before it.
    pub(super) lines: usize,
    /// Whether the file's stack has something in it.
    pub(super) before: bool,
    /// Whether the piece before is a drawn PDF page (see `Stack::page`).
    pub(super) page: bool,
    /// How many of the lines have their bands settled: all but, perhaps, the
    /// last, which waits for the line that may come below it.
    pub(super) settled: usize,
    /// The band of the last line, as it was before it was settled, when it
    /// is not yet.
    pub(super) tail: Option<Box<Loading>>,
    pub(super) pen: Saved,
}

impl Checkpoint {
    /// The start of the file numbered `file`, `lines` lines in.
    pub(super) fn of_file(file: usize, lines: usize) -> Self {
        Self {
            file,
            started: false,
            place: Place::start(false),
            lines,
            before: false,
            page: false,
            settled: lines,
            tail: None,
            pen: Saved::default(),
        }
    }
}

/// The checkpoints of a layout in steps: where it is, and where it can go
/// back to.
#[derive(Debug)]
pub(super) struct Run {
    pub(super) now: Checkpoint,
    /// Earlier checkpoints, by the lines before them.
    pub(super) saved: Vec<Checkpoint>,
    /// What is not laid out yet starts at this place of the document, when
    /// something is not.
    pub(super) frontier: Option<Pos>,
    pub(super) done: bool,
    /// The stretches after the first of the code blocks laid out in
    /// stretches, in the order of the lines, when the layout measures.
    pub(super) parts: Vec<Part>,
    /// The pages made before the newest, by their number among `parts`,
    /// which are let go when their lines are settled.
    pub(super) behind: Vec<usize>,
    /// The rows of the pages let go since [`advance`] last gave them.
    pub(super) gone: Vec<std::ops::Range<usize>>,
    /// Whether the highlighting of the pen is where the whole code before
    /// it puts it: not after a stretch that was only measured.
    pub(super) truth: bool,
    pub(super) colours: Colours,
}

impl Run {
    /// A layout that is at `now`, where nothing after it is laid out.
    pub(super) fn at(now: Checkpoint) -> Self {
        Self {
            now,
            saved: Vec::new(),
            frontier: None,
            done: false,
            parts: Vec::new(),
            behind: Vec::new(),
            gone: Vec::new(),
            truth: true,
            colours: Colours::default(),
        }
    }
}

/// How far the highlighting of the stretches that are only measured is
/// known, and how well a guess does in this layout.
#[derive(Debug, Default)]
pub(super) struct Colours {
    /// The time spent taking the highlighting on from the top.
    pub(super) spent: std::time::Duration,
    /// The lines of code a guess was held against the highlighting from
    /// the top, and how many of them it coloured the same.
    pub(super) lines: usize,
    pub(super) equal: usize,
    /// No stretch before this one has its highlighting to take on.
    pub(super) next: usize,
}

impl Colours {
    /// Whether a stretch whose highlighting is not known is highlighted
    /// from a guess: when enough lines were compared and nearly all of them
    /// were the same.
    pub(super) fn guesses(&self) -> bool {
        self.lines >= GUESS_LINES && self.equal * 100 >= self.lines * GUESS_PERCENT
    }
}

/// The lines a guess is held against the highlighting from the top before
/// guesses are used, and the share of them, in percent, that must be the
/// same.
const GUESS_LINES: usize = 1000;
const GUESS_PERCENT: usize = 99;

/// What a layout in steps keeps between its steps besides its lines.
#[derive(Debug)]
pub(crate) struct Progress {
    pub(super) derived: Derived,
    /// The number the keys of the first document's images carry.
    pub(super) first: usize,
    /// The number of the first file.
    pub(super) at: usize,
    /// The source lines of a stretch of a code block.
    pub(super) size: usize,
    /// Whether the stretches between the first and the last of a code
    /// block are only measured, until [`Laid::show`] lays them out.
    pub(super) measure: bool,
    /// Whether, when it measures, the pages of reading mode it lays out are
    /// let go but the newest, until [`Laid::show`] lays them out again.
    pub(super) pages: bool,
    /// The lines the view is near, as far as it is known while the layout
    /// is laid out: a page near them is not let go as the next page is made.
    pub(super) near: Option<std::ops::Range<usize>>,
    pub(super) run: Run,
}

impl Progress {
    /// A layout with nothing laid out, of the files from `at` on, the keys of
    /// the images of the first carrying `first`, and a code block of more
    /// than `size` lines cut in stretches of `size` lines. `documents` are
    /// the numbers of every file laid out, which reading mode's copies are
    /// told of.
    pub(super) fn begin(
        inputs: &Inputs,
        (first, at): (usize, usize),
        size: usize,
        documents: std::ops::Range<usize>,
    ) -> Self {
        begin_pictures(inputs, documents);
        // Reading mode cuts a code block of more than a page, whatever the
        // cell layout's stretch is.
        let size = match Engine::of(inputs) {
            Engine::Pixels(_) => stretch_lines(inputs),
            Engine::Cells => size,
        };
        Self {
            derived: Derived::new(inputs),
            first,
            at,
            size,
            measure: false,
            pages: false,
            near: None,
            run: Run::at(Checkpoint::of_file(0, 0)),
        }
    }

    /// Has the stretches between the first and the last of a large code block
    /// only measured, from the next step on.
    pub(super) fn measures(&mut self) {
        self.measure = true;
    }

    /// Lets go of the pages of reading mode it lays out but the newest, when
    /// it measures, from the next step on.
    pub(super) fn lets_pages_go(&mut self) {
        self.pages = true;
    }

    /// Keeps the pages of reading mode that are near the lines `near` laid
    /// out as the layout goes on, where it lets go of the pages it lays out.
    pub(super) fn keeps_near(&mut self, near: std::ops::Range<usize>) {
        self.near = Some(near);
    }

    /// The number of the first file.
    pub(super) fn first_file(&self) -> usize {
        self.at
    }

    /// The lines before the last stretch of the lone block of a whole
    /// layout, where a block that grew is laid out again from: the layout
    /// is back at the checkpoint at its start.
    pub(super) fn last_stretch(&self) -> Option<usize> {
        let saved = &self.run.saved;
        let last = saved
            .iter()
            .rfind(|saved| saved.file == 0 && saved.started && saved.place.is_at(&[0]));
        last.map(|saved| saved.lines)
    }

    /// Whether the layout is whole.
    pub(crate) fn is_done(&self) -> bool {
        self.run.done
    }

    /// The first place of the document that is not laid out, `None` when
    /// all is.
    pub(crate) fn frontier(&self) -> Option<&Pos> {
        self.run.frontier.as_ref()
    }

    /// Takes the layout back to the last checkpoint at or before `line`:
    /// `lines`, the lines laid out so far, lose those after it. The first
    /// checkpoint is the start of the first file.
    pub(crate) fn restart(&mut self, lines: &mut Vec<Line>, content: Content, line: usize) {
        let shown = units(content, self.first, self.at);
        let run = &mut self.run;
        let at = run.saved.iter().rposition(|saved| saved.lines <= line);
        let mut now = match at {
            Some(at) => {
                run.saved.truncate(at + 1);
                run.saved[at].clone()
            }
            None => Checkpoint::of_file(0, 0),
        };
        lines.truncate(now.lines);
        // The stretches from there on are measured again; the highlighting
        // is known there if it was at the stretch that started there.
        let kept = run
            .parts
            .partition_point(|part| part.from.lines < now.lines);
        // The pen of a checkpoint inside a measured block has the
        // highlighting of the last stretch that was laid out, not its own:
        // it goes on from what is known of the stretch that starts there.
        let known = (run.parts.get(kept))
            .filter(|part| part.from.lines == now.lines)
            .and_then(Part::highlight)
            .map(|highlight| highlight.truth.clone());
        match known {
            Some(Some(truth)) => (now.pen, run.truth) = (truth, true),
            Some(None) => run.truth = false,
            None => run.truth = true,
        }
        run.parts.truncate(kept);
        run.behind.retain(|&behind| behind < kept);
        run.colours.next = run.colours.next.min(kept);
        if let Some(tail) = &now.tail
            && let Some(last) = lines.last_mut()
        {
            last.loading = Some(tail.clone());
        }
        run.frontier = frontier_after(&shown, &now);
        run.now = now;
        run.done = false;
    }
}

/// Tells reading mode's copies of the pictures that the documents numbered
/// `documents` are about to be laid out with `inputs`.
pub(super) fn begin_pictures(inputs: &Inputs, documents: Range<usize>) {
    if let Some(reading) = &inputs.reading {
        let (width, cell) = (inputs.caps.width, cell_size(&inputs.caps));
        let scale = Scale {
            cell,
            zoom: inputs.zoom,
            width,
            wide: reading.wide,
        };
        reading.pictures.borrow_mut().begin(scale, documents);
    }
}

/// How many lines the layout lays out between two checkpoints it keeps, at
/// least, and the start of every stretch of a code block is one.
const KEPT_EVERY: usize = 512;

/// Lays out `content`, which is what `progress` was begun with, from where
/// the layout stopped, until `lines` has `until` lines or it is whole, with
/// `inputs` and the blocks in `blocks`. The rows of the pages it let go, in
/// order: those that were laid out before it began are among them.
pub(super) fn advance(
    progress: &mut Progress,
    content: Content,
    inputs: &Inputs,
    blocks: &mut Blocks,
    lines: &mut Vec<Line>,
    until: usize,
) -> Vec<std::ops::Range<usize>> {
    let shown = units(content, progress.first, progress.at);
    lay(progress, &shown, inputs, (blocks, lines), until);
    let run = &mut progress.run;
    if run.now.file >= shown.len() && !run.done {
        run.done = true;
        run.frontier = None;
    } else if !run.done {
        run.frontier = frontier_after(&shown, &run.now);
    }
    std::mem::take(&mut run.gone)
}

/// The work of [`advance`], for the files `shown` of the layout, which may be
/// the first of more: lays them out from where `progress` is until there are
/// `until` lines or they are all laid out.
pub(super) fn lay(
    progress: &mut Progress,
    shown: &[Unit],
    inputs: &Inputs,
    (blocks, lines): (&mut Blocks, &mut Vec<Line>),
    until: usize,
) {
    while !progress.run.done && lines.len() < until {
        let Some(unit) = shown.get(progress.run.now.file) else {
            break;
        };
        if !progress.run.now.started {
            // The start of a file is a checkpoint to go back to.
            let start = progress.run.now.clone();
            keep(&mut progress.run, start);
            let now = &mut progress.run.now;
            if now.file > 0 {
                lines.push(Line::blank());
                now.lines += 1;
                now.settled = now.lines;
            }
            now.started = true;
            now.place = Place::start(unit.header.is_some());
        }
        let walk = Walk::new(unit.header, &unit.document.blocks, progress.size);
        let numbers = (unit.number, unit.keys);
        let run = &mut progress.run;
        let to = (
            until,
            progress.measure,
            progress.pages,
            progress.near.clone(),
        );
        let finished =
            with_cells(
                inputs,
                &progress.derived,
                numbers,
                blocks,
                |cells| match Engine::of(inputs) {
                    Engine::Cells => step(cells, &walk, run, lines, to),
                    Engine::Pixels(reading) => {
                        step(Pixels::new(cells, reading), &walk, run, lines, to)
                    }
                },
            );
        if finished {
            // What the file did not say again goes now: the notes of a file
            // that is laid out again apart from the others end with it too.
            end(inputs, unit.keys..unit.keys + 1);
            let next = run.now.file + 1;
            run.now = Checkpoint::of_file(next, lines.len());
        }
    }
}

/// Where what is not laid out starts in the document, for the checkpoint
/// `now`, which is not the last: the first block reading mode holds, or the
/// piece the walk gives next, or the start of the next file.
pub(super) fn frontier_after(shown: &[Unit], now: &Checkpoint) -> Option<Pos> {
    let unit = shown.get(now.file)?;
    let walk = Walk::new(unit.header, &unit.document.blocks, usize::MAX);
    if let Some((first, _)) = &now.pen.held {
        return walk.pos(first, unit.number);
    }
    let at = match now.started {
        true => now.place.clone(),
        false => Place::start(unit.header.is_some()),
    };
    // A file whose last piece is laid is not done until the walk is asked
    // for another, so what is not laid is the start of the next file.
    walk.pos(&at, unit.number).or_else(|| {
        (shown[now.file + 1..].iter()).find_map(|next| match next.header {
            Some(_) => Some(Pos::block(next.number, &[])),
            None => (!next.document.blocks.is_empty()).then(|| Pos::block(next.number, &[0])),
        })
    })
}

/// Keeps the checkpoint `at`, unless the last kept one is the same place.
fn keep(run: &mut Run, at: Checkpoint) {
    let same = run.saved.last().is_some_and(|last| {
        (last.file, last.started, last.lines) == (at.file, at.started, at.lines)
            && last.place == at.place
    });
    if !same {
        run.saved.push(at);
    }
}

/// Keeps the checkpoint of `pen` at `at` in the file `file`, when `stretch`
/// says a stretch starts here or a page is about to be laid out, or `lines`
/// has grown by `KEPT_EVERY` since the last one kept.
fn kept<'d>(
    run: &mut Run,
    pen: &impl Pen<'d>,
    (file, at): (usize, &Place),
    (lines, stack, settled): (&[Line], &Stack, usize),
    stretch: bool,
) {
    let far = (run.saved.last()).is_none_or(|last| lines.len() >= last.lines + KEPT_EVERY);
    if far || stretch {
        keep(run, checkpoint(pen, (file, at), (lines, stack, settled)));
    }
}

/// The checkpoint of `pen` at `at` in the file `file`, after `lines`, with
/// `stack` empty and `settled` lines settled.
fn checkpoint<'d>(
    pen: &impl Pen<'d>,
    (file, at): (usize, &Place),
    (lines, stack, settled): (&[Line], &Stack, usize),
) -> Checkpoint {
    Checkpoint {
        file,
        started: true,
        place: at.clone(),
        lines: lines.len(),
        before: stack.before,
        page: stack.page,
        settled,
        tail: lines.get(settled).and_then(|line| line.loading.clone()),
        pen: pen.save(),
    }
}

/// Lays out the file `walk` is of with `pen`, from the checkpoint `run` is
/// at, until `lines` has `until` lines. Whether the file is whole. `run` is
/// at where it stopped. When it `measure`s and lets `pages` go, each page
/// the pen lays out is a part, and the pages before the newest are let go
/// once their lines are settled.
fn step<'d>(
    mut pen: impl Pen<'d>,
    walk: &Walk<'d>,
    run: &mut Run,
    lines: &mut Vec<Line>,
    (until, measure, pages, near): (usize, bool, bool, Option<std::ops::Range<usize>>),
) -> bool {
    let from = run.now.clone();
    pen.restore(&from.pen, walk);
    let mut stack = Stack::after(lines.len(), from.before, from.page);
    let (mut at, mut settled) = (from.place, from.settled);
    let mut finished = false;
    let pages = measure && pages;
    loop {
        lines.append(&mut stack.lines);
        stack.base = lines.len();
        settle(lines, &mut settled, false);
        if pages {
            let_behind_go(run, lines, settled, near.as_ref());
        }
        // A step does not stop with the band of its last line waiting for
        // the line below it: the lines it leaves are those of the whole
        // layout. It lays out one more piece instead.
        let waiting = settled < lines.len();
        if lines.len() >= until && !waiting {
            break;
        }
        let want = if waiting {
            until.max(lines.len() + 1)
        } else {
            until
        };
        // A run that reading mode holds is laid out a page at a time, with a
        // checkpoint before each page.
        let one_more = want.min(lines.len() + 1);
        let place = (from.file, &at);
        let Some((piece, next)) = walk.next(&at, |block| pen.cuts(block)) else {
            let at = (&lines[..], settled, one_more);
            if cut_kept(&mut pen, run, (place, at), &mut stack, (measure, pages)) {
                finished = true;
                break;
            }
            continue;
        };
        if !pen.holds(&piece) {
            // What the cut lays out is stacked before the piece is.
            let at = (&lines[..], settled, one_more);
            if !cut_kept(&mut pen, run, (place, at), &mut stack, (measure, pages))
                || !stack.lines.is_empty()
            {
                continue;
            }
        }
        kept(
            run,
            &pen,
            (from.file, &at),
            (lines, &stack, settled),
            piece.shape.ends().is_some(),
        );
        if piece.shape.ends().is_some() {
            stretch_done();
        }
        match piece.shape.ends() {
            Some((first, _)) if measure && pen.measures() && !first => {
                let start = Checkpoint {
                    file: from.file,
                    started: true,
                    place: at.clone(),
                    lines: lines.len(),
                    before: stack.before,
                    page: stack.page,
                    settled,
                    tail: None,
                    pen: pen.save(),
                };
                part(&mut pen, run, piece, start, &mut stack);
            }
            Some((first, _)) => {
                run.truth = first;
                pen.piece(piece, &mut stack);
            }
            None => pen.piece(piece, &mut stack),
        }
        at = next;
    }
    lines.append(&mut stack.lines);
    settle(lines, &mut settled, finished);
    if pages {
        let_behind_go(run, lines, settled, near.as_ref());
    }
    let tail = lines.get(settled).and_then(|line| line.loading.clone());
    run.now = Checkpoint {
        file: from.file,
        started: true,
        place: at,
        lines: lines.len(),
        before: stack.before,
        page: stack.page,
        settled,
        tail,
        pen: pen.save(),
    };
    finished
}

/// Keeps the checkpoint before a cut, at the place `place` after `lines` of
/// which `settled` are settled, as [`kept`] does when the pen holds pieces,
/// and cuts `pen`'s flow into `stack` until it has `until` lines, as [`cut`]
/// does: the pages it lays out are noted in `run` when the layout lets
/// `pages` go. Whether the pen holds nothing now.
fn cut_kept<'d>(
    pen: &mut impl Pen<'d>,
    run: &mut Run,
    (place, (lines, settled, until)): ((usize, &Place), (&[Line], usize, usize)),
    stack: &mut Stack,
    (measure, pages): (bool, bool),
) -> bool {
    let pending = pen.pending();
    kept(run, pen, place, (lines, stack, settled), pending);
    let start = checkpoint(pen, place, (lines, stack, settled));
    let done = cut(pen, stack, until, measure);
    note_pages(run, stack, &start, pages);
    done
}

/// Cuts `pen`'s flow, as [`Pen::cut`] says, or as [`Pen::cut_measured`] says
/// in a layout that `measure`s.
fn cut<'d>(pen: &mut impl Pen<'d>, stack: &mut Stack, until: usize, measure: bool) -> bool {
    match measure {
        true => pen.cut_measured(stack, until),
        false => pen.cut(stack, until),
    }
}

/// Notes the pages that `stack` says the pen laid out, from the layout at
/// `start`, as parts of `run`, when the layout lets `pages` go: the newest
/// stays laid out, and the one that was newest before it is let go when its
/// lines are settled. The stack is told of no page any more.
fn note_pages(run: &mut Run, stack: &mut Stack, start: &Checkpoint, pages: bool) {
    let laid = std::mem::take(&mut stack.pages);
    let windows = std::mem::take(&mut stack.windows);
    if !pages {
        return;
    }
    debug_assert!(laid.len() <= 1, "a cut of the steps lays one page");
    for (page, window) in laid.into_iter().zip(windows) {
        let newest = (run.parts.iter())
            .rposition(|part| part.last && matches!(part.kind, Kind::Page { .. }));
        if let Some(newest) = newest {
            run.parts[newest].last = false;
            run.behind.push(newest);
        }
        run.parts.push(Part {
            lines: start.lines..page.end,
            from: start.clone(),
            last: true,
            laid: true,
            kind: Kind::Page {
                rows: page.len(),
                window,
                record: None,
            },
        });
    }
}

/// Lets go of the pages of `run` behind the newest whose lines are among the
/// first `settled` of `lines`, which are settled: the band of a page's last
/// line may wait for the line below it. A page near the lines `near`, where
/// the view is, stays laid out: `show` lets it go when the view is away.
fn let_behind_go(run: &mut Run, lines: &mut [Line], settled: usize, near: Option<&Range<usize>>) {
    let mut waiting = Vec::new();
    for index in std::mem::take(&mut run.behind) {
        let part = &mut run.parts[index];
        if part.lines.end > settled {
            waiting.push(index);
        } else if near.is_some_and(|near| keeps(&part.lines, near)) {
            continue;
        } else if let Some(rows) = let_page_go(part, lines) {
            run.gone.push(rows);
        }
    }
    run.behind = waiting;
}

/// Stacks `piece`, a stretch of a code block after its first, in a layout
/// that measures, and notes it in `run`: it is only measured, unless it is
/// the last of its block, which is laid out, without colours when what is
/// before it was only measured. `start` is the layout at its start.
fn part<'d>(
    pen: &mut impl Pen<'d>,
    run: &mut Run,
    piece: Piece<'d>,
    start: Checkpoint,
    stack: &mut Stack,
) {
    let Some((_, last)) = piece.shape.ends() else {
        return pen.piece(piece, stack);
    };
    // A block that is not highlighted has nothing to know.
    let known = run.truth || !start.pen.cells.highlighted();
    let truth = known.then(|| start.pen.clone());
    let basis = match known {
        true => Basis::True,
        false => Basis::Plain,
    };
    if last {
        pen.colour(basis);
    }
    match last {
        true => pen.piece(piece, stack),
        false => pen.measure(piece, stack),
    }
    run.truth = false;
    run.parts.push(Part {
        lines: start.lines..stack.len(),
        from: start,
        last,
        laid: last,
        kind: Kind::Stretch(Box::new(Highlight { basis, truth })),
    });
}

/// Puts each band in `lines` from `settled` on where it is drawn: on the
/// blank line after its block when there is one, a little below its top, so
/// that the band takes no row and nothing moves when the image comes;
/// otherwise over the bottom of the block's last line. It starts where the
/// block's text or image does. The last line's band waits for the line that
/// may come below it, unless `end`: then none does. `settled` is how many
/// lines are done.
fn settle(lines: &mut [Line], settled: &mut usize, end: bool) {
    let mut index = *settled;
    while index < lines.len() {
        if lines[index].loading.is_none() {
            index += 1;
            continue;
        }
        if index + 1 == lines.len() && !end {
            break;
        }
        let Some(mut loading) = lines[index].loading.take() else {
            continue;
        };
        let line = &lines[index];
        let mut indent = width(&line.lead);
        if line.image.is_some() {
            indent += width(&line.spans);
        }
        let blank = (lines.get(index + 1)).is_some_and(|below| {
            below.is_blank() && below.lead.is_empty() && below.block.is_none()
        });
        let at = if blank { index + 1 } else { index };
        loading.above += usize::from(blank);
        if let Some(band) = &mut loading.band {
            (band.indent, band.low) = (indent + band.indent, !blank);
        }
        lines[at].loading = Some(loading);
        index = at + 1;
    }
    *settled = index;
}

#[cfg(test)]
mod tests;

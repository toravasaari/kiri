//! What a layout in steps lays out near the view and lets go of far from it:
//! the stretches of a large block and the pages of reading mode.
//!
//! A layout that measures gives the stretches of a large code block after its
//! first only lines of the right height, which stand in the place of the
//! stretch's own. `show` lays out those among the lines near the view and has
//! those far from it measured again, `work` colours and lays out in the
//! background what is left to do for a reader whose view is among the lines
//! `near`, and `pending` tells whether there is any. No line moves, as a
//! stretch has as many lines either way.
//!
//! A stretch is a `Part`, with the checkpoint at its start, which `Parts`
//! lays it out again from, by the piece of the walk that is the stretch. A
//! page of reading mode is a part too, of another kind: it is no piece of the
//! walk, and is laid out again by the pen's `cut` from the pen's state at its
//! start. A page that is let go gives its rows up for lines that stand in
//! their place, with a record of what they showed (`locate/page.rs`), which
//! also keeps how far its bands were scrolled, to show them so again.
//!
//! The last stretch of a block is always laid out, and so is the newest page
//! a layout made, whose last line's band may still wait for the line below.

use crate::typeset::block::Blocks;
use crate::typeset::driver::{
    Basis, Colouring, Content, Engine, Pen, Piece, Saved, Stack, stretch_done, units,
};
use crate::typeset::inputs::Inputs;
use crate::typeset::layout::with_cells;
use crate::typeset::locate::page::PageRecord;
use crate::typeset::progress::{Checkpoint, Progress, pages_gone};
use crate::typeset::reading::engine;
use crate::typeset::reading::pen::Pixels;
use crate::typeset::style::Line;
use crate::typeset::walk::Walk;
use std::ops::Range;
use std::rc::Rc;

/// A part of a layout that measures: its lines are laid out, or only
/// measured, as many. What any pen's part has is its lines and whether they
/// are laid out; a stretch of a code block after its first also has the
/// highlighting, and a page of reading mode the record of it while it is let
/// go.
#[derive(Debug)]
pub(super) struct Part {
    /// Its lines in the layout: for a page, the blank line before it too,
    /// when the stack set it off with one.
    pub(super) lines: std::ops::Range<usize>,
    /// The layout at its start, with the pen as it was then.
    pub(super) from: Checkpoint,
    /// Whether it is the last of its block, or the newest page made, which
    /// is always laid out.
    pub(super) last: bool,
    /// Whether its lines are laid out.
    pub(super) laid: bool,
    pub(super) kind: Kind,
}

/// What a part is, and what it needs besides its lines.
#[derive(Debug)]
pub(super) enum Kind {
    /// A stretch of a code block after its first, a piece of the walk, with
    /// how it is highlighted and what it needs of what is before it.
    Stretch(Box<Highlight>),
    /// A page of reading mode, its last `rows` lines, which the pen's `cut`
    /// lays out again; while it is let go, the record of it.
    Page {
        rows: usize,
        /// The blocks the pen handed the layout of pages when it laid the
        /// page out in the call that made it, to lay it out again in one.
        window: usize,
        record: Option<Rc<PageRecord>>,
    },
}

/// The highlighting of a stretch of a code block after its first.
#[derive(Debug)]
pub(super) struct Highlight {
    /// How its lines are highlighted, when they are laid out.
    pub(super) basis: Basis,
    /// The pen at its start with the highlighting where the code before it
    /// puts it, when that is known. A block that is not highlighted always
    /// knows.
    pub(super) truth: Option<Saved>,
}

impl Part {
    /// The pen at its start with the highlighting where the code before it
    /// puts it, when it has highlighting and that is known.
    pub(super) fn truth(&self) -> Option<&Saved> {
        self.highlight()?.truth.as_ref()
    }

    /// How a stretch of a code block is highlighted; `None` for a page.
    pub(super) fn highlight(&self) -> Option<&Highlight> {
        match &self.kind {
            Kind::Stretch(highlight) => Some(highlight.as_ref()),
            Kind::Page { .. } => None,
        }
    }

    /// Whether it is only measured, or laid out with less colour than `best`.
    fn wants(&self, best: Basis) -> bool {
        let basis = self.highlight().map(|highlight| highlight.basis);
        !self.laid || basis.is_some_and(|basis| basis < best)
    }
}

/// Puts `new` in the place of `line`, which keeps the bands of the images it
/// has loading: those are settled as they were.
fn put_in_place(line: &mut Line, new: Line) {
    let loading = line.loading.take();
    *line = new;
    line.loading = loading;
}

/// Lets go of the page that `part` is, among `lines`: its rows give way to
/// lines that stand in their place, with the record of what they showed and
/// how its bands are scrolled. The bands of images loading that the rows
/// carry stay on them, settled as they were. The rows, when it was a page
/// laid out; nothing changes for one that is not.
pub(super) fn let_page_go(part: &mut Part, lines: &mut [Line]) -> Option<std::ops::Range<usize>> {
    let Kind::Page { rows, record, .. } = &mut part.kind else {
        return None;
    };
    let page = part.lines.end - *rows..part.lines.end;
    let made = Rc::new(PageRecord::of(&lines[page.clone()])?);
    let stand_ins = PageRecord::stand_ins(Rc::clone(&made), &lines[page.clone()]);
    for (line, stand_in) in lines[page.clone()].iter_mut().zip(stand_ins) {
        put_in_place(line, stand_in);
    }
    *record = Some(made);
    part.laid = false;
    Some(page)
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
    /// Runs `with` with the pen of the layout's engine, whichever it is, where
    /// `from` puts it, and the walk of the part's file.
    fn with_pen<T>(
        &mut self,
        index: usize,
        from: &Saved,
        with: impl for<'d> FnOnce(&mut dyn Pen<'d>, &Walk<'d>) -> Option<T>,
    ) -> Option<T> {
        let progress = &*self.progress;
        let part = &progress.run.parts[index];
        let shown = units(self.content, progress.first, progress.at);
        let unit = shown.get(part.from.file)?;
        let walk = Walk::new(unit.header, &unit.document.blocks, progress.size);
        let numbers = (unit.number, unit.keys);
        let inputs = self.inputs;
        with_cells(
            inputs,
            &progress.derived,
            numbers,
            self.blocks,
            |cells| match Engine::of(inputs) {
                Engine::Cells => {
                    let mut pen = cells;
                    Pen::restore(&mut pen, from, &walk);
                    with(&mut pen, &walk)
                }
                Engine::Pixels(reading) => {
                    let mut pen = Pixels::new(cells, reading);
                    Pen::restore(&mut pen, from, &walk);
                    with(&mut pen, &walk)
                }
            },
        )
    }

    /// Runs `with` with the pen where `from` puts it, at the piece that the
    /// stretch numbered `index` is.
    fn with_piece<T>(
        &mut self,
        index: usize,
        from: &Saved,
        with: impl for<'d> FnOnce(&mut dyn Pen<'d>, Piece<'d>) -> T,
    ) -> Option<T> {
        let place = self.progress.run.parts[index].from.place.clone();
        self.with_pen(index, from, |pen, walk| {
            let (piece, _) = walk.next(&place, |block| pen.cuts(block))?;
            Some(with(pen, piece))
        })
    }

    /// Lays the stretch numbered `index` out, highlighted as `basis` says,
    /// in the place of its lines, as many. A stretch whose highlighted
    /// lines are not as many as were measured is laid out without colours,
    /// which is how it was measured.
    fn lay(&mut self, index: usize, basis: Basis) {
        match self.progress.run.parts[index].kind {
            Kind::Stretch(_) => self.lay_as(index, basis, basis),
            Kind::Page { .. } => self.relay(index),
        }
    }

    /// [`Parts::lay`], noting the stretch as highlighted as `noted` says:
    /// what was asked for, also when it could not be done, so that it is
    /// not asked for again.
    fn lay_as(&mut self, index: usize, basis: Basis, noted: Basis) {
        let part = &self.progress.run.parts[index];
        let from = match (basis, part.truth()) {
            (Basis::True, Some(truth)) => truth.clone(),
            _ => part.from.pen.clone(),
        };
        let (range, start) = (part.lines.clone(), part.from.lines);
        stretch_done();
        let laid = self.with_piece(index, &from, |pen, piece| {
            Pen::colour(pen, basis);
            let mut stack = Stack::after(start, true);
            Pen::piece(pen, piece, &mut stack);
            (stack.lines, Pen::save(pen))
        });
        let Some((laid, after)) = laid else {
            self.note(index, noted);
            return;
        };
        if laid.len() != range.len() && basis != Basis::Plain {
            return self.lay_as(index, Basis::Plain, noted);
        }
        debug_assert_eq!(laid.len(), range.len(), "a stretch has the lines measured");
        self.replace(range, laid);
        self.note(index, noted);
        let parts = &mut self.progress.run.parts;
        let (end, last) = (parts[index].lines.end, parts[index].last);
        if basis == Basis::True
            && !last
            && let Some(next) = parts.get_mut(index + 1)
            && next.from.lines == end
            && let Kind::Stretch(highlight) = &mut next.kind
            && highlight.truth.is_none()
        {
            highlight.truth = Some(after);
        }
    }

    /// Puts `laid` in the place of the lines `range`, as many. The bands that
    /// are settled stay where they are.
    fn replace(&mut self, range: std::ops::Range<usize>, laid: Vec<Line>) {
        let block = self.lines[range.start].block;
        let mut laid = laid.into_iter();
        for line in &mut self.lines[range] {
            let new = laid.next().unwrap_or_else(|| Line {
                block,
                inner: block,
                ..Line::blank()
            });
            put_in_place(line, new);
        }
    }

    /// Lays the page numbered `index`, which no piece of the walk stands for,
    /// out again in the place of its lines, as many: the pen is put where the
    /// part's checkpoint has it, and cut as far as the part's end. Its bands
    /// are scrolled and selected as they were when it was let go. A page
    /// that cannot be laid out is noted as laid all the same, as a stretch
    /// is, so that it is not asked for again.
    fn relay(&mut self, index: usize) {
        let part = &self.progress.run.parts[index];
        let (range, start) = (part.lines.clone(), part.from.lines);
        let (before, from) = (part.from.before, part.from.pen.clone());
        let window = match part.kind {
            Kind::Page { window, .. } => window,
            Kind::Stretch(_) => 0,
        };
        let made = self.with_pen(index, &from, |pen, _| {
            let mut stack = Stack::after(start, before);
            pen.start_with(window);
            pen.cut(&mut stack, range.end);
            Some(stack.lines)
        });
        let part = &mut self.progress.run.parts[index];
        part.laid = true;
        let Some(mut made) = made else {
            return;
        };
        debug_assert_eq!(made.len(), range.len(), "a part is made the same");
        if let Kind::Page { record, .. } = &mut part.kind
            && let Some(record) = record.take()
        {
            let first = made.len().saturating_sub(record.rows());
            for band in record.bands() {
                let rows = first + band.rows.start..(first + band.rows.end).min(made.len());
                if (band.offset, band.selected) != (0, false) {
                    engine::set_band(&mut made[rows], band.offset, band.selected);
                }
            }
        }
        self.replace(range, made);
    }

    /// Notes the stretch numbered `index` as laid out, and as highlighted as
    /// `noted` says.
    fn note(&mut self, index: usize, noted: Basis) {
        let part = &mut self.progress.run.parts[index];
        part.laid = true;
        if let Kind::Stretch(highlight) = &mut part.kind {
            highlight.basis = noted;
        }
    }

    /// Has the lines of the stretch numbered `index` only measured again, or
    /// lets go of the page it is. Whether its lines changed.
    fn let_go(&mut self, index: usize) -> bool {
        if let Kind::Page { .. } = self.progress.run.parts[index].kind {
            let gone = let_page_go(&mut self.progress.run.parts[index], self.lines);
            if let Some(rows) = &gone {
                pages_gone(self.inputs, std::slice::from_ref(rows));
            }
            return gone.is_some();
        }
        let part = &self.progress.run.parts[index];
        let (range, start, from) = (part.lines.clone(), part.from.lines, part.from.pen.clone());
        stretch_done();
        let measured = self.with_piece(index, &from, |pen, piece| {
            let mut stack = Stack::after(start, true);
            Pen::measure(pen, piece, &mut stack);
            stack.lines
        });
        let Some(measured) = measured else {
            return false;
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
        true
    }

    /// How the stretch numbered `index` is best highlighted now: from what
    /// is before it when that is known, from a guess when guesses do well
    /// in this layout, and otherwise not at all.
    fn best(&self, index: usize) -> Basis {
        let run = &self.progress.run;
        match (run.parts[index].truth(), run.colours.guesses()) {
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
            part.truth().is_some()
                && !part.last
                && next.truth().is_none()
                && next.from.lines == part.lines.end
        })
    }

    /// Takes the highlighting on over the stretch numbered `index`, to the
    /// stretch after it, and holds a guess against it on the way. The time
    /// it takes is measured on the clock `now`.
    fn carry(&mut self, index: usize, now: &dyn Fn() -> std::time::Instant) {
        let part = &self.progress.run.parts[index];
        let (Some(truth), rows) = (part.truth().cloned(), part.lines.len()) else {
            return;
        };
        let started = now();
        let carried = self.with_piece(index, &truth, |pen, piece| {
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
        if let Kind::Stretch(highlight) = &mut run.parts[index + 1].kind {
            highlight.truth = Some(after);
        }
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
                parts[index].wants(best).then_some((index, best))
            })
    }
}

/// How many lines from the lines that are wanted a stretch that is laid out
/// stays so, before its lines are only measured again. A page stays laid
/// out while any of its rows is this near, so the page that holds the view
/// stays, and the pages on each side while they are close.
const KEPT_NEAR: usize = 2048;

/// Whether a part of `lines` stays laid out for a view near the lines
/// `near`: when any of its rows is within [`KEPT_NEAR`] of them.
pub(super) fn keeps(lines: &Range<usize>, near: &Range<usize>) -> bool {
    let far = near.start.saturating_sub(KEPT_NEAR)..near.end.saturating_add(KEPT_NEAR);
    lines.start < far.end && far.start < lines.end
}

/// How many lines past the lines that are wanted the stretches are laid
/// out in the background, so that a reader who reads on meets them laid
/// out and coloured.
const AHEAD: usize = 256;

/// Lays out the stretches of `lines` that are only measured and hold a line
/// of `near`, without colours when they are highlighted, which takes no
/// time: [`work`] colours them, and the pages of reading mode let go that
/// hold one. The stretches far from `near` are only measured again, and the
/// pages far from it let go. No line moves: a stretch or a page has as many
/// lines either way. The lines that changed, by stretch or page.
pub(super) fn show(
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
        } else if part.laid && !part.last && !holds(&far) && parts.let_go(index) {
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
pub(super) fn work(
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
pub(super) fn pending(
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
    let best = |part: &Part| match (part.truth(), run.colours.guesses()) {
        (Some(_), _) => Basis::True,
        (None, true) => Basis::Guess,
        (None, false) => Basis::Plain,
    };
    let mut to_colour = near.filter(|part| part.wants(best(part)));
    let carries = run.colours.spent < budget
        && (run.parts[run.colours.next.min(run.parts.len())..].windows(2)).any(|pair| {
            pair[0].truth().is_some()
                && !pair[0].last
                && pair[1].truth().is_none()
                && pair[1].from.lines == pair[0].lines.end
        });
    to_colour.next().is_some() || carries
}

/// The lines of `progress`'s layout that are only measured, by stretch.
pub(super) fn measured(progress: &Progress) -> Vec<std::ops::Range<usize>> {
    let parts = progress.run.parts.iter().filter(|part| !part.laid);
    parts.map(|part| part.lines.clone()).collect()
}

#[cfg(test)]
mod tests;

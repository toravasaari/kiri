//! What a layout in steps lays out near the view and lets go of far from it:
//! the stretches of a large block that are only measured until they are wanted.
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
//! part with no highlighting is not a piece of the walk, as a page of reading
//! mode is not: it is laid out again by the pen's `cut` from the pen's state
//! at its start, and let go by `cut_measured`.

use crate::typeset::block::Blocks;
use crate::typeset::driver::{
    Basis, Colouring, Content, Engine, Pen, Piece, Saved, Stack, stretch_done, units,
};
use crate::typeset::inputs::Inputs;
use crate::typeset::layout::with_cells;
use crate::typeset::progress::{Checkpoint, Progress};
use crate::typeset::reading::pen::Pixels;
use crate::typeset::style::Line;
use crate::typeset::walk::Walk;

/// A part of a layout that measures: its lines are laid out, or only
/// measured, as many. What any pen's part has is its lines and whether they
/// are laid out; a stretch of a code block after its first also has the
/// highlighting.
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
    /// How a stretch of a code block is highlighted, and what it needs of
    /// what is before it. A part with none is not a piece of the walk: it
    /// is laid out again by the pen's `cut` from the pen's state at its start,
    /// as a page of reading mode is.
    pub(super) highlight: Option<Highlight>,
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
        self.highlight.as_ref()?.truth.as_ref()
    }

    /// Whether it is only measured, or laid out with less colour than `best`.
    fn wants(&self, best: Basis) -> bool {
        let basis = self.highlight.as_ref().map(|highlight| highlight.basis);
        !self.laid || basis.is_some_and(|basis| basis < best)
    }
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
        match self.progress.run.parts[index].highlight {
            Some(_) => self.lay_as(index, basis, basis),
            None => self.relay(index, false),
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
            && let Some(highlight) = &mut next.highlight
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
            let loading = line.loading.take();
            *line = laid.next().unwrap_or_else(|| Line {
                block,
                inner: block,
                ..Line::blank()
            });
            line.loading = loading;
        }
    }

    /// Lays the part numbered `index`, which no piece of the walk stands for,
    /// out again in the place of its lines, as many, or has them only measured
    /// again when `measured`: the pen is put where the part's checkpoint has
    /// it, and cut, by `cut` or by `cut_measured`, as far as the part's end.
    fn relay(&mut self, index: usize, measured: bool) {
        let part = &self.progress.run.parts[index];
        let (range, start) = (part.lines.clone(), part.from.lines);
        let (before, from) = (part.from.before, part.from.pen.clone());
        let made = self.with_pen(index, &from, |pen, _| {
            let mut stack = Stack::after(start, before);
            match measured {
                true => pen.cut_measured(&mut stack, range.end),
                false => pen.cut(&mut stack, range.end),
            };
            Some(stack.lines)
        });
        let Some(made) = made else {
            return;
        };
        debug_assert_eq!(made.len(), range.len(), "a part is made the same");
        self.replace(range, made);
        self.progress.run.parts[index].laid = !measured;
    }

    /// Notes the stretch numbered `index` as laid out, and as highlighted as
    /// `noted` says.
    fn note(&mut self, index: usize, noted: Basis) {
        let part = &mut self.progress.run.parts[index];
        part.laid = true;
        if let Some(highlight) = &mut part.highlight {
            highlight.basis = noted;
        }
    }

    /// Has the lines of the stretch numbered `index` only measured again.
    fn let_go(&mut self, index: usize) {
        if self.progress.run.parts[index].highlight.is_none() {
            return self.relay(index, true);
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
        if let Some(highlight) = &mut run.parts[index + 1].highlight {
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

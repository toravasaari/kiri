//! The walk over laid lines that gives each image placed once, in view first and then by distance.
//!
//! The terminal layer asks it which images the terminal may hold, and the
//! state engine which decoded pictures the pager keeps
//! (`src/session/eviction.rs`), so that there is one ordering of what is
//! near the view and not two. The state engine walks outwards from the view
//! ([`outwards`]), in the same order, and stops as soon as it has what it
//! needs, so that a long document is not walked whole at each key.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;

use crate::typeset::images::size::Placement;
use crate::typeset::style::{ImageRow, Line};

/// An image placed in the lines a walk went over.
#[derive(Debug)]
pub struct Placed<'a> {
    pub placement: &'a Placement,
    /// The row of the first line that places it as an image row, when its
    /// first line is one; an embed in a line of text has none.
    pub row: Option<&'a ImageRow>,
    /// How many lines the nearest of its lines is from `visible`: 0 when
    /// any of them is in view.
    pub distance: usize,
    /// Whether its nearest line is above `visible`; not one that is in view.
    pub above: bool,
}

impl Placed<'_> {
    /// Whether any line of the placement is in view.
    pub fn in_view(&self) -> bool {
        self.distance == 0
    }
}

/// Walks the `lines`, of which the range `visible` is on the screen, and
/// gives each image placed once: those in view first, then the nearest
/// first, and at an equal distance the one that comes first in the lines,
/// so that the one above the view comes before the one below it. A part of
/// a page spans many lines, so repeats are dropped; it is in view when any
/// of its lines is.
pub fn walk<'a>(lines: &'a [Line], visible: Range<usize>) -> Vec<Placed<'a>> {
    // The nearest line of each placement, with the first line that is
    // as near and the row of the line that has one.
    let mut nearest: HashMap<&Placement, (usize, usize)> = HashMap::new();
    let mut order: Vec<(&Placement, Option<&ImageRow>)> = Vec::new();
    // Whether the nearest line of each, in that order, is above the view.
    let mut above: Vec<bool> = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        let distance = if at < visible.start {
            visible.start - at
        } else if at >= visible.end {
            at - visible.end + 1
        } else {
            0
        };
        for (placement, row) in placed_on(line) {
            let entry = nearest.entry(placement).or_insert_with(|| {
                order.push((placement, row));
                above.push(at < visible.start);
                (distance, order.len() - 1)
            });
            if distance < entry.0 {
                entry.0 = distance;
                above[entry.1] = at < visible.start;
            }
        }
    }
    let mut found: Vec<(usize, Placed<'a>)> = (order.into_iter().enumerate())
        .map(|(first, (placement, row))| {
            let distance = nearest[placement].0;
            (
                first,
                Placed {
                    placement,
                    row,
                    distance,
                    above: above[first],
                },
            )
        })
        .collect();
    found.sort_by_key(|(first, placed)| (placed.distance, *first));
    found.into_iter().map(|(_, placed)| placed).collect()
}

/// Walks the `lines` as [`walk`] does, but outwards from `visible` one
/// distance at a time, so that a caller that has what it needs stops there
/// and leaves the rest of a long document unwalked: the lines in view
/// first, then the line above them and the line below, then the next two,
/// and so on. The images come in the order `walk` gives, for an image whose
/// lines are next to each other; one placed again apart from its first
/// lines, as the same picture twice, counts where it is met first.
pub fn outwards(lines: &[Line], visible: Range<usize>) -> Outwards<'_> {
    Outwards {
        lines,
        visible: visible.start..visible.end.max(visible.start),
        distance: 0,
        seen: HashSet::new(),
        ready: VecDeque::new(),
        edges: [None, None],
        found: Vec::new(),
    }
}

/// The walk of [`outwards`], a distance at a time.
pub struct Outwards<'a> {
    lines: &'a [Line],
    visible: Range<usize>,
    /// The distance of the lines walked next.
    distance: usize,
    seen: HashSet<&'a Placement>,
    /// The images found at the distance last walked, not given yet.
    ready: VecDeque<Placed<'a>>,
    /// The image rows of the lines last walked above the view and below it:
    /// a part of a page is on many lines, each with its own copy of the
    /// placement, and its next lines are passed over without hashing it
    /// again.
    edges: [Option<&'a Placement>; 2],
    /// The images found at the distance walked, kept to be filled again.
    found: Vec<(usize, Placed<'a>)>,
}

impl<'a> Outwards<'a> {
    /// The lines at `distance` from the view: those in view at 0, and
    /// otherwise the line above and the line below, where there are such;
    /// `None` past both ends.
    fn at(&self, distance: usize) -> Option<(Range<usize>, [Option<usize>; 2])> {
        let (Range { start, end }, count) = (self.visible.clone(), self.lines.len());
        if distance == 0 {
            return Some((start..end.min(count), [None, None]));
        }
        let below = end + distance - 1;
        if start < distance && below >= count {
            return None;
        }
        let above = start.checked_sub(distance).filter(|&at| at < count);
        Some((0..0, [above, Some(below).filter(|&at| at < count)]))
    }

    /// The images of the lines at the next distance that are not given yet,
    /// in the order `walk` gives them: by the first of the lines next to
    /// each other that place them.
    fn step(&mut self) -> bool {
        let Some((in_view, edges)) = self.at(self.distance) else {
            return false;
        };
        let mut found = std::mem::take(&mut self.found);
        let mut last = None;
        for at in in_view {
            self.visit(at, &mut last, &mut found);
        }
        for (edge, at) in edges.into_iter().enumerate() {
            if let Some(at) = at {
                let mut last = self.edges[edge];
                self.visit(at, &mut last, &mut found);
                self.edges[edge] = last;
            }
        }
        found.sort_by_key(|(first, _)| *first);
        self.ready.extend(found.drain(..).map(|(_, placed)| placed));
        self.found = found;
        let lines = self.lines;
        let (start, end) = (self.visible.start, self.visible.end.min(lines.len()));
        if self.distance == 0 && start < end {
            let row = |at: usize| (lines[at].image.as_deref()).map(|row| &*row.placement);
            self.edges = [row(start), row(end - 1)];
        }
        self.distance += 1;
        true
    }

    /// Adds to `found` the images the line `at` places that were not
    /// found yet, each with the first of the lines next to each other that
    /// place it. `last` is the image row of the line walked before on the
    /// same side, whose image is passed over unhashed, and becomes this
    /// line's.
    fn visit(
        &mut self,
        at: usize,
        last: &mut Option<&'a Placement>,
        found: &mut Vec<(usize, Placed<'a>)>,
    ) {
        let lines = self.lines;
        let before = std::mem::replace(last, lines[at].image.as_deref().map(|row| &*row.placement));
        for (placement, row) in placed_on(&lines[at]) {
            if before.is_some_and(|before| same(before, placement)) {
                continue;
            }
            if !self.seen.insert(placement) {
                continue;
            }
            let first = (0..at)
                .rev()
                .take_while(|&above| places(&lines[above], placement))
                .last()
                .unwrap_or(at);
            let row = match first {
                _ if first == at => row,
                _ => lines[first].image.as_deref(),
            };
            let distance = self.distance;
            let above = at < self.visible.start;
            found.push((
                first,
                Placed {
                    placement,
                    row,
                    distance,
                    above,
                },
            ));
        }
    }
}

impl<'a> Iterator for Outwards<'a> {
    type Item = Placed<'a>;

    fn next(&mut self) -> Option<Placed<'a>> {
        while self.ready.is_empty() {
            if !self.step() {
                return None;
            }
        }
        self.ready.pop_front()
    }
}

/// The images `line` places: its image row's, then those of its embeds.
fn placed_on(line: &Line) -> impl Iterator<Item = (&Placement, Option<&ImageRow>)> {
    let row = (line.image.as_deref()).map(|row| (row.placement.as_ref(), Some(row)));
    let embeds = line.spans.iter().filter_map(|span| span.embed.as_ref());
    row.into_iter()
        .chain(embeds.map(|embed| (embed.placement.as_ref(), None)))
}

/// Whether `line` places `placement`.
fn places(line: &Line, placement: &Placement) -> bool {
    placed_on(line).any(|(on, _)| same(on, placement))
}

/// Whether `a` and `b` are the same placement, as the walk's map counts
/// them: equal, which is quicker to tell than to hash them, and quicker
/// still when they are one.
fn same(a: &Placement, b: &Placement) -> bool {
    std::ptr::eq(a, b) || a == b
}

#[cfg(test)]
mod tests;

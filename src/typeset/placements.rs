//! The walk over laid lines that gives each image placed once, in view first and then by distance.
//!
//! The terminal layer asks it which images the terminal may hold, and the
//! state engine which decoded pictures the pager keeps
//! (`src/session/eviction.rs`), so that there is one ordering of what is
//! near the view and not two.

use std::collections::HashMap;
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
    for (at, line) in lines.iter().enumerate() {
        let distance = if at < visible.start {
            visible.start - at
        } else if at >= visible.end {
            at - visible.end + 1
        } else {
            0
        };
        let row = line.image.as_deref();
        let embeds = line.spans.iter().filter_map(|span| span.embed.as_ref());
        let row_placement = row.map(|row| (row.placement.as_ref(), row));
        let embeds = embeds.map(|embed| (embed.placement.as_ref(), None));
        for (placement, row) in row_placement
            .map(|(p, r)| (p, Some(r)))
            .into_iter()
            .chain(embeds)
        {
            let entry = nearest.entry(placement).or_insert_with(|| {
                order.push((placement, row));
                (distance, order.len() - 1)
            });
            if distance < entry.0 {
                entry.0 = distance;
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
                },
            )
        })
        .collect();
    found.sort_by_key(|(first, placed)| (placed.distance, *first));
    found.into_iter().map(|(_, placed)| placed).collect()
}

#[cfg(test)]
mod tests;

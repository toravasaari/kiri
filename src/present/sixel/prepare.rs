//! Slicing the rows of a frame ahead, off the loop: sixel's side of the
//! contract's preparing part (`crate::present::adapter::Prepare`).
//!
//! The thread that builds an animation's frames holds a `Preparer`, plain
//! data made from the adapter's limits and the rows a placement was last
//! written with. After each frame it makes the slices the adapter would
//! encode when it draws the frame, with the same function
//! (`encode::slice_row`), so that the bytes are the same ones. What it makes
//! goes to the adapter's cache; the rows are still written in the frame.

use image::RgbaImage;

use super::{Options, Prepared, slice_row};
use crate::present::adapter::{Identity, Piece, Plan, Prepare, RowSlices, Slices};
use crate::present::cells::Rgb;

/// What a thread slices a placement's frames with.
#[derive(Debug)]
pub struct Preparer {
    registers: usize,
    max_width: u16,
    plan: Plan,
    /// How many bytes of slices to make at most for the placement.
    budget: usize,
}

impl Preparer {
    /// A preparer for the rows `plan` tells, of a terminal that takes
    /// sixels `max_width` pixels wide with `registers` colours, which makes
    /// slices up to `budget` bytes.
    pub fn new(registers: u16, max_width: u16, plan: Plan, budget: usize) -> Self {
        Self {
            registers: usize::from(registers).max(2),
            max_width,
            plan,
            budget,
        }
    }
}

impl Prepare for Preparer {
    fn prepare(&self, frame: &RgbaImage, spent: usize) -> Option<Slices> {
        if spent >= self.budget || self.plan.rows.is_empty() {
            return None;
        }
        let plan = &self.plan;
        let (width, height) = frame.dimensions();
        let image = Identity::of(frame.as_raw(), width, height, plan.cells, plan.run);
        // The picture is made ready once for each colour under it.
        let mut ready: Vec<(Option<Rgb>, Prepared)> = Vec::new();
        let mut rows = Vec::with_capacity(plan.rows.len());
        for row in &plan.rows {
            let at = match ready.iter().position(|(bg, _)| *bg == row.background) {
                Some(at) => at,
                None => {
                    let options = Options {
                        registers: self.registers,
                        background: row.background,
                    };
                    ready.push((row.background, Prepared::new(frame, options)));
                    ready.len() - 1
                }
            };
            let tiles = slice_row(
                &ready[at].1,
                plan.cell,
                row.row,
                &row.columns,
                self.max_width,
            );
            rows.push(RowSlices {
                row: row.row,
                columns: row.columns.clone(),
                background: row.background,
                pieces: (tiles.into_iter())
                    .map(|tile| Piece {
                        offset: tile.offset,
                        bytes: tile.bytes,
                    })
                    .collect(),
            });
        }
        let slices = Slices { image, rows };
        (spent + slices.weight() <= self.budget).then_some(slices)
    }
}

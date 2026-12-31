//! A picture made ready for the block adapter, and the preparing part of
//! blocks.
//!
//! A picture is resampled to 8 by 16 pixels a cell, flattened onto the colour
//! under it, and encoded into cells, by the function the adapter draws with.

use image::RgbaImage;

use super::colour::{Palette16, clamp8};
use super::encode::{gray, mono, palette16, palette256, truecolour};
use super::{H, Sample, Set, W};
use crate::present::adapter::{Made, Plan, Prepare, Slices, UnderCells};
use crate::present::cells::{Grid, Rgb};
use crate::typeset::caps::Depth;

/// What a picture is encoded with: the characters allowed, the colours the
/// terminal shows, and the palette that 16 colours are taken from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub set: Set,
    pub depth: Depth,
    pub palette: Palette16,
}

/// The cells of `image`, which is `cell` pixels to a cell, on `backdrop`
/// where it is transparent, encoded with `look`.
pub fn picture_grid(image: &RgbaImage, cell: (u16, u16), backdrop: Rgb, look: &Look) -> Grid {
    let (cols, rows, rgb) = resample(image, cell, backdrop);
    let sample = Sample::new(cols, rows, &rgb);
    match look.depth {
        Depth::True => truecolour(&sample, look.set),
        Depth::C256 => palette256(&sample, look.set),
        Depth::Gray => gray(&sample, look.set),
        Depth::Mono => mono(&sample, look.set, &look.palette),
        Depth::C16 => palette16(&sample, look.set, &look.palette),
    }
}

/// `image` as cells of 8 by 16 pixels: its columns and rows, and the pixels
/// of the picture, 3 bytes each, rows first. A source pixel is flattened onto
/// `backdrop` by its alpha, and each pixel of the result is the mean of the
/// source pixels under it, an edge pixel by the part of it that lies under.
fn resample(image: &RgbaImage, cell: (u16, u16), backdrop: Rgb) -> (usize, usize, Vec<u8>) {
    let (width, height) = (image.width() as usize, image.height() as usize);
    let cols = width.div_ceil(usize::from(cell.0).max(1));
    let rows = height.div_ceil(usize::from(cell.1).max(1));
    let (across, down) = (cols * W, rows * H);
    if across == 0 || down == 0 {
        return (0, 0, Vec::new());
    }
    let (xs, ys) = (spans(width, across), spans(height, down));
    // The rows of the source, flattened and averaged across.
    let mut tall = vec![0f32; height * across * 3];
    for (y, line) in tall.chunks_exact_mut(across * 3).enumerate() {
        let flat: Vec<[f32; 3]> = (0..width)
            .map(|x| flatten(image.get_pixel(x as u32, y as u32).0, backdrop))
            .collect();
        for (px, span) in line.as_chunks_mut::<3>().0.iter_mut().zip(&xs) {
            for &(x, weight) in span {
                for k in 0..3 {
                    px[k] += flat[x][k] * weight;
                }
            }
        }
    }
    // Then down.
    let mut rgb = Vec::with_capacity(across * down * 3);
    let mut line = vec![0f32; across * 3];
    for span in &ys {
        line.fill(0.0);
        for &(y, weight) in span {
            let row = &tall[y * across * 3..(y + 1) * across * 3];
            for (sum, v) in line.iter_mut().zip(row) {
                *sum += v * weight;
            }
        }
        rgb.extend(line.iter().map(|&v| clamp8(v)));
    }
    (cols, rows, rgb)
}

/// A source pixel flattened onto `backdrop` by its alpha.
fn flatten([r, g, b, a]: [u8; 4], backdrop: Rgb) -> [f32; 3] {
    let alpha = f32::from(a) / 255.0;
    let mix = |over: u8, under: u8| f32::from(over) * alpha + f32::from(under) * (1.0 - alpha);
    [
        mix(r, backdrop[0]),
        mix(g, backdrop[1]),
        mix(b, backdrop[2]),
    ]
}

/// For each of `to` pixels, the source pixels of `from` under it and how
/// much of the pixel each covers, the weights adding to 1.
fn spans(from: usize, to: usize) -> Vec<Vec<(usize, f32)>> {
    let scale = from as f64 / to as f64;
    (0..to)
        .map(|i| {
            let (start, end) = (i as f64 * scale, (i + 1) as f64 * scale);
            let first = start.floor() as usize;
            let last = (end.ceil() as usize).min(from);
            (first..last)
                .map(|k| {
                    let covered = end.min((k + 1) as f64) - start.max(k as f64);
                    (k, (covered / scale) as f32)
                })
                .collect()
        })
        .collect()
}

/// What a thread makes the cells of a placement's frames with: plain data,
/// made from the adapter's look and backdrop and the rows a placement was
/// last written with.
#[derive(Debug)]
pub struct Preparer {
    look: Look,
    backdrop: Rgb,
    plan: Plan,
    /// How many bytes of cells to make at most for the placement.
    budget: usize,
}

impl Preparer {
    /// A preparer for the rows `plan` tells, which makes cells up to `budget`
    /// bytes with `look`, on `backdrop` where a picture is transparent.
    pub fn new(look: Look, backdrop: Rgb, plan: Plan, budget: usize) -> Self {
        Self {
            look,
            backdrop,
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
        let image = plan.identity(frame);
        // The picture is made once for each colour under the rows, with the
        // backdrop where the row shows none, as the adapter makes it.
        let made = (plan.backgrounds().into_iter())
            .map(|background| UnderCells {
                background,
                grid: picture_grid(
                    frame,
                    plan.cell,
                    background.unwrap_or(self.backdrop),
                    &self.look,
                ),
            })
            .collect();
        let slices = Slices {
            image,
            made: Made::Cells(made),
        };
        (spent + slices.weight() <= self.budget).then_some(slices)
    }
}

#[cfg(test)]
mod tests;

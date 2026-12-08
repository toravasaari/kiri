//! A picture made ready for the block adapter: resampled to 8 by 16 pixels a
//! cell, flattened onto the colour under it, and encoded into cells.

use image::RgbaImage;

use super::colour::{Palette16, Rgb, clamp8};
use super::encode::{gray, mono, palette16, palette256, truecolour};
use super::{Cell, Grid, H, Sample, Set, W};
use crate::typeset::caps::Depth;

/// What a picture is encoded with: the characters allowed, the colours the
/// terminal shows, and the palette that 16 colours are taken from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub set: Set,
    pub depth: Depth,
    pub palette: Palette16,
}

/// A picture as cells: the grid of its characters and colours.
#[derive(Debug)]
pub struct Prepared {
    grid: Grid,
}

impl Prepared {
    /// The cells of `image`, which is `cell` pixels to a cell, on `backdrop`
    /// where it is transparent.
    pub fn new(image: &RgbaImage, cell: (u16, u16), backdrop: Rgb, look: &Look) -> Self {
        let (cols, rows, rgb) = resample(image, cell, backdrop);
        let sample = Sample::new(cols, rows, &rgb);
        let grid = match look.depth {
            Depth::True => truecolour(&sample, look.set),
            Depth::C256 => palette256(&sample, look.set),
            Depth::Gray => gray(&sample, look.set),
            Depth::Mono => mono(&sample, look.set, &look.palette),
            Depth::C16 => palette16(&sample, look.set, &look.palette),
        };
        Self { grid }
    }

    /// The cell at `row`, `col`, or none past the picture.
    pub fn cell(&self, row: u16, col: u16) -> Option<Cell> {
        let (row, col) = (usize::from(row), usize::from(col));
        (row < self.grid.rows && col < self.grid.cols)
            .then(|| self.grid.cells[row * self.grid.cols + col])
    }

    /// About how many bytes the grid holds, for a cache's budget.
    pub fn weight(&self) -> usize {
        self.grid.cells.len() * std::mem::size_of::<Cell>()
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

#[cfg(test)]
mod tests;

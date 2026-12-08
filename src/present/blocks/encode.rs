//! The truecolour encoder: per cell, the character and the two colours nearest its pixels, and the same cells with their colours mapped to the 256 palette.

use super::colour::{Ink, Palette16, Rgb, clamp8, dist2};
use super::quant::{self, Mix};
use super::symbols::{Mask, N, Set, Symbol, candidates};
use super::tone;
use super::{Cell, Grid, H, Sample, W};
use crate::present::sgr;

/// A pixel as three floats, sRGB.
type Px = [f32; 3];

/// The truecolour cells: for each candidate character the means of the
/// pixels under and outside its mask are the two colours, and the character
/// with the least squared error wins.
pub fn truecolour(sample: &Sample, set: Set) -> Grid {
    means(sample, set, &[])
}

/// The truecolour cells with each colour mapped to the nearest of the 256
/// palette's colours from 16 on.
pub fn palette256(sample: &Sample, set: Set) -> Grid {
    let palette: Vec<(Ink, Px)> = (16..=255u8)
        .map(|i| (Ink::Index(i), to_px(sgr::palette_rgb(i))))
        .collect();
    means(sample, set, &palette)
}

/// The cells of `sample`; an empty `palette` keeps the true colours.
fn means(sample: &Sample, set: Set, palette: &[(Ink, Px)]) -> Grid {
    let symbols = candidates(set);
    let mut cells = Vec::with_capacity(sample.cols * sample.rows);
    for row in 0..sample.rows {
        for col in 0..sample.cols {
            let (px, total, total_sq) = cell_pixels(sample, col, row);
            let (ch, fg, bg) = best_split(&px, total, total_sq, &symbols);
            cells.push(Cell {
                ch,
                fg: pick(palette, fg),
                bg: pick(palette, bg),
            });
        }
    }
    Grid {
        cols: sample.cols,
        rows: sample.rows,
        cells,
    }
}

fn to_px(c: Rgb) -> Px {
    [c[0] as f32, c[1] as f32, c[2] as f32]
}

/// The pixels of a cell, the sum of them and the sum of their squares.
fn cell_pixels(sample: &Sample, col: usize, row: usize) -> ([Px; N], Px, f32) {
    let mut px = [[0f32; 3]; N];
    let (mut total, mut total_sq) = ([0f32; 3], 0f32);
    for y in 0..H {
        for x in 0..W {
            let v = to_px(sample.pixel(col, row, x, y));
            px[y * W + x] = v;
            for k in 0..3 {
                total[k] += v[k];
            }
            total_sq += v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
        }
    }
    (px, total, total_sq)
}

/// The character of the least error and its two colours: the means under
/// and outside its mask. A space takes the cell's mean for both.
fn best_split(px: &[Px; N], total: Px, total_sq: f32, symbols: &[Symbol]) -> (char, Px, Px) {
    let mut best = (f32::INFINITY, ' ', total, total);
    for s in symbols {
        let n1 = s.mask.count_ones() as usize;
        if n1 == 0 || n1 == N {
            let err = total_sq - norm2(total) / N as f32;
            if err < best.0 {
                best = (err, s.ch, total, total);
            }
            continue;
        }
        let (sum1, sq1) = under(px, s.mask);
        let sum0 = [total[0] - sum1[0], total[1] - sum1[1], total[2] - sum1[2]];
        let sq0 = total_sq - sq1;
        let n0 = N - n1;
        let err = (sq1 - norm2(sum1) / n1 as f32) + (sq0 - norm2(sum0) / n0 as f32);
        if err < best.0 {
            best = (err, s.ch, scale(sum1, n1), scale(sum0, n0));
        }
    }
    let (_, ch, fg, bg) = best;
    if ch == ' ' {
        let mean = scale(total, N);
        (ch, mean, mean)
    } else {
        (ch, fg, bg)
    }
}

/// The sum of the pixels under `mask` and the sum of their squares.
fn under(px: &[Px; N], mask: Mask) -> (Px, f32) {
    let (mut sum, mut sq) = ([0f32; 3], 0f32);
    let mut m = mask;
    while m != 0 {
        let v = px[m.trailing_zeros() as usize];
        for k in 0..3 {
            sum[k] += v[k];
        }
        sq += v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
        m &= m - 1;
    }
    (sum, sq)
}

fn norm2(v: Px) -> f32 {
    v[0] * v[0] + v[1] * v[1] + v[2] * v[2]
}

fn scale(v: Px, n: usize) -> Px {
    let n = n as f32;
    [v[0] / n, v[1] / n, v[2] / n]
}

/// The palette's colour nearest `v`, or the true colour when there is no
/// palette.
fn pick(palette: &[(Ink, Px)], v: Px) -> Ink {
    if palette.is_empty() {
        return Ink::Rgb([clamp8(v[0]), clamp8(v[1]), clamp8(v[2])]);
    }
    let mut best = (f32::INFINITY, Ink::Default);
    for &(ink, p) in palette {
        let d = dist2(v, p);
        if d < best.0 {
            best = (d, ink);
        }
    }
    best.1
}

/// The 16-colour cells: the picture toned for the palette (its light end
/// lifted, its faint colours made stronger), then the mix encoder with the
/// preset's knobs (chroma 8, pure 10, mix 1).
pub fn palette16(sample: &Sample, set: Set, palette: &Palette16) -> Grid {
    let toned = tone::apply(sample, palette);
    let toned = Sample::new(sample.cols, sample.rows, &toned);
    let knobs = Mix {
        mix: 1.0,
        chroma: 8.0,
        pure: 10.0,
    };
    quant::encode(&toned, set, palette, knobs)
}

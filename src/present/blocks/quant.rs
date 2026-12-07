//! The 16-colour encoder: each character and pair of palette colours is judged by the colour the cell shows from a distance as well as by its pixels, so that two palette colours can mix into one the palette lacks.
//!
//! The cost of a character with colours f (under its mask) and g is the
//! squared error of its pixels against f and g, plus the error of the mix of
//! f and g in linear light, at the mask's coverage, against the cell's mean:
//! the eye mixes colours from a distance. Without the second term a flat grey
//! wins over any pattern of two far colours. Both are in Oklab, with the
//! chroma scaled by `sqrt(chroma)`, and a palette colour more saturated than
//! the cell costs `pure` per pixel.

use super::colour::{Ink, Palette16, Rgb, dist2, oklab_lin, to_linear};
use super::symbols::{Mask, N, Set, Symbol, candidates};
use super::{Cell, Grid, H, Sample, W};

/// Steps of coverage in the table of mixed colours.
const KS: usize = 32;

/// The knobs of the 16-colour encoder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mix {
    /// Weight of the mixed colour beside the pixels.
    pub mix: f32,
    /// Weight of hue and chroma against lightness (1 is plain Oklab).
    pub chroma: f32,
    /// Price of a palette colour more saturated than the cell, per pixel.
    pub pure: f32,
}

/// The palette and its tables, once for a picture.
struct Table {
    ink: Vec<Ink>,
    /// Linear light of each palette colour.
    lin: Vec<[f32; 3]>,
    /// Oklab of each palette colour, its chroma weighted.
    ok: Vec<[f32; 3]>,
    /// Chroma of each palette colour, unweighted.
    chroma: Vec<f32>,
    /// The mix of colours f and g at coverage k / KS, see `Table::at`.
    mixed: Vec<[f32; 3]>,
    cw: f32,
    mix: f32,
    pure: f32,
}

impl Table {
    fn new(palette: &Palette16, q: Mix) -> Table {
        let entries = palette.entries();
        let p = entries.len();
        let cw = q.chroma.sqrt();
        let lin: Vec<[f32; 3]> = entries.iter().map(|(_, c)| lin3(*c)).collect();
        let mut t = Table {
            ink: entries.iter().map(|(i, _)| *i).collect(),
            ok: lin.iter().map(|&l| okw(cw, l)).collect(),
            chroma: lin.iter().map(|&l| chroma_of(l)).collect(),
            lin,
            mixed: vec![[0f32; 3]; (KS + 1) * p * p],
            cw,
            mix: q.mix,
            pure: q.pure,
        };
        for k in 0..=KS {
            for f in 0..p {
                for g in 0..p {
                    let i = t.at(k, f, g);
                    t.mixed[i] = okw(cw, lerp(t.lin[g], t.lin[f], k as f32 / KS as f32));
                }
            }
        }
        t
    }

    fn len(&self) -> usize {
        self.ink.len()
    }

    /// The index of the mix at coverage `k` of colour f over colour g.
    fn at(&self, k: usize, f: usize, g: usize) -> usize {
        let p = self.len();
        (k * p + f) * p + g
    }
}

/// The 16-colour cells of `sample`: each cell's character and two palette
/// colours are the cheapest by the cost of the module's docs.
pub fn encode(sample: &Sample, set: Set, palette: &Palette16, q: Mix) -> Grid {
    let table = Table::new(palette, q);
    let symbols = candidates(set);
    let mut cells = Vec::with_capacity(sample.cols * sample.rows);
    for row in 0..sample.rows {
        for col in 0..sample.cols {
            let view = CellView::new(sample, col, row, &table);
            let (ch, f, g) = view.cheapest(&symbols, &table);
            cells.push(Cell {
                ch,
                fg: table.ink[f],
                bg: table.ink[g],
            });
        }
    }
    Grid {
        cols: sample.cols,
        rows: sample.rows,
        cells,
    }
}

/// A cell's pixels and the sums that its costs are made of.
struct CellView {
    /// Oklab of each pixel, chroma weighted.
    px: [[f32; 3]; N],
    /// Sums of `px` over the cell, and of their squares.
    tot: [f32; 3],
    tot_sq: f32,
    /// The cell's mean colour in Oklab, which the cell is judged by.
    cell_mean: [f32; 3],
    target_ok: [f32; 3],
    /// Cost of a palette colour more saturated than the target, per colour.
    excess: Vec<f32>,
    /// The cost of the whole cell as one colour.
    sse_all: f32,
}

impl CellView {
    fn new(sample: &Sample, col: usize, row: usize, t: &Table) -> CellView {
        let nf = N as f32;
        let (mut px, mut tot, mut tot_sq, mut mean) = ([[0f32; 3]; N], [0f32; 3], 0f32, [0f32; 3]);
        for y in 0..H {
            for x in 0..W {
                let c = sample.pixel(col, row, x, y);
                let l = lin3(c);
                let o = okw(t.cw, l);
                px[y * W + x] = o;
                for k in 0..3 {
                    mean[k] += l[k] / nf;
                    tot[k] += o[k];
                }
                tot_sq += o[0] * o[0] + o[1] * o[1] + o[2] * o[2];
            }
        }
        let target = [clamp01(mean[0]), clamp01(mean[1]), clamp01(mean[2])];
        let target_ok = okw(t.cw, target);
        let target_chroma = chroma_of(target);
        let excess = t
            .chroma
            .iter()
            .map(|c| t.pure * nf * (c - target_chroma).max(0.0).powi(2))
            .collect();
        let sse_all = tot_sq - norm2(tot) / nf;
        let cell_mean = scale_by(tot, N);
        CellView {
            px,
            tot,
            tot_sq,
            cell_mean,
            target_ok,
            excess,
            sse_all,
        }
    }

    /// The character of least cost and the palette indices of its
    /// colours under the mask (f) and outside it (g).
    fn cheapest(&self, symbols: &[Symbol], t: &Table) -> (char, usize, usize) {
        let nf = N as f32;
        let mut best = (f32::INFINITY, ' ', 0, 0);
        for s in symbols {
            let n1 = s.mask.count_ones() as usize;
            if n1 == 0 {
                for g in 0..t.len() {
                    let cost = self.sse_all
                        + nf * dist2(self.cell_mean, t.ok[g])
                        + t.mix * nf * dist2(t.ok[g], self.target_ok)
                        + self.excess[g];
                    if cost < best.0 {
                        best = (cost, ' ', g, g);
                    }
                }
                continue;
            }
            self.split(s, n1, t, &mut best);
        }
        (best.1, best.2, best.3)
    }

    /// Costs every pair of colours for a character that splits the cell.
    fn split(&self, s: &Symbol, n1: usize, t: &Table, best: &mut (f32, char, usize, usize)) {
        let nf = N as f32;
        let n0 = N - n1;
        let (s1, q1) = under(&self.px, s.mask);
        let s0 = [
            self.tot[0] - s1[0],
            self.tot[1] - s1[1],
            self.tot[2] - s1[2],
        ];
        let sse = (q1 - norm2(s1) / n1 as f32) + (self.tot_sq - q1 - norm2(s0) / n0 as f32);
        let (a, b) = (scale_by(s1, n1), scale_by(s0, n0));
        let k = (n1 * KS + N / 2) / N;
        let len = t.len();
        let da: Vec<f32> = (0..len).map(|c| n1 as f32 * dist2(a, t.ok[c])).collect();
        let db: Vec<f32> = (0..len).map(|c| n0 as f32 * dist2(b, t.ok[c])).collect();
        for f in 0..len {
            for g in 0..len {
                if f == g {
                    continue;
                }
                let cost = sse
                    + da[f]
                    + db[g]
                    + t.mix * nf * dist2(t.mixed[t.at(k, f, g)], self.target_ok)
                    + self.excess[f]
                    + self.excess[g];
                if cost < best.0 {
                    *best = (cost, s.ch, f, g);
                }
            }
        }
    }
}

/// The sum of the Oklab pixels under `mask` and the sum of their squares.
fn under(px: &[[f32; 3]; N], mask: Mask) -> ([f32; 3], f32) {
    let (mut sum, mut sq) = ([0f32; 3], 0f32);
    let mut m = mask;
    while m != 0 {
        let o = px[m.trailing_zeros() as usize];
        sum = [sum[0] + o[0], sum[1] + o[1], sum[2] + o[2]];
        sq += norm2(o);
        m &= m - 1;
    }
    (sum, sq)
}

fn lin3(c: Rgb) -> [f32; 3] {
    [to_linear(c[0]), to_linear(c[1]), to_linear(c[2])]
}

fn lerp(g: [f32; 3], f: [f32; 3], t: f32) -> [f32; 3] {
    [
        g[0] + t * (f[0] - g[0]),
        g[1] + t * (f[1] - g[1]),
        g[2] + t * (f[2] - g[2]),
    ]
}

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

/// Oklab of linear light, its chroma scaled by `cw`.
fn okw(cw: f32, v: [f32; 3]) -> [f32; 3] {
    let o = oklab_lin([clamp01(v[0]), clamp01(v[1]), clamp01(v[2])]);
    [o[0], o[1] * cw, o[2] * cw]
}

fn chroma_of(l: [f32; 3]) -> f32 {
    let o = oklab_lin([clamp01(l[0]), clamp01(l[1]), clamp01(l[2])]);
    (o[1] * o[1] + o[2] * o[2]).sqrt()
}

fn norm2(v: [f32; 3]) -> f32 {
    v[0] * v[0] + v[1] * v[1] + v[2] * v[2]
}

fn scale_by(v: [f32; 3], n: usize) -> [f32; 3] {
    [v[0] / n as f32, v[1] / n as f32, v[2] / n as f32]
}

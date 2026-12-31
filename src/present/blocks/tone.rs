//! The tone step of the 16-colour preset: the picture's light end lifted and its faint colours made stronger, before the palette sees it.
//!
//! A dim photo has no white, so a 16-colour palette draws it grey; a faint
//! colour, such as an aurora, sinks into grey. Both are fixed in Oklab: the
//! lightness above a knee is stretched to the palette's lightest colour, and
//! the chroma is raised where it is faint, leaving near grey and strong
//! colour alone. The strength is the preset's, and the values are the ones
//! the experiment's sheets were judged by.

use super::colour::{Palette16, from_oklab, oklab};
use super::{H, Sample, W};
use crate::present::cells::Rgb;

/// The percentage of the lightest pixels that the stretch's top reaches.
const PERCENT: f32 = 0.5;
/// Oklab lightness where the top stretch starts, rising to full at the
/// lightest pixels.
const KNEE: f32 = 0.65;
/// The saturation factor of faint colour, at full strength.
const SATURATE: f32 = 1.7;
/// How much of the stretch and of the saturation applies, from 0 to 1.
const STRENGTH: f32 = 0.6;

/// The picture toned for the palette: the same size, its bytes changed.
pub fn apply(sample: &Sample, palette: &Palette16) -> Vec<u8> {
    if sample.cols == 0 || sample.rows == 0 {
        return Vec::new();
    }
    let pmax = palette
        .entries()
        .iter()
        .map(|(_, c)| oklab(*c)[0])
        .fold(f32::NEG_INFINITY, f32::max);
    let labs: Vec<[f32; 3]> = (0..sample.rows * H)
        .flat_map(|y| (0..sample.cols * W).map(move |x| (x, y)))
        .map(|(x, y)| oklab(sample.pixel(x / W, y / H, x % W, y % H)))
        .collect();
    let hi = percentile(&labs, 1.0 - PERCENT / 100.0);
    let full_top = (pmax / hi.max(1e-3)).max(1.0);
    let mut out = Vec::with_capacity(labs.len() * 3);
    for v in &labs {
        let c = stretch_and_saturate(*v, hi, full_top);
        out.extend(c);
    }
    out
}

fn percentile(labs: &[[f32; 3]], q: f32) -> f32 {
    let mut ls: Vec<f32> = labs.iter().map(|v| v[0]).collect();
    ls.sort_by(f32::total_cmp);
    ls[((ls.len() - 1) as f32 * q).round() as usize]
}

/// One pixel: its lightness raised above the knee, its chroma raised where
/// it is faint.
fn stretch_and_saturate(v: [f32; 3], hi: f32, full_top: f32) -> Rgb {
    let w = smoothstep(KNEE, hi.max(KNEE + 1e-3), v[0]);
    let l = v[0] + STRENGTH * w * (v[0] * full_top - v[0]);
    let c = (v[1] * v[1] + v[2] * v[2]).sqrt();
    let s = 1.0 + STRENGTH * (SATURATE - 1.0) * vibrance(c);
    from_oklab([l.clamp(0.0, 1.0), v[1] * s, v[2] * s])
}

fn smoothstep(e0: f32, e1: f32, v: f32) -> f32 {
    let t = ((v - e0) / (e1 - e0).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much of the saturation a colour of Oklab chroma `c` gets: none near
/// grey (a snow's faint tint), all for faint colour, none for strong colour.
fn vibrance(c: f32) -> f32 {
    smoothstep(0.015, 0.05, c) * (1.0 - smoothstep(0.08, 0.16, c))
}

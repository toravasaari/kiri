//! Block characters as an image: a picture cut into cells, each drawn with a
//! character of a set and two colours, pure and with no terminal in it.
//!
//! The picture comes already resampled to 8 by 16 pixels a cell. The
//! encoders are `encode`'s presets: true colour, 256 colours and grey mapped
//! from it, 16 colours of a palette the caller gives, and black and white
//! of the terminal's own two colours.

pub mod adapter;
pub mod colour;
pub mod encode;
pub mod prepare;
pub mod quant;
pub mod symbols;
pub mod tone;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_tables;

pub use colour::{Ink, Palette16, Rgb};
#[cfg(test)]
pub use symbols::Group;
pub use symbols::{H, N, Set, W};

/// A picture of `cols * 8` by `rows * 16` pixels, 3 bytes a pixel, rows
/// first: the cells are the blocks of 8 by 16 pixels it is cut into.
#[derive(Clone, Copy, Debug)]
pub struct Sample<'a> {
    pub cols: usize,
    pub rows: usize,
    rgb: &'a [u8],
}

impl<'a> Sample<'a> {
    /// Panics when `rgb` is not the size of the picture: the caller makes
    /// both, so a mismatch is a bug there.
    pub fn new(cols: usize, rows: usize, rgb: &'a [u8]) -> Sample<'a> {
        assert_eq!(
            rgb.len(),
            cols * rows * N * 3,
            "a picture of {cols} x {rows} cells"
        );
        Sample { cols, rows, rgb }
    }

    /// The pixel at `x`, `y` (0 to 7, 0 to 15) of the cell at `col`, `row`.
    pub fn pixel(&self, col: usize, row: usize, x: usize, y: usize) -> Rgb {
        let i = ((row * H + y) * self.cols * W + col * W + x) * 3;
        [self.rgb[i], self.rgb[i + 1], self.rgb[i + 2]]
    }
}

/// One cell: a character and the colours of its foreground and background.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub fg: Ink,
    pub bg: Ink,
}

/// The cells of a picture, row by row: `cells[row * cols + col]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<Cell>,
}

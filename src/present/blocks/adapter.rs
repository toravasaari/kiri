//! Block characters behind the adapter contract, in the Inline model: a row of
//! a picture is its cells' characters in their colours.
//!
//! A row is written each time it is drawn.
//!
//! Nothing is held, so the adapter has no held part and answers nothing. What
//! it keeps between frames is kiri's own: the cells of each picture, by image
//! and the colour under it, in a cache with a budget. A picture is asked of
//! the row only when it is not kept. The cells of a picture can also be made
//! ahead, on the thread that builds an animation's frames, and handed over to
//! the cache (`preparing`, `adopt`), as sixel's bytes are.
//!
//! A cell is written as the colours that differ from the cell before it and
//! its character. A row ends with the terminal's own colours again (`39;49`),
//! which is what the writer expects of cells that set both.

use std::io::{self, Write};
use std::rc::Rc;
use std::sync::Arc;

use crate::present::adapter::{
    Adapter, Drawing, Facts, FrameSignal, Identity, Made, Model, Plan, Prepare, Row, Slices,
};
use crate::present::blocks::Palette16;
use crate::present::blocks::prepare::{Look, Preparer, picture_grid};
use crate::present::cache::Lru;
use crate::present::cells::{Cell, Grid, Ink, Rgb};
use crate::present::cells::{clip, write_runs};
use crate::present::sgr;
use crate::typeset::caps::{BlockGraphics, Capabilities};
use crate::typeset::color::Color;

#[cfg(test)]
mod tests;

/// What the cells of the pictures may take, in bytes.
const GRIDS: usize = 64 << 20;

/// Block characters, with the set, the depth and the palette the terminal
/// has.
#[derive(Debug)]
pub struct Blocks {
    look: Look,
    /// What shows through where a picture is transparent, when the row says
    /// nothing: the terminal's background as far as it is known.
    backdrop: Rgb,
    /// Pictures as cells, by image and the colour under them.
    grids: Lru<(Identity, Option<Rgb>), Grid>,
    /// What the grids may take, in bytes.
    grids_budget: usize,
    /// How many grids were made on the loop, for the tests.
    #[cfg(test)]
    encoded: usize,
}

impl Blocks {
    /// The adapter for a terminal with `caps`, which draws `graphics`:
    /// the 16 colours are those the terminal told, when it told all of them,
    /// and Tango's otherwise; its foreground and background are those it
    /// told, else Tango's, or black on white for a light terminal.
    pub fn new(graphics: &BlockGraphics, caps: &Capabilities) -> Self {
        let tango = Palette16::tango();
        let rgb = |color: Option<Color>| match color {
            Some(Color::Rgb(r, g, b)) => Some([r, g, b]),
            _ => None,
        };
        let told: Option<Vec<Rgb>> = caps.palette.iter().map(|&color| rgb(color)).collect();
        // The terminal's foreground and background, as far as it told them;
        // else Tango's, or black on white where it is known to be light.
        let (fg, bg) = match caps.dark_background {
            Some(false) => ([46, 52, 54], [255, 255, 255]),
            _ => (tango.fg, tango.bg),
        };
        let palette = Palette16 {
            ansi: told
                .and_then(|ansi| <[Rgb; 16]>::try_from(ansi).ok())
                .unwrap_or(tango.ansi),
            fg: rgb(caps.foreground).unwrap_or(fg),
            bg: rgb(caps.background).unwrap_or(bg),
        };
        let backdrop = rgb(caps.background).unwrap_or(match caps.dark_background {
            Some(false) => [255, 255, 255],
            _ => [0, 0, 0],
        });
        Self::made(
            Look {
                set: graphics.set,
                depth: graphics.colours,
                palette,
            },
            backdrop,
        )
    }

    fn made(look: Look, backdrop: Rgb) -> Self {
        Self::sized(look, backdrop, GRIDS)
    }

    /// [`Blocks::made`] with a cache of `budget` bytes of grids.
    fn sized(look: Look, backdrop: Rgb, budget: usize) -> Self {
        Self {
            look,
            backdrop,
            grids: Lru::new(budget),
            grids_budget: budget,
            #[cfg(test)]
            encoded: 0,
        }
    }

    /// The cells of `image`, an image of `row`, from the pixels the row
    /// offers when they are not kept.
    fn grid(&mut self, row: &Row<'_>, image: Identity) -> io::Result<Rc<Grid>> {
        let key = (image, row.background);
        if let Some(grid) = self.grids.get(&key) {
            return Ok(grid);
        }
        let pixels = row.pixels.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("no pixels for the blocks of image {}", image.value()),
            )
        })?;
        let backdrop = row.background.unwrap_or(self.backdrop);
        let grid = picture_grid(pixels(image)?.as_ref(), row.cell, backdrop, &self.look);
        let weight = grid.weight();
        #[cfg(test)]
        {
            self.encoded += 1;
        }
        Ok(self.grids.put(key, grid, weight))
    }

    /// How many pictures are kept.
    #[cfg(test)]
    pub(crate) fn kept(&self) -> usize {
        self.grids.len()
    }

    /// How many bytes of pictures are pinned.
    #[cfg(test)]
    pub(crate) fn pinned(&self) -> usize {
        self.grids.pinned()
    }

    /// How many pictures were made on the loop, a row that a frame drew
    /// with its cells not made ahead.
    #[cfg(test)]
    pub(crate) fn encoded_pictures(&self) -> usize {
        self.encoded
    }
}

impl Adapter for Blocks {
    fn facts(&self) -> Facts {
        Facts {
            model: Model::Inline,
            frame_gap: None,
            signal: FrameSignal::CursorQuery,
            max_cells: None,
            max_pixels_across: None,
            drawing: Drawing::Cells,
            rows_moved_by_picture: 0,
            draws_by_row: true,
            redraws_on_focus: false,
            stores_at_most: None,
            loses_on_resize: false,
            erase_keeps_pictures: false,
        }
    }

    /// The characters of the row's cells, each in its colours, with the
    /// links over them. Where an inset covers a cell, the inset's cell is
    /// written instead.
    fn write_row(&mut self, row: &Row<'_>, mut out: &mut dyn Write) -> io::Result<()> {
        let still = self.grid(row, row.image)?;
        let over = match row.inset.filter(|inset| inset.rows.contains(&row.row)) {
            Some(inset) => Some((inset, self.grid(row, inset.image)?)),
            None => None,
        };
        let links = clip(row.links, &row.columns);
        let width = row.columns.end.saturating_sub(row.columns.start);
        let mut state = State::default();
        write_runs(&mut out, width, &links, |out, at, _| {
            let column = row.columns.start + at;
            let cell = match &over {
                Some((inset, grid)) if inset.columns.contains(&column) => {
                    grid.cell(row.row - inset.rows.start, column - inset.columns.start)
                }
                _ => still.cell(row.row, column),
            };
            state.paint(cell.unwrap_or(BLANK), out)
        })?;
        state.end(&mut out)
    }

    /// The cache keeps within its budget itself, so a picture the frame did
    /// not draw stays until a newer one needs its room.
    fn release_unused(&mut self) {}

    fn release_all(&mut self) {
        self.grids = Lru::new(self.grids_budget);
    }

    /// The cells a thread may make for the placement: the pins take half
    /// the cache's budget, and the placements of a picture share it.
    fn preparing(&self, plan: Plan) -> Option<Arc<dyn Prepare>> {
        let budget = self.grids.pin_share(plan.share);
        Some(Arc::new(Preparer::new(
            self.look,
            self.backdrop,
            plan,
            budget,
        )))
    }

    fn adopt(&mut self, slices: Vec<Slices>, pinned: bool) {
        for frame in slices {
            let image = frame.image;
            // Rows are sixel's: such a frame is not held here.
            let Made::Cells(cells) = frame.made else {
                continue;
            };
            let values = (cells.into_iter())
                .map(|under| {
                    let weight = under.grid.weight();
                    ((image, under.background), under.grid, weight)
                })
                .collect();
            self.grids.adopt(values, pinned);
        }
    }

    fn pin(&mut self, images: &[Identity]) {
        for keys in self.grids.keys_of(images, |key| key.0) {
            self.grids.pin_all(&keys);
        }
    }

    fn unpin(&mut self, images: &[Identity]) {
        for keys in self.grids.keys_of(images, |key| key.0) {
            self.grids.unpin_all(&keys);
        }
    }
}

/// A cell of the terminal's own colours, for a place the picture does not
/// reach.
const BLANK: Cell = Cell {
    ch: ' ',
    fg: Ink::Default,
    bg: Ink::Default,
};

/// What the terminal shows now, as far as the cells of one row have set it:
/// whether it swaps the colours, and the colour of the foreground and of the
/// background. A colour not yet set is `None`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct State {
    reverse: bool,
    fg: Option<Ink>,
    bg: Option<Ink>,
}

impl State {
    /// Writes `cell`: the codes of what differs from the state, and its
    /// character.
    fn paint(&mut self, cell: Cell, out: &mut impl Write) -> io::Result<()> {
        let shown = Shown::of(cell);
        let mut codes: Vec<String> = Vec::new();
        if shown.reverse != self.reverse {
            codes.push(if shown.reverse { "7" } else { "27" }.into());
            self.reverse = shown.reverse;
        }
        for (wanted, now, base) in [(shown.fg, &mut self.fg, 30), (shown.bg, &mut self.bg, 40)] {
            if let Some(ink) = wanted.filter(|ink| *now != Some(*ink)) {
                codes.push(colour_code(ink, base));
                *now = Some(ink);
            }
        }
        if !codes.is_empty() {
            write!(out, "\x1b[{}m", codes.join(";"))?;
        }
        write!(out, "{}", shown.ch)
    }

    /// Gives the terminal its own colours again, and the colours back to
    /// where they were if the cells swapped them.
    fn end(&self, out: &mut impl Write) -> io::Result<()> {
        match self.reverse {
            true => out.write_all(b"\x1b[27;39;49m"),
            false => out.write_all(b"\x1b[39;49m"),
        }
    }
}

/// How a cell is written: its character, whether the terminal swaps the
/// colours for it, and the colours to set, where the cell shows them: a
/// space shows only its background, or only its foreground when swapped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shown {
    ch: char,
    reverse: bool,
    fg: Option<Ink>,
    bg: Option<Ink>,
}

impl Shown {
    /// The terminal's default foreground can be set as a foreground only, and
    /// its default background as a background only. A cell that has them the
    /// other way round is swapped (SGR 7) and given the colours the other
    /// way round, which draws the same cell.
    fn of(cell: Cell) -> Shown {
        let (fits_fg, fits_bg) = (|ink| ink != Ink::Default, |ink| ink != Ink::Fg);
        // One colour is a space: it shows the background.
        if cell.ch == ' ' || cell.fg == cell.bg {
            return match fits_bg(cell.bg) {
                true => Shown::new(' ', false, None, Some(cell.bg)),
                false => Shown::new(' ', true, Some(cell.bg), None),
            };
        }
        match fits_fg(cell.fg) && fits_bg(cell.bg) {
            true => Shown::new(cell.ch, false, Some(cell.fg), Some(cell.bg)),
            false => Shown::new(cell.ch, true, Some(cell.bg), Some(cell.fg)),
        }
    }

    fn new(ch: char, reverse: bool, fg: Option<Ink>, bg: Option<Ink>) -> Shown {
        Shown {
            ch,
            reverse,
            fg,
            bg,
        }
    }
}

/// The SGR code that sets `ink` as the foreground (`base` 30) or the
/// background (`base` 40).
fn colour_code(ink: Ink, base: u8) -> String {
    match ink {
        Ink::Rgb(rgb) => sgr::rgb_code(rgb, base, true),
        Ink::Index(i) => sgr::index_code(i, base),
        Ink::Fg | Ink::Default => (base + 9).to_string(),
    }
}

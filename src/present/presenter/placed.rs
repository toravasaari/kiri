//! The tiles of sixel pictures kept back from a frame's cells, placed after
//! the frame through tmux's passthrough at their cells of the client's
//! screen. The bars over them are written again.
//!
//! tmux keeps the cells a program writes until the end of what it reads,
//! but writes a passthrough at once, wherever it left the terminal's cursor;
//! tmux 3.7 and later redraw each row an update touched, whole, at its end,
//! and drop a passthrough written inside an update. So the tiles go after
//! the update's end, after a reset of the scroll region that makes tmux 3.6
//! send the cells it holds, each with an absolute move to its cell; and
//! those of every row of the window the frame wrote go, of every area on
//! it, as tmux redraws the whole row. One order serves every tmux: in 3.6
//! it costs only the tiles of the rows that changed. The bytes of a placed
//! tile are `present/tmux.rs`'s.

use std::io::{self, Write};

use super::{Place, Rendered};
use crate::present::output;
use crate::present::tmux;
use crate::typeset::caps::PanePlace;

/// Writes the tiles of every row of the window that the frame wrote, as
/// `wrote` tells for each of `places`, at their cells on the client's
/// screen, the pane starting at `pane`; then the bars on the rows of those
/// tiles again, whose characters cover the picture under them, as they do
/// where a bar is written after its row. Nothing where no tile was kept
/// back, nor without a place, which no run that keeps tiles back lacks.
pub(super) fn place(
    rendered: &Rendered,
    places: &[Place],
    wrote: &[bool],
    pane: Option<PanePlace>,
    out: &mut impl Write,
) -> io::Result<()> {
    let Some(pane) = pane else {
        return Ok(());
    };
    let written: Vec<usize> = (0..places.len())
        .filter(|&r| wrote[r])
        .map(|r| places[r].row)
        .collect();
    let tiled: Vec<usize> = (0..places.len())
        .filter(|&r| written.contains(&places[r].row) && !rendered.tiles[r].is_empty())
        .collect();
    if tiled.is_empty() {
        return Ok(());
    }
    output::reset_scroll_region(out)?;
    for &r in &tiled {
        let place = &places[r];
        let row = usize::from(pane.row) + place.row - 1;
        for tile in &rendered.tiles[r] {
            let column = usize::from(pane.column) + place.column - 1 + usize::from(tile.column);
            tmux::place_sixel(row, column, &tile.bytes, out)?;
        }
    }
    let rows: Vec<usize> = tiled.iter().map(|&r| places[r].row).collect();
    for bar in rendered.bars.iter().filter(|bar| rows.contains(&bar.row)) {
        out.write_all(&bar.bytes)?;
    }
    Ok(())
}

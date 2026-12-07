//! The pieces of pictures kept back from a frame's cells, placed where the
//! carrier takes them. Sixel tiles behind tmux go after the frame through its passthrough, any
//! other piece inside the update right after its row. The bars over the
//! tiles behind tmux are written again.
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
//!
//! Where no carrier wraps graphics, a piece goes into the row's own bytes,
//! right after its cells, with an absolute move to its cell.

use std::io::{self, Write};

use super::{Place, Rendered};
use crate::present::output::{self, LinePiece};
use crate::present::tmux;
use crate::typeset::caps::{Carrier, PanePlace};

/// Where the pieces kept back go, as the carrier tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Route {
    /// After the update's end, through the carrier's passthrough, at the
    /// cells of the client's screen, the pane starting at the place; no
    /// place, nothing placed.
    Passthrough(Option<PanePlace>),
    /// Inside the update, right after the row's cells.
    Inline,
}

impl Route {
    /// The way the pieces go to a terminal behind `carrier`: a carrier that
    /// wraps graphics takes them through its passthrough, none inline.
    pub(super) fn of(carrier: &Carrier) -> Self {
        match carrier.wraps_graphics {
            true => Self::Passthrough(carrier.place),
            false => Self::Inline,
        }
    }
}

/// Appends each row's pieces to its bytes in `lines`, after the cells, each
/// with an absolute move to its cell of the window, when the route is
/// inline; otherwise nothing. `pieces` and `places` are of each row, as
/// `Rendered` has them, and a row without bytes is not written, nor are
/// its pieces.
pub(super) fn inline(
    route: Route,
    lines: &mut [Option<Vec<u8>>],
    pieces: &[Vec<LinePiece>],
    places: &[Place],
) -> io::Result<()> {
    if route != Route::Inline {
        return Ok(());
    }
    for ((line, pieces), place) in lines.iter_mut().zip(pieces).zip(places) {
        let Some(bytes) = line else {
            continue;
        };
        for piece in pieces {
            output::move_to(place.row, place.column + usize::from(piece.column), bytes)?;
            bytes.extend_from_slice(&piece.bytes);
        }
    }
    Ok(())
}

/// Writes the tiles of every row of the window that the frame wrote, as
/// `wrote` tells for each of `places`, at their cells on the client's
/// screen; then the bars on the rows of those tiles again, whose characters
/// cover the picture under them, as they do where a bar is written after
/// its row. Only on the passthrough route: an inline piece was written with
/// its row. Nothing where no tile was kept back, nor without a place of the
/// pane, which no run that keeps tiles back lacks.
pub(super) fn place(
    route: Route,
    rendered: &Rendered,
    places: &[Place],
    wrote: &[bool],
    out: &mut impl Write,
) -> io::Result<()> {
    let Route::Passthrough(Some(pane)) = route else {
        return Ok(());
    };
    let written: Vec<usize> = (0..places.len())
        .filter(|&r| wrote[r])
        .map(|r| places[r].row)
        .collect();
    let tiled: Vec<usize> = (0..places.len())
        .filter(|&r| written.contains(&places[r].row) && !rendered.pieces[r].is_empty())
        .collect();
    if tiled.is_empty() {
        return Ok(());
    }
    output::reset_scroll_region(out)?;
    for &r in &tiled {
        let place = &places[r];
        let row = usize::from(pane.row) + place.row - 1;
        for tile in &rendered.pieces[r] {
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

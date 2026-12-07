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
//! right after its cells, with an absolute move to its cell. A piece that
//! says what it shows, a row of a held image over blank cells, is placed
//! here under the number of its cell, so two copies of one image never
//! share one, and cut around the bars on its row: a placement stays over
//! text written on it. Before a row is erased or written again, what its
//! pieces placed is deleted by those numbers; a frame drawn whole needs
//! no delete, as its clear takes every placement. Placing a number again
//! without its delete would leave a stuck copy in zellij. An image sent
//! again or deleted loses every placement, so each row whose pieces show
//! it is written again, not only the row that sent it.

use std::io::{self, Write};
use std::ops::Range;

use super::{Bar, Place, Rendered};
use crate::present::adapter::Crop;
use crate::present::output::{self, LinePiece, Writer};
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

/// Appends each row's pieces to its bytes, after the cells, each with an
/// absolute move to its cell of the window, when the route is inline, and
/// gives the pieces as they are placed, row by row, as `rendered.pieces`;
/// on the passthrough route nothing, as the pieces go as they are. A piece
/// that says what it shows is placed here, through the adapter of `writer`:
/// cut around the bars on its row, each part under the number of its first
/// cell in a window `columns` wide, with the delete of that number as what
/// takes it away. A row without bytes is not written, nor are its pieces.
pub(super) fn inline(
    route: Route,
    rendered: &mut Rendered,
    places: &[Place],
    columns: u16,
    writer: &mut Writer<'_>,
) -> io::Result<Option<Vec<Vec<LinePiece>>>> {
    if route != Route::Inline {
        return Ok(None);
    }
    let mut placed = Vec::with_capacity(places.len());
    for ((line, pieces), place) in rendered.lines.iter_mut().zip(&rendered.pieces).zip(places) {
        let mut row = Vec::new();
        let Some(bytes) = line else {
            placed.push(row);
            continue;
        };
        for piece in pieces {
            let Some(crop) = &piece.shows else {
                output::move_to(place.row, place.column + usize::from(piece.column), bytes)?;
                bytes.extend_from_slice(&piece.bytes);
                row.push(piece.clone());
                continue;
            };
            let first = place.column + usize::from(piece.column);
            let bars = (rendered.bars.iter()).filter(|bar| bar.row == place.row);
            for (from, crop) in cut(crop, first, bars) {
                let number = number(place.row, from, columns);
                let held = writer.held_part()?;
                let mut placing = Vec::new();
                held.place_crop(&crop, number, &mut placing)?;
                let mut away = Vec::new();
                held.unplace(crop.image, number, &mut away)?;
                output::move_to(place.row, from, bytes)?;
                bytes.extend_from_slice(&placing);
                let column = piece.column + u16::try_from(from - first).unwrap_or(u16::MAX);
                row.push(LinePiece {
                    column,
                    bytes: placing,
                    away,
                    shows: Some(crop),
                });
            }
        }
        placed.push(row);
    }
    Ok(Some(placed))
}

/// The parts of `crop`, drawn from the window's column `first`, that no
/// bar of `bars` lies over, each with the column it starts at: the whole
/// where none does, nothing where one covers it, and the cells left and
/// right of a bar in the middle.
fn cut<'a>(crop: &Crop, first: usize, bars: impl Iterator<Item = &'a Bar>) -> Vec<(usize, Crop)> {
    let whole: Range<usize> = first..first + usize::from(crop.columns);
    let mut parts = Vec::from([whole]);
    for bar in bars {
        parts = (parts.into_iter())
            .flat_map(|part| {
                let left = part.start..part.end.min(bar.columns.start);
                let right = part.start.max(bar.columns.end)..part.end;
                [left, right]
            })
            .filter(|part| !part.is_empty())
            .collect();
    }
    let across = crop.width / u32::from(crop.columns.max(1));
    (parts.into_iter())
        .map(|part| {
            let skipped = u32::try_from(part.start - first).unwrap_or(u32::MAX);
            let cells = u16::try_from(part.len()).unwrap_or(u16::MAX);
            let part_crop = Crop {
                x: crop.x + skipped * across,
                width: u32::from(cells) * across,
                columns: cells,
                ..*crop
            };
            (part.start, part_crop)
        })
        .collect()
}

/// The number a piece is placed under: that of its first cell, counted
/// from 1 along the rows of a window `columns` wide, the row and the column
/// from 1 too. Two pieces on the screen never start on one cell, so no two
/// share it, and a piece placed again at its cell is placed only after its
/// delete.
fn number(row: usize, column: usize, columns: u16) -> u32 {
    let cell = (row - 1) * usize::from(columns) + column;
    u32::try_from(cell).unwrap_or(u32::MAX)
}

/// Marks as sending each row of `rendered` with a piece that shows an
/// image whose placements the adapter of `writer` took away since the last
/// frame, as an image deleted or sent again does: the row is written again
/// with its pieces, also where its cells did not change and it sent
/// nothing itself. Nothing where the terminal holds no images.
pub(super) fn unplaced(rendered: &mut Rendered, writer: &mut Writer<'_>) -> io::Result<()> {
    if !writer.holds_images() {
        return Ok(());
    }
    let images = writer.held_part()?.take_unplaced();
    if images.is_empty() {
        return Ok(());
    }
    for (sent, pieces) in rendered.sent.iter_mut().zip(&rendered.pieces) {
        let shows = |piece: &LinePiece| {
            (piece.shows.as_ref()).is_some_and(|crop| images.contains(&crop.image))
        };
        *sent |= pieces.iter().any(shows);
    }
    Ok(())
}

/// Takes away what the old pieces of each row of `dirty` placed, before
/// the row is erased or written again: text written over a piece leaves
/// it. `old` is the pieces of the last frame, row by row as `dirty`.
pub(super) fn take_away(
    old: &[Vec<LinePiece>],
    dirty: &[bool],
    out: &mut impl Write,
) -> io::Result<()> {
    for (pieces, _) in old.iter().zip(dirty).filter(|(_, dirty)| **dirty) {
        for piece in pieces {
            out.write_all(&piece.away)?;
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

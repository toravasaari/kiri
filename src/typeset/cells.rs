//! Which cells pixels cover: the rules by which links, in reading mode and on a
//! PDF's pages, and the pictures that play in reading mode find theirs. The
//! rules are functions of pixels and the size of a cell. Which of two links
//! gets a cell that both claim is defined here too, as is the range of rows
//! from the first of several ranges to the end of the last ([`hull`]). Pure
//! arithmetic, with no page or terminal in it. Tests: `props.rs`, `tests.rs`.

#[cfg(test)]
mod props;
#[cfg(test)]
mod tests;

use std::ops::Range;

/// The cells, of `most`, that the pixels `pixels` along one axis touch, when
/// a cell has `cell` of them: from the cell of the first to that of the last.
pub fn cells_over(pixels: Range<u32>, cell: u32, most: u16) -> Range<u16> {
    let cells = |at: u32| u16::try_from(at).unwrap_or(u16::MAX).min(most);
    cells(pixels.start / cell)..cells(pixels.end.div_ceil(cell))
}

/// From the first row of several ranges of rows to the end of the last; none
/// when there is no range.
pub fn hull(rows: impl Iterator<Item = Range<usize>>) -> Option<Range<usize>> {
    rows.reduce(|all, rows| all.start.min(rows.start)..all.end.max(rows.end))
}

/// The columns a piece covers, `left..right` in pixels, with cells `cell_width`
/// wide: each column as `(column, over)`, where `over` says that the column's
/// centre is over the piece. A piece over no column's centre claims only the
/// column its middle is in, with `over` false. Empty when `right <= left`, and
/// for a piece wholly left of the picture (`right <= 0`).
pub fn columns_of_piece(left: f32, right: f32, cell_width: f32) -> Vec<(u16, bool)> {
    if right <= left || right <= 0.0 {
        return Vec::new();
    }
    let first = (left / cell_width - 0.5).ceil().max(0.0) as u16;
    let last = (right / cell_width - 0.5).ceil().max(0.0) as u16;
    if first >= last {
        let at = ((left + right) / 2.0 / cell_width).floor() as u16;
        return vec![(at, false)];
    }
    (first..last).map(|at| (at, true)).collect()
}

/// Whether a piece `top..top + height` in pixels is over the middle of row
/// `row`, in rows `cell_height` high. With `fallback`, a piece over no row's
/// middle is on the row its own middle is in, and on no other.
pub fn piece_on_row(top: f32, height: f32, row: u32, cell_height: f32, fallback: bool) -> bool {
    let within = |row: u32| {
        let middle = (row as f32 + 0.5) * cell_height;
        (top..top + height).contains(&middle)
    };
    if within(row) {
        return true;
    }
    if !fallback {
        return false;
    }
    // The rows whose middles are nearest the piece's top: one of them is the
    // first at or after it, to be sure of the float arithmetic of `within`.
    let first = ((top / cell_height) - 0.5).ceil().max(0.0) as u32;
    let holds_middle = (first.saturating_sub(1)..=first.saturating_add(1)).any(within);
    // Compared as floats: a piece above the picture has a negative row,
    // which a cast to an integer would turn into row 0.
    let own = ((top + height / 2.0) / cell_height).floor();
    !holds_middle && row as f32 == own
}

/// Who gets each of the `columns` cells of a row, of the `claims` on them: the
/// columns a link claims, whether its text is over their middles, and its
/// number. A cell goes to a link that is over its middle before one that has
/// it only for the middle of its text, and then to the earlier link. Gives the
/// runs of cells of one link, in order and apart, each with its link's number.
pub fn owned_runs(
    claims: impl IntoIterator<Item = (Range<u16>, bool, usize)>,
    columns: u16,
) -> Vec<(Range<u16>, usize)> {
    // The better claim on each cell is the smaller one.
    let mut owners: Vec<Option<(bool, usize)>> = vec![None; usize::from(columns)];
    for (claimed, over, number) in claims {
        let claim = (!over, number);
        let cells = owners.iter_mut().take(usize::from(claimed.end));
        for owner in cells.skip(usize::from(claimed.start)) {
            if owner.is_none_or(|owner| claim < owner) {
                *owner = Some(claim);
            }
        }
    }
    let mut runs: Vec<(Range<u16>, usize)> = Vec::new();
    for (at, owner) in (0..columns).zip(owners) {
        let Some((_, number)) = owner else { continue };
        match runs.last_mut() {
            Some((run, last)) if *last == number && run.end == at => run.end = at + 1,
            _ => runs.push((at..at + 1, number)),
        }
    }
    runs
}

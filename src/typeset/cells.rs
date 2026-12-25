//! Which cells a piece of a link in pixels covers: the rule that reading mode's
//! links use to find their cells, as functions of one piece and the size of a
//! cell. Pure arithmetic, with no page or terminal in it. Tests: `tests.rs`.

#[cfg(test)]
mod tests;

/// The columns a piece covers, `left..right` in pixels, with cells `cell_width`
/// wide: each column as `(column, over)`, where `over` says that the column's
/// centre is over the piece. A piece over no column's centre claims only the
/// column its middle is in, with `over` false. Empty when `right <= left`.
pub fn columns_of_piece(left: f32, right: f32, cell_width: f32) -> Vec<(u16, bool)> {
    if right <= left {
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
/// `row`, in rows `cell_height` high.
pub fn piece_on_row(top: f32, height: f32, row: u16, cell_height: f32) -> bool {
    let middle = (f32::from(row) + 0.5) * cell_height;
    (top..top + height).contains(&middle)
}

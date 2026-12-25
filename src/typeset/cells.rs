//! Which cells a piece of a link in pixels covers: the rule that reading mode's
//! links use to find their cells, as functions of one piece and the size of a
//! cell. Pure arithmetic, with no page or terminal in it. Tests: `props.rs`, `tests.rs`.

#[cfg(test)]
mod props;
#[cfg(test)]
mod tests;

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
pub fn piece_on_row(top: f32, height: f32, row: u16, cell_height: f32, fallback: bool) -> bool {
    let within = |row: u16| {
        let middle = (f32::from(row) + 0.5) * cell_height;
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
    let first = ((top / cell_height) - 0.5).ceil().max(0.0) as u16;
    let holds_middle = (first.saturating_sub(1)..=first.saturating_add(1)).any(within);
    // Compared as floats: a piece above the picture has a negative row,
    // which a cast to u16 would turn into row 0.
    let own = ((top + height / 2.0) / cell_height).floor();
    !holds_middle && f32::from(row) == own
}

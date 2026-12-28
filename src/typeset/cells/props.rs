//! Property tests of the rule from pixels to cells: every piece inside a
//! picture has a cell, and the fallback to the row of a piece's middle only
//! adds that row, and only to a piece over no row's middle.

use proptest::prelude::*;

use super::*;
use crate::testing::props_config;

/// A picture `columns` cells wide and `rows` cells high, with cells
/// `cell_width` by `cell_height` pixels, and a piece lying inside it, given
/// as fractions of the room it has.
fn picture() -> impl Strategy<Value = (u16, u16, f32, f32, [f32; 4])> {
    (
        1u16..=40,
        1u16..=40,
        4u16..=40,
        4u16..=40,
        [0.0f32..1.0, 0.0f32..1.0, 0.0f32..1.0, 0.0f32..1.0],
    )
        .prop_map(|(columns, rows, cw, ch, fractions)| {
            (columns, rows, f32::from(cw), f32::from(ch), fractions)
        })
}

/// A piece `left..right` by `top..bottom` in a picture of the size given,
/// inside it and at least a pixel big.
fn piece(size: f32, fraction: (f32, f32)) -> (f32, f32) {
    let start = fraction.0 * (size - 1.0);
    let end = start + 1.0 + fraction.1 * (size - start - 1.0);
    (start, end)
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    fn every_piece_inside_a_picture_has_a_cell_and_a_row(
        (columns, rows, cell_width, cell_height, [x, y, w, h]) in picture(),
    ) {
        let (left, right) = piece(f32::from(columns) * cell_width, (x, w));
        let (top, bottom) = piece(f32::from(rows) * cell_height, (y, h));
        let claims = columns_of_piece(left, right, cell_width);
        prop_assert!(!claims.is_empty(), "{left}..{right} claims no column");
        prop_assert!(claims.iter().all(|&(column, _)| column < columns));

        let on_rows = |fallback| {
            (0..rows)
                .filter(|&row| piece_on_row(top, bottom - top, u32::from(row), cell_height, fallback))
                .collect::<Vec<_>>()
        };
        let with = on_rows(true);
        prop_assert!(!with.is_empty(), "{top}..{bottom} has no row");
        let without = on_rows(false);
        prop_assert!(without.iter().all(|row| with.contains(row)));
        if without.is_empty() {
            let middle = ((top + bottom) / 2.0 / cell_height).floor() as u16;
            prop_assert_eq!(with, vec![middle]);
        } else {
            prop_assert_eq!(with, without);
        }
    }
}

use super::*;

#[test]
fn a_piece_claims_each_column_whose_centre_it_is_over() {
    // Cells 10 pixels wide: the centres are at 5, 15, 25 and 35.
    assert_eq!(
        columns_of_piece(12.0, 31.0, 10.0),
        vec![(1, true), (2, true)]
    );
}

#[test]
fn a_piece_over_no_column_centre_claims_the_column_its_middle_is_in() {
    // From 6 to 14 holds no centre (5 and 15 are outside), and its middle,
    // 10, is in column 1.
    assert_eq!(columns_of_piece(6.0, 14.0, 10.0), vec![(1, false)]);
}

#[test]
fn an_empty_or_backwards_piece_claims_no_column() {
    assert!(columns_of_piece(12.0, 12.0, 10.0).is_empty());
    assert!(columns_of_piece(31.0, 12.0, 10.0).is_empty());
}

#[test]
fn a_piece_is_on_the_row_whose_middle_is_in_it_and_on_no_other() {
    // Rows 20 pixels high: the middles are at 10, 30 and 50.
    assert!(piece_on_row(5.0, 10.0, 0, 20.0, false));
    assert!(!piece_on_row(5.0, 10.0, 1, 20.0, false));
}

#[test]
fn a_piece_between_two_row_middles_is_on_no_row() {
    // From 12 to 27 holds neither 10 nor 30.
    assert!(!(0..3).any(|row| piece_on_row(12.0, 15.0, row, 20.0, false)));
}

#[test]
fn a_piece_over_no_row_middle_is_on_the_row_of_its_middle_only_when_asked() {
    // Rows 20 pixels high: the piece from 12 to 27 holds no middle, and its
    // own middle, 19.5, is in row 0.
    assert!(!piece_on_row(12.0, 15.0, 0, 20.0, false));
    assert!(piece_on_row(12.0, 15.0, 0, 20.0, true));
    assert!(!piece_on_row(12.0, 15.0, 1, 20.0, true));
}

#[test]
fn a_piece_wholly_above_the_picture_is_on_no_row_even_with_the_fallback() {
    // Rows 20 pixels high: the piece from -30 to -25 is above row 0, and its
    // middle, -27.5, is above it too.
    assert!(!piece_on_row(-30.0, 5.0, 0, 20.0, true));
}

#[test]
fn a_piece_wholly_left_of_the_picture_claims_no_column() {
    // Cells 10 pixels wide: the piece from -25 to -5 lies left of column 0.
    assert!(columns_of_piece(-25.0, -5.0, 10.0).is_empty());
}

#[test]
fn a_cell_goes_to_the_link_over_its_middle_and_then_to_the_earlier() {
    // Link 0 has column 2 only for its middle, so link 1, over its middle,
    // has it; of links 1 and 2, both over column 3, the earlier has it.
    let claims = [
        (0..1, true, 0),
        (2..3, false, 0),
        (2..4, true, 1),
        (3..6, true, 2),
    ];
    assert_eq!(owned_runs(claims, 8), vec![(0..1, 0), (2..4, 1), (4..6, 2)]);
}

#[test]
fn the_runs_of_a_link_are_joined_and_cut_at_the_last_column() {
    // Two pieces of link 3 side by side are one run, and a gap makes two;
    // nothing is past the columns there are.
    let claims = [(0..2, true, 3), (2..3, false, 3), (5..9, true, 3)];
    assert_eq!(owned_runs(claims, 7), vec![(0..3, 3), (5..7, 3)]);
}

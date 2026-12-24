use super::largest_share;

#[test]
fn the_page_with_the_largest_share_in_view_is_the_one_taken() {
    // A third of a page against two fifths of a larger one.
    assert_eq!(largest_share([(0, 1, 3), (1, 2, 5)]), Some(1));
    assert_eq!(largest_share([(0, 2, 5), (1, 1, 3)]), Some(0));
}

#[test]
fn on_a_tie_the_upper_page_is_taken() {
    assert_eq!(largest_share([(0, 1, 2), (1, 3, 6)]), Some(0));
    assert_eq!(largest_share([(4, 7, 7), (5, 3, 3)]), Some(4));
}

#[test]
fn a_page_with_no_rows_and_no_pages_give_no_page() {
    assert_eq!(largest_share([(0, 0, 0), (1, 2, 4)]), Some(1));
    assert_eq!(largest_share([]), None);
}

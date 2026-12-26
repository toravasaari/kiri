//! The row after the last entry of contents that are only partly read.

use super::tests::text_of;
use super::*;
use crate::typeset::contents::Given;

/// The outline Alpha, Beta under it and Gamma, all on the first page.
fn outline(partial: bool) -> Contents {
    let given = [(1, "Alpha"), (2, "Beta"), (1, "Gamma")];
    let given = given.map(|(level, text)| Given {
        level,
        text: text.to_owned(),
        page: Some(0),
        folded: false,
    });
    Contents::listed(given, partial)
}

fn names() -> Vec<String> {
    vec!["a.pdf".to_owned()]
}

fn drawn(partial: bool, rows_shown: usize, first: usize) -> Vec<String> {
    let looks = Looks::plain(Style::default(), Style::default(), Style::default());
    let folds = Folds::default();
    let lines = rows(
        &outline(partial),
        (&folds, &names()),
        (None, None),
        (20, rows_shown),
        (&looks, first),
    );
    let text = |line| text_of(line).trim_end().to_owned();
    lines.iter().map(text).collect()
}

#[test]
fn an_ellipsis_is_after_the_entries_of_a_list_that_goes_on() {
    assert_eq!(
        drawn(true, 5, 0),
        [" ▾ Alpha", "     Beta", "   Gamma", "   …", ""]
    );
    assert_eq!(
        drawn(false, 5, 0),
        [" ▾ Alpha", "     Beta", "   Gamma", "", ""]
    );
}

#[test]
fn the_ellipsis_scrolls_with_the_entries() {
    // The scroll bar is at the end of a row.
    let last = &drawn(true, 2, 2)[1];
    assert!(last.starts_with("   …"), "{last:?}");
}

#[test]
fn no_key_selects_the_ellipsis_and_every_way_down_ends_at_the_last_entry() {
    let contents = outline(true);
    let pressed = |key, from| press(key, from, &contents, (&mut Folds::default(), &names()), 10);
    for key in [BarKey::Last, BarKey::PageDown] {
        for from in 0..3 {
            assert_eq!(
                pressed(key, from),
                Chosen::Selected(2),
                "{key:?} from {from}"
            );
        }
    }
    assert_eq!(pressed(BarKey::Down, 2), Chosen::Selected(2));
    assert_eq!(pressed(BarKey::Up, 2), Chosen::Selected(1));
}

#[test]
fn a_click_on_the_ellipsis_does_nothing() {
    let folds = Folds::default();
    let clicked = |row| hit(&outline(true), (&folds, &names()), 0, (20, 4, row));
    assert_eq!(clicked(3), Some(Clicked::Entry(2)));
    assert_eq!(clicked(4), None);
}

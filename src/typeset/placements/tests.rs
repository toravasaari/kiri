use std::rc::Rc;

use super::*;
use crate::typeset::images::size::{Shows, Size};
use crate::typeset::images::{ImageKey, PlacedKey};

fn placement(name: &str) -> Rc<Placement> {
    let size = Size {
        width: 20,
        height: 20,
        columns: 2,
        rows: 1,
    };
    Rc::new(Placement::block(ImageKey::from(name), size, Shows::Image))
}

fn line(name: &str) -> Line {
    Line::image(placement(name), 0)
}

fn keys(found: &[Placed<'_>]) -> Vec<String> {
    found
        .iter()
        .map(|placed| format!("{:?}", placed.placement.key))
        .collect()
}

fn named(names: &[&str]) -> Vec<String> {
    names
        .iter()
        .map(|name| format!("{:?}", PlacedKey::from(ImageKey::from(*name))))
        .collect()
}

#[test]
fn an_empty_walk_has_nothing() {
    assert!(walk(&[], 0..0).is_empty());
}

#[test]
fn the_one_above_the_view_comes_first_at_an_equal_distance() {
    let lines = [line("above.png"), line("in.png"), line("below.png")];
    let found = walk(&lines, 1..2);
    assert_eq!(keys(&found), named(&["in.png", "above.png", "below.png"]));
    assert_eq!(
        found.iter().map(Placed::in_view).collect::<Vec<_>>(),
        [true, false, false]
    );
    assert_eq!(
        found
            .iter()
            .map(|placed| placed.distance)
            .collect::<Vec<_>>(),
        [0, 1, 1]
    );
}

#[test]
fn a_placement_is_given_once_at_the_distance_of_its_nearest_line() {
    let (p, q) = (placement("p.png"), placement("q.png"));
    let lines = [
        Line::image(p.clone(), 0),
        Line::image(q, 0),
        line("v.png"),
        Line::image(p, 0),
    ];
    let found = walk(&lines, 2..3);
    assert_eq!(keys(&found), named(&["v.png", "p.png", "q.png"]));
    assert_eq!(found[1].distance, 1);
}

#[test]
fn a_part_of_many_lines_is_in_view_when_any_of_its_lines_is() {
    let part = placement("part.png");
    let lines: Vec<Line> = (0..30).map(|row| Line::image(part.clone(), row)).collect();
    let found = walk(&lines, 28..40);
    assert_eq!(found.len(), 1);
    assert!(found[0].in_view());
    // The row is the first line's.
    assert_eq!(found[0].row.map(|row| row.row), Some(0));
}

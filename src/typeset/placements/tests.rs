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

/// What `outwards` gives, each image with its distance and row, as `walk`
/// gives it.
fn both(lines: &[Line], visible: Range<usize>) -> [Vec<(String, usize, Option<u16>)>; 2] {
    let seen = |found: Vec<Placed<'_>>| -> Vec<(String, usize, Option<u16>)> {
        (found.into_iter())
            .map(|placed| {
                let key = format!("{:?}", placed.placement.key);
                (key, placed.distance, placed.row.map(|row| row.row))
            })
            .collect()
    };
    [
        seen(walk(lines, visible.clone())),
        seen(outwards(lines, visible).collect()),
    ]
}

#[test]
fn the_walk_outwards_gives_what_the_whole_walk_gives_in_its_order() {
    // Parts of many lines above, in and below the view, a picture of one
    // line beside the view at either side, and two side by side on a line.
    let part = |name: &str, rows: u16| -> Vec<Line> {
        let placement = placement(name);
        (0..rows)
            .map(|row| Line::image(placement.clone(), row))
            .collect()
    };
    let mut lines = Vec::new();
    lines.extend(part("far-above.png", 5));
    lines.extend(part("above.png", 30));
    lines.push(line("one-above.png"));
    lines.extend(part("in.png", 4));
    lines.push(line("one-below.png"));
    lines.extend(part("below.png", 30));
    let mut text = Line::image(placement("row.png"), 0);
    let embed = crate::typeset::style::Embed::new(placement("embed.png"), 0, 1);
    let style = crate::typeset::style::Style::default();
    (text.spans).push(crate::typeset::style::Span::embed("e", style, embed));
    lines.push(text);
    for view in [
        0..0,
        0..3,
        10..20,
        36..38,
        30..70,
        70..72,
        72..80,
        80..80,
        0..200,
    ] {
        let [whole, outwards] = both(&lines, view.clone());
        assert_eq!(outwards, whole, "{view:?}");
    }
    assert!(outwards(&[], 0..0).next().is_none());
}

#[test]
fn an_image_placed_again_apart_counts_where_the_walk_outwards_meets_it() {
    // As in `a_placement_is_given_once_at_the_distance_of_its_nearest_line`:
    // `p.png` is above and below the view, `q.png` above at the same
    // distance; the whole walk orders them by the first line of all.
    let (p, q) = (placement("p.png"), placement("q.png"));
    let lines = [
        Line::image(p.clone(), 0),
        Line::image(q, 0),
        line("v.png"),
        Line::image(p, 0),
    ];
    let found: Vec<Placed<'_>> = outwards(&lines, 2..3).collect();
    assert_eq!(keys(&found), named(&["v.png", "q.png", "p.png"]));
    assert_eq!(found[2].distance, 1);
}

#[test]
fn the_walk_outwards_stops_where_its_caller_does() {
    let lines: Vec<Line> = (0..1000).map(|n| line(&format!("{n}.png"))).collect();
    let near: Vec<Placed<'_>> = outwards(&lines, 500..501).take(3).collect();
    assert_eq!(keys(&near), named(&["500.png", "499.png", "501.png"]));
}

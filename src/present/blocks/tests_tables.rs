//! Tests of the block encoder's tables and its tone step, and of pictures
//! with no cells.

use std::collections::HashSet;

use super::encode::{palette16, palette256, truecolour};
use super::symbols::{Group, Set, table};
use super::tests::tango;
use super::{H, Sample, W, tone};

fn count(group: Group) -> usize {
    table().iter().filter(|(g, _)| *g == group).count()
}

#[test]
fn each_group_has_the_characters_the_experiment_has() {
    // Pinned from the experiment's tables; a typo in a point list changes
    // a count or makes two characters alike.
    for (group, n) in [
        (Group::Half, 2),
        (Group::Quad, 14),
        (Group::Eighths, 16),
        (Group::Sextant, 60),
        (Group::Wedge, 56),
        (Group::Octant, 254),
    ] {
        assert_eq!(count(group), n, "{group:?}");
    }
}

#[test]
fn no_two_characters_of_a_group_are_alike() {
    for group in [
        Group::Quad,
        Group::Eighths,
        Group::Sextant,
        Group::Wedge,
        Group::Octant,
    ] {
        let chars: HashSet<char> = table()
            .iter()
            .filter(|(g, _)| *g == group)
            .map(|(_, s)| s.ch)
            .collect();
        assert_eq!(chars.len(), count(group), "{group:?}");
    }
}

#[test]
fn a_wedge_is_neither_empty_nor_full() {
    for (g, s) in table() {
        if *g == Group::Wedge {
            assert!(s.mask != 0 && s.mask != !0, "{:?}", s.ch);
        }
    }
}

#[test]
fn a_picture_with_no_cells_gives_a_grid_with_no_cells() {
    let empty = Sample::new(0, 0, &[]);
    let set = Set::of(&[Group::Half, Group::Quad]);
    assert!(truecolour(&empty, set).cells.is_empty());
    assert!(palette256(&empty, set).cells.is_empty());
    assert!(palette16(&empty, set, &tango()).cells.is_empty());
}

fn one_cell(f: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
    let mut out = vec![];
    for y in 0..H {
        for x in 0..W {
            out.extend(f(x, y));
        }
    }
    out
}

#[test]
fn the_tone_step_leaves_a_dark_picture_dark() {
    let px = one_cell(|_, _| [30, 30, 30]);
    let toned = tone::apply(&Sample::new(1, 1, &px), &tango());
    assert_eq!(toned.len(), px.len());
    assert!(toned.iter().all(|&v| v < 60), "{:?}", &toned[..3]);
}

#[test]
fn the_tone_step_gives_a_faint_colour_more_chroma() {
    let px = one_cell(|_, _| [140, 120, 100]);
    let toned = tone::apply(&Sample::new(1, 1, &px), &tango());
    let spread = |c: &[u8]| f32::from(c[0] - c[2]) / f32::from(c[0]);
    assert!(
        spread(&toned) > spread(&px),
        "{:?} from {:?}",
        &toned[..3],
        &px[..3]
    );
}

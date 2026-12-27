//! The rule for each kind of place: what becomes of it when the file it is in,
//! or another one, shows another document.

use std::ops::Range;

use super::*;
use crate::session::document::{BarPlace, Reached, Went};
use crate::session::edition::{Aligned, Edition, Held, Moves};
use crate::session::reveal::Show;
use crate::session::sources::Session;
use crate::session::view::{Anchor, Need};
use crate::typeset::driver::Content;
use crate::typeset::model::File;
use crate::typeset::parse::parse;

fn stream(sources: [&str; 3]) -> Vec<File> {
    let file = |(name, source): (&str, &str)| File {
        name: name.to_owned(),
        document: parse(source).into(),
    };
    ["a.md", "b.md", "c.md"]
        .into_iter()
        .zip(sources)
        .map(file)
        .collect()
}

/// The editions of three files before and after file 1 shows another
/// document.
fn editions() -> (Edition, Edition) {
    let mut session = Session::new(["a.md", "b.md", "c.md"]);
    let view = session.base().id();
    let old = stream(["# A\n", "one two\n\nthree\n", "# C\n\nend\n"]);
    let before = Edition::new(Content::Files(&old), &session, view, None);
    let new = stream(["# A\n", "# New\n\n## Pages\n", "# C\n\nend\n"]);
    session.reload(session.base().shows()[1], None);
    let after = Edition::new(Content::Files(&new), &session, view, None);
    (before, after)
}

/// `value` after file 1 was replaced.
fn moved<T: Aligned + Clone>(value: T) -> Option<T> {
    let (before, after) = editions();
    let moves = Moves::replacing(&before, &after, &[1]);
    let held = Held::new(&before, value).align(&moves, &after)?;
    held.get(&after).cloned()
}

fn header(file: usize) -> Pos {
    Pos::block(file, &[])
}

#[test]
fn a_place_on_the_header_stays_and_one_on_what_the_file_showed_goes_to_the_first_block() {
    assert_eq!(moved(header(1)), Some(header(1)));
    let first = Some(Pos::block(1, &[0]));
    assert_eq!(moved(Pos::text(1, &[0], 0, 4)), first);
    assert_eq!(moved(Pos::block(1, &[1])), first);
    assert_eq!(moved(Pos::end(1, &[1])), first);
}

#[test]
fn a_place_in_another_file_stays() {
    for pos in [
        header(0),
        Pos::end(0, &[0]),
        header(2),
        Pos::text(2, &[1], 0, 2),
    ] {
        assert_eq!(moved(pos.clone()), Some(pos));
    }
}

#[test]
fn a_range_with_an_end_in_what_the_file_showed_is_dropped() {
    let text = |file, from, to| Pos::text(file, &[0], 0, from)..Pos::text(file, &[0], 0, to);
    let gone = [
        text(1, 0, 3),
        header(1)..Pos::text(1, &[0], 0, 3),
        Pos::text(0, &[0], 0, 0)..Pos::text(1, &[0], 0, 3),
        Pos::text(1, &[1], 0, 0)..Pos::text(2, &[0], 0, 1),
    ];
    for range in gone {
        assert_eq!(moved(range.clone()), None, "{range:?}");
    }
    let kept: [Range<Pos>; 4] = [
        text(0, 0, 1),
        text(2, 0, 1),
        header(1)..header(1),
        Pos::text(0, &[0], 0, 0)..Pos::text(2, &[0], 0, 1),
    ];
    for range in kept {
        assert_eq!(moved(range.clone()), Some(range));
    }
}

#[test]
fn a_block_that_the_file_showed_is_gone_and_those_of_other_files_stay() {
    let (before, after) = editions();
    let moves = Moves::replacing(&before, &after, &[1]);
    assert_eq!(moves.block(1, &[0]), None);
    assert_eq!(moves.block(2, &[1]), Some(vec![1]));
}

#[test]
fn the_top_of_the_view_on_what_the_file_showed_is_the_first_line_of_the_first_block() {
    let at = |pos, lines| Anchor::At { pos, lines };
    let first = |lines| Some(at(Pos::block(1, &[0]), lines));
    // Rows into a block, and the blank line above a block further on.
    assert_eq!(moved(at(Pos::text(1, &[0], 0, 4), 0)), first(0));
    assert_eq!(moved(at(Pos::block(1, &[0]), 5)), first(0));
    assert_eq!(moved(at(Pos::block(1, &[1]), -1)), first(0));
    // The blank line between the header and the first block is still there.
    assert_eq!(moved(at(Pos::text(1, &[0], 0, 0), -1)), first(-1));
    // On a header the rows stay, as they do in another file.
    for anchor in [
        at(header(1), 2),
        at(header(2), -1),
        at(Pos::block(2, &[1]), 3),
    ] {
        assert_eq!(moved(anchor.clone()), Some(anchor));
    }
    assert_eq!(moved(Anchor::Start), Some(Anchor::Start));
}

#[test]
fn what_the_view_waits_for_stays_what_it_was() {
    let note = Pos::text(1, &[0], 0, 0)..Pos::text(1, &[0], 0, 3);
    let place = |pos, lines| Need::Place { pos, lines };
    for need in [Need::End, place(header(1), 0), place(header(2), 3)] {
        assert_eq!(moved(need.clone()), Some(need));
    }
    // Rows into what the file showed are its first block, with none.
    let first = place(Pos::block(1, &[0]), 0);
    assert_eq!(moved(place(Pos::block(1, &[1]), 5)), Some(first));
    assert_eq!(moved(Need::Reveal(note, Show::Line)), None);
}

#[test]
fn the_entry_that_the_bar_went_to_is_the_same_entry_in_the_new_contents() {
    let (before, after) = editions();
    let texts = |edition: &Edition| -> Vec<String> {
        let entries = edition.contents.entries().iter();
        entries.map(|entry| entry.text.to_string()).collect()
    };
    assert_eq!(texts(&before), ["a.md", "A", "b.md", "c.md", "C"]);
    assert_eq!(
        texts(&after),
        ["a.md", "A", "b.md", "New", "Pages", "c.md", "C"]
    );
    let moves = Moves::replacing(&before, &after, &[1]);
    for (old, new) in [(0, 0), (1, 1), (2, 2), (3, 5), (4, 6)] {
        let mut bar = BarPlace::default();
        bar.reach(old, Some(7));
        let went = Went {
            file: 2,
            top: Some(7),
            replaced: false,
        };
        let start = Spot::Anchor(Held::new(&before, Anchor::Start));
        bar.save_view((start, None, 0), Some(went), None);
        bar.realigned(&moves, &after);
        // The top is a line of the old layout, and the view of the new one
        // gives it.
        let entry = |reached: Option<Reached>| reached.map(|at| (at.entry, at.top));
        assert_eq!(entry(bar.reached), Some((new, None)));
        let kept = bar.before.expect("the kept view");
        assert_eq!(entry(kept.reached), Some((new, None)));
        assert_eq!(kept.went.map(|went| (went.file, went.top)), Some((2, None)));
    }
    // An entry of what the file showed is gone with it.
    let moves = Moves::replacing(&after, &before, &[1]);
    let mut bar = BarPlace::default();
    bar.reach(3, Some(7));
    bar.realigned(&moves, &before);
    assert!(bar.reached.is_none());
}

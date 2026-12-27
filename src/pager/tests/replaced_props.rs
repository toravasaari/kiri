//! The rule of files that get other documents, as a property: whatever the
//! reader did and whichever files are replaced, in any order, the row at the
//! top of the view stays there, but for a row of what a replaced file showed,
//! which becomes the first row of the file's first block. A place to go back
//! to keeps the same rule.
//!
//! The rule is held against rows counted from the file's header, and not
//! against places, which is what the pager keeps.

use proptest::prelude::*;

use super::replaced::{TO_THE_FIRST_BLOCK, note, pages, replaced, stream, text, top_of};
use super::*;
use crate::session::step::harness::Harness;
use crate::session::view::Motion;
use crate::testing::props_config;
use crate::typeset::model::Block;
use crate::typeset::parse::{csv, file as text_file, parse};
use crate::typeset::position::Pos;
use crate::typeset::source_rows::Separator;

/// What a file shows.
#[derive(Clone, Copy, Debug)]
pub(super) enum Kind {
    Note,
    Pages(usize),
    /// Why a file cannot be shown.
    Error,
    Text(usize),
    Code(usize),
    Table(usize),
    /// Blocks inside blocks, the first block among them.
    Nested,
}

impl Kind {
    pub(super) fn document(self) -> Document {
        match self {
            Kind::Note => note(),
            Kind::Pages(count) => pages(count),
            Kind::Error => Document::new(vec![Block::Error("it cannot be opened".into())]),
            Kind::Text(count) => text("m", count),
            Kind::Code(lines) => {
                let code: String = (0..lines).map(|n| format!("let x{n} = {n};\n")).collect();
                text_file(&code, Some("rust"))
            }
            Kind::Table(rows) => {
                let rows: String = (0..rows).map(|n| format!("{n},name {n}\n")).collect();
                csv::parse(&format!("id,name\n{rows}"), Separator::Comma).expect("a CSV")
            }
            Kind::Nested => {
                parse("> A quote\n>\n> - one\n> - two\n>\n> ends\n\n## A heading\n\nText.\n")
            }
        }
    }
}

pub(super) fn kind() -> impl Strategy<Value = Kind> {
    prop_oneof![
        3 => Just(Kind::Note),
        3 => (1..6usize).prop_map(Kind::Pages),
        1 => Just(Kind::Error),
        2 => (1..12usize).prop_map(Kind::Text),
        1 => (1..150usize).prop_map(Kind::Code),
        1 => (1..40usize).prop_map(Kind::Table),
        1 => Just(Kind::Nested),
    ]
}

/// What happens between two looks at the top of the view.
#[derive(Clone, Debug)]
enum Event {
    /// The reader moves: so many times one of the keys of [`KEYS`].
    Moves(usize, usize),
    /// Files get other documents at once, each a share of the files there are.
    Replaced(Vec<(prop::sample::Index, Kind)>),
}

/// The keys that move the view.
const KEYS: [&[u8]; 8] = [b"j", b"k", b" ", b"b", b"G", b"g", b":n", b":p"];

fn event() -> impl Strategy<Value = Event> {
    let files = proptest::collection::vec((any::<prop::sample::Index>(), kind()), 1..3);
    prop_oneof![
        1 => (0..KEYS.len(), 1..8usize).prop_map(|(key, times)| Event::Moves(key, times)),
        1 => files.prop_map(Event::Replaced),
    ]
}

/// The row that `(file, rows)` is once `files` were replaced.
fn after((file, rows): (usize, isize), files: &[usize]) -> (usize, isize) {
    match files.contains(&file) {
        true => (file, rows.min(TO_THE_FIRST_BLOCK)),
        false => (file, rows),
    }
}

/// Whether the top of the view is the row `wanted`, or the last it can be
/// when the lines below that row are too few.
fn is_at(harness: &mut Harness, wanted: (usize, isize)) -> bool {
    let start = Pos::block(wanted.0, &[]);
    let start = harness.laid().map().line_of(&start).expect("a header");
    let view = harness.view();
    let above = view.rows_in(0..start) as isize + wanted.1;
    let top = view.rows_in(0..view.top()) as isize;
    let mut last = view.clone();
    last.scroll(Motion::End);
    top == above || (top < above && last.top() == view.top())
}

/// Runs the events on a stream of `kinds`, in reading mode when `read`.
fn holds(kinds: &[Kind], events: &[Event], read: bool) -> Result<(), TestCaseError> {
    let documents = kinds.iter().map(|kind| kind.document()).collect();
    let mut harness = stream(documents, read);
    // The place that Backspace goes back to, which a row with nothing on it
    // is not.
    let mut kept = None;
    for (at, event) in events.iter().enumerate() {
        match event {
            Event::Moves(key, times) => {
                for _ in 0..*times {
                    harness.keys(KEYS[*key]).waited_out();
                }
                let line = harness.view().top();
                if kept.is_none() && line > 0 && harness.laid().map().first_on(line).is_some() {
                    let top = top_of(&mut harness);
                    harness.keys(b":1\r").waited_out();
                    let jumped = harness.view().top() != line;
                    kept = jumped.then_some(top);
                }
            }
            Event::Replaced(files) => {
                let files: Vec<_> = (files.iter())
                    .map(|(file, kind)| (file.index(kinds.len()), *kind))
                    .collect();
                let numbers: Vec<_> = files.iter().map(|(file, _)| *file).collect();
                let top = top_of(&mut harness);
                let wanted = after(top, &numbers);
                let files = files
                    .iter()
                    .map(|(file, kind)| replaced(*file, kind.document()));
                harness.replace(files.collect()).waited_out();
                prop_assert!(
                    is_at(&mut harness, wanted),
                    "event {at}: from {top:?} to {:?}, not {wanted:?}",
                    top_of(&mut harness)
                );
                kept = kept.map(|kept| after(kept, &numbers));
            }
        }
    }
    if let Some(kept) = kept {
        harness.keys(b"\x7f").waited_out();
        prop_assert!(
            is_at(&mut harness, kept),
            "back at {:?}, not {kept:?}",
            top_of(&mut harness)
        );
    }
    Ok(())
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    fn the_top_of_the_view_stays_whichever_files_are_replaced(
        kinds in proptest::collection::vec(kind(), 1..5),
        events in proptest::collection::vec(event(), 1..8),
        read in any::<bool>(),
    ) {
        holds(&kinds, &events, read)?;
    }
}

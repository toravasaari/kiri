//! The folds of an outline that comes in slices and is read again, in any
//! order with the reader's own: a fold of the reader's stays until the
//! reader opens the entry, or a whole list has no such entry.

use proptest::prelude::*;

use super::*;
use crate::testing::props_config;
use crate::typeset::contents::Given;

/// How many titles there are: `0`, `1` and so on.
const TITLES: usize = 5;

/// One version of an outline: its titles in order, each with whether it
/// starts folded.
type Version = Vec<(usize, bool)>;

#[derive(Debug, Clone)]
enum Event {
    /// The document is read again, and this many entries of the version come
    /// first.
    Reload(Version, usize),
    /// The same version is read again, as after a change to a page.
    Again(usize),
    /// This many entries more come.
    Slice(usize),
    /// The reader folds or opens the entry at this place of the list.
    Fold(usize, bool),
}

fn version() -> impl Strategy<Value = Version> {
    let titles = Just((0..TITLES).collect::<Vec<_>>()).prop_shuffle();
    let kept = prop::collection::vec((any::<bool>(), any::<bool>()), TITLES);
    (titles, kept).prop_map(|(titles, kept)| {
        let titles = titles.into_iter().zip(kept);
        titles
            .filter(|(_, (kept, _))| *kept)
            .map(|(title, (_, folded))| (title, folded))
            .collect()
    })
}

fn event() -> impl Strategy<Value = Event> {
    prop_oneof![
        1 => (version(), 0..=TITLES).prop_map(|(version, first)| Event::Reload(version, first)),
        2 => (0..TITLES).prop_map(Event::Again),
        2 => (1..=TITLES).prop_map(Event::Slice),
        3 => (0..TITLES, any::<bool>()).prop_map(|(at, folded)| Event::Fold(at, folded)),
    ]
}

/// The bar's list of the first `read` entries of `version`.
fn list(version: &Version, read: usize) -> Contents {
    let given = version.iter().take(read).map(|&(title, folded)| Given {
        level: 1,
        text: title.to_string(),
        page: Some(0),
        folded,
    });
    Contents::listed(given, read < version.len())
}

/// Runs `events` and checks the rule after each: `Err` with the title that
/// is not as the reader left it.
fn run(events: &[Event]) -> Result<(), String> {
    let names = ["a.pdf".to_owned()];
    let mut folds = Folds::default();
    let mut version: Version = (0..TITLES).map(|title| (title, false)).collect();
    let mut read = TITLES;
    // As the reader left them: folded, or opened after a start as folded.
    let mut left: BTreeMap<String, bool> = BTreeMap::new();
    for (number, event) in events.iter().enumerate() {
        match event {
            Event::Reload(new, first) => (version, read) = (new.clone(), *first),
            Event::Again(first) => read = *first,
            Event::Slice(more) => read += more,
            Event::Fold(..) => {}
        }
        let contents = list(&version, read);
        if let Event::Fold(at, folded) = event {
            if let Some(entry) = contents.entries().get(*at) {
                folds.fold("a.pdf", entry, *folded);
                match *folded || entry.folded {
                    true => left.insert(entry.text.clone(), *folded),
                    false => left.remove(&entry.text),
                };
            }
        } else {
            folds.follow(&names, &contents);
        }
        if read >= version.len() {
            let listed = |title: &String| contents.entries().iter().any(|e| e.text == *title);
            left.retain(|title, folded| !*folded || listed(title));
        }
        for entry in contents.entries() {
            let is = folds.is_folded("a.pdf", entry);
            if left.get(&entry.text).is_some_and(|left| *left != is) {
                return Err(format!("entry {} after event {number}", entry.text));
            }
        }
    }
    Ok(())
}

#[test]
fn a_fold_stays_through_a_reload_that_gives_only_the_start_of_the_outline() {
    let version = vec![(0, false), (1, false)];
    let events = [
        Event::Reload(version.clone(), 2),
        Event::Fold(1, true),
        Event::Reload(version, 1),
        Event::Slice(1),
    ];
    assert_eq!(run(&events), Ok(()));
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    fn a_fold_is_as_the_reader_left_it_in_any_order_of_slices_and_reloads(
        events in prop::collection::vec(event(), 1..30),
    ) {
        prop_assert_eq!(run(&events), Ok(()));
    }
}

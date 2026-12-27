use super::*;
use crate::session::settings::SearchCase;
use crate::session::sources::Session;
use crate::typeset::contents::Given;
use crate::typeset::driver::Content;
use crate::typeset::model::Document;

/// `count` entries at the top of an outline, on the first page.
fn entries(count: usize) -> Vec<Given> {
    let entry = |at| Given {
        level: 1,
        text: format!("Entry {at}"),
        page: Some(0),
        folded: false,
    };
    (0..count).map(entry).collect()
}

/// The state that shows a PDF whose first slice had `count` entries, with
/// more after them.
fn showing(count: usize) -> State {
    let mut document = Document::new(Vec::new());
    document.outline = Some(Bookmarks {
        entries: entries(count),
        more: true,
    });
    let mut state = State::new(SearchCase::Smart);
    state.show(Content::Document(&document), &Session::new(["a.pdf"]));
    state
}

#[test]
fn a_slice_past_the_most_entries_is_cut_to_the_room_left() {
    for (first, more) in [(MOST_ENTRIES - 1, 3), (MOST_ENTRIES, 1), (1, MOST_ENTRIES)] {
        let mut state = showing(first);
        state.outline_came(
            0,
            Some(Bookmarks {
                entries: entries(more),
                more: true,
            }),
        );
        let edition = state.document().edition.as_ref().unwrap();
        assert_eq!(edition.contents.entries().len(), MOST_ENTRIES);
        assert!(!edition.reads_on(), "from {first}");
    }
}

#[test]
fn nothing_is_wanted_of_the_outline_of_a_pdf_that_is_being_read_again() {
    let mut state = showing(2);
    assert_eq!(state.outline_wanted(120, 0), Some((0, 2)));
    for waiting in [Waiting::Asked, Waiting::Came] {
        state.rereading = waiting;
        assert_eq!(state.outline_wanted(120, 0), None);
    }
}

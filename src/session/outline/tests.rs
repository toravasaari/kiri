use std::time::Instant;

use super::*;
use crate::session::settings::SearchCase;
use crate::session::sidebar;
use crate::session::sources::{Session, ViewId};
use crate::typeset::contents::Given;
use crate::typeset::driver::Content;
use crate::typeset::images::bookmarks::MOST_ENTRIES;
use crate::typeset::model::{Block, Document, File, PdfPage};

/// `count` entries at the top of an outline, on the first page.
fn entries(count: usize) -> Vec<Given> {
    named("Entry", count)
}

/// `count` entries as [`entries`] has them, each called `name` and its number.
fn named(name: &str, count: usize) -> Vec<Given> {
    let entry = |at| Given {
        level: 1,
        text: format!("{name} {at}"),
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

/// The state that shows the stream of two PDFs, `p` and `q`, `q` with its
/// bookmarks and `p` with none read yet.
fn streaming() -> State {
    let pdf = |name: &str, outline: Option<Bookmarks>| {
        let page = Block::PdfPage(PdfPage::new(1, 600.0, 800.0));
        let mut document = Document::new(vec![page]);
        document.outline = outline;
        File {
            name: name.to_owned(),
            document: document.into(),
        }
    };
    let whole = Bookmarks {
        entries: named("Q", 3),
        more: false,
    };
    let files = [pdf("p.pdf", None), pdf("q.pdf", Some(whole))];
    let mut state = State::new(SearchCase::Smart);
    state.show(Content::Files(&files), &Session::new(["p.pdf", "q.pdf"]));
    state
}

/// The text of the entry at `at`.
fn text_of(state: &State, at: usize) -> String {
    let edition = state.document().edition.as_ref().unwrap();
    edition.contents.entries()[at].text.clone()
}

/// The text of the entry in row `row` of the bar's list.
fn row_text(state: &State, row: usize) -> String {
    let edition = state.document().edition.as_ref().unwrap();
    let folds = (&state.sidebar.folds, &edition.names[..]);
    let at = sidebar::listed(&edition.contents, folds)[row];
    text_of(state, at.expect("an entry"))
}

/// Two entries more for `p`, above those of `q`.
fn more_of_p(state: &mut State) {
    state.outline_came(
        0,
        Some(Bookmarks {
            entries: named("P", 2),
            more: false,
        }),
    );
}

#[test]
fn entries_that_come_above_move_the_selection_the_jump_and_the_list_along() {
    let mut state = streaming();
    // `p.pdf`, `q.pdf` and `q`'s three entries: its second is number 3, on
    // the list's sixth row, after `p`'s `…` and the blank one between the
    // files.
    assert_eq!(text_of(&state, 3), "Q 1");
    state.sidebar.selected = Some(3);
    let bar = &mut doc!(state).bar;
    bar.reach(3, Some(0));
    bar.first = 3;
    bar.scroll_free(5, 0);
    more_of_p(&mut state);
    assert_eq!(state.sidebar.selected, Some(5));
    let bar = &state.document().bar;
    assert_eq!(bar.reached.map(|reached| reached.entry), Some(5));
    let scrolled = bar.scrolled.unwrap().first;
    assert_eq!(row_text(&state, bar.first), "q.pdf");
    assert_eq!(row_text(&state, scrolled), "Q 1");
}

#[test]
fn entries_that_come_under_an_opened_view_leave_its_selection() {
    let mut state = streaming();
    doc!(state).bar.reach(3, Some(0));
    state.push_view(ViewId::BASE, Vec::new(), Instant::now());
    state.sidebar.selected = Some(3);
    more_of_p(&mut state);
    assert_eq!(state.sidebar.selected, Some(3));
    let reached = state.base.bar.reached.map(|reached| reached.entry);
    assert_eq!(reached, Some(5));
}

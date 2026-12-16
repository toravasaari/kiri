//! The contents bar's place in a view: where its list starts, where the
//! reader scrolled it, the heading the last jump from it reached, and the
//! view that its focus keeps for Escape. The place goes through a reload,
//! through a visit to another view and back, and through Escape and Enter.
//! The window is 120 × 12: the bar has 11 rows, and `many(30)` lists
//! 30 headings, `H00` to `H29`, each a paragraph apart.

use super::sidebar::{many, wheel_down};
use super::*;
use crate::session::areas::Role;
use crate::session::sidebar::Visibility;
use crate::session::step::harness::Harness;

/// The bar's place in the top view of a run, as a value to compare.
#[derive(Debug, PartialEq, Eq)]
struct Place {
    /// The listed row at the top of the bar.
    first: usize,
    /// The reader's scroll of the list: its first row and the view's top
    /// then.
    scrolled: Option<(usize, usize)>,
    /// The last jump from the bar: the entry and the view's top after it.
    reached: Option<(usize, usize)>,
    /// Whether the view is kept for Escape, and the jump that it keeps.
    kept: Option<Option<(usize, usize)>>,
}

fn place_of(harness: &mut Harness) -> Place {
    let doc = harness.state().document();
    let reached = |reached: &Option<crate::session::document::Reached>| {
        reached.map(|reached| (reached.entry, reached.top))
    };
    Place {
        first: doc.bar.first,
        scrolled: (doc.bar.scrolled).map(|scrolled| (scrolled.first, scrolled.top)),
        reached: reached(&doc.bar.reached),
        kept: doc.bar.before.as_ref().map(|kept| reached(&kept.reached)),
    }
}

/// A run of `source` with the bar open, in a window of 120 × 12, with
/// `toc_preview` as chosen, and `files` that a link may open.
fn harness(source: &str, toc_preview: bool, files: &[(&str, &str)]) -> Harness {
    let settings = PagerSettings {
        sidebar: Visibility::Auto,
        toc_preview,
        ..PagerSettings::new(SearchCase::Smart)
    };
    let mut harness = Harness::new(source, (120, 12))
        .caps(screen_caps(120))
        .settings(settings);
    for (path, source) in files {
        harness = harness.with_file(path, source);
    }
    harness
}

/// How many headings the bar lists.
fn listed(harness: &mut Harness) -> usize {
    let edition = harness.state().document().edition.as_ref();
    edition.map_or(0, |edition| edition.contents.entries().len())
}

/// Reads the document again, as `r` does, after the reader edited it to
/// `source`.
fn reload(harness: &mut Harness, source: &str) {
    harness.edit(source);
    harness.keys(b"r").idle();
}

#[test]
fn a_reload_keeps_the_readers_scroll_of_the_list_and_where_the_list_starts() {
    on_both(|| {
        let source = many(30);
        let mut harness = harness(&source, false, &[]).reloadable();
        harness.keys(&wheel_down(5, 3));
        let scrolled = place_of(&mut harness);
        assert_eq!(scrolled.scrolled, Some((3, 0)), "{scrolled:?}");
        assert_eq!(scrolled.first, 3);
        reload(&mut harness, &format!("{source}# Last\n\nend\n"));
        assert_eq!(listed(&mut harness), 31, "the document was read again");
        assert_eq!(place_of(&mut harness), scrolled);
    });
}

#[test]
fn a_reload_that_moves_the_view_takes_the_scroll_of_the_list_along() {
    on_both(|| {
        // The document is scrolled by its own keys, and then the list by
        // the wheel; the reload puts a heading above, so that the view's
        // top is another line of the new layout.
        let source = many(30);
        let mut harness = harness(&source, false, &[]).reloadable();
        harness.keys(b"jjjjjjjjjjjj").keys(&wheel_down(5, 3));
        let top = harness.view().top();
        assert_eq!(place_of(&mut harness).scrolled, Some((3, top)));
        reload(&mut harness, &format!("# New\n\nfirst\n\n{source}"));
        assert_eq!(listed(&mut harness), 31, "the document was read again");
        let moved = harness.view().top();
        assert_ne!(moved, top, "the same words are on other lines");
        let place = place_of(&mut harness);
        assert_eq!((place.first, place.scrolled), (3, Some((3, moved))));
        // The list is the reader's until the document moves.
        harness.keys(b"j");
        let place = place_of(&mut harness);
        assert_eq!((place.first, place.scrolled), (3, None));
    });
}

#[test]
fn a_reload_forgets_the_last_jump_and_the_jump_the_kept_view_has_and_keeps_the_view() {
    on_both(|| {
        let source = many(30);
        let mut harness = harness(&source, true, &[]).reloadable();
        // A jump to H01 with Enter, then the focus again, and the selection
        // moved by two: the view is kept at H01, and shows H03.
        harness
            .keys(b"t")
            .keys(b"j")
            .keys(b"\r")
            .keys(b"t")
            .keys(b"jj");
        let top = harness.view().top();
        let place = place_of(&mut harness);
        assert!(top > 0 && place.reached == Some((3, top)), "{place:?}");
        assert_eq!(place.kept, Some(Some((1, 5))), "{place:?}");
        reload(&mut harness, &format!("# New\n\nfirst\n\n{source}"));
        assert_eq!(listed(&mut harness), 31, "the document was read again");
        // Entry 3 of the old contents is another heading now: the jump is
        // forgotten; the kept view stays, and knows no jump.
        let place = place_of(&mut harness);
        assert_eq!((place.reached, place.kept), (None, Some(None)));
        assert_eq!(harness.state().key_area, Role::Contents);
        // Escape puts the view back at H01, which is on a later line now.
        harness.keys(b"\x1b").idle();
        let place = place_of(&mut harness);
        assert_eq!((place.reached, place.kept), (None, None));
        let seen = harness.seen().last().unwrap();
        let first = super::sidebar::document_of(seen);
        assert!(
            first.lines().next().is_some_and(|row| row.contains("H01")),
            "{}",
            seen.text()
        );
    });
}

/// The link to a file at the top of a document of 30 headings, and the file.
fn linked() -> (String, &'static str) {
    let source = format!("# H00\n\n[go](docs/other.md)\n\n{}", many(30));
    (source, "# Other\n\nRow a\n\nRow b\n")
}

#[test]
fn going_to_another_view_and_back_leaves_the_place_the_list_had() {
    on_both(|| {
        let (source, other) = linked();
        let mut harness = harness(&source, false, &[("docs/other.md", other)]);
        harness.keys(&wheel_down(5, 3));
        let scrolled = place_of(&mut harness);
        assert_eq!((scrolled.first, scrolled.scrolled), (3, Some((3, 0))));
        // Tab selects the link, Enter opens the file over the document.
        harness.keys(b"\t").keys(b"\r");
        assert!(
            harness.seen().last().unwrap().text().contains("› other.md"),
            "the file shows"
        );
        // The other view has a bar of its own, at its start.
        let fresh = Place {
            first: 0,
            scrolled: None,
            reached: None,
            kept: None,
        };
        assert_eq!(place_of(&mut harness), fresh);
        harness.keys(b"\x7f");
        assert_eq!(place_of(&mut harness), scrolled);
    });
}

#[test]
fn going_to_another_view_and_back_leaves_the_last_jump_from_the_bar() {
    on_both(|| {
        let (source, other) = linked();
        let mut harness = harness(&source, true, &[("docs/other.md", other)]);
        // A jump to H00 with Enter gives the focus back to the document.
        harness.keys(b"t").keys(b"\r");
        let reached = place_of(&mut harness);
        assert_eq!((reached.reached, reached.kept), (Some((0, 0)), None));
        harness.keys(b"\t").keys(b"\r");
        assert!(
            harness.seen().last().unwrap().text().contains("› other.md"),
            "the file shows"
        );
        assert_eq!(place_of(&mut harness).reached, None);
        harness.keys(b"\x7f");
        assert_eq!(place_of(&mut harness), reached);
    });
}

#[test]
fn with_the_preview_a_moved_selection_moves_the_view_and_escape_puts_it_and_the_jump_back() {
    on_both(|| {
        let source = many(30);
        let mut harness = harness(&source, true, &[]);
        // A jump to H01, and the focus again: the view is kept there.
        harness.keys(b"t").keys(b"j").keys(b"\r").keys(b"t");
        let top = harness.view().top();
        let kept = place_of(&mut harness);
        assert_eq!(kept.reached, Some((1, top)));
        assert_eq!(kept.kept, Some(Some((1, top))));
        // The selection moves the view, and the last jump with it; the kept
        // view still has the jump it had.
        harness.keys(b"jj");
        let moved = harness.view().top();
        assert!(moved > top, "{moved} {top}");
        let place = place_of(&mut harness);
        assert_eq!(place.reached, Some((3, moved)));
        assert_eq!(place.kept, Some(Some((1, top))));
        // Escape: the focus goes to the document, the view and the jump
        // come back, and nothing is kept.
        harness.keys(b"\x1b").idle();
        assert_eq!(harness.state().key_area, Role::Document);
        assert_eq!(harness.view().top(), top);
        let place = place_of(&mut harness);
        assert_eq!((place.reached, place.kept), (Some((1, top)), None));
    });
}

#[test]
fn enter_keeps_the_view_the_selection_moved_it_to_and_drops_what_was_kept() {
    on_both(|| {
        let source = many(30);
        let mut harness = harness(&source, true, &[]);
        harness.keys(b"t").keys(b"jj");
        assert_eq!(place_of(&mut harness).kept, Some(None));
        harness.keys(b"\r");
        let top = harness.view().top();
        assert!(top > 0);
        assert_eq!(harness.state().key_area, Role::Document);
        let place = place_of(&mut harness);
        assert_eq!((place.reached, place.kept), (Some((2, top)), None));
    });
}

#[test]
fn without_the_preview_the_focus_keeps_no_view_and_the_view_stays_put() {
    on_both(|| {
        let source = many(30);
        let mut harness = harness(&source, false, &[]);
        harness.keys(b"t").keys(b"jj");
        assert_eq!(harness.view().top(), 0);
        let place = place_of(&mut harness);
        assert_eq!((place.reached, place.kept), (None, None));
        harness.keys(b"\x1b").idle();
        assert_eq!(harness.state().key_area, Role::Document);
        assert_eq!(place_of(&mut harness).kept, None);
    });
}

#[test]
fn the_focus_and_a_key_of_the_bar_end_the_readers_scroll_of_the_list() {
    on_both(|| {
        let source = many(30);
        let mut harness = harness(&source, false, &[]);
        harness.keys(&wheel_down(5, 3));
        assert_eq!(place_of(&mut harness).scrolled, Some((3, 0)));
        // The focus: the selection starts at the entry the bar marks, and
        // the list moves the least that shows it.
        harness.keys(b"t");
        let place = place_of(&mut harness);
        assert_eq!((place.first, place.scrolled), (0, None));
        // A key of the bar brings the selection into view, wherever the
        // wheel took the list.
        harness.keys(&wheel_down(5, 3));
        assert_eq!(place_of(&mut harness).scrolled, Some((3, 0)));
        harness.keys(b"j");
        let place = place_of(&mut harness);
        assert_eq!((place.first, place.scrolled), (0, None));
    });
}

#[test]
fn going_back_in_a_view_ends_the_readers_scroll_of_the_list() {
    on_both(|| {
        let source = format!("[to the end](#h29)\n\n{}", many(30));
        let mut harness = harness(&source, false, &[]);
        harness.keys(&wheel_down(5, 3));
        assert!(place_of(&mut harness).scrolled.is_some());
        // Tab selects the link, Enter jumps to the heading, Backspace comes
        // back to where the view was.
        harness.keys(b"\t").keys(b"\r").keys(b"\x7f");
        assert_eq!(place_of(&mut harness).scrolled, None);
    });
}

#[test]
fn a_click_in_the_document_drops_the_kept_view_and_escape_has_nothing_to_put_back() {
    on_both(|| {
        let source = many(30);
        let mut harness = harness(&source, true, &[]);
        harness.keys(b"t").keys(b"jj");
        let moved = harness.view().top();
        assert!(moved > 0);
        assert_eq!(place_of(&mut harness).kept, Some(None));
        // A click far to the right is in the document, not on the bar.
        harness.keys(&super::sidebar::click(100, 3));
        assert_eq!(harness.state().key_area, Role::Document);
        // The previewed place stays, and no view is kept for Escape.
        assert_eq!(harness.view().top(), moved);
        assert_eq!(place_of(&mut harness).kept, None);
    });
}

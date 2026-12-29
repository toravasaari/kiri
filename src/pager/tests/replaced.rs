//! A file of the stream gets another document while the reader looks at the
//! stream, as a PDF that opened late gets its pages in the place of its note:
//! what the reader has at the top of the view stays there until they move.
//!
//! The tests run on the harness, whose `replace` does what the loop does when
//! documents came. The rule is in `src/session/replaced.rs`.

use super::reading::reading;
use super::*;
use crate::session::replaced::Replaced;
use crate::session::sidebar::Visibility;
use crate::session::step::harness::Harness;
use crate::session::view::Need;
use crate::typeset::model::{Block, PdfPage};
use crate::typeset::parse::parse;
use crate::typeset::position::Pos;

/// The window of the tests.
pub(super) const WINDOW: (u16, u16) = (60, 12);

/// A PDF of `count` pages, each less than a window high.
pub(super) fn pages(count: usize) -> Document {
    let page = |number| Block::PdfPage(PdfPage::new(number, 300.0, 200.0));
    Document::new((1..=count).map(page).collect())
}

/// The note that stands for a PDF, of a few lines in the window.
pub(super) fn note() -> Document {
    parse(
        "Opening the PDF, which takes a while because the file is on a disk far away and has a great many pages in it.\n",
    )
}

/// `count` paragraphs, each with a word of its own: `{word}{n}z`.
pub(super) fn text(word: &str, count: usize) -> Document {
    let line = |n| format!("Paragraph {word}{n}z.\n\n");
    parse(&(1..=count).map(line).collect::<String>())
}

/// `documents` as the files of a stream, named `file0` and on.
pub(super) fn named(documents: Vec<Document>) -> Vec<File> {
    let file = |(at, document): (usize, Document)| File {
        name: format!("file{at}"),
        document: document.into(),
    };
    documents.into_iter().enumerate().map(file).collect()
}

/// The harness on a stream of `documents`, in reading mode when `read`, the
/// first frame drawn.
pub(super) fn stream(documents: Vec<Document>, read: bool) -> Harness {
    let files = named(documents);
    let caps = Capabilities::kitty_with_cells(WINDOW.0);
    let mut harness = Harness::new("", WINDOW).caps(caps).stream(files);
    if read {
        harness = harness.reading(reading());
    }
    harness.seen();
    harness
}

/// File `file` shows `document` from now on.
pub(super) fn replaced(file: usize, document: Document) -> Replaced {
    Replaced {
        file,
        document: document.into(),
    }
}

/// The row at the top of the view, which the sticky row may cover, as the
/// file it is in and the rows down to it from the header's first. A row with
/// nothing on it goes with what is below it, so those between the last thing
/// a file shows and the next header are that header's, above it.
pub(super) fn top_of(harness: &mut Harness) -> (usize, isize) {
    let view = harness.view().clone();
    let (laid, top) = (harness.laid(), view.top());
    let map = laid.map();
    let below = (top..laid.len()).find_map(|line| map.first_on(line));
    let on = below.or_else(|| (0..top).rev().find_map(|line| map.first_on(line)));
    let file = on.expect("a line that shows something").file;
    let start = map.line_of(&Pos::block(file, &[])).expect("a header");
    match start <= top {
        true => (file, view.rows_in(start..top) as isize),
        false => (file, -(view.rows_in(top..start) as isize)),
    }
}

/// The rows from a header's first to the first block below it.
const TO_THE_FIRST_BLOCK: isize = 4;

/// Runs `test` in text and in reading mode.
fn on_both(test: impl Fn(bool)) {
    [false, true].into_iter().for_each(test);
}

#[test]
fn the_top_in_another_file_stays_when_a_file_above_or_below_it_is_replaced() {
    on_both(|read| {
        for above in [true, false] {
            let mut harness = stream(vec![note(), text("a", 30), note()], read);
            harness.keys(b":n").keys(b"jjjjjjj").waited_out();
            let top = top_of(&mut harness);
            assert_eq!(top.0, 1);
            let lines = harness.view().top();
            let at = if above { 0 } else { 2 };
            harness.replace(vec![replaced(at, pages(3))]);
            assert_eq!(top_of(&mut harness), top, "read {read}, above {above}");
            assert_eq!(harness.view().top() > lines, above, "the line moved");
        }
    });
}

#[test]
fn the_top_on_the_header_stays_and_on_the_note_becomes_the_top_of_the_first_page() {
    on_both(|read| {
        let mut on_the_note = 0;
        for down in 0..8 {
            let mut harness = stream(vec![text("a", 3), note(), text("b", 30)], read);
            harness.keys(b":n");
            for _ in 0..down {
                harness.keys(b"j");
            }
            let (file, rows) = top_of(&mut harness);
            harness.replace(vec![replaced(1, pages(3))]);
            let wanted = match (file, rows) {
                // Past the note is the blank row above the next header.
                (1, rows) => (1, rows.min(TO_THE_FIRST_BLOCK)),
                other => other,
            };
            on_the_note += usize::from(file == 1 && rows > TO_THE_FIRST_BLOCK);
            assert_eq!(top_of(&mut harness), wanted, "read {read}, down {down}");
        }
        assert!(on_the_note > 0, "a row inside the note was tried");
    });
}

#[test]
fn a_view_at_the_end_stays_where_it_is_and_does_not_go_to_the_new_end() {
    on_both(|read| {
        let mut harness = stream(vec![text("a", 30), note()], read);
        harness.keys(b"G").waited_out();
        assert!(harness.view().at_end());
        let top = top_of(&mut harness);
        assert_eq!(top.0, 0, "the text of the first file is in view");
        harness.replace(vec![replaced(1, pages(3))]);
        assert_eq!(top_of(&mut harness), top, "read {read}");
        assert!(!harness.view().at_end());
    });
}

#[test]
fn a_g_that_waits_goes_to_the_end_of_the_new_files() {
    let mut harness = stream(vec![text("a", 2000), note()], true);
    harness.keys(b"G");
    assert_eq!(harness.view().need(), Some(&Need::End), "G waits");
    harness.replace(vec![replaced(1, pages(9))]).waited_out();
    assert!(harness.laid().is_whole());
    assert!(harness.view().at_end());
    assert_eq!(top_of(&mut harness).0, 1, "in the pages");
}

#[test]
fn a_move_to_a_file_that_waits_ends_on_the_header_of_the_file_replaced() {
    let mut harness = stream(vec![text("a", 2000), note(), text("b", 30)], true);
    harness.keys(b":n");
    assert!(harness.view().need().is_some(), "the move waits");
    harness.replace(vec![replaced(1, pages(9))]).waited_out();
    assert_eq!(top_of(&mut harness), (1, 0));
    // The next `:n` goes on from the file that this one went to.
    harness.keys(b":n").waited_out();
    assert_eq!(top_of(&mut harness), (2, 0));
}

#[test]
fn a_file_the_reader_went_to_is_left_once_the_new_pages_put_it_off_the_screen() {
    on_both(|read| {
        let mut harness = stream(vec![note(), note()], read);
        let status = |harness: &mut Harness| {
            let text = harness.seen().last().expect("a frame").text();
            text.lines().last().unwrap_or_default().to_owned()
        };
        // The stream is too short to put the header at the top.
        harness.keys(b":n");
        assert_eq!(top_of(&mut harness).0, 0);
        assert!(status(&mut harness).contains("file1 [2/2]"), "read {read}");
        harness.replace(vec![replaced(0, pages(9))]).waited_out();
        assert_eq!(top_of(&mut harness).0, 0, "the top stays");
        let shown = status(&mut harness);
        assert!(shown.contains("file0 [1/2]"), "read {read}: {shown}");
        // The next `:n` goes on from there, to the header on the last page.
        harness.keys(b":n").waited_out();
        let shown = status(&mut harness);
        assert!(shown.contains("file1 [2/2]"), "read {read}: {shown}");
        assert!(harness.view().at_end());
    });
}

#[test]
fn a_smaller_window_keeps_the_file_the_reader_went_to_and_next_skips_none() {
    on_both(|read| {
        let files = ["a", "b", "c", "z"].map(|name| text(name, 1));
        let mut harness = stream(files.into(), read);
        let status = |harness: &mut Harness| {
            let text = harness.seen().last().expect("a frame").text();
            text.lines().last().unwrap_or_default().to_owned()
        };
        harness.resize(100, 24).keys(b"");
        harness.keys(b":n");
        assert!(status(&mut harness).contains("file1 [2/4]"), "read {read}");
        // The file is now below the screen.
        harness.resize(40, 4).keys(b"");
        let shown = status(&mut harness);
        assert!(shown.contains("[2/4]"), "read {read}: {shown}");
        harness.keys(b":n").waited_out();
        let shown = status(&mut harness);
        assert!(shown.contains("[3/4]"), "read {read}: {shown}");
    });
}

#[test]
fn a_zoom_keeps_the_file_the_reader_went_to_and_next_skips_none() {
    let files = ["a", "b", "c", "d", "z"].map(|name| text(name, 2));
    let mut harness = stream(files.into(), true);
    let status = |harness: &mut Harness| {
        let text = harness.seen().last().expect("a frame").text();
        text.lines().last().unwrap_or_default().to_owned()
    };
    harness.resize(100, 24).keys(b"").waited_out();
    harness.keys(b":n").waited_out().keys(b":n").waited_out();
    for &key in b"ZZZZzzzzzzzz" {
        harness.keys(&[key]).waited_out();
    }
    // The file is now off the screen.
    let view = harness.view().clone();
    let laid = harness.laid();
    let mut shown = view.visible().filter_map(|line| laid.map().first_on(line));
    assert!(shown.all(|pos| pos.file != 2), "the file is off the screen");
    let line = status(&mut harness);
    assert!(line.contains("[3/5]"), "{line}");
    harness.keys(b":n").waited_out();
    let line = status(&mut harness);
    assert!(line.contains("[4/5]"), "{line}");
}

#[test]
fn a_file_the_reader_went_to_stays_the_current_one_while_it_is_on_the_screen() {
    on_both(|read| {
        let mut harness = stream(vec![note(), note()], read);
        harness.keys(b":n");
        harness.replace(vec![replaced(1, pages(9))]).waited_out();
        assert_eq!(top_of(&mut harness).0, 0, "the top stays");
        let went = harness.state().document().went;
        assert_eq!(went.map(|went| went.file), Some(1), "read {read}");
    });
}

#[test]
fn an_entry_jumped_to_is_left_once_the_new_pages_put_it_off_the_screen() {
    on_both(|read| {
        let mut harness = with_bar(vec![note(), parse("# Last\n\nText.\n")], read);
        harness.keys(b"t").keys(b"G").keys(b"\r").waited_out();
        let current = |harness: &mut Harness| {
            let top = harness.view().top();
            let reached = harness.state().document().bar.reached_at(top);
            entry_text(harness, reached.map(|reached| reached.entry))
        };
        assert_eq!(current(&mut harness).as_deref(), Some("Last"));
        harness.replace(vec![replaced(0, pages(9))]).waited_out();
        assert_eq!(current(&mut harness), None, "read {read}");
    });
}

#[test]
fn the_match_the_reader_is_on_stays_and_one_on_the_note_is_dropped() {
    let mut harness = stream(vec![note(), text("a", 30), note()], false);
    // The view goes on from the match, so that it is not the one at the top.
    harness.keys(b"/paragraph\r").keys(b"n").keys(b"jjjjjjj");
    let current = |harness: &mut Harness| {
        let search = harness.state().document().search.as_ref().unwrap();
        search.current().map(|found| found.range.clone())
    };
    let (at, top) = (current(&mut harness), top_of(&mut harness));
    assert_eq!(at.as_ref().map(|range| range.start.file), Some(1));
    harness.replace(vec![replaced(0, pages(2)), replaced(2, pages(2))]);
    assert_eq!((current(&mut harness), top_of(&mut harness)), (at, top));

    let mut harness = stream(vec![text("a", 3), note(), text("b", 30)], false);
    harness.keys(b"/disk\r");
    assert_eq!(current(&mut harness).map(|range| range.start.file), Some(1));
    harness.replace(vec![replaced(1, pages(2))]);
    assert_eq!(current(&mut harness), None);
}

#[test]
fn the_selected_link_stays_selected_unless_its_file_is_replaced() {
    let links = "[one](#x)\n\n[two](#y)\n\n# X\n\n# Y\n";
    let mut harness = stream(vec![note(), parse(links)], false);
    harness.keys(b"\t").keys(b"\t");
    let selected = |harness: &mut Harness| {
        let document = harness.state().document();
        let held = document.stop_selection.selected.as_ref()?;
        held.get(document.edition.as_ref()?).cloned()
    };
    let link = selected(&mut harness);
    assert!(link.is_some());
    harness.replace(vec![replaced(0, pages(2))]);
    assert_eq!(selected(&mut harness), link);
    // The new file has a link at the same place, which is another one.
    harness.replace(vec![replaced(1, parse(links))]);
    assert_eq!(selected(&mut harness), None);
}

#[test]
fn backspace_comes_back_to_the_place_and_not_to_the_new_end() {
    on_both(|read| {
        let mut harness = stream(vec![note(), text("a", 30), note()], read);
        harness.keys(b"G").waited_out();
        let top = top_of(&mut harness);
        harness.keys(b":1\r").waited_out();
        assert_ne!(top_of(&mut harness), top, "the jump moved the view");
        harness.replace(vec![replaced(2, pages(4))]);
        harness.replace(vec![replaced(0, pages(4))]);
        harness.keys(b"\x7f").waited_out();
        // Going back puts a blank line at the top out of view, as always.
        let line = harness.view().top();
        assert!(harness.laid().map().first_on(line).is_some());
        let (file, rows) = top_of(&mut harness);
        assert!(
            file == top.0 && (0..=1).contains(&(rows - top.1)),
            "read {read}: {rows}, {top:?}"
        );
    });
}

#[test]
fn a_file_that_is_replaced_is_no_reload() {
    let mut harness = stream(vec![text("a", 1), note()], false);
    let hashes = crate::typeset::model::hashes_made();
    harness.replace(vec![replaced(1, pages(2))]);
    let made = crate::typeset::model::hashes_made() - hashes;
    assert_eq!(made, 1, "the file that stayed is not hashed again");
    let document = harness.state().document();
    assert!(document.changed.is_none(), "nothing is tinted");
    let screen = harness.seen().last().unwrap().text();
    assert!(!screen.contains("reload"), "{screen}");
    assert!(screen.contains("⟦p1@1 r0"), "{screen}");
}

#[test]
fn the_images_are_planned_again_for_the_new_documents() {
    let asked = std::cell::RefCell::new(Vec::new());
    let files = [("a.md", text("a", 2)), ("b.pdf", note())].map(|(name, document)| File {
        name: name.to_owned(),
        document: document.into(),
    });
    let mut terminal = Fake::new(60, 12, &[]);
    let mut inputs = Inputs::new(Capabilities::kitty_with_cells(60));
    let options = Options {
        planner: Some(Box::new(|planned, _, _, _| {
            let documents = crate::session::edition::documents(planned.content);
            let blocks = documents.iter().map(|document| document.blocks.len());
            asked.borrow_mut().push(blocks.collect::<Vec<_>>());
            Vec::new()
        })),
        ..Options::new(SearchCase::Smart)
    };
    let mut loads = Loads::new();
    let mut driver = Driver::new(
        Content::Files(&files),
        None,
        Session::new(["a.md", "b.pdf"]),
        &mut inputs,
        options,
        &mut loads,
        &mut terminal,
    );
    driver.begin();
    driver.begin();
    driver.tools.source.replaced = vec![replaced(1, pages(3))];
    driver.begin();
    driver.begin();
    drop(driver);
    // Once for each content, and not again when nothing is replaced.
    assert_eq!(*asked.borrow(), [[2, 1], [2, 3]]);
}

/// The place first shown at or below the top of the view: what stays when
/// the lines are wrapped to another width.
fn place_of(harness: &mut Harness) -> Pos {
    let top = harness.view().top();
    let laid = harness.laid();
    let place = (top..laid.len()).find_map(|line| laid.map().first_on(line));
    place.expect("a place in view").clone()
}

/// A harness in reading mode whose history has the end of its files, which
/// the view was at, and whose layout is not whole any more: the place at the
/// top of the end's page too.
fn end_kept_and_layout_begun_anew() -> (Harness, Pos) {
    let mut harness = stream(vec![text("a", 2000), note()], true);
    harness.keys(b"G").waited_out();
    let end = place_of(&mut harness);
    assert_eq!(end.file, 0, "the end shows the text of the first file");
    harness.keys(b":1\r").resize(50, WINDOW.1).keys(b"\x1b");
    assert!(!harness.laid().is_whole(), "laid out anew from the start");
    (harness, end)
}

#[test]
fn an_end_kept_while_the_layout_was_whole_stays_when_it_no_longer_is() {
    let (mut harness, end) = end_kept_and_layout_begun_anew();
    harness.replace(vec![replaced(1, pages(9))]);
    harness.keys(b"\x7f").waited_out();
    assert_eq!(place_of(&mut harness), end);
}

#[test]
fn going_back_to_the_end_still_ends_there_when_a_file_is_replaced_on_the_way() {
    let (mut harness, end) = end_kept_and_layout_begun_anew();
    harness.keys(b"\x7f");
    assert!(harness.view().need().is_some(), "going back waits");
    harness.replace(vec![replaced(1, pages(9))]).waited_out();
    assert_eq!(place_of(&mut harness), end);
}

/// The harness on `documents` in a window with the contents bar, whose
/// selection moves the view.
fn with_bar(documents: Vec<Document>, read: bool) -> Harness {
    let settings = PagerSettings {
        sidebar: Visibility::Auto,
        toc_preview: true,
        ..PagerSettings::new(SearchCase::Smart)
    };
    let caps = Capabilities::kitty_with_cells(120);
    let mut harness = Harness::new("", (120, 14))
        .caps(caps)
        .settings(settings)
        .stream(named(documents));
    if read {
        harness = harness.reading(reading());
    }
    harness.seen();
    harness
}

#[test]
fn escape_from_the_bar_comes_back_to_the_old_end() {
    on_both(|read| {
        let mut harness = with_bar(vec![text("a", 60), note()], read);
        harness.keys(b"G").waited_out();
        let end = place_of(&mut harness);
        assert_eq!(end.file, 0);
        // The first entry of the bar is selected, and shown.
        harness.keys(b"t").keys(b"g").waited_out();
        assert_eq!(harness.view().top(), 0);
        harness.replace(vec![replaced(1, pages(9))]);
        harness.keys(b"\x1b").keys(b"").waited_out();
        assert_eq!(place_of(&mut harness), end, "read {read}");
    });
}

#[test]
fn leaving_the_bar_does_not_name_a_file_that_the_new_pages_put_off_the_screen() {
    on_both(|read| {
        let mut harness = with_bar(vec![note(), note(), note()], read);
        let status = |harness: &mut Harness| {
            let text = harness.seen().last().expect("a frame").text();
            text.lines().last().unwrap_or_default().to_owned()
        };
        harness.keys(b":n").keys(b":n").waited_out();
        assert!(status(&mut harness).contains("file2 [3/3]"), "read {read}");
        // The bar's selection moves the view, and the file it was in is kept.
        harness.keys(b"t").keys(b"g").waited_out();
        harness.replace(vec![replaced(1, pages(9))]);
        // `0` leaves the bar, and the view goes back to where it was.
        harness.keys(b"0").waited_out();
        let top = harness.view().top();
        let map = harness.laid().map();
        let above = (0..=top).rev().find_map(|line| map.first_on(line));
        let file = above.expect("a file at the top").file;
        assert!(file < 2, "the third file is below the pages");
        let shown = status(&mut harness);
        let named = format!("file{file} [{}/3]", file + 1);
        assert!(shown.contains(&named), "read {read}, not {named}: {shown}");
    });
}

/// The text of the entry of the contents numbered `entry`.
fn entry_text(harness: &mut Harness, entry: Option<usize>) -> Option<String> {
    let edition = harness.state().document().edition.as_ref().unwrap();
    let entry = edition.contents.entries().get(entry?)?;
    Some(entry.text.to_string())
}

#[test]
fn the_entry_selected_in_the_bar_stays_selected() {
    let two = || parse("# One\n\nText.\n\n# Two\n\nText.\n");
    let selected = |harness: &mut Harness| {
        let at = harness.state().selected_entry();
        entry_text(harness, at)
    };
    let mut harness = with_bar(vec![note(), two(), note()], false);
    harness.keys(b"t").keys(b"g").keys(b"jjj");
    assert_eq!(selected(&mut harness).as_deref(), Some("Two"));
    harness.replace(vec![replaced(0, parse("# New\n\n# Newer\n"))]);
    assert_eq!(selected(&mut harness).as_deref(), Some("Two"));
    // The heading of a file that is replaced is gone: its file is selected.
    harness.replace(vec![replaced(1, note())]);
    assert_eq!(selected(&mut harness).as_deref(), Some("file1"));
}

#[test]
fn an_entry_the_view_has_left_does_not_become_the_current_one_again() {
    let headings: String = (0..30)
        .map(|n| format!("# H{n}\n\nText {n}.\n\n"))
        .collect();
    let mut harness = with_bar(vec![note(), parse(&headings)], false);
    // The view stops short of the last headings, on the last page.
    harness.keys(b"t").keys(b"G").keys(b"k").keys(b"\r");
    let current = |harness: &mut Harness| {
        let top = harness.view().top();
        let reached = harness.state().document().bar.reached_at(top);
        entry_text(harness, reached.map(|reached| reached.entry))
    };
    assert_eq!(current(&mut harness).as_deref(), Some("H28"));
    // A narrower window wraps the note above, which moves the top's line.
    harness.resize(50, 14).keys(b"");
    assert_eq!(current(&mut harness).as_deref(), Some("H28"), "no move");
    // Nor is one too short to show the heading.
    harness.resize(50, 5).keys(b"");
    assert_eq!(
        current(&mut harness).as_deref(),
        Some("H28"),
        "off the screen"
    );
    harness.keys(b"k");
    assert_eq!(current(&mut harness), None, "the scroll ended the jump");
    harness.replace(vec![replaced(0, pages(2))]);
    assert_eq!(current(&mut harness), None);
}

#[test]
fn a_match_in_a_file_that_is_replaced_is_dropped_though_the_new_file_has_it_too() {
    let mut harness = stream(vec![parse("the disk one\n"), text("b", 30)], false);
    harness.keys(b"/disk\r");
    let current = |harness: &mut Harness| {
        let search = harness.state().document().search.as_ref().unwrap();
        search.current().map(|found| found.range.clone())
    };
    let old = current(&mut harness).expect("a match");
    harness.replace(vec![replaced(0, parse("the disk two\n\nanother disk\n"))]);
    assert_eq!(current(&mut harness), None);
    // `n` goes on from the top of the window, as from a match out of it.
    harness.keys(b"n");
    assert_eq!(current(&mut harness), Some(old));
}

#[test]
fn going_back_to_the_old_end_lands_on_its_line_before_the_layout_is_whole() {
    let end = |count: usize, again: Again, whole: bool| {
        let mut harness = stream(vec![text("a", count), note()], true);
        harness.keys(b"G").waited_out().keys(b":1\r");
        match again {
            Again::Resized => harness.resize(50, WINDOW.1).keys(b""),
            Again::Zoomed => harness.keys(b"z"),
        };
        harness.replace(vec![replaced(1, pages(9))]);
        while whole && !harness.laid().is_whole() {
            harness.idle();
        }
        assert_eq!(harness.laid().is_whole(), whole);
        harness.keys(b"\x7f").waited_out().view().top()
    };
    for count in [300, 700] {
        for again in [Again::Resized, Again::Zoomed] {
            let wanted = end(count, again, true);
            assert_eq!(end(count, again, false), wanted, "{count}, {again:?}");
        }
    }
}

/// What begins the layout anew.
#[derive(Clone, Copy, Debug)]
enum Again {
    Resized,
    Zoomed,
}

#[test]
fn a_place_on_its_way_keeps_its_lines_in_a_mode_whose_layout_is_whole_at_once() {
    let after = |whole: bool| {
        let mut harness = stream(vec![text("a", 300), note()], true);
        harness.keys(b"G").waited_out().keys(b":1\r");
        harness.resize(50, WINDOW.1).keys(b"");
        harness.replace(vec![replaced(1, pages(9))]);
        while whole && !harness.laid().is_whole() {
            harness.idle();
        }
        harness.keys(b"\x7f");
        assert_eq!(harness.view().need().is_none(), whole);
        harness.keys(b"M");
        assert!(harness.laid().is_whole());
        harness.view().top()
    };
    assert_eq!(after(false), after(true));
}

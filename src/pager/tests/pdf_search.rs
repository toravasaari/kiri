//! The search of the pages of PDFs while their texts are read: where the
//! moves go, what waits, what stops it, and what the status line shows.
//!
//! The tests run on the harness, whose polls get the texts from [`Worker`].
//! The rules are in `src/session/page_texts.rs`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use proptest::prelude::*;

use super::pdf_place::pages_of;
use super::reading::reading;
use super::replaced::{named, note, replaced, text};
use super::*;
use crate::session::page_texts::{ReadText, Texts, TextsCame, Unread};
use crate::session::pages::PageAt;
use crate::session::search::{Match, page_finds};
use crate::session::settings::PagerSettings;
use crate::session::step::harness::Harness;
use crate::testing::props_config;
use crate::typeset::contents::Given;
use crate::typeset::images::bookmarks::Bookmarks;
use crate::typeset::images::page_text::PageText;
use crate::typeset::images::page_text::testing::page_of;

/// The window of the tests.
const WINDOW: (u16, u16) = (80, 24);

/// The points of every page: 21 rows at 100 % in [`WINDOW`].
const POINTS: (f32, f32) = (600.0, 300.0);

/// The tops of the needles on a page, in the order of its text.
type Tops = Vec<u16>;

/// A page with a needle at each of `tops`.
fn needles(tops: &[u16]) -> Option<PageText> {
    let lines: Vec<_> = tops.iter().map(|&top| ("a needle", top)).collect();
    let lines = if lines.is_empty() {
        vec![("hay", 30)]
    } else {
        lines
    };
    Some(page_of(&lines))
}

/// What gives the texts of the pages: those of each file.
#[derive(Clone, Default)]
struct Worker(Rc<RefCell<Inner>>);

#[derive(Default)]
struct Inner {
    files: Vec<Vec<Option<PageText>>>,
    /// How many polls a slice takes, how many pages it has at most, and after
    /// how many slices one gives way to a page, 0 for never.
    slice: (usize, usize, usize),
    /// The polls that the slice under way has had, and the slices given.
    polls: usize,
    given: usize,
    /// Why no text can be read.
    fails: Option<&'static str>,
    /// What was asked for, each once.
    asked: Vec<Texts>,
}

impl Worker {
    fn new(files: Vec<Vec<Option<PageText>>>, slice: (usize, usize, usize)) -> Self {
        Self(Rc::new(RefCell::new(Inner {
            files,
            slice,
            ..Inner::default()
        })))
    }

    fn read(&self, texts: Texts) -> Option<TextsCame> {
        let inner = &mut *self.0.borrow_mut();
        let (polls, most, gives_way) = inner.slice;
        if inner.polls == 0 {
            inner.asked.push(texts);
        }
        inner.polls += 1;
        if inner.polls <= polls {
            return None;
        }
        inner.polls = 0;
        inner.given += 1;
        let pages = &inner.files[texts.file];
        let read = if let Some(why) = inner.fails {
            Err(Unread::Lost(why.to_owned()))
        } else if gives_way > 0 && inner.given.is_multiple_of(gives_way) {
            Err(Unread::Stopped)
        } else {
            assert!(texts.most > 0 && texts.from + texts.most <= pages.len());
            let pages = pages[texts.from..].iter().take(texts.most.min(most));
            Ok(pages
                .map(|text| Some(Arc::new(ReadText::new(text.clone()?))))
                .collect())
        };
        Some(TextsCame {
            from: texts.from,
            read,
        })
    }

    fn asked(&self) -> Vec<Texts> {
        self.0.borrow().asked.clone()
    }
}

/// The harness on `setup`, its pages drawn as pictures, with their texts from
/// `worker`.
fn on(setup: Harness, worker: &Worker) -> Harness {
    let caps = Capabilities::kitty_with_cells(WINDOW.0);
    let worker = worker.clone();
    let mut harness = (setup.caps(caps)).texts(Box::new(move |texts| worker.read(texts)));
    harness.seen();
    harness
}

/// A PDF alone with the needles of `pages`, whose texts come one page a poll.
fn lone(pages: &[&[u16]]) -> (Harness, Worker) {
    lone_of(pages.iter().map(|tops| needles(tops)).collect())
}

/// A PDF alone with these texts.
fn lone_of(texts: Vec<Option<PageText>>) -> (Harness, Worker) {
    let document = pages_of(&vec![POINTS; texts.len()]);
    let worker = Worker::new(vec![texts], (0, 1, 0));
    let harness = Harness::new("", WINDOW).document(document);
    (on(harness, &worker), worker)
}

/// `count` pages with no needle but those that `with` names.
fn far(count: usize, with: &[(usize, &'static [u16])]) -> Vec<&'static [u16]> {
    let mut pages: Vec<&[u16]> = vec![&[]; count];
    for &(page, tops) in with {
        pages[page] = tops;
    }
    pages
}

/// The status line now.
fn status(harness: &mut Harness) -> String {
    let text = harness.seen().last().expect("a frame").text();
    text.lines().last().unwrap_or_default().trim().to_owned()
}

/// The end of a stream of a PDF, a text with the term and one of `last`
/// paragraphs, with a search that waits for the PDF, whose texts do not come.
fn waits_at_the_end(last: usize) -> Harness {
    let files = named(vec![
        pages_of(&[POINTS]),
        text("needle", 30),
        text("b", last),
    ]);
    let worker = Worker::new(vec![vec![needles(&[])], vec![], vec![]], (usize::MAX, 1, 0));
    let mut harness = on(Harness::new("", WINDOW).stream(files), &worker);
    harness.keys(b"G").idle().keys(b"/needle1z\r");
    assert!(search(&mut harness).waits().is_some());
    harness
}

/// The PDF of the stream cannot be opened: the search waits for nothing more.
fn pdf_goes(harness: &mut Harness) {
    let error = crate::typeset::model::Block::Error("it cannot be opened".into());
    harness.replace(vec![replaced(0, Document::new(vec![error]))]);
    harness.idle().idle();
    assert!(!search(harness).is_reading() && search(harness).waits().is_none());
}

#[test]
fn a_jump_or_a_way_back_that_ends_on_the_same_line_ends_the_wait_of_a_search() {
    // The end of the stream holds the view where it is for each of them: the
    // last file is a window high, or shorter for the move to its start.
    let cases: [(usize, &[&[u8]]); 3] = [(9, &[b":1\r"]), (9, &[b":1\r", b"\x7f"]), (3, &[b":n"])];
    for (last, keys) in cases {
        let mut harness = waits_at_the_end(last);
        let there = place(&mut harness);
        for key in keys {
            harness.keys(key);
            assert_eq!(place(&mut harness), there, "{keys:?}");
        }
        pdf_goes(&mut harness);
        assert_eq!(place(&mut harness), there, "{keys:?}");
    }
    // With no key pressed since, the search goes to its match.
    let mut harness = waits_at_the_end(9);
    pdf_goes(&mut harness);
    assert!(sees_current(&mut harness));
}

#[test]
fn a_move_to_an_end_that_the_view_is_at_ends_the_wait_of_a_search() {
    // At the end of a stream: the PDF then goes, and the search has a match in
    // the text.
    for key in [&b"G"[..], b"\x1b[F"] {
        let mut harness = waits_at_the_end(9);
        let there = place(&mut harness);
        harness.keys(key);
        assert_eq!(place(&mut harness), there, "{key:?}");
        pdf_goes(&mut harness);
        assert_eq!(place(&mut harness), there, "{key:?}");
    }
    // At the start of a PDF: the match is on a page that is not read yet.
    for key in [&b"g"[..], b"\x1b[H"] {
        let (mut harness, _) = lone(&far(50, &[(39, &[150])]));
        harness.keys(b"/needle\r").keys(key);
        read_out(&mut harness);
        assert_eq!(place(&mut harness), (0, Some(0), 0), "{key:?}");
    }
}

/// Empty reads until nothing is left to read.
fn read_out(harness: &mut Harness) {
    for _ in 0..2000 {
        if !search(harness).is_reading() {
            harness.idle();
            return;
        }
        harness.idle();
    }
    panic!("the reading does not end");
}

/// Empty reads until no move waits.
fn moved_out(harness: &mut Harness) {
    for _ in 0..2000 {
        let waits = harness.state().base.search.as_ref();
        if waits.is_none_or(|search| search.waits().is_none()) {
            return;
        }
        harness.idle();
    }
    panic!("the move does not end");
}

fn search(harness: &mut Harness) -> &crate::session::search::Search {
    harness.state().base.search.as_ref().expect("a search")
}

/// The place at the top of the view: a page and a row of it, or another block,
/// by its file and number, and the lines from it.
fn place(harness: &mut Harness) -> (usize, Option<usize>, isize) {
    let top = harness.view().top();
    let map = harness.laid().map();
    let pos = map.first_from(top).expect("a line that shows something");
    let start = match pos.top_block() {
        Some(block) => crate::typeset::position::Pos::block(pos.file, &[block]),
        None => pos.clone(),
    };
    let line = map.line_of(&start).expect("its line");
    (pos.file, pos.top_block(), top as isize - line as isize)
}

/// The page and the row of the current match.
fn current(harness: &mut Harness) -> Option<(PageAt, u16)> {
    let found = search(harness).current()?;
    Some((PageAt::of(&found.range.start)?, found.row?))
}

/// Whether the current match is on a line in view.
fn sees_current(harness: &mut Harness) -> bool {
    let line = search(harness).current().and_then(|found| found.line);
    line.is_some_and(|line| harness.view().uncovered().contains(&line))
}

#[test]
fn a_first_match_on_a_far_page_comes_to_the_top_once_the_pages_before_it_are_read() {
    let (mut harness, _) = lone(&far(50, &[(39, &[150]), (45, &[30])]));
    harness.keys(b"/needle\r");
    let line = status(&mut harness);
    assert!(
        line.contains("searching… ") && line.contains("/50"),
        "{line}"
    );
    assert_eq!(place(&mut harness), (0, Some(0), 0));
    moved_out(&mut harness);
    // 150 points down a page of 300, whose 400 pixels are 20 rows.
    assert_eq!(place(&mut harness), (0, Some(39), 10));
    let line = status(&mut harness);
    assert!(line.contains("/needle 1/1+"), "{line}");
    read_out(&mut harness);
    let line = status(&mut harness);
    assert!(line.contains("/needle 1/2 "), "{line}");
    assert_eq!(place(&mut harness), (0, Some(39), 10));
}

#[test]
fn two_n_in_one_read_go_past_a_match_on_a_far_page() {
    let (mut harness, _) = lone(&far(60, &[(0, &[30]), (30, &[150]), (50, &[60])]));
    harness.keys(b"/needle\r");
    read_out(&mut harness);
    harness.keys(b"nn").idle();
    assert_eq!(current(&mut harness), Some((PageAt::lone(50), 4)));
    assert!(sees_current(&mut harness));
    harness.keys(b"NN").idle();
    assert_eq!(current(&mut harness), Some((PageAt::lone(0), 2)));
    assert!(sees_current(&mut harness));
}

#[test]
fn a_reader_who_scrolls_before_the_match_comes_stays_and_sees_the_count() {
    let (mut harness, _) = lone(&far(50, &[(39, &[150]), (45, &[30])]));
    harness.keys(b"/needle\r").keys(b"j");
    let there = place(&mut harness);
    for _ in 0..42 {
        harness.idle();
    }
    let line = status(&mut harness);
    assert!(line.contains("/needle –/1+"), "{line}");
    read_out(&mut harness);
    let line = status(&mut harness);
    assert!(line.contains("/needle –/2 "), "{line}");
    assert_eq!(place(&mut harness), there);
}

#[test]
fn escape_stops_the_reading_and_n_goes_on_with_it() {
    let (mut harness, worker) = lone(&far(50, &[(39, &[150])]));
    harness
        .keys(b"/needle\r")
        .idle()
        .keys(b"\x1b")
        .idle()
        .idle();
    let asked = worker.asked().len();
    for _ in 0..20 {
        harness.idle();
    }
    assert_eq!(worker.asked().len(), asked, "read on after Escape");
    let line = status(&mut harness);
    assert!(
        !line.contains("needle") && !line.contains("searching"),
        "{line}"
    );
    harness.keys(b"n");
    let line = status(&mut harness);
    assert!(line.contains("searching… "), "{line}");
    moved_out(&mut harness);
    assert_eq!(current(&mut harness), Some((PageAt::lone(39), 10)));
}

#[test]
fn a_move_back_reads_the_pages_before_the_view_next() {
    let (mut harness, worker) = lone(&far(200, &[(90, &[30])]));
    harness.keys(b":100\r").idle().keys(b"/needle\r").keys(b"N");
    moved_out(&mut harness);
    assert_eq!(current(&mut harness), Some((PageAt::lone(90), 2)));
    let read = worker.asked().len();
    assert!(read < 60, "{read} slices before the match");
}

#[test]
fn a_match_is_shown_below_the_sticky_row_and_the_move_back_goes_past_it() {
    let texts: Vec<_> = far(40, &[(3, &[30]), (20, &[0, 150]), (30, &[90])])
        .iter()
        .map(|tops| needles(tops))
        .collect();
    let files = named(vec![text("a", 40), pages_of(&[POINTS; 40])]);
    let worker = Worker::new(vec![vec![], texts], (0, 1000, 0));
    let settings = PagerSettings {
        sticky_header: true,
        ..PagerSettings::new(SearchCase::Smart)
    };
    let harness = Harness::new("", WINDOW).stream(files).settings(settings);
    let mut harness = on(harness, &worker);
    let page = |page| PageAt { file: 1, page };
    harness.keys(b"/needle\r");
    read_out(&mut harness);
    for (key, at) in [
        (b"n", (page(20), 0)),
        (b"n", (page(20), 10)),
        (b"n", (page(30), 6)),
    ] {
        harness.keys(key).idle();
        assert_eq!(current(&mut harness), Some(at));
        assert!(sees_current(&mut harness), "{at:?}");
    }
    for at in [(page(20), 10), (page(20), 0), (page(3), 2)] {
        harness.keys(b"N").idle();
        assert_eq!(current(&mut harness), Some(at));
        assert!(sees_current(&mut harness), "{at:?}");
    }
}

#[test]
#[ignore = "slow"]
fn a_first_jump_that_waits_goes_where_one_at_once_does_under_a_sticky_row() {
    let tops: Vec<Tops> = vec![vec![30], vec![], vec![150], vec![]];
    let at_line = |line: usize, kept: bool| {
        let (mut harness, _) = run_of((&tops, Some(&tops)), (0, 1, 0), true);
        if kept {
            harness.keys(b"/absent\r");
            read_out(&mut harness);
        }
        for _ in 0..line {
            harness.keys(b"j");
        }
        harness.idle().keys(b"/needle\r");
        moved_out(&mut harness);
        harness.idle();
        (current(&mut harness), place(&mut harness))
    };
    for line in 0..70 {
        assert_eq!(
            at_line(line, false),
            at_line(line, true),
            "from line {line}"
        );
    }
}

#[test]
#[ignore = "slow"]
fn a_jump_past_the_laid_lines_is_made_also_when_the_outline_grows_in_the_same_poll() {
    let slice = || Bookmarks {
        entries: vec![Given {
            level: 1,
            text: "Entry".to_owned(),
            page: Some(0),
            folded: false,
        }],
        more: true,
    };
    for polls in 0..4 {
        let mut pdf = pages_of(&[POINTS; 30]);
        pdf.outline = Some(Bookmarks {
            entries: Vec::new(),
            more: true,
        });
        let texts = far(30, &[(20, &[150])]).into_iter().map(needles);
        let worker = Worker::new(vec![vec![], texts.collect()], (0, 1000, 0));
        let files = named(vec![text("a", 3_000), pdf]);
        let mut harness = on(
            Harness::new("", WINDOW).stream(files).reading(reading()),
            &worker,
        );
        harness.keys(b"/needle\r");
        assert!(!harness.laid().is_whole());
        // With keys that do nothing the loads are polled and nothing is laid out.
        for poll in 0..4 {
            if poll == polls {
                harness.outline_came(1, slice());
            }
            harness.keys(b"@");
        }
        moved_out(&mut harness);
        harness.waited_out().idle();
        let at = PageAt { file: 1, page: 20 };
        assert_eq!(current(&mut harness), Some((at, 10)), "after {polls} polls");
        assert!(sees_current(&mut harness), "after {polls} polls");
    }
}

#[test]
fn a_pdf_with_no_text_says_so_once_all_is_read() {
    let blank = Some(PageText::default());
    let (mut harness, _) = lone_of(vec![blank.clone(), blank.clone(), blank]);
    harness.keys(b"/needle\r");
    let line = status(&mut harness);
    assert!(line.contains("searching…"), "{line}");
    read_out(&mut harness);
    let line = status(&mut harness);
    assert!(line.contains("this PDF has no text to search"), "{line}");
    // Also for the next term, which starts from what is known.
    harness.keys(b"/other\r").idle();
    let line = status(&mut harness);
    assert!(line.contains("this PDF has no text to search"), "{line}");
}

#[test]
fn a_pdf_with_no_text_that_is_read_again_is_told_so_again_once_all_is_read() {
    let blank = vec![Some(PageText::default()); 3];
    let worker = Worker::new(vec![blank], (2, 1, 0));
    let harness = Harness::new("", WINDOW)
        .document(pages_of(&[POINTS; 3]))
        .reloadable();
    let mut harness = on(harness, &worker);
    harness.keys(b"/needle\r");
    read_out(&mut harness);
    let asked = worker.asked().len();
    harness.reread(pages_of(&[POINTS; 3])).idle();
    // The message that it was read again fades meanwhile.
    harness.pass(Duration::from_secs(10)).idle();
    let line = status(&mut harness);
    assert!(line.contains("searching… 0/3"), "{line}");
    read_out(&mut harness);
    assert!(worker.asked().len() > asked, "the pages are read again");
    let line = status(&mut harness);
    assert!(line.contains("this PDF has no text to search"), "{line}");
}

/// The status lines of the frames from number `from` on.
fn statuses(harness: &mut Harness, from: usize) -> Vec<String> {
    let last = |seen: &Seen| seen.text().lines().last().unwrap_or_default().to_owned();
    harness.seen()[from..].iter().map(last).collect()
}

#[test]
fn a_term_that_a_new_version_of_the_text_beside_a_pdf_has_is_counted_at_once() {
    let files = named(vec![text("a", 3), pages_of(&[POINTS; 2])]);
    let worker = Worker::new(vec![vec![], vec![needles(&[]); 2]], (0, 1, 0));
    let mut harness = on(Harness::new("", WINDOW).stream(files), &worker);
    harness.keys(b"/needle\r");
    read_out(&mut harness);
    let line = status(&mut harness);
    assert!(line.contains("not found: needle"), "{line}");
    harness.replace(vec![replaced(0, text("needle", 1))]);
    let line = status(&mut harness);
    assert!(line.contains("/needle –/1 "), "{line}");
}

#[test]
fn no_frame_of_a_pdf_read_again_shows_what_was_not_found_before() {
    let files = named(vec![text("a", 3), pages_of(&[POINTS; 2])]);
    let worker = Worker::new(vec![vec![], vec![needles(&[]); 2]], (3, 1, 0));
    let mut harness = on(Harness::new("", WINDOW).stream(files), &worker);
    harness.keys(b"/needle\r");
    read_out(&mut harness);
    let line = status(&mut harness);
    assert!(line.contains("not found: needle"), "{line}");
    let from = harness.seen().len();
    harness.replace(vec![replaced(1, pages_of(&[POINTS; 2]))]);
    assert!(search(&mut harness).is_reading());
    let lines = statuses(&mut harness, from);
    assert!(!lines.is_empty());
    let all = lines.iter().all(|line| line.contains("searching… 0/2"));
    assert!(all, "{lines:?}");
}

#[test]
fn a_term_that_is_on_no_page_is_not_found_once_all_is_read() {
    let (mut harness, _) = lone(&[&[], &[30], &[]]);
    harness.keys(b"/absent\r");
    let line = status(&mut harness);
    assert!(line.contains("searching…"), "{line}");
    read_out(&mut harness);
    let line = status(&mut harness);
    assert!(line.contains("not found: absent"), "{line}");
}

#[test]
fn pages_whose_text_cannot_be_read_are_passed_over_and_told_at_the_end() {
    let (mut harness, _) = lone_of(vec![needles(&[]), None, needles(&[60])]);
    harness.keys(b"/needle\r");
    moved_out(&mut harness);
    assert_eq!(current(&mut harness), Some((PageAt::lone(2), 4)));
    read_out(&mut harness);
    let line = status(&mut harness);
    assert!(line.contains("some pages could not be read"), "{line}");
    harness.keys(b"n");
    let line = status(&mut harness);
    assert!(line.contains("/needle 1/1 "), "{line}");
}

#[test]
fn a_pdf_whose_texts_cannot_be_read_ends_the_search_with_what_was_found() {
    let (mut harness, worker) = lone(&far(20, &[(1, &[30]), (3, &[30]), (15, &[30])]));
    harness.keys(b"/needle\r");
    for _ in 0..6 {
        harness.idle();
    }
    worker.0.borrow_mut().fails = Some("the file changed");
    read_out(&mut harness);
    let line = status(&mut harness);
    assert!(
        line.contains("some pages could not be read: the file changed"),
        "{line}"
    );
    // `n` goes round the matches there are, which may not be all.
    for at in [(PageAt::lone(3), 2), (PageAt::lone(1), 2)] {
        harness.keys(b"n");
        assert_eq!(current(&mut harness), Some(at));
    }
    let line = status(&mut harness);
    assert!(line.contains("/needle 1/2+"), "{line}");
    // A new term asks again.
    worker.0.borrow_mut().fails = None;
    harness.keys(b"/a needle\r");
    read_out(&mut harness);
    let line = status(&mut harness);
    assert!(line.contains("/a needle 1/3 "), "{line}");
}

#[test]
fn a_term_is_not_told_not_found_when_no_page_could_be_read() {
    // Either the reading is lost, or no page has a text that can be read.
    let lost = {
        let (harness, worker) = lone(&[&[30], &[]]);
        worker.0.borrow_mut().fails = Some("the file changed");
        harness
    };
    let unreadable = lone_of(vec![None, None]).0;
    // A text file without the term beside a PDF whose reading is lost.
    let beside = {
        let files = named(vec![pages_of(&[POINTS]), text("hay", 3)]);
        let worker = Worker::new(vec![vec![needles(&[30])], vec![]], (0, 1, 0));
        let harness = on(Harness::new("", WINDOW).stream(files), &worker);
        worker.0.borrow_mut().fails = Some("the file changed");
        harness
    };
    for mut harness in [lost, unreadable, beside] {
        harness.keys(b"/needle\r");
        read_out(&mut harness);
        let line = status(&mut harness);
        assert!(line.contains("some pages could not be read"), "{line}");
        harness.pass(Duration::from_secs(60)).idle();
        let line = status(&mut harness);
        assert!(line.contains("some pages could not be read"), "{line}");
        assert!(!line.contains("not found"), "{line}");
        harness.keys(b"n").idle();
        harness.pass(Duration::from_secs(60)).idle();
        let line = status(&mut harness);
        assert!(line.contains("some pages could not be read"), "{line}");
        assert!(!line.contains("not found"), "{line}");
    }
}

#[test]
fn a_term_is_not_found_when_some_pages_were_read() {
    let (mut harness, _) = lone_of(vec![needles(&[]), None]);
    harness.keys(b"/absent\r");
    read_out(&mut harness);
    harness.pass(Duration::from_secs(60)).idle();
    let line = status(&mut harness);
    assert!(line.contains("not found: absent"), "{line}");
}

#[test]
fn a_pdf_read_again_after_its_texts_were_lost_is_not_told_at_the_end() {
    let texts = || vec![needles(&[30]); 4];
    let files = named(vec![pages_of(&[POINTS; 4]), pages_of(&[POINTS; 4])]);
    let worker = Worker::new(vec![texts(), texts()], (0, 1, 0));
    let mut harness = on(Harness::new("", WINDOW).stream(files), &worker);
    worker.0.borrow_mut().fails = Some("the file changed");
    harness.keys(b"/needle\r").idle();
    worker.0.borrow_mut().fails = None;
    assert!(search(&mut harness).is_reading(), "the other file is read");
    harness.replace(vec![replaced(0, pages_of(&[POINTS; 4]))]);
    read_out(&mut harness);
    let line = status(&mut harness);
    assert!(
        line.contains("/8 ") && !line.contains("could not"),
        "{line}"
    );
}

#[test]
fn a_term_that_a_new_version_of_a_pdf_has_is_no_longer_told_not_found() {
    let files = named(vec![text("a", 3), pages_of(&[POINTS; 2])]);
    let worker = Worker::new(vec![vec![], vec![needles(&[]); 2]], (0, 1, 0));
    let mut harness = on(Harness::new("", WINDOW).stream(files), &worker);
    harness.keys(b"/needle\r");
    read_out(&mut harness);
    let line = status(&mut harness);
    assert!(line.contains("not found: needle"), "{line}");
    worker.0.borrow_mut().files[1] = vec![needles(&[]), needles(&[30])];
    harness.replace(vec![replaced(1, pages_of(&[POINTS; 2]))]);
    read_out(&mut harness);
    let line = status(&mut harness);
    assert!(line.contains("/needle –/1 "), "{line}");
}

#[test]
fn only_the_reason_of_the_file_read_again_is_forgotten() {
    let files = named(vec![pages_of(&[POINTS; 4]); 3]);
    let worker = Worker::new(vec![vec![needles(&[30]); 4]; 3], (0, 1, 0));
    let mut harness = on(Harness::new("", WINDOW).stream(files), &worker);
    let fails = |why| worker.0.borrow_mut().fails = why;
    fails(Some("the first reason"));
    harness.keys(b"/needle\r").idle();
    fails(Some("the second reason"));
    harness.idle();
    fails(None);
    let asked: Vec<_> = worker.asked().iter().map(|texts| texts.file).collect();
    assert_eq!(asked[..2], [0, 1], "a file each");
    assert!(search(&mut harness).is_reading(), "the third file is read");
    harness.replace(vec![replaced(0, pages_of(&[POINTS; 4]))]);
    read_out(&mut harness);
    let line = status(&mut harness);
    assert!(
        line.contains("could not be read: the second reason"),
        "{line}"
    );
}

#[test]
fn a_search_waits_for_a_pdf_that_still_opens_and_goes_to_its_match() {
    let mut opening = note();
    opening.opening = true;
    let files = named(vec![text("a", 3), opening]);
    let worker = Worker::new(vec![vec![], vec![needles(&[]), needles(&[60])]], (0, 1, 0));
    let mut harness = on(Harness::new("", WINDOW).stream(files), &worker);
    harness.keys(b"/needle\r").idle();
    let line = status(&mut harness);
    assert!(line.contains("searching…"), "{line}");
    harness.replace(vec![replaced(1, pages_of(&[POINTS; 2]))]);
    moved_out(&mut harness);
    let at = PageAt { file: 1, page: 1 };
    assert_eq!(current(&mut harness), Some((at, 4)));
    assert!(sees_current(&mut harness));
}

#[test]
fn a_pdf_that_could_not_be_opened_is_not_waited_for() {
    let mut opening = note();
    opening.opening = true;
    let files = named(vec![text("a", 3), opening]);
    let mut harness = on(Harness::new("", WINDOW).stream(files), &Worker::default());
    harness.keys(b"/needle\r").idle();
    harness.replace(vec![replaced(1, text("why", 1))]).idle();
    let line = status(&mut harness);
    assert!(line.contains("not found: needle"), "{line}");
}

#[test]
fn the_reading_rests_under_another_document_and_what_comes_is_kept() {
    let link = crate::typeset::parse::parse("A [link](other.md).\n");
    let files = named(vec![link, pages_of(&[POINTS; 30])]);
    let texts = far(30, &[(25, &[30])])
        .iter()
        .map(|tops| needles(tops))
        .collect();
    let worker = Worker::new(vec![vec![], texts], (1, 1, 0));
    let harness = Harness::new("", WINDOW)
        .stream(files)
        .with_file("other.md", "Another document.\n");
    let mut harness = on(harness, &worker);
    harness.keys(b"\t").keys(b"/needle\r").idle();
    harness.keys(b"\r");
    assert!(harness.state().deck.document().is_some(), "no view opened");
    let asked = worker.asked().len();
    for _ in 0..10 {
        harness.idle();
    }
    assert_eq!(worker.asked().len(), asked, "read on under the document");
    harness.keys(b"\x7f");
    assert!(
        harness.state().deck.document().is_none(),
        "the view is open"
    );
    let there = place(&mut harness);
    read_out(&mut harness);
    // Opening the link was going elsewhere: the first match does not move it.
    assert_eq!(place(&mut harness), there);
    let line = status(&mut harness);
    assert!(line.contains("/needle –/1 "), "{line}");
    let slices = worker.asked();
    let pages: std::collections::BTreeSet<_> = slices.iter().map(|texts| texts.from).collect();
    assert_eq!((slices.len(), pages.len()), (30, 30), "a page read twice");
}

#[test]
fn a_new_term_starts_from_the_texts_that_are_kept() {
    let (mut harness, worker) = lone(&far(10, &[(2, &[30]), (7, &[60])]));
    harness.keys(b"/hay\r");
    read_out(&mut harness);
    let asked = worker.asked().len();
    harness.keys(b"/needle\r");
    // At once: no page is read again.
    assert_eq!(current(&mut harness), Some((PageAt::lone(2), 2)));
    read_out(&mut harness);
    assert_eq!(worker.asked().len(), asked);
}

/// What the reader does, or what happens.
#[derive(Clone, Copy, Debug)]
enum Event {
    /// A search for `needle`, for `a needle` or for what is on no page.
    Find(&'static [u8]),
    Next,
    Previous,
    /// Two `n` in one read.
    Twice,
    Escape,
    /// A key that moves the view, or is to.
    Move(&'static [u8]),
    /// `z`, `Z` and `V`.
    Zoom(&'static [u8]),
    Resize(u16, u16),
    /// A poll or a few.
    Idle(usize),
    /// The second file shows the other version of its pages.
    Replace,
    /// The first file, a text, gets the term or loses it.
    Text(bool),
}

impl Event {
    /// Whether the reader asks for a match.
    fn asks(self) -> bool {
        matches!(
            self,
            Self::Find(_) | Self::Next | Self::Previous | Self::Twice
        )
    }

    fn does(self, harness: &mut Harness, version: &mut Version) {
        match self {
            Self::Find(keys) | Self::Move(keys) | Self::Zoom(keys) => {
                harness.keys(keys);
            }
            Self::Next => {
                harness.keys(b"n");
            }
            Self::Previous => {
                harness.keys(b"N");
            }
            Self::Twice => {
                harness.keys(b"nn");
            }
            // The read after it shows that it is no part of a longer sequence.
            Self::Escape => {
                harness.keys(b"\x1b").idle();
            }
            Self::Resize(columns, rows) => {
                harness.resize(columns, rows).idle();
            }
            Self::Idle(polls) => {
                for _ in 0..polls {
                    harness.idle();
                }
            }
            Self::Replace => version.turn(harness),
            Self::Text(_) => unreachable!("only `Turns` replaces the text"),
        }
    }
}

/// The two versions of the second file of a stream, a PDF, and which of them it
/// shows: a version is given by the needles of its pages.
struct Version {
    worker: Worker,
    now: Vec<Tops>,
    other: Vec<Tops>,
}

impl Version {
    /// None, for events that turn to no other version.
    fn none() -> Self {
        Self {
            worker: Worker::default(),
            now: Vec::new(),
            other: Vec::new(),
        }
    }

    fn turn(&mut self, harness: &mut Harness) {
        // In a PDF alone there is no other file.
        if self.other.is_empty() {
            harness.idle();
            return;
        }
        std::mem::swap(&mut self.now, &mut self.other);
        let texts = self.now.iter().map(|tops| needles(tops)).collect();
        let inner = &mut *self.worker.0.borrow_mut();
        inner.files[1] = texts;
        inner.polls = 0;
        let document = pages_of(&vec![POINTS; self.now.len()]);
        harness.came(vec![replaced(1, document)]);
    }
}

/// A run on the pages with the needles of `pages`, alone, or with `other` for
/// another version of them as the second file of three, with a sticky row or not.
fn run_of(
    (pages, other): (&[Tops], Option<&[Tops]>),
    slice: (usize, usize, usize),
    sticky_header: bool,
) -> (Harness, Version) {
    let texts = |pages: &[Tops]| pages.iter().map(|tops| needles(tops)).collect::<Vec<_>>();
    let document = |pages: &[Tops]| pages_of(&vec![POINTS; pages.len()]);
    let harness = Harness::new("", WINDOW).settings(PagerSettings {
        sticky_header,
        ..PagerSettings::new(SearchCase::Smart)
    });
    let (harness, files) = match other {
        None => (harness.document(document(pages)), vec![texts(pages)]),
        Some(_) => {
            let end = crate::typeset::parse::parse("The end.\n\nA needle in it.\n");
            let files = vec![text("a", 9), document(pages), end];
            let texts = vec![vec![], texts(pages), vec![]];
            (harness.stream(named(files)), texts)
        }
    };
    let worker = Worker::new(files, slice);
    let harness = on(harness, &worker);
    let version = Version {
        worker,
        now: pages.to_vec(),
        other: other.unwrap_or_default().to_vec(),
    };
    (harness, version)
}

fn tops() -> impl Strategy<Value = Vec<Tops>> {
    let page = prop_oneof![
        4 => Just(Vec::new()),
        2 => prop::collection::vec(0u16..280, 1..4),
    ];
    let count = prop_oneof![1usize..4, 8usize..30];
    count.prop_flat_map(move |count| prop::collection::vec(page.clone(), count))
}

fn event() -> impl Strategy<Value = Event> {
    let find = prop::sample::select(vec![
        b"/needle\r".as_slice(),
        b"/a needle\r",
        b"/needle\r",
        b"/absent\r",
    ]);
    let moves = prop::sample::select(vec![b"j".as_slice(), b"k", b" ", b"b", b"G", b"g", b"d"]);
    let zooms = prop::sample::select(vec![b"z".as_slice(), b"Z", b"V"]);
    prop_oneof![
        4 => find.prop_map(Event::Find),
        4 => Just(Event::Next),
        3 => Just(Event::Previous),
        2 => Just(Event::Twice),
        1 => Just(Event::Escape),
        4 => moves.prop_map(Event::Move),
        1 => zooms.prop_map(Event::Zoom),
        1 => (40u16..=130, 10u16..=40).prop_map(|(columns, rows)| Event::Resize(columns, rows)),
        5 => (1usize..6).prop_map(Event::Idle),
        1 => Just(Event::Replace),
    ]
}

/// A slice of up to this many polls and pages, some of which give way.
fn slice() -> impl Strategy<Value = (usize, usize, usize)> {
    (0usize..3, 1usize..6, prop_oneof![Just(0usize), 2usize..5])
}

fn ranges(harness: &mut Harness) -> Vec<Match> {
    let bare = |found| Match {
        line: None,
        row: None,
        ..found
    };
    search(harness).matches().into_iter().map(bare).collect()
}

/// Whether the view of `harness` moves only for a key: runs `events` and gives
/// the first poll that moved the view with no move waiting, or to no match.
fn moves_alone(harness: &mut Harness, version: &mut Version, events: &[Event]) -> Option<String> {
    // Whether the reader asked for a match, and has not gone elsewhere since.
    let mut asked = false;
    for (at, event) in events.iter().enumerate() {
        let from = place(harness);
        event.does(harness, version);
        asked = match event {
            Event::Move(_) => asked && place(harness) == from,
            Event::Escape => false,
            event => asked || event.asks(),
        };
        // Files that came are taken in, and the layout lies still.
        harness.pass(crate::session::arrivals::GAP).idle();
        for poll in 0..4 {
            let waited = harness.state().base.search.as_ref();
            let waited = waited.is_some_and(|search| search.waits().is_some());
            let before = place(harness);
            harness.idle();
            let after = place(harness);
            if before == after {
                continue;
            }
            let told = format!("after {event:?} ({at}), poll {poll}: {before:?} to {after:?}");
            if !(asked && waited) {
                return Some(format!("{told}, and nothing asked for it"));
            }
            if !sees_current(harness) {
                return Some(format!("{told}, where the match is not"));
            }
        }
    }
    None
}

/// The texts of a version of a PDF: of pages with a needle or without, with no
/// text, and that cannot be read.
fn texts() -> impl Strategy<Value = Vec<Option<PageText>>> {
    let blank = || Just(Some(PageText::default()));
    let page = prop_oneof![
        4 => Just(needles(&[])),
        2 => blank(),
        1 => Just(needles(&[30])),
        1 => Just(None),
    ];
    prop_oneof![
        2 => prop::collection::vec(page, 1..6),
        1 => prop::collection::vec(blank(), 1..6),
        1 => prop::collection::vec(Just(needles(&[])), 1..6),
    ]
}

/// A run on a PDF that is read again, alone or as the second file of a stream,
/// by turns with the texts of two versions.
struct Turns {
    harness: Harness,
    worker: Worker,
    now: Vec<Option<PageText>>,
    other: Vec<Option<PageText>>,
    alone: bool,
}

impl Turns {
    fn new(
        (now, other): (Vec<Option<PageText>>, Vec<Option<PageText>>),
        alone: bool,
        slice: (usize, usize, usize),
    ) -> Self {
        let document = pages_of(&vec![POINTS; now.len()]);
        let harness = Harness::new("", WINDOW);
        let (harness, texts) = match alone {
            true => (harness.document(document).reloadable(), vec![now.clone()]),
            false => (
                harness.stream(named(vec![text("a", 3), document])),
                vec![vec![], now.clone()],
            ),
        };
        let worker = Worker::new(texts, slice);
        Self {
            harness: on(harness, &worker),
            worker,
            now,
            other,
            alone,
        }
    }

    /// The PDF shows its other version, with no key pressed.
    fn turn(&mut self) {
        std::mem::swap(&mut self.now, &mut self.other);
        {
            let inner = &mut *self.worker.0.borrow_mut();
            *inner.files.last_mut().expect("the PDF") = self.now.clone();
            inner.polls = 0;
        }
        let document = pages_of(&vec![POINTS; self.now.len()]);
        match self.alone {
            true => self.harness.reread(document).idle(),
            false => self.harness.replace(vec![replaced(1, document)]),
        };
    }

    /// The text of the stream is another, with the term or without it.
    fn turn_text(&mut self, found: bool) {
        let word = if found { "needle" } else { "a" };
        match self.alone {
            true => self.harness.idle(),
            false => self.harness.replace(vec![replaced(0, text(word, 3))]),
        };
    }

    /// What is told wrong after an event, whose frames are those from `before`
    /// on.
    fn wrong(&mut self, before: usize) -> Option<String> {
        let told = statuses(&mut self.harness, before)
            .into_iter()
            .find(|line| line.contains("not found:") || line.contains("no text to search"));
        let state = self.harness.state();
        let search = state.base.search.as_ref()?;
        let open = search.total() > 0 || search.is_reading();
        if open && (state.nowhere || told.is_some()) {
            let (total, progress) = (search.total(), search.progress());
            return Some(format!("{total} matches, {progress:?} read: {told:?}"));
        }
        let blank = Some(PageText::default());
        let wordless = self.alone && self.now.iter().all(|text| *text == blank);
        let told = told?;
        (told.contains("no text to search") != wordless).then_some(told)
    }
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    #[ignore = "slow"]
    fn the_view_moves_only_for_a_key_and_the_matches_end_as_with_all_read(
        (pages, other) in (tops(), prop::option::of(tops())),
        slice in slice(),
        sticky in any::<bool>(),
        events in prop::collection::vec(event(), 1..12),
    ) {
        let (mut harness, mut version) = run_of((&pages, other.as_deref()), slice, sticky);
        let found = moves_alone(&mut harness, &mut version, &events);
        prop_assert!(found.is_none(), "{found:?}");
        // The last search, read to its end, and one made then.
        harness.keys(b"\x1b").idle().keys(b"/needle\r");
        read_out(&mut harness);
        let ended = ranges(&mut harness);
        let (mut whole, _) = run_of(
            (&version.now, other.as_deref()),
            (0, 1000, 0),
            sticky,
        );
        whole.keys(b"/needle\r");
        read_out(&mut whole);
        prop_assert_eq!(ended, ranges(&mut whole));
    }

    #[test]
    fn each_move_ends_where_it_does_with_all_the_pages_read(
        (pages, other) in (tops(), prop::option::of(tops())),
        slice in slice(),
        sticky in any::<bool>(),
        events in prop::collection::vec(event(), 1..12),
    ) {
        let (mut slow, mut version) = run_of((&pages, other.as_deref()), slice, sticky);
        let (mut whole, mut all) = run_of((&pages, other.as_deref()), (0, 1000, 0), sticky);
        for (at, &event) in events.iter().enumerate() {
            // One move waits at a time: the second of two takes the place of the
            // first where that waits.
            let more = slow.state().base.search.as_ref();
            let more = more.is_some_and(|search| search.has_more());
            let event = match event {
                Event::Twice if more => Event::Next,
                event => event,
            };
            for (harness, version) in [(&mut slow, &mut version), (&mut whole, &mut all)] {
                event.does(harness, version);
                harness.pass(crate::session::arrivals::GAP).idle();
                moved_out(harness);
                harness.idle();
            }
            prop_assert_eq!(place(&mut slow), place(&mut whole), "after {:?} ({})", event, at);
            let shown = |harness: &mut Harness| {
                let search = harness.state().base.search.as_ref();
                search.and_then(|search| search.current()).map(|found| found.range)
            };
            if event.asks() {
                prop_assert_eq!(shown(&mut slow), shown(&mut whole), "after {:?} ({})", event, at);
            }
        }
    }

    /// The rule: a term is told not found, or a PDF without text, only while no
    /// match is known and no page is still to be read; and once all is read the
    /// one that is told is right.
    #[test]
    fn a_term_is_told_nowhere_only_once_all_is_read_and_nothing_is_found(
        versions in (texts(), texts()),
        alone in any::<bool>(),
        slice in slice(),
        events in prop::collection::vec(
            prop_oneof![8 => event(), 1 => any::<bool>().prop_map(Event::Text)],
            1..16,
        ),
    ) {
        let mut run = Turns::new(versions, alone, slice);
        for (at, event) in events.iter().enumerate() {
            let polls = if let Event::Idle(polls) = event { *polls } else { 1 };
            for poll in 0..polls {
                let before = run.harness.seen().len();
                match event {
                    Event::Idle(_) => {
                        run.harness.idle();
                    }
                    Event::Replace => run.turn(),
                    Event::Text(found) => run.turn_text(*found),
                    event => event.does(&mut run.harness, &mut Version::none()),
                }
                let wrong = run.wrong(before);
                prop_assert!(wrong.is_none(), "after {:?} ({}), poll {}: {:?}", event, at, poll, wrong);
            }
        }
    }

    #[test]
    fn a_page_is_searched_once_for_a_term_whatever_lays_it_out(
        (pages, other) in (tops(), prop::option::of(tops())),
        slice in slice(),
        sticky in any::<bool>(),
        events in prop::collection::vec(event(), 1..12),
    ) {
        let (mut harness, mut version) = run_of((&pages, other.as_deref()), slice, sticky);
        let before = page_finds();
        harness.keys(b"/needle\r");
        for event in &events {
            if !matches!(event, Event::Find(_) | Event::Replace) {
                event.does(&mut harness, &mut version);
            }
        }
        harness.keys(b"n");
        read_out(&mut harness);
        prop_assert_eq!(page_finds() - before, pages.len());
        harness.keys(b"z").resize(70, 20).idle().keys(b"G").keys(b"g").idle();
        prop_assert_eq!(page_finds() - before, pages.len());
    }
}

/// A PDF alone with the needles of `pages`, whose pages are drawn, but for
/// those of `failed`, which failed.
fn lone_drawn(pages: &[&[u16]], failed: &[usize]) -> Harness {
    let document = pages_of(&vec![POINTS; pages.len()]);
    let caps = Capabilities::kitty_with_cells(WINDOW.0);
    let room = crate::typeset::images::size::PageRoom::of(&caps);
    let mut images = crate::images::Images::new();
    for (number, block) in document.blocks.iter().enumerate() {
        let crate::typeset::model::Block::PdfPage(page) = block else {
            unreachable!("only pages");
        };
        let picture = match failed.contains(&number) {
            true => Err(ImageError::Page("no box".to_owned())),
            false => Ok(image::RgbaImage::new(800, 400).into()),
        };
        images.insert(
            ImageKey::page(page, room),
            picture.map(crate::images::Source::Raster),
        );
    }
    let texts = pages.iter().map(|tops| needles(tops)).collect();
    let worker = Worker::new(vec![texts], (0, 1, 0));
    let harness = Harness::new("", WINDOW).document(document).images(images);
    on(harness, &worker)
}

/// The rows of the screen, from 0, whose cells have the ground of a match, each
/// with the columns, and whether it is the current one.
fn marked(harness: &mut Harness) -> Vec<(usize, std::ops::Range<usize>, bool)> {
    let shown = harness.seen().last().expect("a frame");
    let rows = shown.rows.iter().enumerate();
    rows.filter_map(|(row, shown)| {
        let on = |at: &usize| shown.text().contains('⟦') && shown.cells[*at].style.bg.is_some();
        let columns: Vec<usize> = (0..shown.cells.len()).filter(on).collect();
        let (first, last) = (*columns.first()?, *columns.last()?);
        Some((row, first..last + 1, shown.cells[first].style.bold))
    })
    .collect()
}

#[test]
fn the_matches_have_boxes_on_the_page_and_n_moves_the_current_one() {
    // Rows 2 and 10, 40 and 200 pixels down and 16 high; the needle is 72 to
    // 108 points across, 96 to 144 pixels.
    let mut harness = lone_drawn(&[&[30, 150]], &[]);
    assert_eq!(marked(&mut harness), []);
    harness.keys(b"/needle\r");
    read_out(&mut harness);
    let at = |row, current| (row, 9..15, current);
    // The frame of the current one reaches a pixel up, into the row above.
    let first = [at(1, true), at(2, true), at(10, false)];
    assert_eq!(marked(&mut harness), first);
    harness.keys(b"n");
    let second = [at(2, false), at(9, true), at(10, true)];
    assert_eq!(marked(&mut harness), second);
    // Esc takes them away, and `n` brings them back.
    harness.keys(b"\x1b").idle();
    assert_eq!(marked(&mut harness), []);
    harness.keys(b"n");
    assert_eq!(marked(&mut harness), first);
}

#[test]
fn the_boxes_stay_on_their_rows_when_the_page_scrolls() {
    let mut harness = lone_drawn(&[&[30, 150], &[60]], &[]);
    harness.keys(b"/needle\r");
    read_out(&mut harness);
    // From row 5 of the first page: its second match, and on row 4 of the
    // second page, 16 rows further down, the third.
    harness.keys(b"jjjjj");
    let rows: Vec<usize> = marked(&mut harness).iter().map(|at| at.0).collect();
    assert_eq!(rows, [5, 20]);
}

#[test]
fn a_match_on_a_page_that_failed_has_no_box() {
    let mut harness = lone_drawn(&[&[30], &[30]], &[0]);
    harness.keys(b"/needle\r");
    read_out(&mut harness);
    let line = status(&mut harness);
    assert!(line.contains("/needle 1/2 "), "{line}");
    let marks = marked(&mut harness);
    assert_eq!(marks.len(), 1, "{marks:?}");
}

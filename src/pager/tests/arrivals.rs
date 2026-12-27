//! Documents that come for files of the stream while the pager shows it: when
//! they are taken in, and what the reader sees of it. What they do to the
//! reader's place is in `replaced.rs`.

use std::collections::VecDeque;

use super::replaced::{WINDOW, named, note, pages, replaced, stream, text};
use super::*;
use crate::session::arrivals::GAP;
use crate::session::state::POLL;
use crate::session::step::harness::Harness;
use crate::typeset::parse::parse;

/// The text of the last frame.
fn screen(harness: &mut Harness) -> String {
    harness.seen().last().expect("a frame").text()
}

/// What the frames show of the first page of a PDF.
const PAGE: &str = "⟦p1 r0";

#[test]
fn a_file_that_comes_within_the_gap_waits_for_its_end() {
    let mut harness = stream(vec![note(), note()], false);
    harness.came(vec![replaced(1, text("a", 2))]).idle();
    assert_eq!(harness.arrivals_left(), None, "the first is taken in");
    let shown = harness.now();
    harness.came(vec![replaced(0, pages(1))]);
    assert_eq!(harness.arrivals_left(), Some(GAP));
    // The gap does not end at a poll: the last wait for keys is shorter.
    harness.pass(POLL / 4);
    while harness.arrivals_left().is_some() {
        assert!(!screen(&mut harness).contains(PAGE));
        harness.idle();
    }
    assert!(screen(&mut harness).contains(PAGE));
    assert_eq!(harness.now() - shown, GAP, "taken in as the gap ends");
}

#[test]
fn files_that_come_under_an_opened_view_wait_for_the_way_back() {
    let mut harness = Harness::new("", WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .stream(named(vec![note(), parse("[other](other.md)\n")]))
        .with_file("other.md", "# Other\n");
    harness.keys(b"\t").keys(b"\r");
    harness.came(vec![replaced(0, pages(1))]);
    for _ in 0..5 {
        harness.idle();
    }
    assert!(harness.state().deck.document().is_some(), "the view is on");
    assert!(screen(&mut harness).contains("Other"));
    harness.keys(b"\x7f");
    assert!(!screen(&mut harness).contains(PAGE), "not taken in yet");
    harness.idle().keys(b":1\r");
    assert!(screen(&mut harness).contains(PAGE));
}

/// Files of which some come at each poll of the loads, and when each poll was,
/// for `stream_measure.rs`.
#[derive(Default)]
pub(super) struct Late(
    pub(super) VecDeque<Vec<(usize, Document)>>,
    pub(super) std::rc::Rc<std::cell::RefCell<Vec<std::time::Instant>>>,
);

impl SourceFiles for Late {
    fn look(&mut self, _: &Path) -> Result<Look, String> {
        Err("no file".to_owned())
    }

    fn reread(
        &mut self,
        _: &Reread,
        _: Option<&Document>,
        _: &mut Images,
        _: &mut Loads,
        _: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        (None, Reloaded::Failed("nothing is read again".to_owned()))
    }

    fn files_came(&mut self) -> Vec<(usize, Document)> {
        self.1.borrow_mut().push(std::time::Instant::now());
        self.0.pop_front().unwrap_or_default()
    }
}

#[test]
fn the_loop_takes_in_the_files_that_come_and_shows_no_reload() {
    let files = named(vec![note(), note(), note()]);
    let came = [vec![(0, pages(1))], vec![(1, pages(1)), (2, pages(1))]];
    let mut late = Late(came.into(), Default::default());
    let mut terminal = Fake::new(60, 60, &[&b""[..]; 12]);
    let mut inputs = Inputs::new(Capabilities::kitty_with_cells(60));
    let options = Options {
        files: Some(&mut late),
        ..Options::new(SearchCase::Smart)
    };
    let mut loads = Loads::new();
    let session = Session::new(["file0", "file1", "file2"]);
    let shown = (Content::Files(&files), None);
    let (inputs, loads) = (&mut inputs, &mut loads);
    run(
        shown.0,
        shown.1,
        session,
        inputs,
        options,
        loads,
        &mut terminal,
    )
    .unwrap();
    let texts: Vec<String> = terminal.seen().iter().map(Seen::text).collect();
    // The two that came at one poll are taken in together.
    let mut pages: Vec<usize> = (texts.iter())
        .map(|text| text.matches(PAGE).count())
        .collect();
    pages.dedup();
    assert_eq!(pages, [0, 1, 3], "{texts:#?}");
    assert!(texts.iter().all(|text| !text.contains("reload")));
}

//! The jumps that wait for their target to be laid out: a jump ends where it
//! would on a whole layout, whether or not the layout that follows it is
//! whole.
//!
//! The rule: a jump that landed stays landed through relayouts until the
//! reader moves.
//!
//! A property tries `:n`, `:p`, `:12`, `G`, a search and a link, each followed
//! by zooms, windows of other sizes, pages that come and keys that do nothing,
//! in the read of the jump, right after it or once it has landed, in streams of
//! Markdown and PDFs, in cell mode and in reading mode. The target of the jump
//! is taken from the lines of the stream as the run left the window and the
//! zoom, all laid out.

use std::cell::RefCell;
use std::rc::Rc;

use proptest::prelude::*;

use super::pdf_ahead::drive_content;
use super::pdf_place::{PORTRAIT, SHORT};
use super::pdf_place_props::START;
use super::pdf_stream::{pdf, words};
use super::pdf_stream_props::{Model, Shape, shape, shows};
use super::pdf_zoom::text;
use super::sidebar::status_of;
use super::*;
use crate::images::Source;
use crate::load::testing::Arrival;
use crate::session::fade::{FADE_OUT, STAY};
use crate::session::sidebar::Visibility;
use crate::session::step::harness::Harness;
use crate::testing::props_config;
use crate::typeset::model::Block;
use crate::typeset::position::Pos;
use crate::typeset::reading::engine::Reading;
use crate::typeset::reading::page::Wide;
use crate::typeset::text::DocumentText;

/// The paragraphs after the one that the link and the search go to, more than
/// any window here holds.
const AFTER: usize = 50;

/// The reads at the end, in which the layout gets whole and every picture
/// comes.
const TAIL: usize = 120;

/// How long the word of a zoom hides the file's name in the status line.
const WORD: Duration = STAY.saturating_add(FADE_OUT);

/// The reads after those, in which that word goes: every picture has come, so
/// each waits a frame's time or more, except while a search reads the pages.
const WORD_GOES: usize = WORD.as_millis().div_ceil(FRAME.as_millis()) as usize;

#[derive(Clone, Copy, Debug)]
enum Jump {
    /// `:n` this many times in a read, from the start.
    NextFile(usize),
    /// `:p`, from the start of this file.
    PreviousFile(usize),
    /// `:n` this many times and a page number, in a read, from the start: the
    /// file come to is a PDF with that page.
    Page(usize, usize),
    /// `G`.
    End,
    /// A search for a word of the last file.
    Search,
    /// Tab to the link of the first file and Enter, to a place in the last.
    Link,
}

/// What the window or the reader does besides the jump, none of which moves.
#[derive(Clone, Copy, Debug)]
enum Change {
    Larger,
    Smaller,
    Natural,
    Resize(u16, u16),
    /// The pictures of the pages that were asked for come.
    Arrive,
    /// A key that neither moves the view nor ends the layout.
    Idle,
    /// Reads with no key, until the layout is whole and a jump has landed.
    Wait,
}

impl Change {
    fn keys(self) -> &'static [u8] {
        match self {
            Self::Larger => b"z",
            Self::Smaller => b"Z",
            Self::Natural => b"V",
            Self::Idle => b"x",
            Self::Resize(..) | Self::Arrive | Self::Wait => b"",
        }
    }
}

#[derive(Clone, Debug)]
struct Case {
    /// The files between the first and the last.
    middle: Vec<Shape>,
    /// The paragraphs of the first file, after its link.
    first: usize,
    /// The paragraphs of the last file before the one that is gone to.
    before_target: usize,
    /// The last file has only the target and a paragraph, so that a move to
    /// it stops at the end, with lines of the file before at the top.
    short: bool,
    reading: bool,
    /// A change in the read before the jump, whose layout is then new.
    before: Option<Change>,
    jump: Jump,
    /// Each in the read of the one before it, or in the next one.
    changes: Vec<(Change, bool)>,
}

impl Case {
    fn files(&self) -> Vec<File> {
        let parsed = |name: &str, source: String| File {
            name: format!("{name}.md"),
            document: crate::typeset::parse::parse(&source).into(),
        };
        let paragraphs = |name: &str, from: usize, count: usize| -> String {
            (from..from + count)
                .map(|n| format!("{name}{n}\n\n"))
                .collect()
        };
        let first = format!("[go](z.md#deep)\n\n{}", paragraphs("a", 1, self.first));
        // Only a move to a file: a search or a link to a word that is on the
        // screen already would not move.
        let short = self.short && matches!(self.jump, Jump::NextFile(_));
        let (before, after) = match short {
            true => (0, 1),
            false => (self.before_target, AFTER),
        };
        let last = format!(
            "{}<a id=\"deep\"></a>deepword\n\n{}",
            paragraphs("z", 1, before),
            paragraphs("z", before + 1, after),
        );
        let middle = (self.middle.iter().zip(["b", "c", "d"])).map(|(shape, name)| match shape {
            Shape::Text(count) => words(name, *count),
            Shape::Pdf(pages) => pdf(name, pages),
        });
        let mut files = vec![parsed("a", first)];
        files.extend(middle);
        if let Jump::Page(times, page) = self.jump {
            while files.len() <= times {
                files.push(words("e", 1));
            }
            let document = &files[times].document;
            let pages = matches!(document.blocks.first(), Some(Block::PdfPage(_)));
            if !pages || document.blocks.len() < page {
                files[times] = pdf("p", &vec![PORTRAIT; page]);
            }
        }
        files.push(parsed("z", last));
        files
    }
}

/// What the reads of a run are: the keys of each, the size of the window from
/// it on, and whether the pictures asked for come at it.
#[derive(Default)]
struct Script {
    keys: Vec<Vec<u8>>,
    sizes: Vec<(u16, u16)>,
    arrives: Vec<bool>,
}

impl Script {
    fn read(&mut self, keys: &[u8]) {
        let size = self.sizes.last().copied().unwrap_or(START);
        self.keys.push(keys.to_vec());
        self.sizes.push(size);
        self.arrives.push(false);
    }

    /// `change` in the last read.
    fn change(&mut self, change: Change) {
        let at = self.keys.len() - 1;
        self.keys[at].extend_from_slice(change.keys());
        match change {
            Change::Resize(columns, rows) => self.sizes[at] = (columns, rows),
            Change::Arrive => self.arrives[at] = true,
            _ => {}
        }
    }
}

/// The reads of `case`, with the jump and the changes as close together as
/// they are written. With `landed`, the layout is whole before each event, and
/// the jump comes after that many of the changes: it lands in a layout of its
/// own, and the changes after it keep the place as they keep any other.
fn script(case: &Case, count: usize, landed: Option<usize>) -> Script {
    let mut script = Script::default();
    let settle = |script: &mut Script| {
        for _ in 0..TAIL {
            script.read(b"");
        }
        let tail = script.arrives.len() - TAIL / 2;
        script.arrives[tail..].fill(true);
    };
    if let Jump::PreviousFile(from) = case.jump {
        script.read(&b":n".repeat(from.min(count - 1)));
        settle(&mut script);
    }
    if let Some(change) = case.before {
        script.read(b"");
        script.change(change);
    }
    if landed.is_some() {
        settle(&mut script);
    }
    let jump = match case.jump {
        Jump::NextFile(times) => b":n".repeat(times.min(count - 1)),
        Jump::PreviousFile(_) => b":p".to_vec(),
        Jump::Page(times, page) => {
            let mut keys = b":n".repeat(times);
            keys.extend(format!(":{page}\r").into_bytes());
            keys
        }
        Jump::End => b"G".to_vec(),
        Jump::Search => b"/deepword\r".to_vec(),
        Jump::Link => b"\t\r".to_vec(),
    };
    if landed.is_none() {
        script.read(&jump);
    }
    // A key after one that ends the layout is dropped with it, so a zoom in
    // the read of an earlier one is none, and the settled reads leave it out.
    let mut zoomed = false;
    // A window of another size and a zoom made in one read reach another zoom
    // than made in two, so the settled runs keep such a read whole.
    let joined = |at: usize| {
        let apart =
            |&(change, together): &(Change, bool)| !together || matches!(change, Change::Wait);
        let changes = &case.changes;
        if at == 0 || at >= changes.len() || apart(&changes[at]) || landed == Some(at) {
            return false;
        }
        let from = changes[..at].iter().rposition(apart).unwrap_or(0);
        let to = (changes[at..].iter().position(apart)).map_or(changes.len(), |to| at + to);
        let read = &changes[from..to];
        let resizes = read
            .iter()
            .any(|(change, _)| matches!(change, Change::Resize(..)));
        let zooms = read.iter().any(|(change, _)| {
            matches!(change, Change::Larger | Change::Smaller | Change::Natural)
        });
        resizes && zooms
    };
    for (at, &(change, together)) in case.changes.iter().enumerate() {
        let dropped = together && zoomed && !change.keys().is_empty();
        zoomed = (together && zoomed) || !change.keys().is_empty();
        if landed == Some(at) {
            script.read(&jump);
            settle(&mut script);
        }
        if matches!(change, Change::Wait) {
            // The runs that settle before each event have waited already.
            if landed.is_none() {
                settle(&mut script);
            }
            zoomed = false;
            continue;
        }
        if (landed.is_some() && !joined(at)) || !together {
            script.read(b"");
        }
        if !dropped {
            script.change(change);
        }
        if landed.is_some() && !joined(at + 1) {
            settle(&mut script);
        }
    }
    if landed == Some(case.changes.len()) {
        script.read(&jump);
    }
    settle(&mut script);
    for _ in 0..WORD_GOES {
        script.read(b"");
    }
    let end = script.arrives.len() - WORD_GOES;
    script.arrives[end..].fill(true);
    script
}

/// Runs the reads of `script` on `files`, and gives the last screen, the
/// window and the zoom it was left at, and how long the reads at the end took.
fn run(files: &[File], reading: bool, script: &Script) -> (Seen, (u16, u16), u16, Duration) {
    let mut typed: Vec<&[u8]> = script.keys.iter().map(Vec::as_slice).collect();
    typed.push(b"q");
    let sizes: Vec<_> = (script.sizes.iter())
        .map(|&(columns, rows)| window(columns, rows))
        .collect();
    let arrives = script.arrives.clone();
    let mut session = Session::new(files.iter().map(|file| file.name.as_str()));
    // A link to another file of the stream is found by their paths.
    for (number, file) in files.iter().enumerate() {
        session.came_from(
            session.sources()[number].id(),
            Some(file.name.clone().into()),
            FileKind::Regular,
        );
    }
    let content = (Content::Files(files), Some(session), Visibility::Closed);
    let mut inputs = text(START.0);
    inputs.reading = reading.then(super::reading::reading);
    let waiting: Rc<RefCell<Vec<Arrival>>> = Rc::default();
    let (terminal, inputs) = drive_content(
        content,
        None,
        (inputs, START),
        &typed,
        None,
        |terminal, asked| {
            terminal.sizes = sizes.into();
            let asked = asked.clone();
            terminal.hook = Some(Box::new(move |read| {
                let mut waiting = waiting.borrow_mut();
                waiting.extend(asked.0.borrow_mut().drain(..).map(|(_, arrival)| arrival));
                if arrives.get(read).copied().unwrap_or(false) {
                    for arrival in waiting.drain(..).filter(|arrival| !arrival.stopped()) {
                        let picture = image::RgbaImage::new(8, 8);
                        arrival.come(Ok(Source::Raster(picture.into())));
                    }
                }
            }));
        },
        || {},
    );
    let marks = &terminal.marks;
    let quiet = marks[marks.len() - 1].1 - marks[marks.len() - WORD_GOES - TAIL].1;
    let size = *script.sizes.last().expect("a read");
    let frame = terminal.seen().last().expect("a frame").clone();
    (frame, size, inputs.zoom, quiet)
}

/// Runs `case` and gives how the last screen differs from the rule's, if it
/// does. The jump ends at its target in the layout that the run is left
/// with, or, when it landed before a change, where the changes after it leave
/// it: where a run ends that lets the layout get whole after each event, with
/// the jump after as many of the changes as had come when it landed.
fn differs(case: &Case) -> Option<String> {
    let files = case.files();
    let count = files.len();
    let (frame, size, zoom, quiet) = run(&files, case.reading, &script(case, count, None));
    let model = Model {
        files: &files,
        reading: case.reading,
        failed: &[],
        size,
        zoom,
        top: 0,
        place: None,
    };
    let lines = model.lines();
    let last = count - 1;
    let line = |pos: Pos| lines.map.line_of(&pos).expect("a place that is laid");
    // The file the status line names after a move to one.
    let (top, named) = match case.jump {
        Jump::NextFile(times) => {
            let file = times.min(last);
            (line(Pos::block(file, &[])), Some(file))
        }
        Jump::PreviousFile(from) => {
            let file = from.min(last) - 1;
            (line(Pos::block(file, &[])), Some(file))
        }
        Jump::Page(file, page) => (line(Pos::block(file, &[page - 1])), Some(file)),
        Jump::End => (usize::MAX, None),
        // The rows that show the word, which is where the link goes too.
        Jump::Search | Jump::Link => {
            let documents = files.iter().map(|file| &*file.document);
            let word = DocumentText::new(documents).find("deepword", false)[0].clone();
            let shown = lines.map.drawn_rows(&lines.lines, &word);
            (shown.expect("the word is shown").1.start, None)
        }
    };
    // The name is compared, so the word of a zoom must have gone from its place.
    assert!(named.is_none() || quiet >= WORD, "{quiet:?} at the end");
    let top = top.min(model.last_top(&lines));
    let (seen, rule) = (Model::seen(&frame), Model::screen_at(&lines, top));
    let status = status_of(&frame);
    // A narrow window cuts the name, so the file is told by its number.
    let names = named.is_none_or(|file| status.contains(&format!("{}/{count}] ", file + 1)));
    if names && shows(&seen, &rule) {
        return None;
    }
    let mut settled = Vec::new();
    let landed = (0..=case.changes.len()).any(|after| {
        let (whole, ..) = run(&files, case.reading, &script(case, count, Some(after)));
        settled.push(Model::seen(&whole));
        seen == settled[after]
    });
    (!(names && landed))
        .then(|| format!("{seen:?}, rule {rule:?}, settled {settled:?}, {status:?}"))
}

fn change() -> impl Strategy<Value = Change> {
    prop_oneof![
        2 => Just(Change::Larger),
        2 => Just(Change::Smaller),
        1 => Just(Change::Natural),
        3 => (30u16..=130, 14u16..=40).prop_map(|(columns, rows)| Change::Resize(columns, rows)),
        1 => Just(Change::Arrive),
        2 => Just(Change::Idle),
        2 => Just(Change::Wait),
    ]
}

fn jump() -> impl Strategy<Value = Jump> {
    prop_oneof![
        3 => (1usize..=4).prop_map(Jump::NextFile),
        1 => (1usize..=4).prop_map(Jump::PreviousFile),
        3 => (1usize..=3, 1usize..=3).prop_map(|(times, page)| Jump::Page(times, page)),
        2 => Just(Jump::End),
        2 => Just(Jump::Search),
        2 => Just(Jump::Link),
    ]
}

fn case() -> impl Strategy<Value = Case> {
    (
        prop::collection::vec(shape(), 0..=3),
        0usize..=60,
        30usize..=60,
        prop::bool::weighted(0.3),
        any::<bool>(),
        prop::option::weighted(0.3, change()),
        jump(),
        prop::collection::vec((change(), any::<bool>()), 0..=4),
    )
        .prop_map(
            |(middle, first, before_target, short, reading, before, jump, changes)| Case {
                middle,
                first,
                before_target,
                short,
                reading,
                before,
                jump,
                changes,
            },
        )
}

/// Reading mode, a file of 54 paragraphs, PDFs of 12 and 3 pages and a text.
fn stream_of_four(jump: Jump, changes: Vec<(Change, bool)>) -> Case {
    Case {
        middle: vec![
            Shape::Pdf([PORTRAIT, SHORT].repeat(6)),
            Shape::Pdf(vec![PORTRAIT; 3]),
        ],
        first: 54,
        before_target: 40,
        short: false,
        reading: true,
        before: None,
        jump,
        changes,
    }
}

#[test]
fn next_file_three_times_ends_at_the_third_when_the_next_layout_is_whole() {
    let case = stream_of_four(Jump::NextFile(3), Vec::new());
    assert_eq!(differs(&case), None);
}

#[test]
fn next_file_three_times_and_a_zoom_end_at_the_third() {
    let case = stream_of_four(Jump::NextFile(3), vec![(Change::Larger, true)]);
    assert_eq!(differs(&case), None);
}

#[test]
fn next_file_and_a_zoom_end_at_it_in_a_stream_of_markdown() {
    let case = Case {
        middle: vec![Shape::Text(60), Shape::Text(60)],
        ..stream_of_four(Jump::NextFile(3), vec![(Change::Larger, true)])
    };
    assert_eq!(differs(&case), None);
}

#[test]
fn a_page_of_the_third_file_typed_in_the_read_of_next_file_ends_there() {
    let case = stream_of_four(Jump::Page(2, 2), Vec::new());
    assert_eq!(differs(&case), None);
}

#[test]
fn a_link_and_a_zoom_end_at_its_place() {
    let case = stream_of_four(Jump::Link, vec![(Change::Larger, true)]);
    assert_eq!(differs(&case), None);
}

#[test]
fn a_search_and_a_zoom_end_at_its_match() {
    let case = stream_of_four(Jump::Search, vec![(Change::Larger, true)]);
    assert_eq!(differs(&case), None);
}

#[test]
fn next_file_stays_landed_through_a_resize_and_a_key_that_does_nothing() {
    let changes = [Change::Wait, Change::Resize(60, 20), Change::Idle];
    let case = Case {
        short: true,
        ..stream_of_four(
            Jump::NextFile(3),
            changes.map(|change| (change, false)).to_vec(),
        )
    };
    assert_eq!(differs(&case), None);
}

#[test]
fn a_move_to_a_short_last_file_stays_at_the_end_through_a_zoom_from_a_pages_top() {
    let pages = [PORTRAIT, (849.0, 600.0), SHORT].repeat(4);
    let case = Case {
        middle: vec![Shape::Pdf(pages)],
        first: 40,
        before_target: 30,
        short: true,
        before: Some(Change::Resize(54, 14)),
        ..stream_of_four(Jump::NextFile(2), vec![(Change::Smaller, true)])
    };
    assert_eq!(differs(&case), None);
}

#[test]
fn a_window_and_a_zoom_of_one_read_reach_one_zoom_in_the_runs_that_settle() {
    let changes = vec![(Change::Resize(40, 20), false), (Change::Smaller, true)];
    let case = Case {
        middle: Vec::new(),
        first: 5,
        short: true,
        ..stream_of_four(Jump::NextFile(1), changes)
    };
    assert_eq!(differs(&case), None);
}

#[test]
fn g_through_pdfs_in_reading_mode_ends_at_the_end() {
    // A case the property once failed on: the row of a page, read while `G`
    // waited, was taken as the place at the end that the next layout, a whole
    // one, went to.
    let case = Case {
        middle: vec![
            Shape::Pdf(vec![PORTRAIT; 2]),
            Shape::Pdf([PORTRAIT, (849.0, 600.0), SHORT].repeat(4)),
        ],
        first: 25,
        before_target: 30,
        short: false,
        ..stream_of_four(Jump::End, Vec::new())
    };
    assert_eq!(differs(&case), None);
}

#[test]
fn next_file_to_a_pdf_stays_landed_through_a_resize_and_a_zoom_while_it_loads() {
    // A case the property once failed on: the reads at the end took less time
    // than the word of the zoom stays, as the pager looks often for a picture
    // that loads.
    let changes = vec![(Change::Resize(37, 32), false), (Change::Larger, false)];
    let case = Case {
        middle: vec![Shape::Pdf(vec![PORTRAIT])],
        first: 0,
        before_target: 30,
        ..stream_of_four(Jump::NextFile(1), changes)
    };
    assert_eq!(differs(&case), None);
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    #[ignore = "slow"]
    fn a_jump_that_waits_ends_where_it_would_on_a_whole_layout(case in case()) {
        let found = differs(&case);
        prop_assert!(found.is_none(), "(screen, rule, status): {:?}", found);
    }
}

#[test]
#[ignore = "slow"]
fn the_entry_jumped_to_from_the_bar_stays_after_a_resize_and_a_key_that_does_nothing() {
    let source: String = (0..400)
        .map(|n| format!("## Section {n}\n\nParagraph {n}.\n\n"))
        .collect::<String>()
        .repeat(4);
    let mut harness = Harness::new(&source, (100, 24)).reading(super::reading::reading());
    harness.keys(b"t").keys(b"G").keys(b"\r");
    assert!(harness.view().need().is_some(), "the jump waits");
    harness.waited_out();
    let reached = |harness: &mut Harness| {
        let bar = &harness.state().document().bar;
        bar.reached.map(|reached| reached.entry)
    };
    assert_eq!(reached(&mut harness), Some(1599), "the jump landed");
    harness.resize(80, 16).keys(b"").keys(b"x");
    assert_eq!(reached(&mut harness), Some(1599));
}

/// Sections `of` of a long document, each with a wide code block that holds
/// the word of its number.
fn wide_sections(of: std::ops::Range<usize>) -> String {
    let wide = "x".repeat(160);
    of.map(|n| format!("## Section {n}\n\nParagraph {n}.\n\n```\n{wide} needle{n}x\n```\n\n"))
        .collect()
}

/// A run on 315 wide sections in reading mode, whose first layout ends before
/// the last one, with the word of the last one searched for.
fn searching_the_last_section() -> Harness {
    // Past the first page of reading mode at 100 %, and all in it at 90 %.
    let mode = Reading {
        wide: Wide::Scroll,
        ..super::reading::reading()
    };
    let mut harness = Harness::new(&wide_sections(0..315), (60, 24))
        .caps(Capabilities::kitty_with_cells(60))
        .reading(mode)
        .reloadable();
    harness.seen();
    assert!(!harness.laid().is_whole(), "the jump has a wait ahead");
    harness.keys(b"/").keys(b"needle314x").keys(b"\r");
    assert!(harness.view().need().is_some(), "the jump waits");
    harness
}

/// Asserts that the code block of section `n` of the sections shown is
/// scrolled to its word, and selected.
fn assert_scrolled_to(harness: &mut Harness, n: usize) {
    let code = Pos::block(0, &[3 * n + 2]);
    let (offset, selected) = super::reading::band_at(harness, &code);
    assert!(
        offset > 0 && selected,
        "the band shows the match: {offset} {selected}"
    );
}

#[test]
#[ignore = "slow"]
fn a_match_in_a_band_is_scrolled_to_when_the_next_layout_is_whole() {
    let mut harness = searching_the_last_section();
    harness.keys(b"Z");
    assert!(harness.laid().is_whole(), "the next layout is whole");
    assert_scrolled_to(&mut harness, 314);
}

#[test]
#[ignore = "slow"]
fn a_match_in_a_band_is_scrolled_to_after_a_reload_that_moves_its_block() {
    let mut harness = searching_the_last_section();
    harness.edit(&wide_sections(40..315));
    harness.keys(b"r").waited_out();
    assert_scrolled_to(&mut harness, 314 - 40);
}

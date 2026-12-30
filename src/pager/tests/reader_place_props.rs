//! A property of the reader's place in text: what is at the top of the view
//! depends only on the reader's moves, not on the layouts that came between
//! them.
//!
//! Two runs make the same moves. Between two moves, the first run gets any
//! changes in any order, and the second only their sum: one window of the last
//! size, `V` and as many `z` or `Z` as it takes, `M` when the mode differs, and
//! one reread of the last text. After each group the two show the same rows.
//! Against a mistake that both runs make, the first run's top is held to where
//! the reader left it: at the start or the end, or as many rows from the row
//! that shows the first place from the top down as it was then, which is above
//! it on a blank line. Only the end of the document holds the view short of
//! that.
//!
//! In reading mode a long document is laid out a part at a time, and `G`
//! waits for its end. When it is the last move of a group, the first run gets
//! its windows of other sizes, keys that do nothing and empty reads during the
//! wait, and waits it out before any other change. The other orders during a
//! wait have their tests in `reader_place` and `reading_parts`.

use proptest::prelude::*;
use proptest::test_runner::TestRunner;

use super::reading::reading;
use crate::session::settings::{PagerSettings, SearchCase};
use crate::session::sidebar::Visibility;
use crate::session::step::harness::Harness;
use crate::testing::props_config;
use crate::typeset::caps::Capabilities;
use crate::typeset::model::File;
use crate::typeset::parse::parse;
use crate::typeset::position::Pos;
use crate::typeset::reading::zoom_step;

/// The window a run starts in.
const START: (u16, u16) = (60, 14);

/// The paragraphs that make a document long: more lines than what reading
/// mode lays out for the first frames.
const LONG: usize = 900;

/// The narrowest window in which `T` shows the contents bar.
const BAR_FITS: u16 = 60;

/// The zoom a run starts at.
const ZOOM: u16 = 100;

/// A block of a document.
#[derive(Clone, Copy, Debug)]
enum Part {
    Paragraph(usize),
    Heading,
    Code(usize),
    Table(usize),
    List(usize),
}

impl Part {
    /// The source of the block, the `at`th of the file named `name`: every
    /// word is one of a kind.
    fn source(self, name: &str, at: usize) -> String {
        let word = |n: usize| format!("{name}{at}w{n}");
        match self {
            Self::Paragraph(words) => (0..words).map(word).collect::<Vec<_>>().join(" "),
            Self::Heading => format!("## {}", word(0)),
            Self::Code(lines) => {
                let code: String = (0..lines).map(|n| format!("{};\n", word(n))).collect();
                format!("```\n{code}```")
            }
            Self::Table(rows) => {
                let rows: String = (0..rows)
                    .map(|n| format!("| {} | {} |\n", word(2 * n), word(2 * n + 1)))
                    .collect();
                format!("| a | b |\n|---|---|\n{rows}")
            }
            Self::List(items) => (0..items).map(|n| format!("- {}\n", word(n))).collect(),
        }
    }
}

fn part() -> impl Strategy<Value = Part> {
    prop_oneof![
        3 => (15usize..80).prop_map(Part::Paragraph),
        1 => Just(Part::Heading),
        1 => (2usize..8).prop_map(Part::Code),
        1 => (1usize..5).prop_map(Part::Table),
        1 => (2usize..6).prop_map(Part::List),
    ]
}

/// The documents of a run: one file that can be read again, or a stream.
#[derive(Clone, Debug)]
enum Docs {
    Alone(Vec<Part>),
    Stream(Vec<Vec<Part>>),
}

fn docs() -> impl Strategy<Value = Docs> {
    let file = |parts: std::ops::Range<usize>| prop::collection::vec(part(), parts);
    prop_oneof![
        4 => file(4..10).prop_map(Docs::Alone),
        2 => prop::collection::vec(file(1..5), 3).prop_map(Docs::Stream),
    ]
}

/// The blocks of a text as it was read again: a paragraph above the rest, and
/// so many at the end.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Edits {
    above: bool,
    after: usize,
}

/// The source of the lone file of `parts`, with `edits`.
fn source(parts: &[Part], edits: Edits) -> String {
    let mut blocks: Vec<String> = Vec::new();
    if edits.above {
        blocks.push(Part::Paragraph(12).source("new", 0));
    }
    blocks.extend((parts.iter().enumerate()).map(|(at, part)| part.source("p", at)));
    blocks.extend((0..edits.after).map(|at| Part::Paragraph(8).source("end", at)));
    blocks.join("\n\n")
}

#[derive(Clone, Copy, Debug)]
enum Move {
    Down,
    Up,
    Space,
    Back,
    HalfDown,
    HalfUp,
    First,
    Last,
}

impl Move {
    fn key(self) -> &'static [u8] {
        match self {
            Self::Down => b"j",
            Self::Up => b"k",
            Self::Space => b" ",
            Self::Back => b"b",
            Self::HalfDown => b"d",
            Self::HalfUp => b"u",
            Self::First => b"g",
            Self::Last => b"G",
        }
    }
}

fn a_move() -> impl Strategy<Value = Move> {
    prop_oneof![
        4 => Just(Move::Down),
        2 => Just(Move::Up),
        2 => Just(Move::Space),
        1 => Just(Move::Back),
        1 => Just(Move::HalfDown),
        1 => Just(Move::HalfUp),
        1 => Just(Move::First),
        2 => Just(Move::Last),
    ]
}

/// What happens that moves nothing.
#[derive(Clone, Copy, Debug)]
enum Change {
    Resize(u16, u16),
    Larger,
    Smaller,
    Natural,
    /// `M`.
    Mode,
    /// `T` twice: the contents bar is shown and hidden.
    Contents,
    /// The same text read again.
    Reread,
    /// A paragraph added above, or taken away.
    Above(bool),
    /// A paragraph added at the end.
    Append,
    /// A key that does nothing.
    Idle,
    /// A read with no key.
    Empty,
    /// Time goes by.
    Rest,
}

fn change() -> impl Strategy<Value = Change> {
    prop_oneof![
        5 => (30u16..=90, 8u16..=24).prop_map(|(columns, rows)| Change::Resize(columns, rows)),
        2 => Just(Change::Larger),
        2 => Just(Change::Smaller),
        1 => Just(Change::Natural),
        3 => Just(Change::Mode),
        1 => Just(Change::Contents),
        1 => Just(Change::Reread),
        1 => any::<bool>().prop_map(Change::Above),
        1 => Just(Change::Append),
        1 => Just(Change::Idle),
        1 => Just(Change::Empty),
        1 => Just(Change::Rest),
    ]
}

/// What the window, the zoom, the mode and the text of a run are.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    size: (u16, u16),
    zoom: u16,
    reading: bool,
    edits: Edits,
}

/// A run, and what it was left like.
struct Run<'a> {
    harness: Harness,
    docs: &'a Docs,
    look: Look,
}

impl<'a> Run<'a> {
    fn new(docs: &'a Docs, reading_mode: bool, sticky_header: bool) -> Self {
        let settings = PagerSettings {
            sidebar: Visibility::Closed,
            sticky_header,
            ..PagerSettings::new(SearchCase::Smart)
        };
        let lone = match docs {
            Docs::Alone(parts) => source(parts, Edits::default()),
            Docs::Stream(_) => String::new(),
        };
        let mut harness = Harness::new(&lone, START)
            .caps(Capabilities::kitty_with_cells(START.0))
            .settings(settings);
        harness = match docs {
            Docs::Alone(_) => harness.reloadable(),
            Docs::Stream(files) => {
                let files = (files.iter().zip(["a", "b", "c"]))
                    .map(|(parts, name)| {
                        let blocks: Vec<String> = (parts.iter().enumerate())
                            .map(|(at, part)| part.source(name, at))
                            .collect();
                        File {
                            name: format!("{name}.md"),
                            document: parse(&blocks.join("\n\n")).into(),
                        }
                    })
                    .collect();
                harness.stream(files)
            }
        };
        harness = match reading_mode {
            true => harness.reading(reading()),
            false => harness.reading_on_m(reading()),
        };
        harness.seen();
        Self {
            harness,
            docs,
            look: Look {
                size: START,
                zoom: ZOOM,
                reading: reading_mode,
                edits: Edits::default(),
            },
        }
    }

    fn keys(&mut self, keys: &[u8]) {
        self.harness.keys(keys).waited_out();
    }

    fn waits(&mut self) -> bool {
        self.harness.view().need().is_some()
    }

    /// `change` as it comes while the view waits, when it is one of those
    /// that may; `false` when it may not, and nothing is done.
    fn apply_waiting(&mut self, change: Change) -> bool {
        match change {
            Change::Resize(columns, rows) => {
                self.look.size = (columns, rows);
                self.harness.resize(columns, rows).keys(b"x");
            }
            Change::Idle => {
                self.harness.keys(b"x");
            }
            Change::Empty => {
                self.harness.keys(b"");
            }
            _ => return false,
        }
        true
    }

    fn resize(&mut self, size: (u16, u16)) {
        self.look.size = size;
        self.harness.resize(size.0, size.1);
        self.keys(b"");
    }

    fn zoom(&mut self, larger: bool) {
        self.look.zoom = zoom_step(self.look.zoom, larger);
        self.keys(if larger { b"z" } else { b"Z" });
    }

    fn natural(&mut self) {
        self.look.zoom = ZOOM;
        self.keys(b"V");
    }

    fn mode(&mut self) {
        self.look.reading = !self.look.reading;
        self.keys(b"M");
    }

    fn reread(&mut self, edits: Edits) {
        let Docs::Alone(parts) = self.docs else {
            return;
        };
        self.look.edits = edits;
        self.harness.edit(&source(parts, edits));
        self.keys(b"r");
    }

    fn apply(&mut self, change: Change) {
        let edits = self.look.edits;
        match change {
            Change::Resize(columns, rows) => self.resize((columns, rows)),
            Change::Larger => self.zoom(true),
            Change::Smaller => self.zoom(false),
            Change::Natural => self.natural(),
            Change::Mode => self.mode(),
            // In a window too narrow for the bar, `T` asks for it in a wider
            // one, and a second press does not take that back.
            Change::Contents => {
                if self.look.size.0 >= BAR_FITS {
                    self.keys(b"T");
                    self.keys(b"T");
                }
            }
            Change::Reread => self.reread(edits),
            Change::Above(above) => self.reread(Edits { above, ..edits }),
            Change::Append => self.reread(Edits {
                after: edits.after + 1,
                ..edits
            }),
            Change::Idle => self.keys(b"x"),
            Change::Empty => self.keys(b""),
            Change::Rest => {
                self.harness.pass(std::time::Duration::from_secs(5));
                self.keys(b"");
            }
        }
    }

    /// Takes the run to `look` in as few changes as it can.
    fn sum(&mut self, look: Look) {
        if self.look.size != look.size {
            self.resize(look.size);
        }
        if self.look.zoom != look.zoom {
            self.natural();
            let larger = look.zoom > ZOOM;
            while self.look.zoom != look.zoom {
                self.zoom(larger);
            }
        }
        if self.look.reading != look.reading {
            self.mode();
        }
        if self.look.edits != look.edits {
            self.reread(look.edits);
        }
        assert_eq!(self.look, look, "the sum");
    }

    /// The document's rows on the screen: all but the status line.
    fn rows(&mut self) -> Vec<String> {
        let rows = self.harness.view().rows();
        let seen = self.harness.seen().last().expect("a frame").clone();
        (1..=rows)
            .map(|row| {
                seen.row(u16::try_from(row).expect("a row of a window"))
                    .to_owned()
            })
            .collect()
    }

    /// Where the top is, as a move leaves it.
    fn left(&mut self) -> Left {
        let view = self.harness.view();
        let (top, at_end) = (view.top(), view.at_end());
        if top == 0 {
            return Left::Start;
        }
        if at_end {
            return Left::End;
        }
        let map = self.harness.laid().map();
        let above = || (0..top).rev().find_map(|line| map.first_on(line));
        let place = map
            .first_from(top)
            .or_else(above)
            .cloned()
            .expect("a place");
        let line = map.line_of(&place).expect("the line of a place");
        Left::At {
            place,
            below: top as isize - line as isize,
            above: self.look.edits.above,
        }
    }

    /// Whether the top is where `left` has it, or short of it at the end.
    fn has(&mut self, left: &Left) -> Result<(), TestCaseError> {
        let view = self.harness.view();
        let (top, at_end, shown) = (view.top(), view.at_end(), view.visible().end);
        // A document that fits in the window is at its end at the start.
        let at_end = at_end || top == 0 && shown >= self.harness.laid().len();
        match left {
            Left::Start => prop_assert_eq!(top, 0, "not at the start"),
            Left::End => prop_assert!(at_end, "not at the end, {}", top),
            Left::At {
                place,
                below,
                above,
            } => {
                let mut place = place.clone();
                if *above != self.look.edits.above {
                    let block = place.path.first_mut().expect("a block");
                    *block = match (self.look.edits.above, *block) {
                        (true, block) => block + 1,
                        // The paragraph that held the place is taken away.
                        (false, 0) => return Ok(()),
                        (false, block) => block - 1,
                    };
                }
                let line = self.harness.laid().map().line_of(&place);
                let wanted = line.map(|line| line.saturating_add_signed(*below));
                prop_assert!(
                    wanted.is_some_and(|wanted| wanted == top || at_end && wanted > top),
                    "the top is line {top}, not {below} from {place:?} on line {line:?}"
                );
            }
        }
        Ok(())
    }
}

/// Where the reader left the top when they last moved.
#[derive(Debug)]
enum Left {
    Start,
    End,
    At {
        /// The first place from the top line down.
        place: Pos,
        /// The rows from the line that shows it down to the top: above it,
        /// as on a blank line, when negative.
        below: isize,
        /// Whether the text had a paragraph above.
        above: bool,
    },
}

/// The groups of a run: the moves, and what changes after them.
fn groups() -> impl Strategy<Value = Vec<(Vec<Move>, Vec<Change>)>> {
    let group = (
        prop::collection::vec(a_move(), 1..5),
        prop::collection::vec(change(), 0..5),
    );
    prop::collection::vec(group, 1..5)
}

/// Makes the groups of `groups` in two runs on `docs`, the changes of one in
/// their order and those of the other as their sum, and holds the first to
/// the second and to where the reader left it. How many changes came while
/// the view waited.
fn ends_as_their_sum(
    docs: &Docs,
    reading_mode: bool,
    sticky: bool,
    groups: &[(Vec<Move>, Vec<Change>)],
) -> Result<usize, TestCaseError> {
    let mut many = Run::new(docs, reading_mode, sticky);
    let mut one = Run::new(docs, reading_mode, sticky);
    let mut left = Left::Start;
    let mut waited = 0;
    for (at, (moves, changes)) in groups.iter().enumerate() {
        for (nth, &a_move) in moves.iter().enumerate() {
            let top = many.harness.view().top();
            // The changes may come while the last `G` of a group waits.
            match nth + 1 == moves.len() && matches!(a_move, Move::Last) {
                true => {
                    many.harness.keys(a_move.key());
                }
                false => many.keys(a_move.key()),
            }
            one.keys(a_move.key());
            // `G` and `g` go to the end and the start also when the top stays
            // on its line.
            if matches!(a_move, Move::Last) {
                left = Left::End;
            } else if many.harness.view().top() != top || matches!(a_move, Move::First) {
                left = many.left();
            }
        }
        for &change in changes {
            if many.waits() && many.apply_waiting(change) {
                waited += 1;
                continue;
            }
            many.harness.waited_out();
            many.apply(change);
        }
        many.harness.waited_out();
        one.sum(many.look);
        prop_assert_eq!(many.rows(), one.rows(), "after group {}", at);
        many.has(&left)?;
    }
    Ok(waited)
}

/// A document that reading mode lays out a part at a time: `parts` around
/// `filler` paragraphs.
fn long_docs(filler: usize) -> impl Strategy<Value = Docs> {
    let parts = || prop::collection::vec(part(), 1..4);
    (parts(), parts()).prop_map(move |(mut above, below)| {
        above.extend([Part::Paragraph(30)].repeat(filler));
        above.extend(below);
        Docs::Alone(above)
    })
}

#[test]
#[ignore = "slow"]
fn changes_while_g_waits_in_a_long_document_are_tried() {
    let docs = Docs::Alone(vec![Part::Paragraph(30); LONG]);
    let changes = vec![Change::Resize(40, 10), Change::Idle, Change::Mode];
    let groups = [(vec![Move::Last], changes)];
    let waited = ends_as_their_sum(&docs, true, false, &groups);
    assert!(matches!(waited, Ok(2)), "{waited:?}");
}

#[test]
fn a_place_in_a_paragraph_that_is_taken_away_is_not_looked_for() {
    // A case the property once failed on, in its own check.
    let docs = Docs::Alone(vec![
        Part::Paragraph(15),
        Part::Paragraph(21),
        Part::Code(3),
    ]);
    let mut run = Run::new(&docs, true, false);
    run.apply(Change::Above(true));
    run.keys(b"j");
    let left = run.left();
    assert!(matches!(left, Left::At { .. }), "{left:?}");
    run.apply(Change::Above(false));
    assert!(run.has(&left).is_ok());
}

/// Paragraphs of a few rows each, more than a window holds.
fn some_paragraphs() -> Docs {
    Docs::Alone(vec![Part::Paragraph(30); 8])
}

#[test]
fn the_check_follows_a_blank_top_line() {
    let docs = some_paragraphs();
    let mut run = Run::new(&docs, false, false);
    let blank = |run: &mut Run| {
        let top = run.harness.view().top();
        top > 0 && run.harness.laid().map().first_on(top).is_none()
    };
    for _ in 0..20 {
        if !blank(&mut run) {
            run.keys(b"j");
        }
    }
    let left = run.left();
    assert!(matches!(left, Left::At { below: -1, .. }), "{left:?}");
    run.resize((40, START.1));
    let held = run.has(&left);
    assert!(held.is_ok(), "{held:?}");
}

#[test]
fn the_check_follows_the_end() {
    let docs = some_paragraphs();
    let mut run = Run::new(&docs, false, false);
    run.keys(b"G");
    let left = run.left();
    assert!(matches!(left, Left::End), "{left:?}");
    run.resize((40, START.1));
    let held = run.has(&left);
    assert!(held.is_ok(), "{held:?}");
}

proptest! {
    #![proptest_config(proptest::test_runner::Config {
        cases: props_config().cases / 4,
        ..props_config()
    })]

    #[test]
    fn any_order_of_changes_ends_as_their_sum(
        docs in docs(),
        reading_mode in any::<bool>(),
        sticky in any::<bool>(),
        groups in groups(),
    ) {
        ends_as_their_sum(&docs, reading_mode, sticky, &groups)?;
    }

    #[test]
    fn changes_that_add_up_to_nothing_leave_the_rows_as_they_were(
        docs in docs(),
        reading_mode in any::<bool>(),
        sticky in any::<bool>(),
        moves in prop::collection::vec(a_move(), 0..8),
        changes in prop::collection::vec(change(), 1..8),
    ) {
        let mut run = Run::new(&docs, reading_mode, sticky);
        for a_move in moves {
            run.keys(a_move.key());
        }
        let (rows, look) = (run.rows(), run.look);
        for change in changes {
            run.apply(change);
        }
        run.sum(look);
        prop_assert_eq!(run.rows(), rows);
    }
}

/// Run without `proptest!`, which would take `PROPTEST_CASES` as the number
/// of cases again: a long document takes long to lay out, so there are few.
#[test]
#[ignore = "slow"]
fn any_order_of_changes_ends_as_their_sum_also_while_g_waits() {
    let config = proptest::test_runner::Config {
        cases: (props_config().cases / 400).max(1),
        source_file: Some(file!()),
        ..props_config()
    };
    let strategy = (
        long_docs(LONG),
        any::<bool>(),
        prop::collection::vec(a_move(), 0..4),
        prop::collection::vec(change(), 1..5),
    );
    let run = TestRunner::new(config).run(&strategy, |(docs, sticky, before, changes)| {
        let mut moves = before;
        moves.push(Move::Last);
        ends_as_their_sum(&docs, true, sticky, &[(moves, changes)]).map(drop)
    });
    if let Err(failure) = run {
        panic!("{failure}");
    }
}

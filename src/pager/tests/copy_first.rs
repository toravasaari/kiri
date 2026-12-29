//! The code `c` copies with nothing selected, tried at every scroll position
//! against what the rows of the window hold.

use proptest::prelude::*;

use super::reading::reading;
use super::*;
use crate::session::step::harness::Harness;
use crate::testing::props_config;
use crate::typeset::model::{Block, Document, File};
use crate::typeset::parse::parse;
use crate::typeset::position::Pos;
use crate::typeset::style::Measured;
use crate::typeset::targets::{Code, targets};

const SIZE: (u16, u16) = (40, 8);
const ESC: &[u8] = b"\x1b";

/// Lines of code between blank lines.
#[derive(Debug, Clone)]
struct Source {
    before: usize,
    lines: usize,
    after: usize,
}

#[derive(Debug, Clone)]
enum Part {
    Heading,
    Paragraph,
    Code(Source),
}

#[derive(Debug, Clone)]
enum Shown {
    Whole(Source),
    Markdown(Vec<Part>),
}

impl Source {
    fn code(&self, name: usize) -> String {
        let lines: String = (0..self.lines).map(|n| format!("c{name} {n}\n")).collect();
        format!(
            "{}{lines}{}",
            "\n".repeat(self.before),
            "\n".repeat(self.after)
        )
    }
}

/// The documents of `shown`, each code in them with lines of its own.
fn documents(shown: &[Shown]) -> Vec<Document> {
    let mut name = 0;
    let mut code = |source: &Source| {
        name += 1;
        source.code(name)
    };
    (shown.iter())
        .map(|file| match file {
            Shown::Whole(source) => Document::new(vec![Block::CodeBlock {
                language: None,
                code: code(source).into(),
                whole_file: true,
            }]),
            Shown::Markdown(parts) => parse(
                &(parts.iter())
                    .map(|part| match part {
                        Part::Heading => "## Heading\n\n".to_owned(),
                        Part::Paragraph => "Some words.\n\n".to_owned(),
                        Part::Code(source) => format!("```\n{}```\n\n", code(source)),
                    })
                    .collect::<String>(),
            ),
        })
        .collect()
}

/// Whether the line `row` is a row of `code`: of a whole file any line that
/// shows it, blank ones too, and of a block a row of its box.
fn is_row_of(harness: &mut Harness, code: &Code, row: usize, in_pages: bool) -> bool {
    let at = &code.range.start;
    let laid = harness.laid();
    let block = laid.blocks().find(at.file, &at.path);
    let line = &laid.lines()[row];
    if code.whole_file {
        line.inner == block
    } else if in_pages {
        let at = Pos::block(at.file, &at.path);
        (laid.map().code_box(laid.lines(), &at)).is_some_and(|rows| rows.contains(&row))
    } else {
        line.inner == block
            && (line.code_row.is_some()
                || matches!(line.measured.as_deref(), Some(Measured::Code { .. })))
    }
}

/// Presses `c` with nothing selected at every scroll position of `shown`,
/// and holds what it copies to the rule: the first, in document order, of the
/// blocks and whole files of which some row is in the window.
fn assert_first_in_window(shown: &[Shown]) {
    let documents = documents(shown);
    let codes = targets(&documents).codes;
    for in_pages in [false, true] {
        let mut harness = Harness::new("", SIZE).caps(Capabilities::kitty_with_cells(SIZE.0));
        harness = match documents.as_slice() {
            [one] => harness.document(one.clone()),
            many => harness.stream(
                (many.iter().enumerate())
                    .map(|(n, document)| File::new(format!("file{n}"), document.clone()))
                    .collect(),
            ),
        };
        if in_pages {
            harness = harness.reading(reading());
        }
        harness.seen();
        let mut copies = 0;
        loop {
            let visible = harness.view().uncovered();
            let expected = codes.iter().find(|code| {
                (visible.clone()).any(|row| is_row_of(&mut harness, code, row, in_pages))
            });
            let expected = expected.map(|code| {
                let edition = harness.state().document().edition.as_ref();
                edition.expect("a document").text.text(&code.range)
            });
            harness.keys(b"c");
            let copied = harness.copied()[copies..].to_vec();
            copies += copied.len();
            let top = harness.view().top();
            assert_eq!(
                copied,
                expected.into_iter().collect::<Vec<_>>(),
                "{shown:?}, in pages: {in_pages}, rows {visible:?}"
            );
            // Takes the selection `c` made away, and goes down a line.
            harness.keys(ESC);
            harness.keys(b"j");
            if harness.view().top() == top {
                break;
            }
        }
    }
}

fn source(before: usize, lines: usize, after: usize) -> Source {
    Source {
        before,
        lines,
        after,
    }
}

#[test]
fn c_finds_a_whole_file_of_which_only_blank_lines_show() {
    let whole = |before, after| Shown::Whole(source(before, 1, after));
    assert_first_in_window(&[whole(20, 0)]);
    assert_first_in_window(&[whole(0, 20)]);
    assert_first_in_window(&[whole(0, 3), whole(0, 3), whole(0, 3)]);
}

#[test]
fn c_finds_a_block_of_which_only_blank_lines_show() {
    assert_first_in_window(&[Shown::Markdown(vec![
        Part::Code(source(12, 1, 0)),
        Part::Heading,
        Part::Code(source(0, 1, 12)),
        Part::Paragraph,
        Part::Code(source(3, 2, 3)),
    ])]);
}

fn any_source() -> impl Strategy<Value = Source> {
    let blank = || prop_oneof![Just(0), 1..4usize, 8..12usize];
    (blank(), 1..3usize, blank()).prop_map(|(before, lines, after)| source(before, lines, after))
}

fn any_shown() -> impl Strategy<Value = Shown> {
    let part = prop_oneof![
        Just(Part::Heading),
        Just(Part::Paragraph),
        any_source().prop_map(Part::Code),
    ];
    prop_oneof![
        any_source().prop_map(Shown::Whole),
        prop::collection::vec(part, 1..4).prop_map(Shown::Markdown),
    ]
}

proptest! {
    #![proptest_config(proptest::test_runner::Config {
        cases: props_config().cases / 4,
        ..props_config()
    })]

    #[test]
    fn c_takes_the_first_code_of_which_a_row_is_in_the_window(
        shown in prop::collection::vec(any_shown(), 1..4),
    ) {
        assert_first_in_window(&shown);
    }
}

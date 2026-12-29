//! The code `c` copies with nothing selected, tried at every scroll position
//! of one file and of streams of several, in both layouts.
//!
//! The rule: `c` takes the first, in document order, of the code blocks and
//! whole files of which a row is in the window, on a line that is not
//! covered. The rows of a block are those of its box: its code, its blank
//! lines and the rows above and below them, but no notice under it. The rows
//! of a whole file, which has no box, are all that stand for its code: text,
//! blank lines, the padding a reading page puts round them and the notices
//! under them. The header of a file among several, which shows its name, is
//! no row of the whole file.
//!
//! A row of a reading page is a box's or a file's when the box covers the
//! middle of the row, as for a click.
//!
//! The rows are found here without what `c` asks. A block's come from the
//! lines of its source in the text layout and from the rectangles of the
//! pages in reading mode. A whole file's come from the headers of the files
//! in the text layout, and in reading mode from the rectangle of the same
//! code laid out as a block, whose box is the same.

use std::ops::Range;
use std::rc::Rc;

use proptest::prelude::*;

use super::reading::reading;
use super::*;
use crate::session::step::harness::Harness;
use crate::testing::props_config;
use crate::typeset::model::{Block, Document, File};
use crate::typeset::parse::parse;
use crate::typeset::style::Line;

const SIZE: (u16, u16) = (40, 8);
const ESC: &[u8] = b"\x1b";

/// Lines of code between blank lines.
#[derive(Debug, Clone)]
struct Source {
    before: usize,
    lines: usize,
    after: usize,
    /// Whether a line has a hidden character, which a notice under the code
    /// names.
    marked: bool,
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

/// A block of code or a whole file of a run, in document order.
struct Code {
    file: usize,
    block: usize,
    whole_file: bool,
    /// The number that its lines start with.
    name: usize,
    source: Source,
    /// What a copy of it puts on the clipboard.
    text: String,
}

impl Source {
    fn code(&self, name: usize) -> String {
        let mark = if self.marked { "\u{202e}" } else { "" };
        let lines: String = (0..self.lines)
            .map(|n| format!("c{name} {n}{mark}\n"))
            .collect();
        format!(
            "{}{lines}{}",
            "\n".repeat(self.before),
            "\n".repeat(self.after)
        )
    }
}

/// The documents of `shown`, each code in them with lines of its own, and the
/// codes.
fn documents(shown: &[Shown]) -> (Vec<Document>, Vec<Code>) {
    let mut codes = Vec::new();
    let mut code = |file, block, whole_file, source: &Source| {
        let name = codes.len() + 1;
        let code = source.code(name);
        codes.push(Code {
            file,
            block,
            whole_file,
            name,
            source: source.clone(),
            text: code.strip_suffix('\n').unwrap_or(&code).to_owned(),
        });
        code
    };
    let documents = (shown.iter().enumerate())
        .map(|(file, shown)| match shown {
            Shown::Whole(source) => Document::new(vec![Block::CodeBlock {
                language: None,
                code: code(file, 0, true, source).into(),
                whole_file: true,
            }]),
            Shown::Markdown(parts) => parse(
                &(parts.iter().enumerate())
                    .map(|(block, part)| match part {
                        Part::Heading => "## Heading\n\n".to_owned(),
                        Part::Paragraph => "Some words.\n\n".to_owned(),
                        Part::Code(source) => {
                            format!("```\n{}```\n\n", code(file, block, false, source))
                        }
                    })
                    .collect::<String>(),
            ),
        })
        .collect();
    (documents, codes)
}

/// The lines of the file `file` of `count`: all of them for a lone document,
/// and otherwise those from its header to the next, without the header and
/// the blank lines round it.
fn lines_of_file(harness: &mut Harness, file: usize, count: usize) -> Range<usize> {
    let laid = harness.laid();
    let len = laid.lines().len();
    if count == 1 {
        return 0..len;
    }
    let header = |file| laid.map().header(file).map(|(rows, _)| rows);
    let start = header(file).expect("a header").end + 1;
    let end = header(file + 1).map_or(len, |next| next.start - 1);
    start..end
}

/// The row of its page that line `row` is, for a line of a reading page.
fn row_of_page(lines: &[Line], row: usize) -> Option<u32> {
    let page = |row: usize| lines[row].image.as_ref()?.page.as_ref();
    let own = page(row)?;
    let above = (0..row)
        .rev()
        .take_while(|&above| page(above).is_some_and(|page| Rc::ptr_eq(page, own)));
    u32::try_from(above.count()).ok()
}

/// The lines of reading pages over which the box of the block `block` of
/// file `file` is, by the rectangles of the pages.
fn rows_of_box(harness: &mut Harness, file: usize, block: usize) -> Vec<usize> {
    let laid = harness.laid();
    let block = laid.blocks().find(file, &[block]);
    let block = block.expect("the block is in the table");
    let lines = laid.lines();
    (0..lines.len())
        .filter(|&row| {
            row_of_page(lines, row).is_some_and(|of_page| {
                let image = lines[row].image.as_ref();
                let parts = image.and_then(|image| image.page.as_ref());
                let parts = parts.expect("a page");
                (0..SIZE.0).any(|column| parts.code_over(block, column, of_page))
            })
        })
        .collect()
}

/// How many rows of a reading page the whole file `code` has: those of the
/// box of the same code as a block, and of the notice under it, if any.
fn rows_in_pages(code: &Code) -> usize {
    let twin = Document::new(vec![Block::CodeBlock {
        language: None,
        code: code.source.code(code.name).into(),
        whole_file: false,
    }]);
    let mut harness = run(&[twin], true);
    let rows = rows_of_box(&mut harness, 0, 0);
    if !code.source.marked {
        return rows.len();
    }
    // The notice has no box to ask: the rows under the box that are the
    // block's.
    let laid = harness.laid();
    let block = laid.blocks().find(0, &[0]);
    let under = (laid.lines().iter().skip(rows.len())).filter(|line| line.inner == block);
    rows.len() + under.count()
}

/// The lines that are rows of `code`, by the rule.
fn rows_of(harness: &mut Harness, code: &Code, files: usize, in_pages: bool) -> Vec<usize> {
    if code.whole_file {
        let mut lines = lines_of_file(harness, code.file, files);
        if !in_pages {
            return lines.collect();
        }
        let laid = harness.laid().lines();
        let first = lines.find(|&row| laid[row].image.is_some());
        let first = first.expect("a page of the file");
        return (first..first + rows_in_pages(code)).collect();
    }
    if in_pages {
        return rows_of_box(harness, code.file, code.block);
    }
    let laid = harness.laid();
    let first = format!("c{} 0", code.name);
    let text = |line: &Line| {
        line.spans
            .iter()
            .map(|s| s.text.as_str())
            .collect::<String>()
    };
    let at = (laid.lines().iter()).position(|line| text(line).contains(&first));
    let at = at.expect("the first line of the code");
    let Source {
        before,
        lines,
        after,
        ..
    } = code.source;
    // The code, the top row of its box and the bottom row.
    (at - before - 1..at + lines + after + 1).collect()
}

/// Lets the layout finish what it does while no key comes.
fn lay_out(harness: &mut Harness) {
    for _ in 0..1000 {
        if harness.idle().laid().is_whole() {
            return;
        }
    }
    panic!("the layout does not finish");
}

/// A run on `documents`, a lone one or a stream of them, laid out whole.
fn run(documents: &[Document], in_pages: bool) -> Harness {
    let mut harness = Harness::new("", SIZE).caps(Capabilities::kitty_with_cells(SIZE.0));
    harness = match documents {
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
    lay_out(&mut harness);
    harness
}

/// Presses `c` with nothing selected at every scroll position of `shown`,
/// from the top to the end, and holds what it copies to the rule.
fn assert_first_in_window(shown: &[Shown]) {
    let (documents, codes) = documents(shown);
    for in_pages in [false, true] {
        let mut harness = run(&documents, in_pages);
        let rows: Vec<Vec<usize>> = (codes.iter())
            .map(|code| rows_of(&mut harness, code, shown.len(), in_pages))
            .collect();
        let mut copies = 0;
        loop {
            let visible = harness.view().uncovered();
            let found = rows
                .iter()
                .position(|rows| rows.iter().any(|row| visible.contains(row)));
            let expected = found.map(|found| &codes[found]);
            harness.keys(b"c");
            let copied = harness.copied()[copies..].to_vec();
            copies += copied.len();
            let top = harness.view().top();
            assert_eq!(
                copied,
                Vec::from_iter(expected.map(|code| code.text.clone())),
                "{shown:?}, in pages: {in_pages}, rows {visible:?}"
            );
            // Takes the selection `c` made away, and goes down a line. The
            // empty read ends the Escape key, which `j` would otherwise
            // make Alt-j of.
            harness.keys(ESC).idle();
            harness.keys(b"j");
            if harness.view().top() == top {
                let end = harness.view().visible().end;
                assert_eq!(
                    end,
                    harness.laid().lines().len(),
                    "{shown:?}, in pages: {in_pages}: j stopped short of the end"
                );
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
        marked: false,
    }
}

fn whole(before: usize, lines: usize, after: usize) -> Shown {
    Shown::Whole(source(before, lines, after))
}

#[test]
fn c_finds_a_whole_file_of_which_only_blank_lines_show() {
    assert_first_in_window(&[whole(20, 1, 0)]);
    assert_first_in_window(&[whole(0, 1, 20)]);
    assert_first_in_window(&[whole(0, 1, 3), whole(0, 1, 3), whole(0, 1, 3)]);
}

#[test]
fn c_finds_a_whole_file_of_which_only_padding_or_a_notice_shows() {
    assert_first_in_window(&[whole(0, 1, 0), whole(2, 1, 2)]);
    assert_first_in_window(&[whole(0, 1, 0), Shown::Markdown(vec![Part::Heading])]);
    let marked = Source {
        marked: true,
        ..source(0, 1, 0)
    };
    assert_first_in_window(&[Shown::Whole(marked), whole(0, 8, 0)]);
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
    let marked = prop::bool::weighted(0.2);
    (blank(), 1..3usize, blank(), marked).prop_map(|(before, lines, after, marked)| Source {
        marked,
        ..source(before, lines, after)
    })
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

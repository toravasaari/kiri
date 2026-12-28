//! The lines of a source: where each ends, how many there are and where one is
//! in its document, counted one way for every reader of a source.

use std::ops::Range;

use unicode_width::UnicodeWidthChar;

use crate::typeset::model::{Block, Document, Extent};
use crate::typeset::position::Pos;
#[cfg(test)]
use crate::typeset::position::Within;

/// Where a line of a file's source is in its document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LineAt {
    /// Before the first block: the start of the file.
    Start,
    /// In the block that the line is in, which may have no text.
    Block(Range<Pos>),
    /// The text of the line itself, or of the CSV row it is in.
    Text(Range<Pos>),
    /// There are fewer lines: the number of the last.
    Past(usize),
    /// The document has no lines, as an image has none.
    Nowhere,
}

/// Where line `line`, counted from 1, of the source of `document`, file `file`
/// of those shown, is.
pub(crate) fn find(document: &Document, file: usize, line: usize) -> LineAt {
    let places = &document.places;
    if places.iter().next().is_none() {
        return LineAt::Nowhere;
    }
    if line > places.lines() {
        return LineAt::Past(places.lines());
    }
    let before = line.saturating_sub(1);
    let whole = whole_file(document);
    match document.blocks.first() {
        Some(Block::CodeBlock { code, .. }) if whole => {
            let start = start_of_line(code, before);
            let end = start_of_line(code, before + 1);
            let at = |offset| Pos::text(file, &[0], 0, offset);
            LineAt::Text(at(start)..at(end))
        }
        Some(Block::Table(table)) if whole && let Some(rows) = table.source() => {
            // Past the end of the rows there are only blank lines: the last.
            let row = rows.row_at(start_of_line(rows.bytes(), before));
            let start = |row| Pos::text(file, &[0], rows.first_text(row), 0);
            let mut empty = true;
            rows.texts(row..row + 1, |_, _, text| empty &= draws_nothing(text));
            // A row whose cells draw nothing has no text on its line: the
            // layouts give the line the place of a byte of its first cell.
            let end = match empty {
                true => Pos::text(file, &[0], rows.first_text(row), 1),
                false => start(row + 1),
            };
            LineAt::Text(start(row)..end)
        }
        _ => {
            // Of those that start last, the deepest, and of those the first:
            // a footnote's back link and the pieces of a paragraph that
            // display math splits have the same line.
            let mut best: Option<(&Vec<usize>, usize)> = None;
            for (path, place) in places.iter() {
                let better = best
                    .is_none_or(|(known, start)| (place.line, path.len()) > (start, known.len()));
                if place.line <= line && better {
                    best = Some((path, place.line));
                }
            }
            match best {
                Some((path, _)) => LineAt::Block(Pos::block(file, path)..Pos::end(file, path)),
                None => LineAt::Start,
            }
        }
    }
}

/// The line of the source of `document` that `place` is on, counted from 1,
/// as the inverse of [`find`]: a place in a text file or a code block is on
/// the line of its byte, a CSV cell on the first line of its row's text, and
/// a Markdown block on the line the block starts, or the nearest block above
/// it that has a place, as `SourceMap::byte_at` walks.
#[cfg(test)]
pub(crate) fn line_of(document: &Document, place: &Pos) -> usize {
    let whole = whole_file(document);
    let (number, offset) = match place.within {
        Within::Text { text, offset } => (text, offset),
        _ => (0, 0),
    };
    match document.blocks.first() {
        Some(Block::CodeBlock { code, .. }) if whole => {
            let offset = offset.min(code.len());
            1 + line_ends(code).take_while(|&end| end <= offset).count()
        }
        Some(Block::Table(table)) if whole && let Some(rows) = table.source() => {
            let row = (0..rows.len())
                .rev()
                .find(|&row| rows.first_text(row) <= number)
                .unwrap_or(0);
            let bytes = rows.bytes();
            let start = rows.row_start(row);
            // The blank lines before a row are part of its stretch: its line
            // is the first one that has text.
            let text = start
                + bytes[start..]
                    .bytes()
                    .take_while(|&b| b == b'\r' || b == b'\n')
                    .count();
            1 + line_ends(bytes).take_while(|&end| end <= text).count()
        }
        _ => (1..=place.path.len())
            .rev()
            .find_map(|steps| document.places.get(&place.path[..steps]))
            .map_or(1, |block| block.line),
    }
}

/// Whether the document is a whole file, as a text file or a CSV is shown.
fn whole_file(document: &Document) -> bool {
    (document.places.get(&[0])).is_some_and(|place| place.extent == Extent::File)
}

/// The byte where the line of `text` that has `before` lines before it
/// starts: the end of `text` when it has no such line.
fn start_of_line(text: &str, before: usize) -> usize {
    let mut starts = std::iter::once(0).chain(line_ends(text));
    starts.nth(before).unwrap_or(text.len())
}

/// Whether `text` draws nothing: it is empty, or only spaces, tabs, line
/// breaks and characters of no width. A control character is drawn.
pub(crate) fn draws_nothing(text: &str) -> bool {
    text.chars().all(|c| {
        matches!(c, ' ' | '\t' | '\n' | '\r')
            || !c.is_control() && (c.is_whitespace() || c.width() == Some(0))
    })
}

/// The byte after each line end of `text`: a line ends at `\n`, at `\r\n`
/// and at a `\r` of its own, as comrak counts them.
pub(crate) fn line_ends(text: &str) -> impl Iterator<Item = usize> + '_ {
    let bytes = text.as_bytes();
    (bytes.iter().enumerate())
        .filter(|&(at, &byte)| {
            byte == b'\n' || (byte == b'\r' && bytes.get(at + 1) != Some(&b'\n'))
        })
        .map(|(at, _)| at + 1)
}

/// How many lines `text` has. A line break at its end starts no line.
pub(crate) fn count(text: &str) -> usize {
    let ended = text.ends_with(['\n', '\r']);
    line_ends(text).count() + usize::from(!ended && !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::{LineAt, draws_nothing, find, line_of};
    use crate::testing::props_config;
    use crate::typeset::model::{Block, Document, Extent};
    use crate::typeset::parse::{code, csv, file, parse};
    use crate::typeset::position::Pos;
    use crate::typeset::source_rows::{Separator, SourceRows};
    use crate::typeset::text::DocumentText;
    use proptest::prelude::*;

    fn text_of(at: std::ops::Range<usize>) -> LineAt {
        LineAt::Text(Pos::text(0, &[0], 0, at.start)..Pos::text(0, &[0], 0, at.end))
    }

    fn block(path: &[usize]) -> LineAt {
        LineAt::Block(Pos::block(0, path)..Pos::end(0, path))
    }

    #[test]
    fn a_line_of_a_text_file_is_its_bytes_with_its_line_break() {
        let document = file("one\r\ntwo\n\nfour", None);
        assert_eq!(find(&document, 0, 1), text_of(0..5));
        assert_eq!(find(&document, 0, 2), text_of(5..9));
        assert_eq!(find(&document, 0, 3), text_of(9..10));
        assert_eq!(find(&document, 0, 4), text_of(10..14));
        assert_eq!(find(&document, 0, 5), LineAt::Past(4));
        let ended = file("a\n\n", None);
        assert_eq!(find(&ended, 0, 2), text_of(2..3));
        assert_eq!(find(&ended, 0, 3), LineAt::Past(2));
        assert_eq!(find(&file("", None), 0, 1), LineAt::Past(0));
    }

    #[test]
    fn a_line_of_a_csv_is_the_row_that_it_is_in() {
        // Header, a row of two lines, a blank line, a row, blank lines.
        let source = "h,i\n\"a\nb\",2\n\n3,4\n\n\n";
        let document = csv::parse(source, Separator::Comma).expect("narrow");
        let row = |n: usize| {
            LineAt::Text(Pos::text(0, &[0], 2 * n, 0)..Pos::text(0, &[0], 2 * (n + 1), 0))
        };
        assert_eq!(find(&document, 0, 1), row(0));
        assert_eq!(find(&document, 0, 2), row(1));
        assert_eq!(find(&document, 0, 3), row(1));
        assert_eq!(find(&document, 0, 4), row(2), "a blank line");
        assert_eq!(find(&document, 0, 5), row(2));
        assert_eq!(find(&document, 0, 6), row(2), "a blank line at the end");
        assert_eq!(find(&document, 0, 7), row(2));
        assert_eq!(find(&document, 0, 8), LineAt::Past(7));
    }

    #[test]
    fn a_line_of_markdown_is_the_innermost_block_at_or_above_it() {
        let source = concat!(
            "---\ntitle: x\n---\n\n",  // 1-4
            "# Head\n\n",              // 5-6
            "- a\n  - b\n    - c\n\n", // 7-10
            "> quoted\n\n",            // 11-12
            "text\n\n\n",              // 13-15
            "\tcode\n\tmore\n",        // 16-17
        );
        let document = parse(source);
        let found = |line| find(&document, 0, line);
        assert_eq!(found(1), block(&[0]), "front matter");
        assert_eq!(found(5), block(&[1]));
        assert_eq!(found(6), block(&[1]), "a line between blocks");
        assert_eq!(found(7), block(&[2, 0, 0]));
        assert_eq!(found(8), block(&[2, 0, 1, 0, 0]));
        assert_eq!(found(9), block(&[2, 0, 1, 0, 1, 0, 0]));
        assert_eq!(found(11), block(&[3, 0]));
        assert_eq!(found(15), block(&[4]));
        assert_eq!(found(17), block(&[5]), "a tab-indented code block");
        assert_eq!(found(18), LineAt::Past(17));
    }

    #[test]
    fn a_line_before_the_first_block_is_the_start_of_the_file() {
        assert_eq!(find(&parse("\n\ntext\n"), 0, 1), LineAt::Start);
    }

    #[test]
    fn a_document_without_places_has_no_lines() {
        let image = Document::new(vec![Block::ImageFile("a.png".into())]);
        assert_eq!(find(&image, 0, 1), LineAt::Nowhere);
    }

    #[test]
    fn a_footnotes_back_link_does_not_take_the_place_of_its_paragraph() {
        // The footnote of examples/S01-text.md:426.
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/S01-text.md");
        let source = std::fs::read_to_string(path).unwrap();
        let line = 426;
        let text = source.lines().nth(line - 1).unwrap();
        assert!(text.starts_with("[^"), "{text}");
        let document = parse(&source);
        let LineAt::Block(range) = find(&document, 0, line) else {
            panic!("a block");
        };
        let word = text.split_whitespace().nth(1).unwrap();
        let held = DocumentText::new([&document]).find(word, false);
        assert!(
            held.iter()
                .any(|found| range.start <= found.start && found.end <= range.end),
            "{word} {range:?}"
        );
    }

    #[test]
    fn the_first_word_of_every_line_is_in_the_block_that_the_line_is_in() {
        for path in crate::testing::documents() {
            let source = std::fs::read_to_string(&path).unwrap();
            let document = parse(&source);
            let held = DocumentText::new([&document]);
            for (index, text) in source.lines().enumerate() {
                // A tag of HTML and the language of a fence are markup, and
                // their names are no words of the text.
                let marks = text.trim_start_matches([' ', '>', '-']);
                // A footnote that nothing refers to is left out of the text.
                if marks.starts_with(['<', '`', '~']) || text.starts_with("[^unused]") {
                    continue;
                }
                let Some(word) = first_word(text) else {
                    continue;
                };
                let found = held.find(word, true);
                // A word that the text does not have is markup.
                if found.is_empty() {
                    continue;
                }
                let range = match find(&document, 0, index + 1) {
                    LineAt::Block(range) | LineAt::Text(range) => range,
                    other => panic!("{}:{}: {other:?}", path.display(), index + 1),
                };
                // A block read from part of a larger piece, such as the
                // caption of an HTML table, starts on a line of its own but
                // does not end before the next: the lines after it may be of
                // another block of the piece.
                let place = document.places.get(&range.start.path);
                if place.is_some_and(|place| place.extent == Extent::Inside) {
                    continue;
                }
                assert!(
                    found
                        .iter()
                        .any(|at| range.start <= at.start && at.end <= range.end),
                    "{}:{}: {word:?} not in {range:?}",
                    path.display(),
                    index + 1,
                );
            }
        }
    }

    /// The first word of a line of Markdown, without the marks that start a
    /// block.
    fn first_word(line: &str) -> Option<&str> {
        // The label of a footnote's definition is no word of its text.
        let line = match line.starts_with("[^") {
            true => line.split_once("]:").map_or(line, |(_, rest)| rest),
            false => line,
        };
        let rest = line.trim_start_matches(|c: char| !c.is_alphabetic());
        let word = rest.split(|c: char| !c.is_alphabetic()).next()?;
        (word.len() >= 4).then_some(word)
    }

    /// Whether `find` of the line `line_of` gives for `place` holds `place`.
    fn holds(document: &Document, place: &Pos) -> bool {
        match find(document, 0, line_of(document, place)) {
            LineAt::Text(range) => range.start <= *place && *place < range.end,
            LineAt::Block(range) => range.start <= *place && *place <= range.end,
            _ => false,
        }
    }

    /// The rows of a CSV document, which its first block is; `None` for a
    /// document with no table, as an empty source has.
    fn rows_of(document: &Document) -> Option<&SourceRows> {
        match document.blocks.first() {
            Some(Block::Table(table)) => table.source(),
            _ => None,
        }
    }

    #[test]
    fn the_line_of_a_text_file_counts_a_lone_cr_as_a_line_end() {
        // "one\r\n" 0..5, "two\r" 5..9, "three\n" 9..15, "\n" 15..16, "five".
        let document = file("one\r\ntwo\rthree\n\nfive", None);
        let at = |offset| line_of(&document, &Pos::text(0, &[0], 0, offset));
        assert_eq!(at(0), 1);
        assert_eq!(at(3), 1, "the \\r of a \\r\\n");
        assert_eq!(at(4), 1, "the \\n that ends the line");
        assert_eq!(at(5), 2);
        assert_eq!(at(9), 3);
        assert_eq!(at(15), 4);
        assert_eq!(at(16), 5);
    }

    #[test]
    fn the_line_of_a_csv_row_is_the_first_line_of_its_text() {
        // Row 1 spans lines 2 and 3; row 2 follows a blank line 4.
        let document = csv::parse("h,i\n\"a\nb\",2\n\n3,4\n", Separator::Comma).expect("narrow");
        let rows = rows_of(&document).expect("rows");
        let cell = |row: usize, column: usize| Pos::text(0, &[0], rows.first_text(row) + column, 0);
        assert_eq!(line_of(&document, &cell(0, 0)), 1);
        assert_eq!(line_of(&document, &cell(1, 0)), 2);
        assert_eq!(
            line_of(&document, &cell(1, 1)),
            2,
            "the second cell of the row"
        );
        assert_eq!(
            line_of(&document, &cell(2, 0)),
            5,
            "the blank line before it is skipped"
        );
    }

    #[test]
    fn the_line_of_markdown_is_the_line_of_its_block_or_the_nearest_above() {
        let source = "- a\n  - b\n    - c\n\n> quoted\n\n";
        let document = parse(source);
        let at = |path: &[usize]| line_of(&document, &Pos::text(0, path, 0, 2));
        assert_eq!(at(&[0, 0, 0]), 1);
        assert_eq!(at(&[0, 0, 1, 0, 0]), 2);
        assert_eq!(at(&[0, 0, 1, 0, 1, 0, 0]), 3);
        assert_eq!(
            at(&[0, 0, 1, 0, 1, 0, 0, 7]),
            3,
            "no place: the block above"
        );
        assert_eq!(at(&[1, 0]), 5);
    }

    proptest! {
        #![proptest_config(props_config())]

        /// The rule: for every place of a text file shown as code, and of
        /// every cell of a CSV, `find` of its `line_of` holds the place. A
        /// row that draws nothing is skipped: its line holds the place of
        /// its first cell only.
        #[test]
        fn every_place_is_found_from_its_line(source in "[a,\"\r\n\t ]{0,40}") {
            let text = file(&source, None);
            let code_document = code(&source, None);
            for document in [&text, &code_document] {
                for offset in (0..source.len()).filter(|&at| source.is_char_boundary(at)) {
                    let place = Pos::text(0, &[0], 0, offset);
                    prop_assert!(holds(document, &place), "{source:?} {place:?}");
                }
            }
            if let Ok(document) = csv::parse(&source, Separator::Comma)
                && let Some(rows) = rows_of(&document)
            {
                for row in 0..rows.len() {
                    let mut empty = true;
                    rows.texts(row..row + 1, |_, _, text| empty &= draws_nothing(text));
                    if empty {
                        continue;
                    }
                    for column in 0..rows.columns() {
                        let place = Pos::text(0, &[0], rows.first_text(row) + column, 0);
                        prop_assert!(holds(&document, &place), "{source:?} {place:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn every_block_of_the_examples_is_found_from_its_line() {
        for path in crate::testing::documents() {
            let source = std::fs::read_to_string(&path).unwrap();
            let document = parse(&source);
            let paths: Vec<&Vec<usize>> = document.places.iter().map(|(path, _)| path).collect();
            let line = |block: &[usize]| document.places.line(block);
            // `find` gives one block for a line: of those that start on it,
            // the deepest, and of those the first. A block that another on
            // its line beats is not found, as the pieces of a display
            // formula that a paragraph splits share one line.
            let beaten = |block: &[usize]| {
                paths.iter().any(|other| {
                    let other: &[usize] = other;
                    other != block
                        && line(other) == line(block)
                        && (other.len() > block.len()
                            || (other.len() == block.len() && other < block))
                })
            };
            // A block that holds another is not found: the line of its start
            // is the start of the block inside it.
            for block in paths.iter().filter(|block| {
                !paths
                    .iter()
                    .any(|other| other.len() > block.len() && other.starts_with(block))
            }) {
                if beaten(block) {
                    continue;
                }
                for place in [
                    Pos::block(0, block),
                    Pos::text(0, block, 0, 0),
                    Pos::end(0, block),
                ] {
                    let line = line_of(&document, &place);
                    assert!(
                        holds(&document, &place),
                        "{}: {place:?} line {line} {:?} {:?}",
                        path.display(),
                        document.places.get(block),
                        find(&document, 0, line),
                    );
                }
            }
        }
    }

    #[test]
    fn a_map_has_the_number_of_lines_of_its_source() {
        let sources = [
            ("", 0),
            ("a", 1),
            ("a\n", 1),
            ("a\nb", 2),
            ("a\nb\n", 2),
            ("a\n\n\n", 3),
            ("\n", 1),
            ("a\r\nb\r\n", 2),
            ("a\rb\r", 2),
            ("---\ntitle: x\n---\n\ntext\n\n", 6),
        ];
        for (source, lines) in sources {
            for document in [parse(source), code(source, None), file(source, None)] {
                assert_eq!(document.places.lines(), lines, "{source:?}");
            }
        }
    }

    #[test]
    fn a_csv_map_counts_the_blank_lines_after_its_table() {
        for (source, lines) in [
            ("a,b\n1,2\n\n\n", 4),
            ("a,b\n\n1,2", 3),
            ("a\n\"b\nc\"\n\n", 4),
            ("\n\n", 2),
        ] {
            let document = csv::parse(source, Separator::Comma).expect("narrow");
            assert_eq!(document.places.lines(), lines, "{source:?}");
        }
    }
}

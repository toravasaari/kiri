//! The lines of a source: where each ends, how many there are and where one is
//! in its document, counted one way for every reader of a source.

use std::ops::Range;

use crate::typeset::model::{Block, Document, Extent};
use crate::typeset::position::Pos;

/// Where a line of a file's source is in its document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LineAt {
    /// Before the first block: the start of the file.
    Start,
    /// In the block that the line is in, which may have no text.
    Block(Range<Pos>),
    /// The text of the line itself, or of the CSV row it is in.
    Text(Range<Pos>),
    /// A CSV row whose cells are all empty, which has no text: the texts of
    /// the nearest rows before and after it that have some.
    Blank {
        before: Option<Range<Pos>>,
        after: Option<Range<Pos>>,
    },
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
    let whole = places
        .get(&[0])
        .is_some_and(|place| place.extent == Extent::File);
    match document.blocks.first() {
        Some(Block::CodeBlock { code, .. }) if whole => {
            let mut starts = std::iter::once(0).chain(line_ends(code)).skip(before);
            let start = starts.next().unwrap_or(code.len());
            let end = starts.next().unwrap_or(code.len());
            let at = |offset| Pos::text(file, &[0], 0, offset);
            LineAt::Text(at(start)..at(end))
        }
        Some(Block::Table(table)) if whole && let Some(rows) = table.source() => {
            let source = rows.source_text();
            // Past the end of the rows there are only blank lines: the last.
            let byte = std::iter::once(0)
                .chain(line_ends(source))
                .nth(before)
                .unwrap_or(source.len());
            let row = rows.row_at(byte);
            let at = |row| {
                let start = |row| Pos::text(file, &[0], rows.first_text(row), 0);
                start(row)..start(row + 1)
            };
            let empty = |row| {
                let mut empty = true;
                rows.texts(row..row + 1, |_, _, text| empty &= text.is_empty());
                empty
            };
            match empty(row) {
                false => LineAt::Text(at(row)),
                true => LineAt::Blank {
                    before: (0..row).rev().find(|&row| !empty(row)).map(at),
                    after: (row + 1..rows.len()).find(|&row| !empty(row)).map(at),
                },
            }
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
    use super::{LineAt, find};
    use crate::typeset::model::{Block, Document, Extent};
    use crate::typeset::parse::{code, csv, file, parse};
    use crate::typeset::position::Pos;
    use crate::typeset::source_rows::Separator;
    use crate::typeset::text::DocumentText;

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
    fn a_row_of_empty_cells_is_told_apart_with_the_rows_around_it() {
        let document = csv::parse("h,i\n1,2\n,\n3,4\n,\n", Separator::Comma).expect("narrow");
        let row = |n: usize| Some(Pos::text(0, &[0], 2 * n, 0)..Pos::text(0, &[0], 2 * (n + 1), 0));
        let blank = |before, after| LineAt::Blank { before, after };
        assert_eq!(find(&document, 0, 3), blank(row(1), row(3)));
        assert_eq!(find(&document, 0, 5), blank(row(3), None));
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
        // The footnote of examples/S01-text.md:424.
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/S01-text.md");
        let source = std::fs::read_to_string(path).unwrap();
        let line = 424;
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

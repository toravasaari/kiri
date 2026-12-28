//! What `E` opens: the line of the place at the top of the view, in the file
//! that the status line names, as `:12` takes a line.

#[cfg(test)]
use crate::typeset::locate::Map;
#[cfg(test)]
use crate::typeset::model::{Block, Document};
#[cfg(test)]
use crate::typeset::position::{Pos, Within};
#[cfg(test)]
use crate::typeset::source_lines::line_of;

/// The line to open file `file` at, counted from 1, when the view's top line
/// is `top`: the line of the first text that the layout shows at or below it,
/// or of the nearest above when none is below, and line 1 at the start of the
/// document. A block with no text of its own is not text of the document's
/// lines, and nor is a label that a stacked CSV row repeats from its header,
/// below the first row. Only tests call it until `E` does.
#[cfg(test)]
pub(crate) fn line_for(map: &Map, top: usize, file: usize, document: &Document) -> usize {
    if top == 0 {
        return 1;
    }
    // A stacked CSV repeats its header above each row: the header that comes
    // before the first row of the body is the document's own, and counts.
    let text = |pos: &Pos| matches!(pos.within, Within::Text { .. });
    let body = |pos: &Pos| text(pos) && !is_header(document, pos);
    let body_from = map.text_near(0, body).and_then(|pos| map.line_of(pos));
    let keep = |pos: &Pos| {
        text(pos) && (!is_header(document, pos) || body_from.is_none_or(|from| top <= from))
    };
    match map.text_near(top, keep) {
        Some(pos) if pos.file == file => line_of(document, pos),
        _ => 1,
    }
}

/// Whether `pos` is a cell of the header of a CSV.
#[cfg(test)]
fn is_header(document: &Document, pos: &Pos) -> bool {
    match (document.blocks.first(), &pos.within) {
        (Some(Block::Table(table)), Within::Text { text, .. }) => table
            .source()
            .is_some_and(|rows| *text < rows.first_text(1)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{is_header, line_for};
    use crate::session::view::{Anchor, View};
    use crate::testing::props_config;
    use crate::typeset::caps::Capabilities;
    use crate::typeset::driver::{Content, Stream, content};
    use crate::typeset::inputs::Inputs;
    use crate::typeset::locate::Map;
    use crate::typeset::model::Document;
    use crate::typeset::parse::{csv, file};
    use crate::typeset::position::{Pos, Within};
    use crate::typeset::source_lines::line_of;
    use crate::typeset::source_rows::Separator;
    use crate::typeset::style::text;
    use proptest::prelude::*;

    /// The layout of `document` in `width` columns, with its map.
    fn laid(document: &Document, width: u16) -> (Stream, Map) {
        let inputs = Inputs::new(Capabilities::kitty(width));
        let stream = content(Content::Document(document), &inputs);
        let map = Map::new(&stream.lines, &stream.blocks);
        (stream, map)
    }

    /// The text of each laid line.
    fn texts(stream: &Stream) -> Vec<String> {
        stream.lines.iter().map(|line| text(&line.spans)).collect()
    }

    /// The words of `line` that are `w` and a number: each row of the test
    /// tables has one, and no other word of the text does.
    fn marks(line: &str) -> Vec<String> {
        (line.split(|c: char| !c.is_alphanumeric()))
            .filter(|word| {
                word.len() > 1
                    && word.starts_with('w')
                    && word[1..].chars().all(|c| c.is_ascii_digit())
            })
            .map(str::to_string)
            .collect()
    }

    /// The line the reader should be sent to, from the text of the layout alone:
    /// the first line from `top` on with a mark, or else the last above it,
    /// counted from 1 in `source`.
    fn expected(source: &str, shown: &[String], top: usize) -> usize {
        if top == 0 {
            return 1;
        }
        // The header above the first row is the document's own text: a top
        // line at or above it, with text in between, is the first line.
        let first_mark = shown.iter().position(|line| !marks(line).is_empty());
        let header_above = first_mark.is_some_and(|first| {
            top <= first && (top..first).any(|line| shown[line].chars().any(char::is_alphanumeric))
        });
        if header_above {
            return 1;
        }
        let below = (top..shown.len()).find_map(|line| marks(&shown[line]).into_iter().next());
        let mark = below.or_else(|| {
            (0..top.min(shown.len()))
                .rev()
                .find_map(|line| marks(&shown[line]).into_iter().next())
        });
        let Some(mark) = mark else {
            return 1;
        };
        let line = source.lines().position(|line| marks(line).contains(&mark));
        line.map_or(1, |line| line + 1)
    }

    /// Asserts that `line_for` gives `expected` for each top line of the layout.
    fn check_every_top(source: &str, document: &Document, width: u16) -> Vec<String> {
        let (stream, map) = laid(document, width);
        let shown = texts(&stream);
        let mut view = View::new(vec![1; shown.len()], 1);
        for top in 0..shown.len() {
            let got = line_for(&map, top, 0, document);
            let want = expected(source, &shown, top);
            assert_eq!(got, want, "top {top} of {shown:?}");
            // Where the view's anchor is a text, that text is the line's place.
            view.go_to(top);
            // A stacked row's label below the first row is no place of the
            // lines that E takes, so the anchor is compared only where it is.
            let header_ok = |pos: &Pos| {
                !is_header(document, pos)
                    || shown
                        .iter()
                        .position(|line| !marks(line).is_empty())
                        .is_some_and(|first| top <= first)
            };
            if let Anchor::At { pos, .. } = view.anchor(&map, true)
                && matches!(pos.within, Within::Text { .. })
                && header_ok(&pos)
            {
                assert_eq!(got, line_of(document, &pos), "top {top}, anchor {pos:?}");
            }
        }
        shown
    }

    #[test]
    fn a_blank_line_at_the_top_gives_the_line_of_the_text_below_it() {
        let source = "a\n\n\nb\n\n\n";
        let document = file(source, None);
        let (stream, map) = laid(&document, 40);
        assert_eq!(texts(&stream)[..4], ["a", "", "", "b"], "the layout");
        assert_eq!(line_for(&map, 1, 0, &document), 4);
        assert_eq!(line_for(&map, 2, 0, &document), 4);
        assert_eq!(line_for(&map, 0, 0, &document), 1, "the start");
    }

    #[test]
    fn every_top_line_of_a_text_file_gives_the_line_of_its_text() {
        let source = "w1 one\r\n\r\n\r\nw2 two\r\nw5 three\r\n\r\nw3 four\n\n";
        let document = file(source, None);
        check_every_top(source, &document, 40);
    }

    #[test]
    fn every_top_line_of_a_wide_and_a_narrow_csv_gives_its_row() {
        let rows: String = (0..30).map(|n| format!("w{n},note w{n}\n")).collect();
        let source = format!("id,name\n{rows}");
        let document = csv::parse(&source, Separator::Comma).expect("narrow");
        check_every_top(&source, &document, 60);
        let shown = check_every_top(&source, &document, 14);
        assert!(
            shown.iter().any(|line| line.starts_with("name:")),
            "the table is not stacked: {shown:?}"
        );
    }

    #[test]
    fn a_stacked_row_far_down_gives_its_own_line_not_the_header() {
        let rows: String = (0..600).map(|n| format!("w{n},note w{n}\n")).collect();
        let source = format!("id,name\n{rows}");
        let document = csv::parse(&source, Separator::Comma).expect("narrow");
        let (stream, map) = laid(&document, 14);
        let shown = texts(&stream);
        // Row 500 is laid as its labels on lines of their own, each above its value.
        let value = shown
            .iter()
            .position(|line| marks(line).contains(&"w500".to_string()))
            .expect("row 500 is laid");
        assert_eq!(shown[value - 1], "id:", "{shown:?}");
        let want = source
            .lines()
            .position(|line| line.starts_with("w500,"))
            .unwrap()
            + 1;
        assert_eq!(
            line_for(&map, value - 1, 0, &document),
            want,
            "the label of row 500"
        );
        assert_eq!(
            line_for(&map, value - 2, 0, &document),
            want,
            "the line above it"
        );
        assert_eq!(line_for(&map, value, 0, &document), want, "its value");
    }

    #[test]
    fn a_csv_with_a_byte_order_mark_and_leading_blank_lines_gives_its_row() {
        let source = "\u{feff}id,name\n\n\nw1,one\nw2,two\n";
        let document = csv::parse(source, Separator::Comma).expect("narrow");
        let (stream, map) = laid(&document, 40);
        let shown = texts(&stream);
        assert_eq!(line_for(&map, 0, 0, &document), 1, "the header");
        let top = shown.iter().position(|line| line.contains("w1")).unwrap();
        assert_eq!(line_for(&map, top - 1, 0, &document), 4, "{shown:?}");
        check_every_top(source, &document, 40);
    }

    proptest! {
        #![proptest_config(props_config())]

        /// The rule: for every top line of a text file with blank lines and
        /// line breaks of each kind, the line is the one of the text the
        /// layout shows first from there on.
        #[test]
        fn the_line_of_a_top_line_is_the_line_of_the_text_below_it(
            text in prop::collection::vec(any::<bool>(), 1..12),
            breaks in prop::collection::vec(prop::sample::select(vec!["\n", "\r\n"]), 12),
        ) {
            // Each line that has text has its own mark, `w` and its number.
            let mut source = String::new();
            for (index, &has_text) in text.iter().enumerate() {
                if has_text {
                    source.push_str(&format!("w{index} text"));
                }
                source.push_str(breaks[index]);
            }
            let document = file(&source, None);
            // Wide enough that no line wraps, which would split a mark.
            check_every_top(&source, &document, 60);
        }
    }
}

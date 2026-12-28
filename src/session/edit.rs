//! What `E` opens: the line of the place at the top of the view, in the file
//! that the status line names, as `:12` takes a line.

use std::ffi::OsStr;
use std::path::Path;

use crate::session::sources::FileKind;
use crate::session::step::Edit;
use crate::typeset::locate::Map;
use crate::typeset::model::{Block, Document};
use crate::typeset::position::{Pos, Within};
use crate::typeset::source_lines::line_of;

/// What the status line tells of a file that is not text.
const NOT_TEXT: &str = "nothing to edit: not a text file";
/// What the status line tells of a file that could not be opened.
const NOT_OPENED: &str = "nothing to edit: the file was not opened";

/// What `E` does at the view's top line `top`, in file `file` of `document`,
/// laid out as `map`: the work that gives the terminal to `editor` on the file
/// `path`, at the line of the top, or the message that the status line shows
/// when nothing can be opened. Standard input has no path, a PDF and an image
/// file are not text, and without an editor there is nothing to start.
pub(crate) fn request(
    editor: Option<&OsStr>,
    path: Option<&Path>,
    kind: FileKind,
    document: &Document,
    (map, top, file): (&Map, usize, usize),
) -> Result<Edit, &'static str> {
    match kind {
        FileKind::NotOpened => return Err(NOT_OPENED),
        FileKind::Pdf | FileKind::NotRegular => return Err(NOT_TEXT),
        FileKind::Regular => {}
    }
    let Some(path) = path else {
        return Err("nothing to edit: the document came from standard input");
    };
    if document.is_pages() || document.is_image_file() {
        return Err(NOT_TEXT);
    }
    let Some(editor) = editor else {
        return Err("set EDITOR to open an editor");
    };
    Ok(Edit {
        editor: editor.to_os_string(),
        file: path.to_path_buf(),
        line: line_for(map, top, file, document),
    })
}

/// The line to open file `file` at, counted from 1, when the view's top line
/// is `top`: the line of the first text that the layout shows at or below it,
/// or of the nearest above when none is below, and line 1 at the start of the
/// document. A block with no text of its own is not text of the document's
/// lines, and nor is a label that a stacked CSV row repeats from its header,
/// below the first row.
pub(crate) fn line_for(map: &Map, top: usize, file: usize, document: &Document) -> usize {
    if top == 0 {
        return 1;
    }
    // A stacked CSV repeats its header above each row: the header that comes
    // before the first row of the body is the document's own, and counts.
    let text = |pos: &Pos| matches!(pos.within, Within::Text { .. });
    // `is_header` reads `document`, so it is asked about its own file only.
    let header = |pos: &Pos| pos.file == file && is_header(document, pos);
    let body = |pos: &Pos| text(pos) && pos.file == file && !header(pos);
    let body_from = map.text_near(0, body).and_then(|pos| map.line_of(pos));
    let keep = |pos: &Pos| text(pos) && (!header(pos) || body_from.is_none_or(|from| top <= from));
    match map.text_near(top, keep) {
        Some(pos) if pos.file == file => line_of(document, pos),
        _ => 1,
    }
}

/// Whether `pos` is a cell of the header of a CSV.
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
    use std::ffi::OsStr;
    use std::path::Path;

    use super::{is_header, line_for, request};
    use crate::session::sources::FileKind;
    use crate::session::step::Edit;
    use crate::session::view::{Anchor, View};
    use crate::testing::props_config;
    use crate::typeset::caps::Capabilities;
    use crate::typeset::driver::{Content, Stream, content};
    use crate::typeset::inputs::Inputs;
    use crate::typeset::locate::Map;
    use crate::typeset::model::{Block, Document, File, PdfPage};
    use crate::typeset::parse::{csv, file, parse};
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

    /// The layout of several `files` in `width` columns, with its map.
    fn laid_files(files: &[File], width: u16) -> (Stream, Map) {
        let inputs = Inputs::new(Capabilities::kitty(width));
        let stream = content(Content::Files(files), &inputs);
        let map = Map::new(&stream.lines, &stream.blocks);
        (stream, map)
    }

    /// The index of the first laid line of `stream` with `word` in it.
    fn at(stream: &Stream, word: &str) -> usize {
        texts(stream)
            .iter()
            .position(|line| line.contains(word))
            .expect("the word is laid")
    }

    #[test]
    fn e_gives_the_editor_the_file_and_the_line_of_the_top() {
        let source = "w1 one\n\nw2 two\n\nw3 three\n";
        let document = parse(source);
        let (stream, map) = laid(&document, 40);
        let top = at(&stream, "w3");
        let want = Edit {
            editor: "vi".into(),
            file: "notes.md".into(),
            line: 5,
        };
        let got = request(
            Some(OsStr::new("vi")),
            Some(Path::new("notes.md")),
            FileKind::Regular,
            &document,
            (&map, top, 0),
        );
        assert_eq!(got, Ok(want));
    }

    #[test]
    fn e_gives_the_line_of_the_file_whose_top_is_shown_when_several_are() {
        let files = [
            File::new("a.md".to_owned(), parse("a1\n\na2\n")),
            File::new("b.md".to_owned(), parse("b1\n\nb2\n\nb3\n")),
        ];
        let (stream, map) = laid_files(&files, 40);
        let top = at(&stream, "b3");
        let got = request(
            Some(OsStr::new("code --wait")),
            Some(Path::new("b.md")),
            FileKind::Regular,
            &files[1].document,
            (&map, top, 1),
        );
        let want = Edit {
            editor: "code --wait".into(),
            file: "b.md".into(),
            line: 5,
        };
        assert_eq!(got, Ok(want));
    }

    #[test]
    fn a_csv_header_after_another_file_is_line_one() {
        // The other file has a table with more cells than the header.
        let source = "id,name\nw1,one\n";
        let files = [
            File::new("a.md".to_owned(), parse("|x|y|\n|-|-|\n|1|2|\n")),
            File::new(
                "b.csv".to_owned(),
                csv::parse(source, Separator::Comma).expect("narrow"),
            ),
        ];
        let (stream, map) = laid_files(&files, 40);
        let top = at(&stream, "name");
        assert_eq!(line_for(&map, top, 1, &files[1].document), 1);
    }

    #[test]
    fn e_gives_the_first_line_at_the_start_of_the_document() {
        let document = parse("a\n\nb\n");
        let (_, map) = laid(&document, 40);
        let got = request(
            Some(OsStr::new("vi")),
            Some(Path::new("notes.md")),
            FileKind::Regular,
            &document,
            (&map, 0, 0),
        );
        assert_eq!(got.map(|edit| edit.line), Ok(1));
    }

    #[test]
    fn e_says_what_cannot_be_opened_and_gives_no_work_for_it() {
        let document = parse("a\n");
        let (_, map) = laid(&document, 40);
        let at_top = (&map, 0, 0);
        let vi = Some(OsStr::new("vi"));
        let stdin = request(vi, None, FileKind::Regular, &document, at_top);
        assert_eq!(
            stdin,
            Err("nothing to edit: the document came from standard input")
        );
        let pdf = Document::new(vec![Block::PdfPage(PdfPage::new(1, 595.0, 842.0))]);
        let image = Document::new(vec![Block::ImageFile("a.png".to_owned())]);
        for document in [&pdf, &image] {
            let (_, map) = laid(document, 40);
            let got = request(
                vi,
                Some(Path::new("a.png")),
                FileKind::Regular,
                document,
                (&map, 0, 0),
            );
            assert_eq!(got, Err("nothing to edit: not a text file"));
        }
        let unset = request(
            None,
            Some(Path::new("notes.md")),
            FileKind::Regular,
            &document,
            at_top,
        );
        assert_eq!(unset, Err("set EDITOR to open an editor"));
    }

    #[test]
    fn a_pdf_is_not_text_by_its_source_whatever_its_document_holds() {
        // The document of a PDF that is still opening, or that failed, holds
        // a note or an error, and one that is shown holds its pages: the
        // source decides.
        let document = parse("a\n");
        let (_, map) = laid(&document, 40);
        let got = request(
            Some(OsStr::new("vi")),
            Some(Path::new("a.pdf")),
            FileKind::Pdf,
            &document,
            (&map, 0, 0),
        );
        assert_eq!(got, Err("nothing to edit: not a text file"));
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

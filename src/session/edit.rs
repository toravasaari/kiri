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
use crate::typeset::source_rows::SourceRows;

/// What the status line shows for a file that is not text.
const NOT_TEXT: &str = "nothing to edit: not a text file";
/// What the status line shows for a file that could not be opened.
const NOT_OPENED: &str = "nothing to edit: the file was not opened";

/// What `E` does at `top`, the first line of the view that can be seen, in file
/// `file` of `document`, laid out as `map`: the work that gives the terminal to `editor` on the file
/// `path`, at the line of the top, or the message that the status line shows
/// when nothing can be opened. What can be opened is as [`FileKind`] says,
/// whatever `document` holds, and without an editor there is nothing to
/// start.
pub(crate) fn request(
    editor: Option<&OsStr>,
    path: Option<&Path>,
    kind: FileKind,
    document: &Document,
    (map, top, file): (&Map, usize, usize),
) -> Result<Edit, &'static str> {
    match kind {
        FileKind::NotOpened => return Err(NOT_OPENED),
        FileKind::Pdf | FileKind::Image | FileKind::NotRegular => return Err(NOT_TEXT),
        FileKind::Regular => {}
    }
    let Some(path) = path else {
        return Err("nothing to edit: the document came from standard input");
    };
    let Some(editor) = editor else {
        return Err("set EDITOR to open an editor");
    };
    Ok(Edit {
        editor: editor.to_os_string(),
        file: path.to_path_buf(),
        line: line_for(map, top, file, document),
    })
}

/// The line to open file `file` at, counted from 1, when the first line of
/// the view that can be seen is `top`: the line of the first text of the file
/// read at or below it, as [`Map::text_near`] has it, or of the nearest above
/// when none of the file is below. A block with no text of its own is not text
/// of the document's lines, and nor is a label that a stacked CSV row repeats
/// from its header, below the first row. Line 1 is given at the start of the
/// document, and for a file without text.
///
/// In a Markdown document the line never decreases as `top` moves down, but
/// for footnotes: their definitions are shown at the end of the document,
/// wherever they were written.
pub(crate) fn line_for(map: &Map, top: usize, file: usize, document: &Document) -> usize {
    if top == 0 && file == 0 {
        return 1;
    }
    // Only text of this file: `document` is its own, and the line between two
    // files is the first one's, with text of the next one below it.
    let text = |pos: &Pos| pos.file == file && matches!(pos.within, Within::Text { .. });
    // A stacked CSV repeats its header above each row: the header that comes
    // before the first row of the body is the document's own, and counts.
    let rows = csv_rows(document);
    let header = |pos: &Pos| rows.is_some_and(|rows| is_header(rows, pos));
    // Looked for from row 0, so only in a CSV, whose header it is for.
    let body_from = rows
        .and_then(|_| map.text_near(0, |pos| text(pos) && !header(pos)))
        .and_then(|pos| map.line_of(&pos));
    let keep = |pos: &Pos| text(pos) && (!header(pos) || body_from.is_none_or(|from| top <= from));
    (map.text_near(top, keep)).map_or(1, |pos| line_of(document, &pos))
}

/// The rows of `document` when it is a CSV shown as a table.
fn csv_rows(document: &Document) -> Option<&SourceRows> {
    match document.blocks.first() {
        Some(Block::Table(table)) => table.source(),
        _ => None,
    }
}

/// Whether `pos`, a place in the CSV of `rows`, is a cell of its header.
fn is_header(rows: &SourceRows, pos: &Pos) -> bool {
    matches!(&pos.within, Within::Text { text, .. } if *text < rows.first_text(1))
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::path::Path;

    use super::{csv_rows, is_header, line_for, request};
    use crate::session::sources::FileKind;
    use crate::session::step::Edit;
    use crate::session::view::{Anchor, View};
    use crate::testing::props_config;
    use crate::typeset::caps::Capabilities;
    use crate::typeset::driver::{Content, Stream, content};
    use crate::typeset::images::Source;
    use crate::typeset::inputs::Inputs;
    use crate::typeset::locate::Map;
    use crate::typeset::model::{Block, Document, File, PdfPage};
    use crate::typeset::parse::{csv, file, parse};
    use crate::typeset::position::{Pos, Within};
    use crate::typeset::reading::engine::{Reading, pages};
    use crate::typeset::source_lines::line_of;
    use crate::typeset::source_rows::Separator;
    use crate::typeset::style::text;
    use image::RgbaImage;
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
                !csv_rows(document).is_some_and(|rows| is_header(rows, pos))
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
    fn the_kind_of_the_source_decides_whatever_its_document_holds() {
        // The document of a PDF that is still opening, or that failed, holds
        // a note or an error. A diagram file that was drawn is text, shown
        // as a picture.
        let text = parse("a\n");
        let drawn = Document::new(vec![Block::ImageFile("flow.mmd".to_owned())]);
        let pages = Document::new(vec![Block::PdfPage(PdfPage::new(1, 595.0, 842.0))]);
        let asked = |kind, document: &Document| {
            let (_, map) = laid(document, 40);
            let vi = Some(OsStr::new("vi"));
            let path = Some(Path::new("a"));
            request(vi, path, kind, document, (&map, 0, 0)).map(|edit| edit.line)
        };
        let not_text = Err("nothing to edit: not a text file");
        for document in [&text, &drawn, &pages] {
            for kind in [FileKind::Pdf, FileKind::Image, FileKind::NotRegular] {
                assert_eq!(asked(kind, document), not_text, "{kind:?}");
            }
        }
        assert_eq!(asked(FileKind::Regular, &drawn), Ok(1));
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

    /// Inputs for reading mode in `width` columns of `cell` pixels, with one
    /// picture, `a.png`, loaded.
    fn reading_inputs(width: u16, cell: (u16, u16)) -> Inputs {
        let caps = Capabilities {
            cell_pixels: Some(cell),
            ..Capabilities::kitty(width)
        };
        let mut inputs = Inputs {
            reading: Some(Reading::fixture()),
            ..Inputs::new(caps)
        };
        let picture = RgbaImage::from_pixel(120, 90, image::Rgba([200, 0, 0, 255]));
        inputs
            .images
            .insert("a.png", Ok(Source::Raster(picture.into())));
        inputs
    }

    /// For each top row of `stream` with text at or below it, the line of the
    /// first such text, from the pixels of the pages alone: a line of text is
    /// below a top row when the row's top edge is not under its middle.
    fn first_read(stream: &Stream, document: &Document) -> Vec<Option<usize>> {
        let mut lines = Vec::new();
        for page in pages(&stream.lines) {
            let height = page.parts.cell_height();
            for seen in page.parts.seen() {
                let block = stream.blocks.get(seen.block);
                let at =
                    |offset: usize| Pos::text(0, block.path(), seen.origin.text as usize, offset);
                // A picture is read on every row it touches.
                let Some(item) = seen.item.filter(|_| !seen.origin.picture) else {
                    if let Some(rows) = &seen.rows {
                        let pos = at(seen.origin.doc.start as usize);
                        let start = page.lines.start;
                        lines.push((start + rows.start, start + rows.end - 1, pos));
                    }
                    continue;
                };
                for (bytes, pixels) in page.parts.line_pixels(item) {
                    let shown = &seen.origin.shown;
                    let from = bytes.start.max(shown.start as usize);
                    if from >= bytes.end.min(shown.end as usize) {
                        continue;
                    }
                    let offset = seen.origin.at(from as u32).expect("shown") as usize;
                    let pos = at(offset);
                    let first = page.lines.start + (pixels.start / height).floor() as usize;
                    let middle = (pixels.start + pixels.end) / 2.0;
                    let last = page.lines.start + (middle / height).floor() as usize;
                    lines.push((first, last, pos));
                }
            }
        }
        (0..stream.lines.len())
            .map(|top| {
                (lines.iter())
                    .filter(|(_, last, _)| *last >= top)
                    .min_by_key(|(first, _, pos)| ((*first).max(top), pos.clone()))
                    .map(|(_, _, pos)| line_of(document, pos))
            })
            .collect()
    }

    /// Markdown of one block of each kind, `picks` in order.
    fn markdown(picks: &[usize]) -> String {
        let mut source = String::new();
        for (index, pick) in picks.iter().enumerate() {
            let n = index;
            let block = match pick {
                0 => format!("Photo {n} of 8."),
                1 => format!("### Heading {n} of the document"),
                2 => format!("{}end {n}.", "A long paragraph of words. ".repeat(12)),
                3 => format!("- one {n}\n- two {n}\n- three {n}"),
                4 => format!("```\nlet a{n} = 1;\n\nlet b = 2;\nlet c = 3;\n```"),
                5 => format!("| a | b |\n|---|---|\n| {n} | two |\n| three | four |"),
                6 => "![a picture](a.png)".to_owned(),
                7 => "---".to_owned(),
                8 => format!("> quoted {n}\n>\n> more"),
                10 => format!("<p>html {n}</p>\n<p>more html</p>"),
                11 => format!("<details open>\n<summary>Sum {n}</summary>\n\ninside\n\n</details>"),
                _ => format!("# Title {n}"),
            };
            source.push_str(&block);
            source.push_str("\n\n");
        }
        source
    }

    /// Asserts the rule of reading mode for every top row of `source`: the
    /// line is the one of the first text read at or below the top, and it
    /// never decreases as the top moves down.
    fn check_every_read_top(source: &str, width: u16, cell: (u16, u16)) {
        let document = parse(source);
        let inputs = reading_inputs(width, cell);
        let stream = content(Content::Document(&document), &inputs);
        let map = Map::new(&stream.lines, &stream.blocks);
        let mut above = 1;
        for (top, want) in first_read(&stream, &document).into_iter().enumerate() {
            let got = line_for(&map, top, 0, &document);
            if let Some(want) = want.filter(|_| top > 0) {
                assert_eq!(
                    got, want,
                    "top {top}, width {width}, cell {cell:?}: {source}"
                );
            }
            assert!(
                got >= above,
                "top {top}: {got} after {above}, width {width}, cell {cell:?}: {source}"
            );
            above = got;
        }
    }

    #[test]
    fn a_row_with_only_the_foot_of_the_paragraph_above_gives_the_heading() {
        // Lines 1, 3, ... 11 are paragraphs, and line 13 is the heading.
        let source = markdown(&[0, 0, 0, 0, 0, 0, 1, 2]);
        let document = parse(&source);
        let inputs = reading_inputs(128, (10, 20));
        let stream = content(Content::Document(&document), &inputs);
        let map = Map::new(&stream.lines, &stream.blocks);
        let row = map.line_of(&Pos::text(0, &[6], 0, 0)).expect("laid");
        // The row above the heading's first has only the foot of the last
        // paragraph's line, which is mostly above the screen.
        let foot = map.first_on(row - 1).expect("the paragraph's row");
        assert_eq!(line_of(&document, foot), 11, "the layout");
        assert_eq!(line_for(&map, row - 1, 0, &document), 13);
        check_every_read_top(&source, 128, (10, 20));
    }

    proptest! {
        #![proptest_config(props_config())]

        /// The rule over layouts of reading mode, wide and narrow.
        #[test]
        fn the_line_of_a_top_row_of_reading_mode_is_of_the_text_read_below_it(
            front in any::<bool>(),
            picks in prop::collection::vec(0..12_usize, 1..10),
            width in prop::sample::select(vec![24_u16, 40, 80, 128]),
            cell in prop::sample::select(vec![(10_u16, 20_u16), (8, 16), (9, 18), (7, 15)]),
        ) {
            let matter = if front { "---\ntitle: T\n---\n\n" } else { "" };
            let source = format!("{matter}{}", markdown(&picks));
            check_every_read_top(&source, width, cell);
            // The rule holds in the text layout too.
            let document = parse(&source);
            let (stream, map) = laid(&document, width);
            let lines: Vec<usize> = (0..stream.lines.len())
                .map(|top| line_for(&map, top, 0, &document))
                .collect();
            prop_assert!(lines.is_sorted(), "{lines:?} {source}");
        }
    }
}

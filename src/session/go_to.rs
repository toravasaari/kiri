//! Going to a number typed after a colon: page 12 of a PDF, or line 12 of a
//! file.
//!
//! `:12` and Enter goes there. The file of a page or a line is the one the
//! status line names: a PDF has its pages, any other file its lines. A PDF
//! that is still opening has neither, which the status line shows.

use std::ops::Range;
use std::time::Instant;

use crate::session::areas::Role;
use crate::session::edition::{document_of, documents};
use crate::session::frame::Layout;
use crate::session::pages::PageAt;
use crate::session::reveal::{Seen, Show, bring};
use crate::session::state::{State, Told};
use crate::session::step::Effect;
use crate::typeset::locate::Hidden;
use crate::typeset::position::Pos;
use crate::typeset::source_lines::{self, LineAt};

/// Where in the layout the view goes for a line.
#[derive(Debug, PartialEq, Eq)]
enum Target {
    /// The lines that show this range.
    Range(Range<Pos>),
    /// The start of the file.
    Start,
    /// The layout's line that a block without texts starts on.
    Line(usize),
    /// No line shows it.
    Hidden,
}

/// Where the view goes for `found`, a line of a file with lines, in the lines
/// that `seen` tells of.
fn target(found: LineAt, seen: Seen) -> Target {
    match found {
        LineAt::Start => Target::Start,
        // The text of one line or row: a block that shows other rows of it
        // does not show this one.
        LineAt::Text(range) => match seen.shows(&range) {
            true => Target::Range(range),
            false => Target::Hidden,
        },
        LineAt::Block(range) => {
            let start = || seen.map.block_line(range.start.file, &range.start.path);
            match seen.shown(&range) {
                Ok((_, lines)) if !lines.is_empty() => Target::Range(range),
                Err(Hidden::NotLaidOut) => Target::Range(range),
                // A block without texts, such as a rule, has its lines too. In
                // a quote or a list of reading mode it has none of its own:
                // the view goes to what comes after it.
                Ok((_, lines)) => Target::Line(start().unwrap_or(lines.start)),
                Err(_) => Target::Hidden,
            }
        }
        LineAt::Past(_) | LineAt::Nowhere => Target::Hidden,
    }
}

impl State {
    /// Answers `:12` and Enter: the top of page 12 of a PDF, and line 12 of
    /// any other file. A number past the end, or of a line that no line of the
    /// screen's layout shows, leaves the view where it is, and the status line
    /// says so. A PDF that has not opened yet has no pages to go to.
    pub(crate) fn go_to_number(
        &mut self,
        number: usize,
        layout: &mut Layout,
        now: Instant,
    ) -> Vec<Effect> {
        let file = self
            .document()
            .file_or_first(&layout.status.files, layout.view.top());
        let document = document_of(layout.shown.content, file);
        if document.is_some_and(|document| document.opening) {
            self.told = Some(Told::fading("the PDF is still opening".to_owned(), now));
            return Vec::new();
        }
        // Only pages that are drawn are numbered.
        let pdf = document.filter(|document| layout.shown.pages.is_some() && document.is_pages());
        let Some(document) = pdf else {
            return self.go_to_line(number, layout, now);
        };
        let last = document.blocks.len();
        if number > last {
            self.told = Some(Told::fading(
                format!("no page {number}, the last is {last}"),
                now,
            ));
            return Vec::new();
        }
        let restore = self.leave_bar_for_jump(layout);
        let at = PageAt {
            file,
            page: number - 1,
        };
        let jump = self.jump_to_page(at, layout);
        self.jumped(jump, restore)
    }

    /// From the contents bar, as Enter there: the focus goes to the
    /// document, and the jump starts from the place the focus came with.
    fn leave_bar_for_jump(&mut self, layout: &mut Layout) -> Vec<Effect> {
        match self.key_area {
            Role::Contents => self.leave_contents(layout),
            _ => Vec::new(),
        }
    }

    /// Goes to line `number` of the file that the status line names. The place
    /// the reader left goes to the history, as a link's does.
    fn go_to_line(&mut self, number: usize, layout: &mut Layout, now: Instant) -> Vec<Effect> {
        let file = self
            .document()
            .file_or_first(&layout.status.files, layout.view.top());
        let found = source_lines::find(documents(layout.shown.content)[file], file, number);
        let not_shown = format!("line {number} is not shown");
        let wrong = match found {
            LineAt::Past(last) => Some(format!("no line {number}, the last is {last}")),
            LineAt::Nowhere => Some("no lines to go to".to_owned()),
            _ => None,
        };
        if let Some(wrong) = wrong {
            self.told = Some(Told::fading(wrong, now));
            return Vec::new();
        }
        let target = target(found, layout.seen());
        if target == Target::Hidden {
            self.told = Some(Told::fading(not_shown, now));
            return Vec::new();
        }
        let restore = self.leave_bar_for_jump(layout);
        let from = self
            .document()
            .file_or_first(&layout.status.files, layout.view.top());
        let back = self.here(from, layout);
        let went = match target {
            Target::Range(range) => self.move_to_range(file, &range, layout).is_ok(),
            Target::Start => self.move_to((file, None), layout).is_ok(),
            Target::Line(line) => {
                bring(layout.view, Show::Top, line..line + 1, layout.lines.len());
                self.arrived(file, layout);
                true
            }
            Target::Hidden => false,
        };
        if !went {
            self.told = Some(Told::fading(not_shown, now));
            return self.jumped(Vec::new(), restore);
        }
        // A jump ends the reader's own scroll of the bar.
        self.document_mut().bar.clear_free_scroll();
        if let Some(back) = back {
            self.history.push(back);
        }
        self.jumped(Vec::new(), restore)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::testing::props_config;
    use crate::typeset::caps::Capabilities;
    use crate::typeset::driver::{Content, content};
    use crate::typeset::inputs::Inputs;
    use crate::typeset::locate::Map;
    use crate::typeset::model::{Block, Document};
    use crate::typeset::parse::{csv, file, parse};
    use crate::typeset::reading::engine::Reading;
    use crate::typeset::source_rows::Separator;

    /// The layout's line that the view goes to the top of for line `line` of
    /// the CSV `source`.
    fn top_for(source: &str, line: usize, reading: Option<Reading>) -> usize {
        let document = csv::parse(source, Separator::Comma).expect("narrow");
        let inputs = Inputs {
            reading,
            ..Inputs::new(Capabilities::kitty_with_cells(80))
        };
        let stream = content(Content::Document(&document), &inputs);
        let map = Map::new(&stream.lines, &stream.blocks);
        let seen = Seen {
            map: &map,
            lines: &stream.lines,
        };
        match target(source_lines::find(&document, 0, line), seen) {
            Target::Range(range) => seen.shown(&range).expect("shown").1.start,
            Target::Line(line) => line,
            other => panic!("{source:?}:{line}: {other:?}"),
        }
    }

    #[test]
    fn every_data_line_of_a_csv_goes_to_the_row_that_holds_it() {
        // Each row as written, with `-` for a row of empty cells, which in the
        // table to compare with is a row of `x`, of the same height.
        let long = "word ".repeat(40);
        let wrapped = format!("\"{long}\",1");
        let tables: [&[&str]; 5] = [
            &["h,i", "-", "-", "-", "a,b", "c,d"],
            &["h,i", "a,b", "-", "-", "c,d", "-", "e,f"],
            &["h,i", "a,b", "c,d", "-", "-", "-"],
            &["-", "a,b", "-", "c,d"],
            &["h,i", "\"a\nb\",c", "-", "", "-", &wrapped, "-", "", "d,e"],
        ];
        for rows in tables {
            let written = |empty: &str| -> String {
                rows.iter()
                    .map(|row| format!("{}\n", if *row == "-" { empty } else { row }))
                    .collect()
            };
            let (bare, filled) = (written(","), written("x,x"));
            for reading in [None, Some(Reading::fixture())] {
                for line in 1..=bare.lines().count() {
                    assert_eq!(
                        top_for(&bare, line, reading.clone()),
                        top_for(&filled, line, reading.clone()),
                        "{bare:?}:{line}, reading {}",
                        reading.is_some()
                    );
                }
            }
        }
    }

    #[test]
    fn a_row_of_empty_cells_of_a_stacked_table_is_gone_to_at_its_first_line() {
        // In 12 columns each row is its values under their headers, after a
        // rule, and a row of empty cells is its headers alone.
        let source = "first_header,second_header\na,b\n,\n,\nc,d\n";
        let document = csv::parse(source, Separator::Comma).expect("narrow");
        let stream = content(
            Content::Document(&document),
            &Inputs::new(Capabilities::kitty(12)),
        );
        let map = Map::new(&stream.lines, &stream.blocks);
        let seen = Seen {
            map: &map,
            lines: &stream.lines,
        };
        let text = |line: usize| -> String {
            (stream.lines[line].spans.iter())
                .map(|span| span.text.as_str())
                .collect()
        };
        let tops: Vec<usize> = (3..=4)
            .map(
                |line| match target(source_lines::find(&document, 0, line), seen) {
                    Target::Range(range) => seen.shown(&range).expect("shown").1.start,
                    other => panic!("{line}: {other:?}"),
                },
            )
            .collect();
        assert!(tops[0] < tops[1], "{tops:?}");
        for top in tops {
            assert!(text(top).starts_with("first"), "{:?}", text(top));
            assert!(text(top - 1).starts_with('─'), "{:?}", text(top - 1));
        }
    }

    #[test]
    #[ignore = "slow"]
    fn every_line_of_every_fixture_is_gone_to_in_both_modes() {
        for path in crate::testing::documents() {
            let document = parse(&std::fs::read_to_string(&path).unwrap());
            for reading in [None, Some(Reading::fixture())] {
                let inputs = Inputs {
                    reading,
                    ..Inputs::new(Capabilities::kitty_with_cells(80))
                };
                let stream = content(Content::Document(&document), &inputs);
                let map = Map::new(&stream.lines, &stream.blocks);
                let seen = Seen {
                    map: &map,
                    lines: &stream.lines,
                };
                for line in 1..=document.places.lines() {
                    let found = source_lines::find(&document, 0, line);
                    if found == LineAt::Nowhere {
                        continue;
                    }
                    let hidden = target(found, seen) == Target::Hidden;
                    assert!(!hidden, "{}:{line}", path.display());
                }
            }
        }
    }

    /// Sources of a whole file, made of what a line may be: nothing, blanks,
    /// line breaks, control characters and characters of no width, and in a
    /// CSV its quotes and separators. A `\r` alone is not promised.
    fn source() -> impl Strategy<Value = String> {
        let pieces = prop_oneof![
            3 => Just("a"),
            4 => Just("\n"),
            1 => Just("\r\n"),
            2 => Just(" "),
            2 => Just("\t"),
            1 => Just("\u{c}"),
            1 => Just("\u{1}"),
            1 => Just("\u{85}"),
            2 => Just("\u{200b}"),
            1 => Just("\u{ad}"),
            2 => Just("\u{202e}"),
            2 => Just("\u{e0041}"),
            3 => Just(","),
            2 => Just("\""),
        ];
        proptest::collection::vec(pieces, 1..24).prop_map(|pieces| pieces.concat())
    }

    /// Whether `document` is a CSV whose header gives no labels.
    fn unlabelled(document: &Document) -> bool {
        let Some(Block::Table(table)) = document.blocks.first() else {
            return false;
        };
        let Some(rows) = table.source() else {
            return false;
        };
        let mut empty = true;
        rows.texts(0..1, |_, _, text| {
            empty &= source_lines::draws_nothing(text)
        });
        empty
    }

    /// The first line of `document` that is not gone to, in `width` columns.
    fn not_gone_to(document: &Document, width: u16, reading: Option<Reading>) -> Option<usize> {
        let inputs = Inputs {
            reading,
            ..Inputs::new(Capabilities::kitty_with_cells(width))
        };
        let stream = content(Content::Document(document), &inputs);
        let map = Map::new(&stream.lines, &stream.blocks);
        let seen = Seen {
            map: &map,
            lines: &stream.lines,
        };
        (1..=document.places.lines()).find(|&line| {
            let found = source_lines::find(document, 0, line);
            found != LineAt::Nowhere && target(found, seen) == Target::Hidden
        })
    }

    /// Checks every line of `source` as a text file, a highlighted one and a
    /// CSV, in both modes, wide and narrow.
    fn every_line_is_gone_to(source: &str) -> Result<(), String> {
        let csv = csv::parse(source, Separator::Comma).ok();
        let documents = [
            ("text", Some(file(source, None))),
            ("highlighted", Some(file(source, Some("rs")))),
            ("csv", csv),
        ];
        for (name, document) in documents {
            let Some(document) = document else { continue };
            for width in [80, 5] {
                for reading in [None, Some(Reading::fixture())] {
                    let mode = if reading.is_some() { "reading" } else { "text" };
                    // A table too narrow for columns draws its header only as
                    // the labels of its rows: with no labels, the header and blank
                    // rows may be on no line.
                    if width == 5 && unlabelled(&document) {
                        continue;
                    }
                    let found = not_gone_to(&document, width, reading);
                    if let Some(line) = found {
                        return Err(format!(
                            "{name} {source:?}:{line}, {mode} mode, {width} columns"
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn a_line_that_holds_only_blanks_is_gone_to() {
        let sources = [
            // Rows of blank cells, and a blank header.
            "h,i\na,b\n , \nc,d\n",
            "h,i\na,b\n\t,\nc,d\n",
            "h,i\na,b\n, \nc,d\n",
            "h,i\n\"\n\",\n",
            " , \na,b\n",
            " ",
            // A form feed, a control character and characters of no width.
            "a\n\u{c}\nb",
            "a\n\u{1}\nb",
            "\u{c}",
            "a\u{c}a\t",
            "h,i\n\u{200b},\nc,d\n",
            "a\n,\u{200b}",
            "\u{200b}\n",
            // Characters of no width that are drawn as a mark.
            "h,i\na,b\n,\u{e0041}\nc,d\n",
            "h,i\na,b\n\u{e0041},\u{202e}\nc,d\n",
        ];
        for source in sources {
            if let Err(error) = every_line_is_gone_to(source) {
                panic!("{error}");
            }
        }
    }

    proptest! {
        #![proptest_config(props_config())]

        /// The rule: every line of a whole file is gone to, unless its row is
        /// left out by the capped view.
        #[test]
        #[ignore = "slow"]
        fn every_line_of_a_whole_file_is_gone_to(source in source()) {
            if let Err(error) = every_line_is_gone_to(&source) {
                prop_assert!(false, "{}", error);
            }
        }
    }
}

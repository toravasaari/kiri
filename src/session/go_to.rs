//! Going to a number typed after a colon: page 12 of a PDF, or line 12 of a
//! file.
//!
//! `:12` and Enter goes there. The file of a line is the one the status line
//! names.

use std::ops::Range;
use std::time::Instant;

use crate::session::areas::Role;
use crate::session::frame::Layout;
use crate::session::reveal::{Seen, Show, bring};
use crate::session::state::{State, Told};
use crate::session::step::Effect;
use crate::typeset::driver::Content;
use crate::typeset::locate::Hidden;
use crate::typeset::model::{Block, Document};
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
    /// says so.
    pub(crate) fn go_to_number(
        &mut self,
        number: usize,
        layout: &mut Layout,
        now: Instant,
    ) -> Vec<Effect> {
        let pdf = match layout.shown.content {
            Content::Document(document) => match document.blocks.first() {
                Some(Block::PdfPage(_)) if layout.shown.pages.is_some() => Some(document),
                _ => None,
            },
            _ => None,
        };
        let Some(document) = pdf else {
            self.go_to_line(number, layout, now);
            return Vec::new();
        };
        let last = document.blocks.len();
        if number > last {
            self.told = Some(Told::fading(
                format!("no page {number}, the last is {last}"),
                now,
            ));
            return Vec::new();
        }
        self.jump_to_page(number - 1, layout)
    }

    /// Goes to line `number` of the file that the status line names. The place
    /// the reader left goes to the history, as a link's does.
    fn go_to_line(&mut self, number: usize, layout: &mut Layout, now: Instant) {
        let file = self
            .document()
            .file(&layout.status.files, layout.view.top())
            .unwrap_or(0);
        let found = source_lines::find(document_of(layout.shown.content, file), file, number);
        let not_shown = format!("line {number} is not shown");
        let wrong = match found {
            LineAt::Past(last) => Some(format!("no line {number}, the last is {last}")),
            LineAt::Nowhere => Some("no lines to go to".to_owned()),
            _ => None,
        };
        if let Some(wrong) = wrong {
            self.told = Some(Told::fading(wrong, now));
            return;
        }
        let seen = Seen {
            map: layout.map,
            lines: layout.lines,
        };
        let target = target(found, seen);
        if target == Target::Hidden {
            self.told = Some(Told::fading(not_shown, now));
            return;
        }
        // From the contents bar, as Enter there: the focus goes to the
        // document, and the jump starts from the place the focus came with.
        if self.key_area == Role::Contents {
            self.key_area = Role::Document;
            self.restore_place(layout);
        }
        let from = self
            .document()
            .file(&layout.status.files, layout.view.top())
            .unwrap_or(0);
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
            return;
        }
        // A jump ends the reader's own scroll of the bar.
        self.document_mut().bar.clear_free_scroll();
        if let Some(back) = back {
            self.history.push(back);
        }
    }
}

/// The document of file `file` of `content`.
fn document_of(content: Content<'_>, file: usize) -> &Document {
    match content {
        Content::Document(document) => document,
        Content::Files(files) => &files[file].document,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typeset::caps::Capabilities;
    use crate::typeset::driver::content;
    use crate::typeset::inputs::Inputs;
    use crate::typeset::locate::Map;
    use crate::typeset::parse::{csv, parse};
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
}

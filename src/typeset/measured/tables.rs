//! Tests of long tables in the pager's cell layout: a table of more rows
//! than a stretch is laid out in stretches of rows, the stretches between the
//! first and the last only measured, and its widths come from its first
//! stretch and what was measured over all its rows.

use crate::typeset::caps::{Capabilities, Depth};
use crate::typeset::driver::{self, Content};
use crate::typeset::inputs::{Inputs, TableRows};
use crate::typeset::laid::Laid;
use crate::typeset::model::{Alignment, Block, Document, Inline, Table, TableCell};
use crate::typeset::parse::csv::{self, Separator};
use crate::typeset::parse::parse;
use crate::typeset::position::Pos;
use crate::typeset::stretch::Tables;
use crate::typeset::style::{Line, text};

/// The inputs of the pager's cell layout, `width` wide, with `rows` told
/// apart as they say.
fn pager(width: u16, rows: TableRows) -> Inputs {
    Inputs {
        tables: Some(Tables::default()),
        table_rows: rows,
        ..Inputs::new(Capabilities::kitty(width))
    }
}

/// The cells of row `row` of a generated table of `rows` rows: short rows,
/// cells that wrap, a wide row in the middle, empty cells, letters of two
/// cells, a tab and a line break in a quoted field.
fn cells(row: usize, rows: usize) -> [String; 4] {
    match row {
        _ if row == rows / 2 => [
            format!("{row}"),
            "the widest row of all with words enough to wrap in any column".to_owned(),
            "日本語の文字は幅が二つ".to_owned(),
            "wide".to_owned(),
        ],
        _ if row % 9 == 4 => [
            format!("{row}"),
            String::new(),
            String::new(),
            String::new(),
        ],
        _ if row % 11 == 6 => [
            format!("{row}"),
            "words to wrap here and there".to_owned(),
            "a\tb".to_owned(),
            "x".to_owned(),
        ],
        _ => [
            format!("{row}"),
            format!("name {row}"),
            "Київ".to_owned(),
            format!("{}", row * 7),
        ],
    }
}

/// A CSV of `rows` body rows under a header.
fn csv_source(rows: usize) -> String {
    let mut source = "Number,Name,Place,Value\n".to_owned();
    for row in 0..rows {
        let [a, b, c, d] = cells(row, rows);
        // The tab goes in a quoted field, with a line break.
        let c = match c.contains('\t') {
            true => "\"a\tb\nc\"".to_owned(),
            false => c,
        };
        source.push_str(&format!("{a},{b},{c},{d}\n"));
    }
    source
}

/// A Markdown table of `rows` body rows, a paragraph before and after it,
/// some cells with inlines.
fn markdown_source(rows: usize) -> String {
    let mut source = "Before.\n\n| Number | Name | Place | Value |\n|---|:-:|---|--:|\n".to_owned();
    for row in 0..rows {
        let [a, b, c, d] = cells(row, rows);
        let b = match row % 13 {
            2 => format!("*{b}* and `code`"),
            _ => b,
        };
        source.push_str(&format!("| {a} | {b} | {} | {d} |\n", c.replace('\t', " ")));
    }
    source + "\nAfter.\n"
}

/// `source` with characters that turn or hide text in many of its cells:
/// marks that take cells, also in words that are cut, and turned text.
fn with_marks(source: &str) -> String {
    let source = source.replace("name ", "\u{E0041}na\u{202E}me\u{E0041}\u{E0042} ");
    let source = source.replace(
        "words to wrap",
        "\u{2067}\u{E0041}wo\u{E0041}rds\u{2069} to wrap",
    );
    let source = source.replace(" 1", " 1\u{FE0F}\u{200D}\u{FE0F}\u{FE0F}");
    (source.replace("ї", "ї\u{E0041}\u{FE0F}"))
        .replace("字", "字\u{FE0F}\u{FE0F}<sup>a</sup>\u{FE0F}")
}

/// The documents of the tests: a CSV and a Markdown table of `rows` rows.
fn documents(rows: usize) -> Vec<(&'static str, Document)> {
    let marked = with_marks(&csv_source(rows));
    vec![
        ("marked csv", csv::parse(&marked, Separator::Comma).unwrap()),
        (
            "marked markdown",
            parse(&with_marks(&markdown_source(rows))),
        ),
        (
            "csv",
            csv::parse(&csv_source(rows), Separator::Comma).unwrap(),
        ),
        ("markdown", parse(&markdown_source(rows))),
    ]
}

fn whole(document: &Document, inputs: &Inputs) -> Laid {
    driver::laid(Content::Document(document), inputs)
}

fn measured(document: &Document, inputs: &Inputs) -> Laid {
    driver::laid_measured(Content::Document(document), 0, inputs)
}

/// The text of `lines`, a line each.
fn texts(lines: &[Line]) -> Vec<String> {
    lines.iter().map(|line| text(&line.spans)).collect()
}

#[test]
#[ignore = "slow"]
fn a_long_table_laid_out_in_steps_is_the_table_laid_out_in_one() {
    use crate::steps::{Step, alike, assert_in_steps_of};
    for (what, document) in documents(300) {
        for rows in [TableRows::Zebra, TableRows::Lines, TableRows::Underline] {
            for width in [80, 30] {
                let inputs = pager(width, rows);
                let what = format!("{what} {rows:?} {width}");
                let steps = [Step::Piece, Step::Window(24), Step::Seam(131)];
                assert_in_steps_of(&what, Content::Document(&document), alike(&inputs), &steps);
            }
        }
    }
}

#[test]
#[ignore = "slow"]
fn a_long_table_is_cut_in_stretches_only_in_the_pager() {
    // A CSV of 300 rows, and a Markdown table of more cells than are fitted
    // to all their rows at the first layout.
    let documents = [
        (
            "csv",
            csv::parse(&csv_source(300), Separator::Comma).unwrap(),
        ),
        ("markdown", parse(&markdown_source(6000))),
    ];
    for (what, document) in documents {
        let laid = whole(&document, &pager(80, TableRows::Zebra));
        let printed = whole(&document, &Inputs::new(Capabilities::kitty(80)));
        // Printed, the widest row widens its column; in the pager, the rows
        // of the first stretch choose the widths, and the wide row wraps.
        assert_ne!(laid.len(), printed.len(), "{what}");
        let top = |laid: &Laid| texts(&laid.lines()[..6]);
        assert_ne!(top(&laid), top(&printed), "{what}");
        // One top border and one bottom border, whatever the stretches.
        let all = texts(laid.lines()).join("\n");
        assert_eq!(all.matches('╭').count(), 1, "{what}");
        assert_eq!(all.matches('╰').count(), 1, "{what}");
        assert_eq!(all.matches("Number").count(), 1, "{what}");
    }
}

#[test]
fn a_markdown_table_of_few_cells_is_fitted_to_all_its_rows_at_once() {
    let document = parse(&markdown_source(300));
    let laid = whole(&document, &pager(80, TableRows::Zebra));
    let printed = whole(&document, &Inputs::new(Capabilities::kitty(80)));
    assert_eq!(laid.lines(), printed.lines());
    // Still cut in stretches, of which those between are only measured.
    let content = Content::Document(&document);
    let measured = driver::laid_measured(content, 0, &pager(80, TableRows::Zebra));
    assert!(!measured.measured().is_empty());
    assert_eq!(measured.len(), printed.len());
}

#[test]
fn a_table_of_one_stretch_is_laid_out_as_in_print() {
    for (what, document) in documents(128) {
        let laid = whole(&document, &pager(80, TableRows::Zebra));
        let printed = whole(&document, &Inputs::new(Capabilities::kitty(80)));
        assert_eq!(laid.lines(), printed.lines(), "{what}");
    }
}

#[test]
#[ignore = "slow"]
fn the_first_stretch_is_laid_out_without_the_rows_after_it() {
    // In a table of 1000 rows whose row 500 is the widest, the first stretch
    // is the same as in the table without that row.
    let narrow = |source: &str| source.replace("the widest row of all, with words", "short");
    let csv_parse = |source: &str| csv::parse(source, Separator::Comma).unwrap();
    type Parse<'a> = &'a dyn Fn(&str) -> Document;
    let sources: [(&str, String, Parse); 2] = [
        ("csv", csv_source(1000), &csv_parse),
        // A Markdown table of more cells than are fitted at once.
        ("markdown", markdown_source(6000), &parse),
    ];
    for (what, source, parse) in sources {
        let inputs = pager(100, TableRows::Zebra);
        let (wide, short) = (parse(&source), parse(&narrow(&source)));
        let (wide, short) = (measured(&wide, &inputs), measured(&short, &inputs));
        let first = wide.measured().first().map_or(0, |stretch| stretch.start);
        assert!(
            first > 100,
            "{what}: the first stretch ends at line {first}"
        );
        assert_eq!(wide.lines()[..first], short.lines()[..first], "{what}");
        // Printed, the row widens its column from the top.
        let printed = whole(&parse(&source), &Inputs::new(Capabilities::kitty(100)));
        let border = |laid: &Laid| {
            let lines = texts(laid.lines());
            let top = lines.iter().find(|line| line.contains('╭'));
            top.map_or(0, |line| line.chars().count())
        };
        assert!(border(&wide) < border(&printed), "{what}");
    }
}

#[test]
#[ignore = "slow"]
fn a_measured_table_has_the_lines_and_the_heights_of_the_whole_one() {
    for (what, document) in documents(700) {
        for rows in [TableRows::Zebra, TableRows::Lines, TableRows::Indent] {
            // Boxed, wrapping, and stacked.
            for width in [100, 40, 24] {
                let inputs = pager(width, rows);
                let what = format!("{what} {rows:?} {width}");
                let (part, all) = (measured(&document, &inputs), whole(&document, &inputs));
                assert_eq!(part.len(), all.len(), "{what}");
                assert_eq!(
                    part.height(&inputs.caps),
                    all.height(&inputs.caps),
                    "{what}"
                );
                let stretches = part.measured();
                assert!(stretches.len() >= 3, "{what}: {stretches:?}");
                for (at, (line, eager)) in part.lines().iter().zip(all.lines()).enumerate() {
                    assert_eq!(line.block, eager.block, "{what}: block of line {at}");
                }
                let first = stretches[0].start;
                assert_eq!(part.lines()[..first], all.lines()[..first], "{what}");
                let last = stretches[stretches.len() - 1].end;
                assert_eq!(part.lines()[last..], all.lines()[last..], "{what}");
            }
        }
    }
}

#[test]
#[ignore = "slow"]
fn a_long_table_with_marks_has_the_rows_it_was_counted_to_have_with_all_settings() {
    use crate::typeset::inputs::{Bidi, HiddenCharacters};
    let marked = |source: String| with_marks(&source).replace("Name", "Na\u{E0041}me\u{202E}");
    let documents = [
        (
            "csv",
            csv::parse(&marked(csv_source(400)), Separator::Comma).unwrap(),
        ),
        // Fitted to all its rows at once, and not.
        ("markdown", parse(&marked(markdown_source(400)))),
        ("long markdown", parse(&marked(markdown_source(6000)))),
    ];
    for (what, document) in &documents {
        for hidden_characters in [HiddenCharacters::Mark, HiddenCharacters::Keep] {
            for bidi in [Bidi::On, Bidi::Off] {
                for rows in [TableRows::Zebra, TableRows::Lines, TableRows::Indent] {
                    for width in [100, 33, 24] {
                        // The longest is laid out twice, as it takes long.
                        if *what == "long markdown"
                            && (bidi, rows, width) != (Bidi::Off, TableRows::Lines, 33)
                        {
                            continue;
                        }
                        let inputs = Inputs {
                            hidden_characters,
                            bidi,
                            ..pager(width, rows)
                        };
                        let what =
                            format!("{what} {hidden_characters:?} {bidi:?} {rows:?} {width}");
                        let (part, all) = (measured(document, &inputs), whole(document, &inputs));
                        assert!(!part.measured().is_empty(), "{what}");
                        assert_eq!(part.len(), all.len(), "{what}");
                        for (at, (line, eager)) in part.lines().iter().zip(all.lines()).enumerate()
                        {
                            assert_eq!(line.block, eager.block, "{what}: line {at}");
                        }
                        let marks = texts(all.lines()).join("\n").contains('▯');
                        assert_eq!(marks, hidden_characters == HiddenCharacters::Mark, "{what}");
                    }
                }
            }
        }
    }
}

#[test]
#[ignore = "slow"]
fn a_stretch_measured_laid_let_go_and_laid_again_is_the_whole_one() {
    // Long enough that a stretch far from the view is let go.
    for (what, document) in documents(4000) {
        for width in [100, 40, 24] {
            let inputs = pager(width, TableRows::Lines);
            let content = Content::Document(&document);
            let (mut part, all) = (measured(&document, &inputs), whole(&document, &inputs));
            let lines = all.len();
            for top in [lines / 2, 40, lines - 50, lines / 2 + 3] {
                let near = top..(top + 40).min(lines);
                part.show(content, &inputs, near.clone());
                assert_eq!(
                    part.lines()[near.clone()],
                    all.lines()[near.clone()],
                    "{what} {width}: {near:?}"
                );
            }
            // Far from all of them, those were let go, and they come back.
            part.show(content, &inputs, lines - 10..lines);
            part.show(content, &inputs, 0..10);
            let middle = lines / 2 + 1000..lines / 2 + 1040;
            assert!(
                part.lines()[middle.clone()]
                    .iter()
                    .any(|line| line.measured.is_some())
            );
            part.show(content, &inputs, middle.clone());
            assert_eq!(part.lines()[middle.clone()], all.lines()[middle], "{what}");
        }
    }
}

#[test]
fn the_map_finds_the_rows_of_cells_in_a_stretch_that_is_only_measured() {
    for (what, document) in documents(700) {
        let inputs = pager(100, TableRows::Zebra);
        let (part, all) = (measured(&document, &inputs), whole(&document, &inputs));
        let path = match what {
            "csv" | "marked csv" => vec![0],
            _ => vec![1],
        };
        let mut found = 0;
        for cell in (8..2800).step_by(37) {
            let range = Pos::text(0, &path, cell, 0)..Pos::text(0, &path, cell, 1);
            let Ok((_, eager)) = all.drawn_rows(&range) else {
                continue;
            };
            let Ok((_, rows)) = part.drawn_rows(&range) else {
                panic!("{what}: cell {cell}");
            };
            // The rows of the cell's row, which hold the cell's lines.
            assert!(
                rows.start <= eager.start && eager.end <= rows.end,
                "{what}: cell {cell}: {rows:?} against {eager:?}"
            );
            assert!(rows.len() <= 4, "{what}: cell {cell}: {rows:?}");
            assert_eq!(part.line_of(&range.start), Some(rows.start), "{what}");
            found += 1;
        }
        assert!(found > 50, "{what}: {found}");
        let last = part.len();
        assert_eq!(part.span_of(0..last), all.span_of(0..last), "{what}");
    }
}

#[test]
#[ignore = "slow"]
fn a_table_drawn_in_stretches_keeps_its_stripes_and_rules_at_the_seams() {
    // Stretches of an even and an odd number of rows: a wide table has
    // shorter ones. Every cell is as wide, so that the first stretch asks
    // for the widths that the whole table does.
    for (columns, width) in [(4, 100), (9, 160), (14, 160)] {
        let header: Vec<String> = (0..columns).map(|c| format!("h{c:04}")).collect();
        let mut source = header.join(",") + "\n";
        for row in 0..400 {
            let row: Vec<String> = (0..columns).map(|c| format!("{row:03}.{c:02}")).collect();
            source += &(row.join(",") + "\n");
        }
        let document = csv::parse(&source, Separator::Comma).unwrap();
        for rows in [TableRows::Zebra, TableRows::Lines, TableRows::Underline] {
            let caps = Capabilities {
                colours: Depth::True,
                ..Capabilities::kitty(width)
            };
            let inputs = Inputs {
                caps: caps.clone(),
                ..pager(width, rows)
            };
            let laid = whole(&document, &inputs);
            let printed = Inputs {
                caps,
                table_rows: rows,
                ..Inputs::new(Capabilities::kitty(width))
            };
            let printed = whole(&document, &printed);
            assert_eq!(laid.lines(), printed.lines(), "{columns} {rows:?}");
        }
    }
    let Block::Table(table) = &csv::parse("a,b\n1,2\n", Separator::Comma).unwrap().blocks[0] else {
        unreachable!()
    };
    assert_eq!(crate::typeset::stretch::rows_of(table, 128), 128);
}

#[test]
#[ignore = "slow"]
fn what_r_measures_of_a_long_table_gives_the_widths_of_all_its_rows() {
    use crate::typeset::driver::fitted;
    for (what, document) in documents(700) {
        for width in [100, 40] {
            let content = Content::Document(&document);
            let fitted = fitted(content, &pager(width, TableRows::Lines));
            let inputs = Inputs {
                tables: Some(fitted),
                ..pager(width, TableRows::Lines)
            };
            // Laid out in stretches with the widths of every row, the table is
            // the one printed whole.
            let printed = Inputs {
                table_rows: TableRows::Lines,
                ..Inputs::new(Capabilities::kitty(width))
            };
            let (laid, printed) = (whole(&document, &inputs), whole(&document, &printed));
            assert_eq!(laid.lines(), printed.lines(), "{what} {width}");
            assert_eq!(
                measured(&document, &inputs).len(),
                laid.len(),
                "{what} {width}"
            );
        }
    }
}

#[test]
fn what_was_measured_of_a_table_with_other_columns_is_not_taken() {
    use crate::typeset::driver::fitted;
    let wide = csv::parse(&csv_source(700), Separator::Comma).unwrap();
    let fitted = fitted(Content::Document(&wide), &pager(100, TableRows::Zebra));
    // The same table with a column more.
    let more = csv_source(700).replace('\n', ",x\n");
    let more = csv::parse(&more, Separator::Comma).unwrap();
    let carried = Inputs {
        tables: Some(fitted),
        ..pager(100, TableRows::Zebra)
    };
    let (carried, first) = (
        whole(&more, &carried),
        whole(&more, &pager(100, TableRows::Zebra)),
    );
    assert_eq!(carried.lines(), first.lines());
}

#[test]
#[ignore = "slow"]
fn a_stacked_long_table_with_styled_headers_has_the_lines_of_the_whole_one() {
    // Code keeps its spaces and a superscript is set small: their labels
    // wrap otherwise than their text alone.
    for header in ["`a  b`", "x<sup>23456</sup>", "**ab** `c d`"] {
        let mut source = format!("| {header} | Second | Third | Fourth |\n|---|---|---|---|\n");
        for row in 0..400 {
            let words: Vec<String> = (0..(row % 13))
                .map(|word| "abcdefghij"[..1 + (word * 7 + row) % 9].to_owned())
                .collect();
            let words = words.join(" ");
            source += &format!("| {words} | abcdefghijkl | abcdefghijkl | abcdefghijkl {row} |\n");
        }
        let document = parse(&source);
        for width in [22, 23, 24, 31] {
            let inputs = pager(width, TableRows::Off);
            let (part, all) = (measured(&document, &inputs), whole(&document, &inputs));
            assert_eq!(part.len(), all.len(), "{header} at {width}");
        }
    }
}

#[test]
fn a_stacked_long_html_table_with_a_header_of_several_lines_has_the_lines_of_the_whole_one() {
    // A header of two paragraphs or of a list is the label of its column, as
    // a Markdown header is, and the stepped layout measures it too.
    for header in ["<p>x</p><p>z</p>", "<ul><li>a</li><li>b</li></ul>"] {
        let mut source = format!("<table>\n<tr><th>{header}</th><th>Second</th></tr>\n");
        for row in 0..400 {
            source += &format!("<tr><td>{row}<td>abcdefghijkl {row}\n");
        }
        source += "</table>\n";
        let document = parse(&source);
        for width in [8, 12, 30, 60] {
            let inputs = pager(width, TableRows::Off);
            let (part, all) = (measured(&document, &inputs), whole(&document, &inputs));
            assert_eq!(part.len(), all.len(), "{header} at {width}");
        }
    }
}

#[test]
fn a_wide_letter_in_a_column_of_one_letter_keeps_its_row_in_line() {
    // The first stretch asks for a column one cell wide; a letter two cells
    // wide comes in row 200, and a later stretch in a measured layout.
    let mut source = "n,f,g\n".to_owned();
    for row in 0..300 {
        let f = if row == 200 { "是" } else { "Y" };
        source.push_str(&format!("{row},{f},😀{}\n", "x".repeat(row % 2)));
    }
    let document = csv::parse(&source, Separator::Comma).unwrap();
    // Boxed at both widths; a stacked table is not a box.
    for width in [40, 22] {
        let laid = whole(&document, &pager(width, TableRows::Off));
        let widths: std::collections::BTreeSet<usize> = (laid.lines().iter())
            .map(|line| {
                crate::typeset::wrap::width(&line.lead) + crate::typeset::wrap::width(&line.spans)
            })
            .collect();
        assert_eq!(widths.len(), 1, "at {width}: {widths:?}");
    }
}

#[test]
fn a_wide_table_of_no_more_rows_than_a_stretch_is_laid_out_as_in_print() {
    // Sixteen columns: a stretch of a table that is cut has 64 rows, but a
    // table of 128 rows or fewer is not cut.
    let columns = 16;
    let header: Vec<String> = (0..columns).map(|column| format!("h{column}")).collect();
    let mut source = format!("| {} |\n|{}\n", header.join(" | "), "---|".repeat(columns));
    for row in 0..100 {
        let cell = if row == 90 { "wider cell" } else { "x" };
        source += &format!("| {} |\n", vec![cell; columns].join(" | "));
    }
    let document = parse(&source);
    for width in [200, 120] {
        let laid = whole(&document, &pager(width, TableRows::Off));
        let printed = whole(&document, &Inputs::new(Capabilities::kitty(width)));
        assert_eq!(laid.lines(), printed.lines(), "at {width}");
    }
}

#[test]
fn the_tables_of_the_emoji_list_are_laid_out_in_the_pager_as_in_print() {
    // Nine tables of 85 to 363 rows: a Markdown table of no more cells than
    // the limit is fitted to all its rows at its first layout.
    let document = parse(&crate::list::emoji_document());
    let long = (document.blocks.iter())
        .filter(|block| matches!(block, Block::Table(table) if table.row_count() > 128))
        .count();
    assert!(long >= 5, "{long}");
    for width in [100, 80] {
        let laid = whole(&document, &pager(width, TableRows::Zebra));
        let printed = Inputs::new(Capabilities::kitty(width));
        let printed = whole(&document, &printed);
        assert_eq!(texts(laid.lines()), texts(printed.lines()), "at {width}");
        assert_eq!(laid.lines(), printed.lines(), "at {width}");
    }
}

#[test]
#[ignore = "slow"]
fn a_long_table_that_is_never_cut_is_not_measured_for_its_widths() {
    use crate::typeset::driver::fitted;
    // Inside a quote and a list a table is laid out whole, in a
    // `<details>` and at the top in stretches. Of more cells than are
    // fitted at the first layout, so that `r` measures it where it is cut.
    let table = markdown_source(5200);
    let table = table
        .trim_start_matches("Before.\n\n")
        .trim_end_matches("\nAfter.\n");
    let quoted: String = table.lines().map(|line| format!("> {line}\n")).collect();
    let listed: String = (table.lines().enumerate())
        .map(|(at, line)| match at {
            0 => format!("- {line}\n"),
            _ => format!("  {line}\n"),
        })
        .collect();
    let source = format!(
        "{quoted}\n{listed}\n<details>\n<summary>S</summary>\n\n{table}\n\n</details>\n\n{table}\n"
    );
    let document = parse(&source);
    let tables = fitted(Content::Document(&document), &pager(80, TableRows::Zebra));
    let measured: Vec<bool> = (0..4)
        .map(|at| {
            let path = match at {
                0 => vec![0, 0],
                1 => vec![1, 0, 0],
                2 => vec![2, 0],
                _ => vec![3],
            };
            tables.measured(0, &path).is_some()
        })
        .collect();
    assert_eq!(measured, [false, false, true, true]);
}

#[test]
fn what_is_measured_of_the_tables_of_two_files_is_kept_by_file() {
    use crate::typeset::driver::fitted;
    use crate::typeset::model::File;
    // Two CSVs of the same columns: the first has a wide row late, the
    // second has none.
    let file = |name: &str, source: String| File {
        name: name.to_owned(),
        document: csv::parse(&source, Separator::Comma).unwrap().into(),
    };
    let narrow = csv_source(300).replace("the widest row of all with words", "short");
    let files = vec![file("a.csv", csv_source(300)), file("b.csv", narrow)];
    let content = Content::Files(&files);
    let tables = fitted(content, &pager(100, TableRows::Zebra));
    assert!(tables.measured(0, &[0]).is_some() && tables.measured(1, &[0]).is_some());
    let borders = |inputs: &Inputs| -> Vec<String> {
        let laid = driver::laid(content, inputs);
        (texts(laid.lines()).into_iter())
            .filter(|line| line.contains('╭'))
            .collect()
    };
    let carried = Inputs {
        tables: Some(tables),
        ..pager(100, TableRows::Zebra)
    };
    let (fitted, first) = (borders(&carried), borders(&pager(100, TableRows::Zebra)));
    assert_eq!(fitted.len(), 2);
    // Each file's table takes what was measured of it: the first is wider
    // than its first stretch asks, the second is as its rows ask.
    assert!(
        fitted[0].chars().count() > first[0].chars().count(),
        "{fitted:?} {first:?}"
    );
    let alone = driver::laid(
        Content::Document(&files[1].document),
        &Inputs {
            tables: Some(crate::typeset::driver::fitted(
                Content::Document(&files[1].document),
                &pager(100, TableRows::Zebra),
            )),
            ..pager(100, TableRows::Zebra)
        },
    );
    let alone = texts(alone.lines())
        .into_iter()
        .find(|line| line.contains('╭'));
    assert_eq!(Some(fitted[1].clone()), alone);
}

#[test]
fn what_r_measures_leaves_a_markdown_table_fitted_at_once_as_it_is() {
    use crate::typeset::driver::fitted;
    // A one-letter column, which what `:w` measures makes two cells wide.
    let table = |rows: usize, last: &str| {
        let mut source = "| n | f | note |\n|---|---|---|\n".to_owned();
        for row in 0..rows {
            source += &format!("| {row} | Y | note {row} |\n");
        }
        source + last
    };
    let opened = parse(&table(300, ""));
    let inputs = pager(80, TableRows::Zebra);
    let first = whole(&opened, &inputs);
    let measured = fitted(Content::Document(&opened), &inputs);
    let carried = Inputs {
        tables: Some(measured),
        ..pager(80, TableRows::Zebra)
    };
    assert_eq!(whole(&opened, &carried).lines(), first.lines());
    // A reload of follow mode brings a wider row, which the table is fitted
    // to as without `r`.
    let wider = table(
        300,
        &format!("| 300 | Y | {} |\n", "a much wider note ".repeat(3)),
    );
    let reloaded = parse(&wider);
    assert_eq!(
        whole(&reloaded, &carried).lines(),
        whole(&reloaded, &inputs).lines()
    );
}

#[cfg(test)]
mod props;

/// A table of `rows` rows of `cells`, with no header row.
fn headerless(rows: usize) -> Document {
    let rows = (0..rows)
        .map(|row| {
            (cells(row, rows).iter())
                .map(|cell| vec![Inline::Text(cell.replace('\t', " "))])
                .collect()
        })
        .collect();
    let table = Table::headerless(vec![Alignment::Left; 4], rows);
    Document::new(vec![Block::Table(table)])
}

#[test]
#[ignore = "slow"]
fn a_long_headerless_table_laid_out_in_steps_is_the_table_laid_out_in_one() {
    use crate::steps::{Step, alike, assert_in_steps_of};
    // 6000 rows are more cells than are fitted at the first layout; one
    // way of laying them out is enough, as they take long.
    let cases = [
        (300, TableRows::Zebra, 80),
        (300, TableRows::Lines, 30),
        (6000, TableRows::Zebra, 80),
    ];
    for (rows, table_rows, width) in cases {
        let document = headerless(rows);
        let inputs = pager(width, table_rows);
        let what = format!("{rows} rows {table_rows:?} {width}");
        let steps = [Step::Piece, Step::Window(24), Step::Seam(131)];
        assert_in_steps_of(&what, Content::Document(&document), alike(&inputs), &steps);
    }
}

#[test]
fn a_long_headerless_table_has_no_header_row_in_a_box_or_stacked() {
    for rows in [300, 6000] {
        let document = headerless(rows);
        // In a box: the first row comes straight under the top border, and
        // no rule is drawn under it.
        let laid = whole(&document, &pager(80, TableRows::Zebra));
        let lines = texts(laid.lines());
        assert!(lines[0].starts_with('╭'), "{rows}: {:?}", lines[0]);
        assert!(lines[1].contains("name 0"), "{rows}: {:?}", lines[1]);
        let all = lines.join("\n");
        assert_eq!(all.matches('├').count(), 0, "{rows}");
        assert_eq!((all.matches('╭').count(), all.matches('╰').count()), (1, 1));
        // Stacked: each row gives its values with no label, the first
        // row first.
        let laid = whole(&document, &pager(12, TableRows::Zebra));
        let lines = texts(laid.lines());
        assert!(lines[0].starts_with('0'), "{rows}: {:?}", lines[0]);
        assert!(!lines.join("\n").contains(':'), "{rows}");
    }
}

/// A cell of a list of three items, one with a nested list.
fn list_cell(row: usize) -> TableCell {
    use crate::typeset::model::{List, ListItem};
    let item = |blocks| ListItem {
        checked: None,
        blocks,
    };
    let nested = Block::List(List {
        start: None,
        tight: true,
        footnotes: false,
        items: vec![item(vec![paragraph(format!("nested {row}"))])],
    });
    TableCell::new(vec![Block::List(List {
        start: Some(1),
        tight: true,
        footnotes: false,
        items: vec![
            item(vec![paragraph(format!("item one of row {row}")), nested]),
            item(vec![paragraph("two".to_owned())]),
            item(vec![paragraph(
                "three has words enough to wrap in a cell".to_owned(),
            )]),
        ],
    })])
}

fn paragraph(text: String) -> Block {
    Block::Paragraph(vec![Inline::Text(text)])
}

/// A table of `rows` rows, 4 columns, with a header unless `headerless`, as
/// parsed tables hold them: every fifth row has a cell of two paragraphs,
/// every thirteenth a list in one and every seventeenth a heading in one,
/// every seventh a short row, and, when `ragged`, every eleventh a row of 6
/// cells, more than the alignments say.
fn of_paragraphs(rows: usize, ragged: bool, headerless: bool) -> Document {
    let one = |text: String| TableCell::new(vec![paragraph(text)]);
    let header = (0..4).map(|n| one(format!("Head {n}"))).collect();
    let body = (0..rows)
        .map(|row| {
            let columns = match row {
                _ if ragged && row % 11 == 3 => 6,
                _ if row % 7 == 2 => 2,
                _ => 4,
            };
            (0..columns)
                .map(|column| match (row % 5 == 1, column) {
                    _ if row % 13 == 5 && column == 2 => list_cell(row),
                    _ if row % 17 == 3 && column == 0 => TableCell::new(vec![
                        Block::Heading {
                            level: 3,
                            content: vec![Inline::Text(format!("Heading {row}"))],
                            id: None,
                        },
                        paragraph(format!("and a paragraph under it, row {row}")),
                    ]),
                    (true, 1) => TableCell::new(vec![
                        paragraph(format!("first {row}")),
                        paragraph(format!("second paragraph of row {row} that wraps")),
                    ]),
                    _ => one(format!("cell {row}.{column}")),
                })
                .collect()
        })
        .collect();
    let header = (!headerless).then_some(header);
    let table = Table::of_cells(vec![Alignment::Left; 4], header, body);
    Document::new(vec![Block::Table(table)])
}

#[test]
#[ignore = "slow"]
fn a_long_table_of_cells_of_paragraphs_laid_out_in_steps_is_the_table_laid_out_in_one() {
    use crate::steps::{Step, alike, assert_in_steps_of};
    // 6000 rows of cells are more than are fitted at the first layout.
    let cases = [(300, false, false), (300, true, false), (6000, true, true)];
    for (rows, ragged, headerless) in cases {
        let document = of_paragraphs(rows, ragged, headerless);
        let inputs = pager(80, TableRows::Zebra);
        let what = format!("{rows} rows, ragged {ragged}, headerless {headerless}");
        let steps = [Step::Piece, Step::Window(24), Step::Seam(131)];
        assert_in_steps_of(&what, Content::Document(&document), alike(&inputs), &steps);
    }
}

#[test]
fn a_long_ragged_table_of_few_cells_is_fitted_to_all_its_rows_with_the_longest_row() {
    let document = of_paragraphs(300, true, false);
    let laid = whole(&document, &pager(100, TableRows::Zebra));
    let printed = whole(&document, &Inputs::new(Capabilities::kitty(100)));
    assert_eq!(laid.lines(), printed.lines());
    // The two paragraphs of a cell are on lines of their own, and the longest
    // row's sixth cell is shown.
    let all = texts(laid.lines()).join("\n");
    assert!(all.contains("second paragraph"), "{all}");
    assert!(all.contains("113.5"), "{all}");
}

use super::*;
use crate::typeset::inputs::TableRows;
use crate::typeset::model::Document;
use crate::typeset::parse::csv::{self, Separator};
use crate::typeset::stretch::Tables;

/// A table with a turned stretch and a hidden character in a header and in
/// two cells, as Markdown, as HTML and as a CSV.
fn documents() -> [(&'static str, Document); 3] {
    let cells = [
        ["na\u{202E}me\u{202C}", "no\u{E0041}te"],
        ["o\u{202E}n\u{202C}e", "t\u{E0041}\u{E0042}wo"],
        ["\u{E0041}", "x\u{200B}y"],
    ];
    let [header, rows @ ..] = &cells;
    let html = |row: &[&str; 2], tag: &str| {
        let cells: String = row.iter().map(|c| format!("<{tag}>{c}</{tag}>")).collect();
        format!("<tr>{cells}</tr>")
    };
    let markdown = |row: &[&str; 2]| format!("| {} |\n", row.join(" | "));
    let body: String = rows.iter().map(markdown).collect();
    let html_body: String = rows.iter().map(|row| html(row, "td")).collect();
    let lines: Vec<String> = cells.iter().map(|row| row.join(",") + "\n").collect();
    [
        (
            "markdown",
            parse(&format!("{}|---|---|\n{body}", markdown(header))),
        ),
        (
            "html",
            parse(&format!(
                "<table>{}{html_body}</table>\n",
                html(header, "th")
            )),
        ),
        (
            "csv",
            csv::parse(&lines.concat(), Separator::Comma).unwrap(),
        ),
    ]
}

/// The text of the cells of the table in `lines`, a row of it a line.
fn cells(lines: &[Line]) -> Vec<String> {
    (texts(lines).iter())
        .filter(|line| line.starts_with('│'))
        .map(|line| line.split('│').map(str::trim).collect::<Vec<_>>().join("|"))
        .collect()
}

#[test]
fn each_pair_of_the_two_settings_shows_the_cells_of_a_table_its_own_way() {
    use {Bidi::*, HiddenCharacters::*};
    for (what, document) in documents() {
        let of = |hidden_characters, bidi| {
            let inputs = Inputs {
                hidden_characters,
                bidi,
                ..on_a_page()
            };
            cells(&layout(&document, &inputs))
        };
        // A blank of no width is not marked in running text, which a cell is.
        assert_eq!(
            of(Mark, On),
            [
                "|na\u{202E}me\u{202C}|no▯te|",
                "|o\u{202E}n\u{202C}e|t▯wo|",
                "|▯|x\u{200B}y|"
            ],
            "{what}"
        );
        assert_eq!(
            of(Mark, Off),
            ["|na▯me▯|no▯te|", "|o▯n▯e|t▯wo|", "|▯|x\u{200B}y|"],
            "{what}"
        );
        assert_eq!(
            of(Keep, On),
            [
                "|na\u{202E}me\u{202C}|no\u{E0041}te|",
                "|o\u{202E}n\u{202C}e|t\u{E0041}\u{E0042}wo|",
                "|\u{E0041}|x\u{200B}y|"
            ],
            "{what}"
        );
        assert_eq!(
            of(Keep, Off),
            [
                "|name|no\u{E0041}te|",
                "|one|t\u{E0041}\u{E0042}wo|",
                "|\u{E0041}|x\u{200B}y|"
            ],
            "{what}"
        );
    }
}

#[test]
fn a_stacked_table_marks_its_labels_and_its_values() {
    for (what, document) in documents() {
        let mut inputs = on_a_page();
        inputs.caps.width = 12;
        let lines = layout(&document, &inputs);
        let rows = texts(&lines);
        let rows: Vec<&str> = (rows.iter().map(String::as_str))
            .filter(|row| !row.starts_with('─'))
            .collect();
        let label = "na\u{202E}me\u{202C}:";
        assert_eq!(
            rows,
            [
                label,
                "o\u{202E}n\u{202C}e",
                "no▯te:",
                "t▯wo",
                label,
                "▯",
                "no▯te:",
                "x\u{200B}y"
            ],
            "{what}"
        );
    }
}

/// The text of `lines` that has a background of its own or is reversed, but
/// for the marks, without spaces.
fn turned_in(lines: &[Line]) -> String {
    (lines.iter().flat_map(|line| &line.spans))
        .filter(|span| {
            let ground = span.style.bg;
            span.style.reverse || ground.is_some_and(|ground| ground != WARNING)
        })
        .flat_map(|span| span.text.chars())
        .filter(|c| !c.is_whitespace())
        .collect()
}

#[test]
fn turned_text_and_marks_are_whole_where_a_cell_wraps() {
    // An unpaired control turns its cell to the end, on every row it wraps
    // to, and not the cell after it; words are cut in the narrow ones.
    let words = "wordswithoutspaces and\u{E0041} more of them ".repeat(3);
    let cell = format!("a \u{202E}{words}end");
    let want = format!("\u{202E}{}end", words.replace([' ', '\u{E0041}'], ""));
    let markdown = parse(&format!("| h | i |\n|---|---|\n| {cell} | after |\n"));
    let csv = csv::parse(&format!("h,i\n{cell},after\n"), Separator::Comma).unwrap();
    for (what, document) in [("markdown", markdown), ("csv", csv)] {
        for rows in [TableRows::Off, TableRows::Lines, TableRows::Indent] {
            for columns in [90, 60, 40, 30, 22, 14, 8] {
                let mut inputs = on_a_page();
                inputs.table_rows = rows;
                inputs.caps.width = columns;
                let lines = layout(&document, &inputs);
                let what = format!("{what} {rows:?} {columns}");
                assert_eq!(turned_in(&lines), want, "{what}");
                let shown: String = lines.iter().map(|line| text(&line.spans)).collect();
                assert_eq!(shown.matches('▯').count(), 3, "{what}");
            }
        }
    }
}

#[test]
fn a_column_has_room_for_the_marks_in_it() {
    // Each mark takes a cell where its characters take none.
    let marks = "a\u{E0041}".repeat(8);
    for source in ["h,i\n#,b\n", "#,i\na,b\n"] {
        let document = csv::parse(&source.replace('#', &marks), Separator::Comma).unwrap();
        let lines = layout(&document, &on_a_page());
        let widths: Vec<usize> = (lines.iter())
            .map(|line| crate::typeset::wrap::width(&line.spans))
            .collect();
        assert_eq!(lines.len(), 5, "{source:?}");
        assert!(widths.iter().all(|width| *width == widths[0]), "{widths:?}");
        assert!(cells(&lines).concat().contains(&"a▯".repeat(8)));
    }
}

#[test]
fn blanks_of_no_width_are_marked_in_the_inline_code_of_a_cell_only() {
    let source = "| a\u{200B}b |\n|---|\n| c\u{AD}d `e\u{200B}f` |\n";
    let shown = cells(&layout(&parse(source), &on_a_page())).concat();
    assert_eq!(shown.replace('\u{a0}', ""), "|a\u{200B}b||c\u{AD}d e▯f|");
}

#[test]
fn a_row_whose_text_is_left_out_keeps_its_place() {
    use crate::typeset::driver::{Content, content};
    use crate::typeset::locate::Map;
    use crate::typeset::position::Pos;
    let markdown = parse("| a |\n|---|\n| \u{202E} |\n| b |\n");
    let csv = csv::parse("a\n\u{202E}\nb\n", Separator::Comma).unwrap();
    for (what, document) in [("markdown", markdown), ("csv", csv)] {
        let inputs = Inputs {
            hidden_characters: HiddenCharacters::Keep,
            bidi: Bidi::Off,
            ..on_a_page()
        };
        let stream = content(Content::Document(&document), &inputs);
        let map = Map::new(&stream.lines, &stream.blocks);
        let range = Pos::text(0, &[0], 1, 0)..Pos::text(0, &[0], 1, 1);
        let rows = map.drawn_rows(&stream.lines, &range);
        assert_eq!(rows.expect("shown").1.len(), 1, "{what}");
    }
}

#[test]
fn a_row_of_two_marks_keeps_the_place_of_its_line() {
    use crate::typeset::style::Aside;
    for cell in ["\u{202E}\u{E0041}", "\u{202E}\u{FE0F}"] {
        let inputs = Inputs {
            bidi: Bidi::Off,
            ..on_a_page()
        };
        let lines = layout(&parse(&format!("| a |\n|---|\n| {cell} |\n")), &inputs);
        let line = lines.iter().find(|line| text(&line.spans).contains("▯▯"));
        let aside = line.expect("two marks").aside.as_deref();
        assert!(matches!(aside, Some(Aside::LineBreak(_))), "{cell:?}");
    }
}

#[test]
fn a_table_without_styling_is_written_as_it_is() {
    use {Bidi::*, HiddenCharacters::*};
    for (what, document) in documents() {
        let of = |hidden_characters, bidi| {
            let inputs = Inputs {
                hidden_characters,
                bidi,
                ..Inputs::new(Capabilities::plain(60))
            };
            cells(&layout(&document, &inputs))
        };
        let want = [
            "|na\u{202E}me\u{202C}|no\u{E0041}te|",
            "|o\u{202E}n\u{202C}e|t\u{E0041}\u{E0042}wo|",
            "|\u{E0041}|x\u{200B}y|",
        ];
        for settings in [(Mark, On), (Mark, Off), (Keep, On), (Keep, Off)] {
            assert_eq!(of(settings.0, settings.1), want, "{what} {settings:?}");
        }
    }
}

#[test]
fn a_csv_without_such_characters_is_laid_out_as_with_them_kept() {
    // Characters that a mark is weighed for and not put on, too.
    let fields = "日本,\"a\tb\",❤\u{FE0F},c\u{200B}d,🏴\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}\n";
    let source = format!("a,b,c,d,e\n{}", fields.repeat(400));
    let document = csv::parse(&source, Separator::Comma).unwrap();
    for rows in [TableRows::Off, TableRows::Zebra, TableRows::Indent] {
        for (columns, long) in [(80, true), (80, false), (20, true)] {
            let mut inputs = on_a_page();
            inputs.caps.width = columns;
            inputs.table_rows = rows;
            inputs.tables = long.then(Tables::default);
            let marked = layout(&document, &inputs);
            assert_eq!(marked, layout(&document, &kept(inputs)), "{rows:?}");
        }
    }
}

#[test]
fn turned_text_is_seen_on_the_stripe_of_every_second_row_too() {
    // A warning whose mix with the page is as near the stripe as the stripe
    // is the page.
    let mut inputs = on_a_page();
    inputs.caps.background = Some(Color::Rgb(0xff, 0xff, 0xff));
    inputs.caps.foreground = Some(Color::Rgb(0, 0, 0));
    inputs.caps.dark_background = Some(false);
    inputs.theme.alerts.warning = AlertColor::Color(Some(Color::Rgb(108, 158, 128)));
    let source = "| a |\n|---|\n| b |\n| c \u{202E}d |\n";
    for (rows, reversed) in [(TableRows::Zebra, true), (TableRows::Off, false)] {
        inputs.table_rows = rows;
        let spans = spans(source, &inputs);
        let turned = spans.iter().find(|span| span.text.contains('d')).unwrap();
        assert_eq!(turned.style.reverse, reversed, "{rows:?}");
    }
}

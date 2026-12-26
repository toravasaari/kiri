use crate::typeset::layout::table::*;
use crate::typeset::style::Spaces;
use std::ops::Range;

fn cell(text: &str) -> Vec<Span> {
    vec![Span::new(text, Style::default())]
}

/// A table with `header` as its first row, as the text layout's tables
/// have it.
fn grid(
    header: Vec<Vec<Span>>,
    rows: Vec<Vec<Cell<Content>>>,
    alignments: Vec<Alignment>,
) -> Grid<Content> {
    Grid {
        rows: std::iter::once(header.into_iter().map(Cell::from).collect())
            .chain(rows)
            .collect(),
        alignments,
        header_row: true,
        header_column: false,
    }
}

fn styles() -> Styles {
    Styles {
        border: Style::default(),
        header: Style::default(),
        rows: Rows::Plain,
        base: None,
    }
}

/// `styles` with `rows`.
fn with_rows(rows: Rows) -> Styles {
    Styles { rows, ..styles() }
}

fn text(lines: &[Line]) -> Vec<String> {
    lines.iter().map(|line| style::text(&line.spans)).collect()
}

fn cell_text(lines: &[Vec<Span>]) -> Vec<String> {
    lines.iter().map(|line| style::text(line)).collect()
}

#[test]
fn aligns_cells_within_columns() {
    let cells = grid(
        vec![cell("left"), cell("right")],
        vec![vec![cell("a").into(), cell("b").into()]],
        vec![Alignment::Left, Alignment::Right],
    );
    assert_eq!(
        text(&layout(&cells, 80, &styles())),
        vec![
            "╭──────┬───────╮",
            "│ left │ right │",
            "├──────┼───────┤",
            "│ a    │     b │",
            "╰──────┴───────╯",
        ]
    );
}

#[test]
fn a_column_is_as_wide_as_the_longest_line_of_a_cell_with_breaks() {
    let cells = grid(
        vec![cell("a"), cell("b")],
        vec![vec![cell("one\ntwo\nthree\nfour").into(), cell("x").into()]],
        vec![Alignment::Left, Alignment::Left],
    );
    assert_eq!(
        text(&layout(&cells, 80, &styles())),
        vec![
            "╭───────┬───╮",
            "│ a     │ b │",
            "├───────┼───┤",
            "│ one   │ x │",
            "│ two   │   │",
            "│ three │   │",
            "│ four  │   │",
            "╰───────┴───╯",
        ]
    );
}

#[test]
fn shares_the_width_in_proportion_to_the_text_and_wraps_it() {
    // Natural widths 59 and 29 over floors of 16 want 43 and 13 cells
    // more; the 18 cells of room are shared 14 and 4.
    let long = ["aaaa"; 12].join(" ");
    let short = ["bbbb"; 6].join(" ");
    let cells = table(&["Long", "Short"], &[&[&long, &short]]);
    let lines = text(&layout(&cells, 57, &styles()));
    assert!(lines.iter().all(|line| line.width() == 57), "{lines:#?}");
    assert_eq!(lines[0], format!("╭{}┬{}╮", "─".repeat(32), "─".repeat(22)));
    assert_eq!(
        lines[3],
        "│ aaaa aaaa aaaa aaaa aaaa aaaa  │ bbbb bbbb bbbb bbbb  │"
    );
    assert_eq!(
        lines[4],
        "│ aaaa aaaa aaaa aaaa aaaa aaaa  │ bbbb bbbb            │"
    );
}

#[test]
fn rounding_fills_the_room_exactly_leftmost_first() {
    // Ten cells of room for three columns that want the same: 3 each,
    // and the cell left over goes to the first.
    let mut widths = vec![20, 20, 20];
    assert!(shrink(&mut widths, &[5, 5, 5], 25));
    assert_eq!(widths, [9, 8, 8]);
    // The larger remainder wins over the column order.
    let mut widths = vec![9, 13];
    assert!(shrink(&mut widths, &[1, 1], 8));
    assert_eq!(widths, [3, 5]);
    assert!(!shrink(&mut widths, &[4, 4], 7));
}

#[test]
fn a_column_at_its_floor_keeps_its_width_while_others_shrink() {
    // The first column wants nothing above its floor; the others share
    // the 11 cells of room 30:20, 6.6 and 4.4 rounded to 7 and 4.
    let mut widths = vec![6, 40, 30];
    assert!(shrink(&mut widths, &[6, 10, 10], 37));
    assert_eq!(widths, [6, 17, 14]);
}

#[test]
fn an_odd_width_column_of_wide_characters_keeps_its_borders_in_line() {
    // A word of twelve cells may split; at eleven cells, five of its
    // characters fit and the borders stay in line.
    let cells = grid(
        vec![cell("名前名前名前"), cell("ab")],
        vec![vec![cell("東京").into(), cell("🦀").into()]],
        vec![],
    );
    let lines = text(&layout(&cells, 20, &styles()));
    let widths: Vec<usize> = lines.iter().map(|line| line.width()).collect();
    assert!(widths.iter().all(|&w| w == 20), "{lines:#?}");
    assert_eq!(lines[1], "│ 名前名前名  │ ab │");
    assert_eq!(lines[2], "│ 前          │    │");
}

#[test]
fn fills_missing_cells() {
    let cells = grid(
        vec![cell("a"), cell("b")],
        vec![vec![cell("1").into()]],
        vec![],
    );
    assert_eq!(text(&layout(&cells, 80, &styles()))[3], "│ 1 │   │");
}

fn table(header: &[&str], rows: &[&[&str]]) -> Grid<Content> {
    grid(
        header.iter().map(|text| cell(text)).collect(),
        (rows.iter())
            .map(|row| row.iter().map(|text| cell(text).into()).collect())
            .collect(),
        vec![],
    )
}

#[test]
fn narrows_other_columns_before_splitting_a_short_word() {
    let cells = table(
        &["Name", "Notes"],
        &[&["Wonderful things happen", "x y z w v u t s r q p"]],
    );
    let lines = text(&layout(&cells, 21, &styles()));
    assert!(lines.iter().all(|line| line.width() <= 21), "{lines:#?}");
    assert_eq!(lines[0], "╭───────────┬───────╮");
    assert_eq!(lines[3], "│ Wonderful │ x y z │");
}

#[test]
fn a_long_url_alone_does_not_stack_the_table() {
    let cells = table(&["Link"], &[&["https://example.com/a/very/long/path"]]);
    let lines = text(&layout(&cells, 20, &styles()));
    assert!(lines.iter().all(|line| line.width() <= 20), "{lines:#?}");
    assert_eq!(lines[3], "│ https://example. │");
}

fn code(text: &str, spaces: Spaces) -> Vec<Span> {
    let style = Style {
        spaces,
        ..Style::default()
    };
    vec![Span::new(text, style)]
}

fn command_table(spaces: Spaces) -> Grid<Content> {
    grid(
        vec![cell("Notes"), cell("Command")],
        vec![vec![
            cell("a fairly long note about the step").into(),
            code("git commit -m message", spaces).into(),
        ]],
        vec![],
    )
}

#[test]
fn code_wraps_at_its_spaces_like_text() {
    // Its longest word is seven cells, so the table fits as a box.
    let lines = text(&layout(&command_table(Spaces::Keep), 20, &styles()));
    assert_eq!(lines[0], "╭────────┬─────────╮");
    assert_eq!(lines[3], "│ a      │ git     │");
    assert_eq!(lines[4], "│ fairly │ commit  │");
}

#[test]
fn code_kept_together_stays_whole_while_other_columns_keep_room() {
    let cells = command_table(Spaces::KeepTogether);
    let lines = text(&layout(&cells, 44, &styles()));
    assert!(lines.iter().all(|line| line.width() <= 44), "{lines:#?}");
    assert_eq!(lines[3], "│ a fairly long    │ git commit -m message │");
    // The same table wraps the code at its spaces when its spaces are
    // ordinary break points.
    let lines = text(&layout(&command_table(Spaces::Keep), 44, &styles()));
    assert_eq!(lines[3], "│ a fairly long note   │ git commit -m     │");
}

#[test]
fn code_kept_together_does_not_squeeze_the_other_columns() {
    // Too narrow for the code and a comfortable description: the table
    // is laid out as if the code wrapped at its spaces.
    let together = command_table(Spaces::KeepTogether);
    let wrapping = command_table(Spaces::Keep);
    let lines = text(&layout(&together, 38, &styles()));
    assert_eq!(lines[3], "│ a fairly long note │ git commit -m │");
    assert_eq!(lines, text(&layout(&wrapping, 38, &styles())));
}

#[test]
fn code_kept_together_splits_at_its_spaces_before_the_table_stacks() {
    let cells = command_table(Spaces::KeepTogether);
    let lines = text(&layout(&cells, 24, &styles()));
    assert!(lines.iter().all(|line| line.width() <= 24), "{lines:#?}");
    assert_eq!(lines[3], "│ a fairly  │ git      │");
    assert_eq!(lines[4], "│ long note │ commit   │");
    // Narrower than its longest words, the table stacks.
    let lines = text(&layout(&cells, 19, &styles()));
    assert_eq!(lines[0], "Notes: a fairly");
}

#[test]
fn a_long_url_beside_code_kept_together_may_still_split() {
    let cells = grid(
        vec![cell("Link"), cell("Command")],
        vec![vec![
            cell("https://example.com/a/very/long/path").into(),
            code("git commit", Spaces::KeepTogether).into(),
        ]],
        vec![],
    );
    let lines = text(&layout(&cells, 33, &styles()));
    assert!(lines.iter().all(|line| line.width() <= 33), "{lines:#?}");
    assert_eq!(lines[3], "│ https://example. │ git commit │");
}

#[test]
fn stacks_a_table_whose_short_words_do_not_fit() {
    let cells = table(
        &["Name", "Notes"],
        &[
            &["Helsinki", "Capital of Finland since 1812"],
            &["Tampere", "Inland"],
        ],
    );
    assert_eq!(
        text(&layout(&cells, 20, &styles())),
        vec![
            "Name: Helsinki",
            "Notes: Capital of",
            "Finland since 1812",
            "────────────────────",
            "Name: Tampere",
            "Notes: Inland",
        ]
    );
}

#[test]
fn puts_values_under_headers_that_leave_too_little_room() {
    let cells = table(&["Population", "Capital"], &[&["5600000", "Helsinki"]]);
    assert_eq!(
        text(&layout(&cells, 16, &styles())),
        vec!["Population:", "5600000", "Capital:", "Helsinki"]
    );
}

#[test]
fn stacked_cells_without_a_header_or_a_value() {
    let cells = table(&["", "City", "Notes"], &[&["10th", "Helsinki", ""]]);
    assert_eq!(
        text(&layout(&cells, 18, &styles())),
        vec!["10th", "City: Helsinki", "Notes:"]
    );
    // A row longer than the header, and a cell empty on both sides.
    let cells = table(&["City", ""], &[&["Helsinki", "", "Finland"]]);
    assert_eq!(
        text(&layout(&cells, 18, &styles())),
        vec!["City: Helsinki", "Finland"]
    );
    // A table with a header only shows its headers.
    let cells = table(&["Population", "Capital"], &[]);
    assert_eq!(
        text(&layout(&cells, 16, &styles())),
        vec!["Population:", "Capital:"]
    );
}

#[test]
fn stacked_cells_keep_their_styles() {
    let bold = Style {
        bold: true,
        ..Style::default()
    };
    let code = Style {
        italic: true,
        ..Style::default()
    };
    let border = Style {
        dim: true,
        ..Style::default()
    };
    let cells = grid(
        vec![
            vec![Span::new("Name", bold.clone())],
            vec![Span::new("Notes", bold.clone())],
        ],
        vec![
            vec![
                cell("Helsinki").into(),
                vec![Span::new("capital", code.clone())].into(),
            ],
            vec![cell("Tampere").into(), cell("inland").into()],
        ],
        vec![],
    );
    let styles = Styles {
        border: border.clone(),
        header: bold.clone(),
        ..styles()
    };
    let lines = layout(&cells, 20, &styles);
    assert_eq!(
        lines[1].spans,
        vec![
            Span::new("Notes:", bold),
            Span::new(" ", Style::default()),
            Span::new("capital", code),
        ]
    );
    assert_eq!(lines[2].spans, vec![Span::new(&"─".repeat(20), border)]);
}

/// A table of `keys` in a header column and their values.
fn keyed(entries: Vec<(&str, Cell<Content>)>) -> Grid<Content> {
    Grid {
        rows: (entries.into_iter())
            .map(|(key, value)| vec![cell(key).into(), value])
            .collect(),
        alignments: Vec::new(),
        header_row: false,
        header_column: true,
    }
}

#[test]
fn a_header_column_takes_the_place_of_the_header_row() {
    let cells = keyed(vec![
        ("name", cell("kiri").into()),
        ("tags", cell("docs, terminal").into()),
    ]);
    assert_eq!(
        text(&layout(&cells, 80, &with_rows(Rows::Lines))),
        vec![
            "╭──────┬────────────────╮",
            "│ name │ kiri           │",
            "├──────┼────────────────┤",
            "│ tags │ docs, terminal │",
            "╰──────┴────────────────╯",
        ]
    );
}

#[test]
fn a_table_in_a_cell_is_laid_out_in_its_column() {
    let author = keyed(vec![
        ("name", cell("Aino").into()),
        ("site", cell("example.com").into()),
    ]);
    let cells = keyed(vec![
        ("title", cell("Notes on a long and winding road").into()),
        ("author", Cell::Table(author)),
    ]);
    assert_eq!(
        text(&layout(&cells, 80, &with_rows(Rows::Lines))),
        vec![
            "╭────────┬──────────────────────────────────╮",
            "│ title  │ Notes on a long and winding road │",
            "├────────┼──────────────────────────────────┤",
            "│ author │ ╭──────┬─────────────╮           │",
            "│        │ │ name │ Aino        │           │",
            "│        │ ├──────┼─────────────┤           │",
            "│        │ │ site │ example.com │           │",
            "│        │ ╰──────┴─────────────╯           │",
            "╰────────┴──────────────────────────────────╯",
        ]
    );
    // Narrower, the text wraps while the table in the cell keeps its
    // box.
    let lines = text(&layout(&cells, 36, &with_rows(Rows::Lines)));
    assert!(lines.iter().all(|line| line.width() <= 36), "{lines:#?}");
    assert_eq!(
        lines,
        vec![
            "╭────────┬─────────────────────────╮",
            "│ title  │ Notes on a long and     │",
            "│        │ winding road            │",
            "├────────┼─────────────────────────┤",
            "│ author │ ╭──────┬─────────────╮  │",
            "│        │ │ name │ Aino        │  │",
            "│        │ ├──────┼─────────────┤  │",
            "│        │ │ site │ example.com │  │",
            "│        │ ╰──────┴─────────────╯  │",
            "╰────────┴─────────────────────────╯",
        ]
    );
}

#[test]
fn a_table_in_a_cell_stacks_before_the_table_around_it() {
    let author = keyed(vec![
        ("name", cell("Aino").into()),
        ("site", cell("example.com").into()),
    ]);
    let cells = keyed(vec![("author", Cell::Table(author))]);
    assert_eq!(
        text(&layout(&cells, 28, &styles())),
        vec![
            "╭────────┬─────────────────╮",
            "│ author │ name:           │",
            "│        │ Aino            │",
            "│        │ site:           │",
            "│        │ example.com     │",
            "╰────────┴─────────────────╯",
        ]
    );
}

#[test]
fn a_stack_puts_its_parts_one_under_another() {
    let item = |title: &str| {
        Cell::Table(keyed(vec![
            ("title", cell(title).into()),
            ("icon", cell("⚡").into()),
        ]))
    };
    let features = Cell::Stack(vec![item("Fast"), cell("and").into(), item("Small")]);
    let cells = keyed(vec![("features", features)]);
    assert_eq!(
        text(&layout(&cells, 80, &with_rows(Rows::Lines))),
        vec![
            "╭──────────┬───────────────────╮",
            "│ features │ ╭───────┬──────╮  │",
            "│          │ │ title │ Fast │  │",
            "│          │ ├───────┼──────┤  │",
            "│          │ │ icon  │ ⚡   │  │",
            "│          │ ╰───────┴──────╯  │",
            "│          │ and               │",
            "│          │ ╭───────┬───────╮ │",
            "│          │ │ title │ Small │ │",
            "│          │ ├───────┼───────┤ │",
            "│          │ │ icon  │ ⚡    │ │",
            "│          │ ╰───────┴───────╯ │",
            "╰──────────┴───────────────────╯",
        ]
    );
}

#[test]
fn a_table_with_a_header_column_stacks_without_rules_between_rows() {
    let author = keyed(vec![("name", cell("Aino").into())]);
    let cells = keyed(vec![
        ("title", cell("Notes").into()),
        ("description", cell("A rather long description").into()),
        ("author", Cell::Table(author)),
    ]);
    assert_eq!(
        text(&layout(&cells, 24, &styles())),
        vec![
            "title: Notes",
            "description: A rather",
            "long description",
            "author:",
            "╭──────┬──────╮",
            "│ name │ Aino │",
            "╰──────┴──────╯",
        ]
    );
}

#[test]
fn words_in_a_header_column_stay_whole() {
    let cells = keyed(vec![
        ("description", cell("How the build is set up").into()),
        ("robots", cell("").into()),
    ]);
    assert_eq!(
        text(&layout(&cells, 28, &with_rows(Rows::Lines))),
        vec![
            "╭─────────────┬────────────╮",
            "│ description │ How the    │",
            "│             │ build is   │",
            "│             │ set up     │",
            "├─────────────┼────────────┤",
            "│ robots      │            │",
            "╰─────────────┴────────────╯",
        ]
    );
}

#[test]
fn tables_in_a_stack_stack_together() {
    let stop = |name: &str, km: &str| {
        Cell::Table(keyed(vec![
            ("name", cell(name).into()),
            ("km", cell(km).into()),
        ]))
    };
    // The second table needs 21 cells as a box, the first 18.
    let stops = Cell::Stack(vec![
        stop("Harbour", "0"),
        stop("Lighthouse", "7.5"),
        cell("More to come").into(),
    ]);
    assert_eq!(
        cell_text(&stops.drawn(18, &with_rows(Rows::Lines)).0),
        vec![
            "name: Harbour",
            "km: 0",
            "──────────────────",
            "name: Lighthouse",
            "km: 7.5",
            "──────────────────",
            "More to come",
        ]
    );
    assert_eq!(
        cell_text(&stops.drawn(21, &with_rows(Rows::Lines)).0)[5],
        "╭──────┬────────────╮"
    );
}

#[test]
fn code_in_a_cell_keeps_its_spaces_and_fills_the_column() {
    let fill = Style {
        italic: true,
        ..Style::default()
    };
    let code = Cell::Leaf(Content::Code {
        lines: vec![
            cell("flags:"),
            cell("  opt: 3"),
            cell("  name: a-long-name"),
        ],
        fill: fill.clone(),
    });
    let lines = code.drawn(12, &styles()).0;
    assert_eq!(
        cell_text(&lines),
        vec![
            "flags:      ",
            "  opt: 3    ",
            "  name: a-lo",
            "ng-name     "
        ]
    );
    assert_eq!(lines[0][1], Span::new("      ", fill));
    // It is as wide as its longest line, and would rather not split.
    let cells = keyed(vec![("linux", code)]);
    assert_eq!(
        text(&layout(&cells, 80, &styles()))[1],
        "│ linux │ flags:              │"
    );
}

#[test]
fn lines_go_between_the_body_rows_of_any_table() {
    let cells = table(
        &["City", "Notes"],
        &[&["Helsinki", "Capital"], &["Oulu", "North"]],
    );
    assert_eq!(
        text(&layout(&cells, 80, &with_rows(Rows::Lines))),
        vec![
            "╭──────────┬─────────╮",
            "│ City     │ Notes   │",
            "├──────────┼─────────┤",
            "│ Helsinki │ Capital │",
            "├──────────┼─────────┤",
            "│ Oulu     │ North   │",
            "╰──────────┴─────────╯",
        ]
    );
    // Without them, a header column has no rules either.
    let cells = keyed(vec![("a", cell("1").into()), ("b", cell("2").into())]);
    assert_eq!(
        text(&layout(&cells, 80, &styles())),
        vec!["╭───┬───╮", "│ a │ 1 │", "│ b │ 2 │", "╰───┴───╯"]
    );
}

const STRIPE: Color = Color::Rgb(1, 1, 1);
const PAGE: Color = Color::Rgb(0, 0, 0);

fn stripes() -> Styles {
    with_rows(Rows::Stripes {
        stripe: STRIPE,
        page: PAGE,
    })
}

/// The background of each span of `line`.
fn backgrounds(line: &Line) -> Vec<Option<Color>> {
    line.spans.iter().map(|span| span.style.bg).collect()
}

#[test]
fn stripes_run_across_every_second_body_row() {
    let cells = table(
        &["City", "Notes"],
        &[
            &["Helsinki", "Capital"],
            &["Oulu", "North"],
            &["Turku", "West"],
        ],
    );
    let lines = layout(&cells, 80, &stripes());
    // No rules between the rows.
    assert_eq!(text(&lines).len(), 7);
    for (index, line) in lines.iter().enumerate() {
        let expected = if index == 4 { Some(STRIPE) } else { None };
        // Between the table's own borders, the border between columns
        // included; the outer borders keep the page, as a stripe there
        // would stick out half a cell past the box.
        let bgs = backgrounds(line);
        let (first, last) = (bgs.first().copied(), bgs.last().copied());
        let inside = bgs.get(1..bgs.len().saturating_sub(1)).unwrap_or_default();
        assert_eq!((first, last), (Some(None), Some(None)), "{index}: {line:?}");
        assert!(inside.iter().all(|bg| *bg == expected), "{index}: {line:?}");
    }
}

#[test]
fn stripes_start_afresh_in_a_table_in_a_striped_row() {
    let inner = keyed(vec![("x", cell("1").into()), ("y", cell("2").into())]);
    let cells = keyed(vec![("a", cell("text").into()), ("b", Cell::Table(inner))]);
    let lines = layout(&cells, 80, &stripes());
    assert_eq!(
        text(&lines),
        vec![
            "╭───┬───────────╮",
            "│ a │ text      │",
            "│ b │ ╭───┬───╮ │",
            "│   │ │ x │ 1 │ │",
            "│   │ │ y │ 2 │ │",
            "│   │ ╰───┴───╯ │",
            "╰───┴───────────╯",
        ]
    );
    // The background of each cell of a line.
    let cells = |line: &Line| -> Vec<Option<Color>> {
        (line.spans.iter())
            .flat_map(|span| span.text.chars().map(|_| span.style.bg))
            .collect()
    };
    let (s, p) = (Some(STRIPE), Some(PAGE));
    // The outer row is striped from inside its left border to inside its
    // right one, the inner table's own borders included; inside them
    // the inner table is drawn on the page, its second row striped.
    assert_eq!(
        cells(&lines[3]),
        [None, s, s, s, s, s, s, p, p, p, p, p, p, p, s, s, None]
    );
    assert_eq!(
        cells(&lines[4]),
        [None, s, s, s, s, s, s, s, s, s, s, s, s, s, s, s, None]
    );
    // The inner table's top and bottom borders are on the stripe: its
    // rules are drawn through the middle of their cells, and the page
    // colour behind them would show half a cell outside its box.
    assert_eq!(
        cells(&lines[2]),
        [None, s, s, s, s, s, s, s, s, s, s, s, s, s, s, s, None]
    );
    assert_eq!(
        cells(&lines[5]),
        [None, s, s, s, s, s, s, s, s, s, s, s, s, s, s, s, None]
    );
    assert!(cells(&lines[1]).iter().all(Option::is_none));
}

#[test]
fn indent_starts_the_lines_after_the_first_of_a_cell_two_cells_in() {
    let author = keyed(vec![("name", cell("Aino Virtanen").into())]);
    let cells = keyed(vec![
        (
            "description",
            cell("Drafts notes from merged pull requests").into(),
        ),
        ("notes", cell("one\ntwo").into()),
        ("tags", cell("a, b").into()),
        ("author", Cell::Table(author)),
    ]);
    assert_eq!(
        text(&layout(&cells, 40, &with_rows(Rows::Indent))),
        vec![
            "╭─────────────┬────────────────────────╮",
            "│ description │ Drafts notes from      │",
            "│             │   merged pull requests │",
            "│ notes       │ one                    │",
            "│             │   two                  │",
            "│ tags        │ a, b                   │",
            "│ author      │ ╭──────┬─────────────╮ │",
            "│             │ │ name │ Aino        │ │",
            "│             │ │      │   Virtanen  │ │",
            "│             │ ╰──────┴─────────────╯ │",
            "╰─────────────┴────────────────────────╯",
        ]
    );
}

#[test]
fn indent_leaves_a_stacked_table_as_it_is() {
    let cells = table(
        &["Name", "Notes"],
        &[&["Helsinki", "Capital of Finland since 1812"]],
    );
    assert_eq!(
        layout(&cells, 20, &with_rows(Rows::Indent)),
        layout(&cells, 20, &styles())
    );
}

#[test]
fn underline_marks_the_last_line_of_each_row_but_the_last() {
    let cells = keyed(vec![
        ("a", cell("one two").into()),
        ("b", cell("three").into()),
    ]);
    let rows = Rows::Underline { color: Some(PAGE) };
    let lines = layout(&cells, 13, &with_rows(rows));
    assert_eq!(
        text(&lines),
        [
            "╭───┬───────╮",
            "│ a │ one   │",
            "│   │ two   │",
            "│ b │ three │",
            "╰───┴───────╯"
        ]
    );
    let underlined = |line: &Line| {
        (line.spans.iter())
            .map(|span| span.style.underline != Underline::None)
            .collect::<Vec<_>>()
    };
    // Only row a's last line, between the outer borders.
    let row = underlined(&lines[2]);
    assert!(!row[0] && !row[row.len() - 1], "{:?}", lines[2]);
    assert!(row[1..row.len() - 1].iter().all(|on| *on), "{:?}", lines[2]);
    assert_eq!(lines[2].spans[1].style.underline_color, Some(PAGE));
    for index in [1, 3] {
        assert!(underlined(&lines[index]).iter().all(|on| !on), "{index}");
    }
}

#[test]
fn underline_skips_the_header_line_and_the_last_body_row() {
    let cells = table(&["A", "B"], &[&["1", "2"], &["3", "4"]]);
    let rows = Rows::Underline { color: Some(PAGE) };
    let lines = layout(&cells, 80, &with_rows(rows));
    let underlined = |line: &Line| {
        (line.spans.iter())
            .map(|span| span.style.underline != Underline::None)
            .collect::<Vec<_>>()
    };
    for index in [1, 4] {
        assert!(underlined(&lines[index]).iter().all(|on| !on), "{index}");
    }
    let row = underlined(&lines[3]);
    assert!(!row[0] && !row[row.len() - 1], "{:?}", lines[3]);
    assert!(row[1..row.len() - 1].iter().all(|on| *on), "{:?}", lines[3]);
}

#[test]
fn a_row_that_ends_in_a_table_is_not_underlined_under_its_border() {
    let inner = keyed(vec![("x", cell("1").into()), ("y", cell("2").into())]);
    let cells = keyed(vec![("a", Cell::Table(inner)), ("b", cell("text").into())]);
    let rows = Rows::Underline { color: Some(PAGE) };
    let lines = layout(&cells, 80, &with_rows(rows));
    assert_eq!(
        text(&lines),
        vec![
            "╭───┬───────────╮",
            "│ a │ ╭───┬───╮ │",
            "│   │ │ x │ 1 │ │",
            "│   │ │ y │ 2 │ │",
            "│   │ ╰───┴───╯ │",
            "│ b │ text      │",
            "╰───┴───────────╯",
        ]
    );
    assert_ends_row_around_its_border(&lines[4]);
    // The inner table still underlines its own row x.
    assert!(
        (lines[2].spans.iter()).any(|span| span.style.underline_color.is_some()),
        "{:?}",
        lines[2]
    );
}

/// The inner table's bottom border on `line` closes the row there
/// itself, so only the rest of the line, the key column, is underlined.
fn assert_ends_row_around_its_border(line: &Line) {
    let on = |span: &Span| span.style.underline_color.is_some();
    let border = |span: &Span| span.text.contains(['╰', '┴', '╯', '─']);
    assert!(
        (line.spans.iter())
            .filter(|span| border(span))
            .all(|span| !on(span)),
        "{line:?}"
    );
    // The key column's padding, after the outer left border.
    assert!(on(&line.spans[1]), "{line:?}");
}

/// The last line of the row before the one keyed `next`.
fn end_of_row_before<'a>(lines: &'a [Line], next: &str) -> &'a Line {
    let at = (lines.iter())
        .position(|line| style::text(&line.spans).starts_with(&format!("│ {next} ")))
        .expect("the next row");
    &lines[at - 1]
}

#[test]
fn a_box_after_text_in_a_stacked_table_ends_its_row_around_its_border() {
    let sub = keyed(vec![("k", cell("v").into())]);
    let mid = keyed(vec![
        ("longer key", cell("some text").into()),
        ("sub", Cell::Table(sub)),
    ]);
    let cells = keyed(vec![("r", Cell::Table(mid)), ("s", cell("text").into())]);
    let rows = Rows::Underline { color: Some(PAGE) };
    for max in [20, 24] {
        let lines = layout(&cells, max, &with_rows(rows));
        assert_ends_row_around_its_border(end_of_row_before(&lines, "s"));
    }
}

#[test]
fn a_boxed_stack_last_in_a_stacked_stack_ends_its_row_around_its_border() {
    let wide = keyed(vec![(
        "a very long key name",
        cell("value of some length").into(),
    )]);
    let small = keyed(vec![("k", cell("v").into())]);
    let value = Cell::Stack(vec![
        Cell::Table(wide),
        Cell::Stack(vec![Cell::Table(small)]),
    ]);
    let cells = keyed(vec![("r", value), ("s", cell("text").into())]);
    let rows = Rows::Underline { color: Some(PAGE) };
    for max in [20, 24] {
        let lines = layout(&cells, max, &with_rows(rows));
        assert_ends_row_around_its_border(end_of_row_before(&lines, "s"));
    }
}

#[test]
fn a_row_ending_in_a_box_inside_a_stacked_table_ends_around_its_border() {
    let innermost = keyed(vec![("x", cell("1").into())]);
    let inner = keyed(vec![("targets", Cell::Table(innermost))]);
    let cells = keyed(vec![("a", Cell::Table(inner)), ("b", cell("text").into())]);
    let rows = Rows::Underline { color: Some(PAGE) };
    let lines = layout(&cells, 17, &with_rows(rows));
    assert_eq!(
        text(&lines),
        vec![
            "╭───┬───────────╮",
            "│ a │ targets:  │",
            "│   │ ╭───┬───╮ │",
            "│   │ │ x │ 1 │ │",
            "│   │ ╰───┴───╯ │",
            "│ b │ text      │",
            "╰───┴───────────╯",
        ]
    );
    assert_ends_row_around_its_border(&lines[4]);
}

#[test]
fn a_row_ending_in_a_stacked_table_is_underlined_whatever_its_text() {
    let inner = keyed(vec![("x", cell("╰ bar").into())]);
    let cells = keyed(vec![("a", Cell::Table(inner)), ("b", cell("text").into())]);
    let rows = Rows::Underline { color: Some(PAGE) };
    let lines = layout(&cells, 14, &with_rows(rows));
    // Too narrow for a box, the inner table is stacked: its last line
    // is text, even though it starts as a border would.
    let last = lines
        .iter()
        .rposition(|line| style::text(&line.spans).contains("bar"));
    let last = &lines[last.expect("the inner table's text")];
    assert!(
        (last.spans.iter()).any(|span| span.style.underline_color.is_some()),
        "{last:?}"
    );
}

/// A table of `rows` body rows in three columns, with words to wrap in the
/// middle of it, a row of empty cells, letters of two cells, a cell with a
/// tab and every seventh row short.
fn long_table(rows: usize) -> Grid<Content> {
    let row = |at: usize| -> Vec<String> {
        match at {
            _ if at == rows / 2 => vec![
                format!("row {at} with a cell long enough to wrap in its column"),
                "日本語の文字".to_owned(),
                "a\tb".to_owned(),
            ],
            _ if at % 7 == 3 => vec![format!("{at}")],
            _ if at % 5 == 4 => vec![String::new(), String::new(), String::new()],
            _ => vec![
                format!("{at}"),
                format!("name {at}"),
                "  spaced  ".to_owned(),
            ],
        }
    };
    let cell = |text: &str| -> Cell<Content> {
        match text {
            "" => Cell::from(Vec::new()),
            text => Cell::from(vec![Span::new(text, Style::default())]),
        }
    };
    grid(
        ["Number", "Name", "Notes"]
            .map(|header| vec![Span::new(header, Style::default())])
            .to_vec(),
        (0..rows)
            .map(|at| row(at).iter().map(|text| cell(text)).collect())
            .collect(),
        vec![Alignment::Left, Alignment::Right, Alignment::Center],
    )
}

/// The grid of `cells` with its header row and the body rows `rows` only.
fn part_of(cells: &Grid<Content>, rows: Range<usize>) -> Grid<Content> {
    Grid {
        rows: std::iter::once(cells.rows[0].clone())
            .chain(cells.body()[rows].iter().cloned())
            .collect(),
        ..cells.clone()
    }
}

/// Every way rows are told apart, each with its look.
fn every_rows() -> Vec<Styles> {
    vec![
        styles(),
        with_rows(Rows::Lines),
        with_rows(Rows::Indent),
        with_rows(Rows::Underline {
            color: Some(STRIPE),
        }),
        stripes(),
    ]
}

#[test]
fn a_table_drawn_in_parts_with_the_widths_of_the_whole_is_the_table_drawn_whole() {
    let cells = long_table(23);
    let body = cells.body().len();
    for styles in every_rows() {
        // Boxed, and stacked in a width too narrow for its columns.
        for max in [60, 30, 14] {
            let widths = fit(&Wants::of(&cells), max);
            let (whole, ends) = drawn_table(&cells, max, &styles);
            // Parts of an odd and an even length, and of one row.
            for size in [1, 4, 5] {
                let mut lines = Vec::new();
                for from in (0..body).step_by(size) {
                    let rows = from..(from + size).min(body);
                    let part = Part {
                        first: from == 0,
                        last: rows.end == body,
                        from,
                        body,
                    };
                    let cells = part_of(&cells, rows);
                    let (drawn, part_ends) =
                        drawn_part(&cells, widths.as_deref(), max, &styles, part);
                    assert_eq!(part_ends, part.last && widths.is_some());
                    lines.extend(drawn);
                }
                assert_eq!(
                    lines,
                    whole,
                    "{:?} in {max}, parts of {size}: {:#?}",
                    styles.rows,
                    text(&lines)
                );
            }
            assert_eq!(ends, widths.is_some(), "{max}");
        }
    }
}

#[test]
fn the_heights_of_rows_are_the_lines_they_are_drawn_on() {
    // Headers of plain text, of code that keeps its spaces, and with a
    // superscript at a fraction of the size: a stacked table's labels.
    use crate::typeset::size::{Fraction, TextSize, VerticalAlign};
    let fraction = TextSize::NORMAL.with_fraction(Fraction::new(1, 2).unwrap(), VerticalAlign::Top);
    let superscript = vec![
        Span::new("x", Style::default()),
        Span::new(
            "23456",
            Style {
                size: fraction,
                ..Style::default()
            },
        ),
    ];
    let headers = [
        None,
        Some(code("a  b", Spaces::Keep)),
        Some(code("a  b", Spaces::KeepTogether)),
        Some(superscript),
    ];
    for header in headers {
        let mut cells = long_table(40);
        if let Some(header) = header {
            cells.rows[0][0] = Cell::from(header);
        }
        heights_are_drawn_lines(&cells);
    }
}

/// The heights `Heights` gives the rows of `cells` are the lines they are
/// drawn on, in every way rows are told apart and at widths boxed and
/// stacked.
fn heights_are_drawn_lines(cells: &Grid<Content>) {
    let body = cells.body().len();
    for styles in every_rows() {
        for max in [60, 30, 22, 20, 14] {
            let widths = fit(&Wants::of(cells), max);
            let heights = Heights::new(&cells.rows[0], 3, widths.as_deref(), max, &styles);
            for (index, row) in cells.body().iter().enumerate() {
                let part = Part {
                    first: false,
                    last: false,
                    from: index,
                    body,
                };
                let one = part_of(cells, index..index + 1);
                let drawn = drawn_part(&one, widths.as_deref(), max, &styles, part).0;
                let texts: Vec<String> = (0..3)
                    .map(|column| match row.get(column) {
                        Some(Cell::Leaf(Content::Text(spans))) => style::text(spans),
                        _ => String::new(),
                    })
                    .collect();
                let measured = heights.before(index)
                    + heights.row(
                        texts
                            .iter()
                            .enumerate()
                            .map(|(column, text)| heights.cell(column, CellText::Text(text))),
                    );
                assert_eq!(
                    measured,
                    drawn.len(),
                    "{:?} in {max}, row {index}: {:#?}",
                    styles.rows,
                    text(&drawn)
                );
                let spans = heights.before(index)
                    + heights.row((0..3).map(|column| {
                        let spans = match row.get(column) {
                            Some(Cell::Leaf(Content::Text(spans))) => spans.clone(),
                            _ => Vec::new(),
                        };
                        heights.cell(column, CellText::Spans(spans))
                    }));
                assert_eq!(
                    spans,
                    drawn.len(),
                    "{:?} in {max}, row {index}",
                    styles.rows
                );
            }
        }
    }
}

#[test]
fn the_wants_of_a_table_are_those_of_its_parts_taken_together() {
    let cells = long_table(23);
    let mut wants = Wants::of(&part_of(&cells, 0..5));
    wants.widen(&Wants::of(&part_of(&cells, 5..23)));
    assert_eq!(wants, Wants::of(&cells));
    // A cell that is plain text asks for what the cell made of it asks for.
    let mut texts = Wants::new(3);
    for row in &cells.rows {
        for (column, cell) in row.iter().enumerate() {
            let Cell::Leaf(Content::Text(spans)) = cell else {
                continue;
            };
            let text = style::text(spans);
            texts.add_text(column, &text, || spans.clone());
        }
    }
    assert_eq!(texts, Wants::of(&cells));
    assert_eq!(fit(&texts, 40), fit(&Wants::of(&cells), 40));
}

#[test]
fn a_text_alone_asks_for_what_its_span_asks_for() {
    // Plain, wide and joined letters, spaces of every kind, and the
    // characters a span shows otherwise: a tab as a space, a control as a
    // replacement character.
    let texts = [
        "",
        " ",
        "a  b",
        "  lead",
        "日本語 の文字",
        "👨\u{200d}👩\u{200d}👧 x",
        "e\u{301}e",
        "a\u{a0}b",
        "a\u{200b}b",
        "\u{3000}x",
        "tab\there",
        "\ttabs\t\tat the ends\t",
        "bell\u{7}",
        "esc\u{1b}[31mred",
        "del\u{7f}x",
        "nul\u{0}",
        "a\u{85}b",
        "\u{feff}x",
        "averyveryverylongwordwithoutspaces",
        "short words\tand a tab",
    ];
    for text in texts {
        let mut alone = Wants::new(1);
        alone.add_text(0, text, || unreachable_spans(text));
        let mut drawn = Wants::new(1);
        let spans = match text {
            "" => Vec::new(),
            text => vec![Span::new(text, Style::default())],
        };
        drawn.add(0, &Cell::from(spans));
        assert_eq!(alone, drawn, "{text:?}");
    }
}

/// The spans of `text`, which a text without a line break is measured
/// without.
fn unreachable_spans(text: &str) -> Vec<Span> {
    assert!(text.contains('\n'), "made the spans of {text:?}");
    vec![Span::new(text, Style::default())]
}

#[test]
fn a_cell_shows_a_tab_as_a_space_and_other_controls_as_replacements() {
    assert_eq!(shown_as_span("a\tb\nc\x1b"), "a b\u{fffd}c\u{fffd}");
}

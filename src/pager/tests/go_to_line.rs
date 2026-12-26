//! Going to a line by its number: `:12` and Enter, typed after the colon, puts
//! line 12 of the file at the top of the window, or the row or block that the
//! line is in; a number past the end, or of a line that is not shown, says so
//! and leaves the view where it was.

use super::files::{show_files, two_files};
use super::reading::{WINDOW, reading};
use super::sidebar::{document_of, run_on_harness};
use super::*;
use crate::session::step::harness::Harness;
use crate::typeset::inputs::FrontMatterStyle;
use crate::typeset::model::{Block, File};
use crate::typeset::parse::{csv, file, parse};
use crate::typeset::position::Pos;
use crate::typeset::source_lines::{self, LineAt};
use crate::typeset::source_rows::Separator;

/// The last screen of `document` in a window of 40 × 6 with the reads `keys`.
fn last_screen(document: &Document, keys: &[&[u8]]) -> Vec<String> {
    let mut terminal = Fake::new(40, 6, keys);
    show(document, &mut terminal);
    terminal.screens().pop().expect("a screen")
}

/// [`last_screen`] with `inputs` of a terminal of 80 × 10.
fn last_with(document: &Document, mut inputs: Inputs, keys: &[&[u8]]) -> Vec<String> {
    let mut terminal = Fake::new(80, 10, keys);
    run_document(
        document,
        &mut inputs,
        Options::new(SearchCase::Smart),
        &mut terminal,
    );
    terminal.screens().pop().expect("a screen")
}

fn text_of(count: usize) -> Document {
    let source: String = (1..=count).map(|n| format!("line {n}\n")).collect();
    file(&source, None)
}

/// A header and `rows` rows that name their line of the file.
fn table_of(rows: usize) -> String {
    let body: String = (2..=rows + 1).map(|n| format!("row{n:03},x\n")).collect();
    format!("name,x\n{body}")
}

fn comma(source: &str) -> Document {
    csv::parse(source, Separator::Comma).expect("narrow")
}

#[test]
fn a_line_of_a_text_file_comes_to_the_top_of_the_window() {
    let screen = last_screen(&text_of(50), &[b":30\r"]);
    assert_eq!(top_row_of(&screen), "line 30", "{screen:#?}");
}

#[test]
fn an_empty_line_and_a_wrapped_line_come_to_the_top() {
    let long = "w ".repeat(60);
    let body: String = (1..=20).map(|n| format!("line {n}\n")).collect();
    let document = file(&format!("one\n\n{long}\n{body}"), None);
    let empty = last_screen(&document, &[b":2\r"]);
    assert_eq!(top_row_of(&empty), "", "{empty:#?}");
    assert!(unstyled(&empty[1]).contains("w w"), "{empty:#?}");
    let wrapped = last_screen(&document, &[b"G", b":3\r"]);
    assert!(top_row_of(&wrapped).starts_with("w w"), "{wrapped:#?}");
}

#[test]
fn a_line_far_into_a_long_file_whose_layout_goes_on_is_reached() {
    let screen = last_screen(&text_of(60_000), &[b":50000\r", b"", b""]);
    assert_eq!(top_row_of(&screen), "line 50000", "{screen:#?}");
}

#[test]
fn a_csv_goes_to_the_row_of_the_line_and_line_one_is_the_header() {
    let document = comma(&table_of(60));
    let screen = last_screen(&document, &[b":30\r"]);
    assert!(screen_text(&screen).contains("row030"), "{screen:#?}");
    assert!(!screen_text(&screen).contains("row028"), "{screen:#?}");
    let header = last_screen(&document, &[b"G", b":1\r"]);
    assert!(screen_text(&header).contains("name"), "{header:#?}");
    assert!(screen_text(&header).contains("row002"), "{header:#?}");
}

#[test]
fn a_row_of_empty_cells_is_gone_to() {
    let source = table_of(40).replace("row020,x\n", ",\n");
    let document = comma(&source);
    let inputs = [
        Inputs::new(Capabilities::ansi(80)),
        Inputs {
            reading: Some(reading()),
            ..Inputs::new(Capabilities::kitty_with_cells(80))
        },
    ];
    for inputs in inputs {
        let is_text = inputs.reading.is_none();
        let screen = last_with(&document, inputs, &[b":20\r"]);
        assert!(!screen_text(&screen).contains("not shown"), "{screen:#?}");
        if is_text {
            // The empty row's line is on the top row, the next one under it.
            assert!(!unstyled(&screen[0]).contains("row"), "{screen:#?}");
            assert!(unstyled(&screen[1]).contains("row021"), "{screen:#?}");
        }
    }
}

#[test]
fn a_row_of_empty_cells_in_a_run_of_them_is_gone_to_also_far_down() {
    // Lines 20 to 22 of a short file, and 30000 to 30002 of a long one, whose
    // layout has not reached them.
    for (rows, first) in [(60, 20), (40_000, 30_000)] {
        let mut source = table_of(rows);
        for line in first..first + 3 {
            source = source.replace(&format!("row{line:03},x\n"), ",\n");
        }
        let document = comma(&source);
        for line in first..first + 3 {
            let asked = format!(":{line}\r");
            let screen = last_screen(&document, &[asked.as_bytes(), b"", b""]);
            let after = first + 3 - line;
            assert!(
                unstyled(&screen[after]).contains(&format!("row{:03}", first + 3)),
                "{line} {screen:#?}"
            );
            assert!(!unstyled(&screen[0]).contains("row"), "{line} {screen:#?}");
        }
    }
}

#[test]
fn a_row_that_reading_mode_leaves_out_of_a_long_csv_is_not_shown_and_the_view_stays() {
    let document = csv::parse_at_most(&table_of(40), Separator::Comma, 20).expect("narrow");
    let inputs = || Inputs {
        reading: Some(reading()),
        ..Inputs::new(Capabilities::kitty_with_cells(80))
    };
    let before = last_with(&document, inputs(), &[b""]);
    let after = last_with(&document, inputs(), &[b":30\r"]);
    assert!(
        screen_text(&after).contains("line 30 is not shown"),
        "{after:#?}"
    );
    assert_eq!(screen_above(&after, 10), screen_above(&before, 10));
}

#[test]
fn a_line_of_markdown_goes_to_its_block_in_text_mode() {
    let source = "# One\n\nalpha\n\n## Two\n\n- item a\n- item b\n\n> quoted\n\n\
                  ```\ncode\ncode\n```\n\nend 1\n\nend 2\n\nend 3\n\nend 4\n\nend 5\n";
    let document = parse(source);
    for (keys, top) in [
        (&b":8\r"[..], "• item b"),
        (b":10\r", "│ quoted"),
        (b":14\r", "╭"),
        (b":17\r", "end 1"),
    ] {
        let screen = last_screen(&document, &[keys]);
        let shown = top_row_of(&screen);
        let code = top == "╭";
        assert!(
            shown.starts_with(top) || code && screen_text(&screen[..3]).contains("code"),
            "{keys:?} {screen:#?}"
        );
    }
}

#[test]
fn a_line_of_markdown_goes_to_its_block_in_reading_mode() {
    let source: String = (1..=30)
        .map(|n| format!("## Heading {n}\n\ntext\n\n"))
        .collect();
    let mut harness = Harness::new(&source, WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .reading(reading());
    // Heading 11 is on line 41, the 21st block.
    harness.keys(b":41\r");
    let top = harness.view().top();
    let heading = harness.laid().map().line_of(&Pos::block(0, &[20]));
    assert_eq!(Some(top), heading);
}

#[test]
fn a_text_file_and_a_csv_are_gone_to_in_reading_mode() {
    for document in [text_of(200), comma(&table_of(200))] {
        let LineAt::Text(range) = source_lines::find(&document, 0, 150) else {
            panic!("a line of text");
        };
        let mut harness = Harness::new("", WINDOW)
            .document(document)
            .caps(Capabilities::kitty_with_cells(WINDOW.0))
            .reading(reading());
        harness.keys(b":150\r").idle();
        assert!(!harness.seen().last().unwrap().text().contains("not shown"));
        let top = harness.view().top();
        let line = harness.laid().map().line_of(&range.start);
        assert_eq!(Some(top), line);
    }
}

#[test]
fn a_line_of_a_rule_is_gone_to() {
    let before: String = (1..=10).map(|n| format!("p{n}\n\n")).collect();
    let after: String = (1..=10).map(|n| format!("q{n}\n\n")).collect();
    let document = parse(&format!("{before}---\n\n{after}"));
    let screen = last_screen(&document, &[b":21\r"]);
    assert!(!screen_text(&screen).contains("not shown"), "{screen:#?}");
    assert!(unstyled(&screen[0]).contains('─'), "{screen:#?}");
}

#[test]
fn a_rule_in_a_quote_of_reading_mode_goes_to_what_comes_after_it() {
    let after: String = (1..=30).map(|n| format!("> after {n}\n>\n")).collect();
    let before: String = (1..=30).map(|n| format!("p{n}\n\n")).collect();
    let source = format!("{before}> quoted\n>\n> ---\n>\n{after}");
    let mut harness = Harness::new(&source, WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .reading(reading());
    // Line 63 is the rule.
    harness.keys(b":63\r");
    assert!(!harness.seen().last().unwrap().text().contains("not shown"));
    let top = harness.view().top();
    let map = harness.laid().map();
    let quoted = map.line_of(&Pos::block(0, &[30, 0]));
    let next = map.line_of(&Pos::block(0, &[30, 2]));
    assert!(
        quoted < Some(top) && Some(top) <= next,
        "{quoted:?} {top} {next:?}"
    );
}

#[test]
fn a_line_jump_wins_over_a_g_that_still_waits_for_the_layout() {
    // `G` and the number in one read, in a long document of reading mode
    // whose layout has not reached the end.
    let source: String = (1..=3000)
        .map(|n| format!("## Heading {n}\n\ntext\n\n"))
        .collect();
    let mut harness = Harness::new(&source, WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .reading(reading());
    harness.seen();
    assert!(!harness.laid().is_whole());
    harness.keys(b"G:41\r").idle().idle();
    let top = harness.view().top();
    let heading = harness.laid().map().line_of(&Pos::block(0, &[20]));
    assert_eq!(Some(top), heading);
}

#[test]
fn a_line_jump_brings_the_scrolled_contents_bar_back_to_its_entry() {
    let source: String = (1..=40)
        .map(|n| format!("# Head {n}\n\ntext\n\n"))
        .collect();
    // The wheel scrolls the bar away from the current entry, and the jump to
    // the line on the top row, which moves nothing, brings the bar back.
    let wheel = wheel_down(5, 5);
    let bar = |keys: &[&[u8]]| -> String {
        let pager = PagerSettings::new(SearchCase::Smart);
        let screens = run_on_harness(&source, 120, pager, keys, &[]);
        let rows = &screens.0.last().unwrap().rows;
        rows[..rows.len() - 1]
            .iter()
            .map(|row| row.cells.iter().take(30).map(|c| c.text.as_str()).collect())
            .collect::<Vec<String>>()
            .join("\n")
    };
    let first = bar(&[b""]);
    assert_ne!(bar(&[&wheel, &wheel]), first, "scrolled");
    assert_eq!(bar(&[&wheel, &wheel, b":1\r"]), first);
}

#[test]
fn a_number_past_the_last_line_says_so_and_the_view_stays() {
    let inputs = Inputs::new(Capabilities::ansi(80));
    let screen = last_with(&text_of(50), inputs, &[b"j", b":900\r"]);
    assert!(
        screen_text(&screen).contains("no line 900, the last is 50"),
        "{screen:#?}"
    );
    assert_eq!(top_row_of(&screen), "line 2", "{screen:#?}");
}

#[test]
fn an_image_has_no_lines_to_go_to() {
    let document = Document::new(vec![Block::ImageFile("a.png".into())]);
    let screen = last_screen(&document, &[b":1\r"]);
    assert!(
        screen_text(&screen).contains("no lines to go to"),
        "{screen:#?}"
    );
}

#[test]
fn a_line_of_hidden_front_matter_is_not_shown_and_as_code_it_is_the_start() {
    let body: String = (1..=30).map(|n| format!("p{n}\n\n")).collect();
    let document = parse(&format!("---\ntitle: Secret\n---\n\n{body}"));
    let inputs = |front_matter| Inputs {
        front_matter,
        ..Inputs::new(Capabilities::ansi(80))
    };
    let hidden = last_with(
        &document,
        inputs(FrontMatterStyle::Hide),
        &[b"jjjj", b":2\r"],
    );
    assert!(
        screen_text(&hidden).contains("line 2 is not shown"),
        "{hidden:#?}"
    );
    assert_eq!(top_row_of(&hidden), "p3", "{hidden:#?}");
    let read = Inputs {
        reading: Some(reading()),
        front_matter: FrontMatterStyle::Code,
        ..Inputs::new(Capabilities::kitty_with_cells(80))
    };
    let read = last_with(&document, read, &[b"G", b":2\r"]);
    assert!(!screen_text(&read).contains("not shown"), "{read:#?}");
    let code = last_with(&document, inputs(FrontMatterStyle::Code), &[b"G", b":2\r"]);
    assert!(!screen_text(&code).contains("not shown"), "{code:#?}");
    assert!(unstyled(&code[1]).contains("title: Secret"), "{code:#?}");
}

#[test]
fn the_number_is_of_the_file_the_status_line_names_also_again() {
    // The last file is short, so the view is held at the end with the first
    // file's lines on top; the number is still of the last file.
    let files: Vec<File> = [("a.md", 20), ("b.md", 2)]
        .into_iter()
        .map(|(name, count)| File {
            name: name.to_owned(),
            document: numbers(count).into(),
        })
        .collect();
    let mut terminal = Fake::new(40, 10, &[b":n", b":3\r", b":12\r"]);
    show_files(&files, &mut terminal);
    let screen = terminal.screens().pop().unwrap();
    assert!(
        screen_text(&screen).contains("no line 12, the last is 4"),
        "{screen:#?}"
    );
}

#[test]
fn a_line_of_a_file_among_several_is_gone_to() {
    let mut terminal = Fake::new(40, 6, &[b":n", b":5\r"]);
    show_files(&two_files(), &mut terminal);
    let screen = terminal.screens().pop().unwrap();
    // The file's header stays on the top row, and the line is under it.
    assert!(unstyled(&screen[1]).contains("Line 3"), "{screen:#?}");
}

#[test]
fn backspace_goes_back_to_where_the_line_was_asked_from() {
    let document = text_of(50);
    let jumped = last_screen(&document, &[b"jj", b":30\r"]);
    assert_eq!(top_row_of(&jumped), "line 30", "{jumped:#?}");
    let screen = last_screen(&document, &[b"jj", b":30\r", b"\x7f"]);
    assert_eq!(top_row_of(&screen), "line 3", "{screen:#?}");
    // Two jumps come back in order.
    let screen = last_screen(&document, &[b":10\r", b":30\r", b"\x7f", b"\x7f"]);
    assert_eq!(top_row_of(&screen), "line 1", "{screen:#?}");
}

#[test]
fn from_the_contents_bar_the_focus_goes_to_the_document_and_the_way_back_is_from_before() {
    let source: String = (1..=12)
        .map(|n| format!("# Head {n}\n\nbody {n}\n\ntext\n\n"))
        .collect();
    let pager = PagerSettings {
        toc_preview: true,
        ..PagerSettings::new(SearchCase::Smart)
    };
    // The focus to the bar, a preview of the second heading, then line 43,
    // `# Head 8`, and Escape, which has nothing to put back.
    let keys: &[&[u8]] = &[b"t", b"j", b":43\r", b"\x1b"];
    let screens = run_on_harness(&source, 120, pager, keys, &[]);
    let last = document_of(screens.0.last().unwrap());
    assert!(last.lines().next().unwrap().contains("Head 8"), "{last}");
    // The keys scroll the document again, and Backspace goes back to before
    // the visit to the bar, not to the preview.
    let keys: &[&[u8]] = &[b"t", b"j", b":43\r", b"j", b"\x7f"];
    let screens = run_on_harness(&source, 120, pager, keys, &[]);
    let last = document_of(screens.0.last().unwrap());
    assert!(last.lines().next().unwrap().contains("Head 1"), "{last}");
    let scrolled = document_of(&screens.0[screens.0.len() - 2]);
    assert!(
        !scrolled.lines().next().unwrap().contains("Head 8"),
        "{scrolled}"
    );
}

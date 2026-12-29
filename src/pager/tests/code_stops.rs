//! Code blocks as stops of Tab.

use super::reading::{WINDOW, reading};
use super::*;
use crate::session::step::harness::Harness;
use crate::typeset::color::Color;
use crate::typeset::position::Pos;
use crate::typeset::reading::page::Wide;

const TAB: &[u8] = b"\t";
const BACK_TAB: &[u8] = b"\x1b[Z";

/// Two links with a code block between them.
const BETWEEN: &str = "A [first](https://one.example/) link.\n\n```sh\nmake build\nmake check\n```\n\n\
     A [second](https://two.example/) link.\n";

/// The harness on `source` in a window of `window`, in text or in reading
/// mode, with the first frame drawn.
fn harness(source: &str, window: (u16, u16), in_pages: bool) -> Harness {
    harness_on(source, window, in_pages, (10, 20))
}

/// [`harness`] on a terminal whose cells are `cell` pixels.
fn harness_on(source: &str, window: (u16, u16), in_pages: bool, cell: (u16, u16)) -> Harness {
    let caps = Capabilities {
        cell_pixels: Some(cell),
        ..Capabilities::kitty(window.0)
    };
    let mut harness = Harness::new(source, window).caps(caps);
    if in_pages {
        harness = harness.reading(reading());
    }
    harness.seen();
    harness
}

/// The status line of the last frame, a window `rows` high.
fn status(harness: &mut Harness, rows: u16) -> String {
    harness.seen().last().expect("a frame").row(rows)
}

#[test]
fn tab_stops_at_a_code_block_between_two_links() {
    for in_pages in [false, true] {
        let rows = WINDOW.1;
        let mut harness = harness(BETWEEN, WINDOW, in_pages);
        let mut told = Vec::new();
        for keys in [TAB, TAB, TAB, BACK_TAB] {
            harness.keys(keys);
            told.push(status(&mut harness, rows));
        }
        let expected = [
            "https://one.example/",
            "make build",
            "https://two.example/",
            "make build",
        ];
        for (line, expected) in told.iter().zip(expected) {
            assert!(line.contains(expected), "{in_pages}: {told:#?}");
        }
    }
}

#[test]
fn the_selected_code_block_is_lighter_in_the_text_layout() {
    let caps = Capabilities {
        foreground: Some(Color::Rgb(200, 200, 200)),
        background: Some(Color::Rgb(0, 0, 0)),
        ..Capabilities::kitty(WINDOW.0)
    };
    let mut harness = Harness::new(BETWEEN, WINDOW).caps(caps);
    // The style of the first letter of the code, on the screen.
    let style = |harness: &mut Harness| {
        let seen = harness.seen();
        let screen = seen.last().expect("a frame");
        let row = (screen.rows.iter()).find_map(|row| {
            let at = row.cells.windows(10).position(|cells| {
                cells
                    .iter()
                    .map(|cell| cell.text.as_str())
                    .collect::<String>()
                    == "make build"
            })?;
            Some(row.cells[at].style.clone())
        });
        row.expect("the code")
    };
    let plain = style(&mut harness);
    for keys in [TAB, TAB] {
        harness.keys(keys);
    }
    let selected = style(&mut harness);
    assert_ne!(selected.bg, plain.bg);
    assert!(!selected.reverse && selected.fg == plain.fg);
}

#[test]
fn tab_stops_at_a_code_block_where_links_are_no_stops() {
    // As in xterm in text mode, B49: the text shows no hyperlinks, so links
    // are no stops.
    let caps = Capabilities {
        hyperlinks: false,
        ..Capabilities::kitty(80)
    };
    let mut harness = Harness::new(BETWEEN, WINDOW).caps(caps);
    for keys in [TAB, TAB] {
        harness.keys(keys);
        let told = status(&mut harness, WINDOW.1);
        assert!(told.contains("make build"), "{told:?}");
    }
}

#[test]
fn the_status_line_shows_the_first_line_of_the_code_that_is_not_blank() {
    let long = "x".repeat(300);
    let source = format!("```\n\n   \n\t{long}\nsecond\n```\n");
    let mut harness = harness(&source, (400, 24), false);
    harness.keys(TAB);
    let told = status(&mut harness, 24);
    // Without its indentation, and cut at 200 characters.
    assert!(told.contains(&format!(" {} ", "x".repeat(200))), "{told:?}");
    assert!(!told.contains(&"x".repeat(201)), "{told:?}");
    assert!(!told.contains("second"), "{told:?}");
}

/// `before` paragraphs, then a code block of `lines` lines, then as many
/// paragraphs.
fn around(before: usize, lines: usize) -> String {
    let filler: String = (0..before).map(|n| format!("Paragraph {n}\n\n")).collect();
    let code: String = (0..lines).map(|n| format!("line {n}\n")).collect();
    format!("{filler}```\n{code}```\n\n{filler}")
}

/// The rows of the box of the block that is block `number` of the harness's
/// document.
fn box_of(harness: &mut Harness, number: usize) -> std::ops::Range<usize> {
    let laid = harness.laid();
    let at = Pos::block(0, &[number]);
    (laid.map().code_box(laid.lines(), &at)).expect("a box")
}

#[test]
fn tab_shows_the_whole_box_of_a_code_block_top_row_and_all() {
    for in_pages in [false, true] {
        // The first line of code is on the last row of the window, the
        // bottom row of the box below it.
        let source = around(3, 3);
        let mut harness = harness(&source, (80, 10), in_pages);
        harness.keys(TAB);
        let block = box_of(&mut harness, 3);
        let visible = harness.view().visible();
        assert!(
            visible.start <= block.start && block.end <= visible.end,
            "{in_pages}: {block:?} in {visible:?}"
        );
    }
}

/// The rows that any of the box of block `number` is on, the ones it covers
/// only in part too.
fn reach_of(harness: &mut Harness, number: usize) -> std::ops::Range<usize> {
    let laid = harness.laid();
    let at = Pos::block(0, &[number]);
    let found = laid.map().code_box_and_reach(laid.lines(), &at);
    found.expect("a box").1
}

/// Scrolls with `j` until `there` holds for the view.
fn scroll_until(harness: &mut Harness, there: impl Fn(&std::ops::Range<usize>) -> bool) {
    for _ in 0..60 {
        if there(&harness.view().visible()) {
            return;
        }
        harness.keys(b"j");
    }
    panic!("never there");
}

#[test]
fn tab_shows_the_edges_of_a_box_that_end_part_of_the_way_into_a_row() {
    // In reading mode a box starts and ends between rows: with the window's
    // first or last row at the box's first or last whole one, the frame and
    // the icon are partly off the screen.
    let tail: String = (0..20).map(|n| format!("Tail {n}\n\n")).collect();
    let mut parts = [0, 0];
    for (in_pages, cell) in [(false, 20), (true, 20), (true, 17)] {
        for before in 6..10 {
            for (edge, lines) in [(0, 3), (1, 3), (0, 30)] {
                let what = format!("{in_pages} {cell} {before} {edge} {lines}");
                let source = format!("{}{tail}", around(before, lines));
                let mut harness = harness_on(&source, (80, 10), in_pages, (8, cell));
                let block = box_of(&mut harness, before);
                let reach = reach_of(&mut harness, before);
                match edge {
                    0 => scroll_until(&mut harness, |view| view.start == block.start),
                    _ => scroll_until(&mut harness, |view| view.end == block.end),
                }
                harness.keys(TAB);
                let view = harness.view().visible();
                if edge == 0 {
                    parts[0] += usize::from(reach.start < block.start);
                    assert_eq!(view.start, reach.start, "{what}: {reach:?}");
                } else {
                    parts[1] += usize::from(reach.end > block.end);
                    assert!(reach.end <= view.end, "{what}: {reach:?} {view:?}");
                }
                // A block that is all in view stays where it is.
                if reach.len() <= view.len() {
                    harness.keys(TAB);
                    assert_eq!(harness.view().visible(), view, "{what}");
                }
            }
        }
    }
    assert!(parts[0] > 0 && parts[1] > 0, "{parts:?}");
}

#[test]
fn tab_shows_a_code_block_taller_than_the_window_from_its_top_row() {
    for in_pages in [false, true] {
        let source = around(5, 30);
        let mut harness = harness(&source, (80, 10), in_pages);
        harness.keys(TAB);
        let block = box_of(&mut harness, 5);
        assert_eq!(harness.view().top(), block.start, "{in_pages}");
        let told = status(&mut harness, 10);
        assert!(told.contains("line 0"), "{in_pages}: {told:?}");
    }
}

#[test]
fn tab_leaves_a_wide_block_where_the_reader_scrolled_it() {
    let source = format!(
        "A [first](https://one.example/) link.\n\n```\n{}\n```\n",
        "wide ".repeat(60)
    );
    let mut harness = Harness::new(&source, WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .reading(crate::typeset::reading::engine::Reading {
            wide: Wide::Scroll,
            ..reading()
        });
    harness.seen();
    harness.keys(b"\x1b[C");
    let (scrolled, _) = harness.state().document().bands.scrolled_and_selected();
    assert!(!scrolled.is_empty(), "the block is scrolled");
    for keys in [TAB, TAB] {
        harness.keys(keys);
    }
    assert!(status(&mut harness, WINDOW.1).contains("wide wide"));
    let (after, _) = harness.state().document().bands.scrolled_and_selected();
    assert_eq!(after, scrolled);
}

#[test]
fn the_selected_code_block_stays_after_a_reload_that_adds_lines_above() {
    for in_pages in [false, true] {
        let source = "```\nalpha\n```\n\n```\nomega\n```\n";
        let caps = Capabilities::kitty_with_cells(WINDOW.0);
        let mut harness = Harness::new(source, WINDOW).caps(caps).reloadable();
        if in_pages {
            harness = harness.reading(reading());
        }
        harness.keys(TAB);
        harness.keys(TAB);
        assert!(
            status(&mut harness, WINDOW.1).contains("omega"),
            "{in_pages}"
        );
        let added = format!("Added above.\n\nAnd more.\n\n{source}");
        harness.edit(&added).keys(b"r");
        let told = status(&mut harness, WINDOW.1);
        assert!(told.contains("omega"), "{in_pages}: {told:?}");
    }
}

const COPY: &[u8] = b"c";
const ENTER: &[u8] = b"\r";

#[test]
fn c_copies_the_selected_code_block() {
    for in_pages in [false, true] {
        let mut harness = harness(BETWEEN, WINDOW, in_pages);
        for keys in [TAB, TAB, COPY] {
            harness.keys(keys);
        }
        assert_eq!(harness.copied(), ["make build\nmake check"], "{in_pages}");
        let told = status(&mut harness, WINDOW.1);
        assert!(told.contains("copied 2 lines"), "{in_pages}: {told:?}");
    }
}

#[test]
fn enter_copies_the_selected_code_block() {
    for in_pages in [false, true] {
        let mut harness = harness(BETWEEN, WINDOW, in_pages);
        for keys in [TAB, TAB, ENTER] {
            harness.keys(keys);
        }
        assert_eq!(harness.copied(), ["make build\nmake check"], "{in_pages}");
    }
}

#[test]
fn c_with_nothing_selected_takes_the_first_code_block_on_the_screen() {
    for in_pages in [false, true] {
        let mut harness = harness(BETWEEN, WINDOW, in_pages);
        harness.keys(COPY);
        assert_eq!(harness.copied(), ["make build\nmake check"], "{in_pages}");
    }
}

#[test]
fn c_takes_a_code_block_of_which_only_the_top_row_shows() {
    for in_pages in [false, true] {
        // Text after the block, so that the view can scroll until the top row
        // of the box is its last row.
        let tail: String = (0..20).map(|n| format!("Tail {n}\n\n")).collect();
        let source = format!("{}{tail}", around(8, 3));
        let mut harness = harness(&source, (80, 10), in_pages);
        let block = box_of(&mut harness, 8);
        // Scrolls down until the top row of the box is the last one shown.
        for _ in 0..40 {
            if harness.view().visible().end == block.start + 1 {
                break;
            }
            harness.keys(b"j");
        }
        assert_eq!(harness.view().visible().end, block.start + 1, "{in_pages}");
        harness.keys(COPY);
        assert_eq!(harness.copied(), ["line 0\nline 1\nline 2"], "{in_pages}");
    }
}

/// What `c` copies from the block of `source`, the only block of it.
fn copied_by_c(source: &str) -> String {
    let mut harness = harness(source, WINDOW, false);
    harness.keys(COPY);
    assert_eq!(harness.copied().len(), 1, "{source:?}");
    harness.copied()[0].clone()
}

#[test]
fn c_copies_the_code_exactly_as_the_document_has_it() {
    let cases = [
        // Tabs and spaces inside a line stay as they are.
        ("```\na\tb\n  c\n```\n", "a\tb\n  c"),
        // Hidden characters and direction controls too: kiri judges nothing.
        (
            "```\nabc\u{202e}def\u{200b}\n```\n",
            "abc\u{202e}def\u{200b}",
        ),
        ("```\nesc \u{1b}[0m end\n```\n", "esc \u{1b}[0m end"),
        // Text in other scripts.
        ("```\n中文 and مرحبا\n```\n", "中文 and مرحبا"),
        // Only the last line break is left out: a blank last line stays.
        ("```\na\n\n```\n", "a\n"),
        // The parser makes a line break of `\r\n` a `\n`, before the copy.
        ("```\na\r\nb\r\n```\n", "a\nb"),
        // A NUL stays as it is, though CommonMark would make it a replacement
        // character.
        ("```\na\u{0}b\n```\n", "a\u{0}b"),
        // A lone CR is a line break, as a CRLF is.
        ("```\na\rb\n```\n", "a\nb"),
        // A `<pre>` block is code, its text as written and not as HTML.
        ("<pre>\nin pre\n</pre>\n", "in pre"),
    ];
    for (source, expected) in cases {
        assert_eq!(copied_by_c(source), expected, "{source:?}");
    }
}

#[test]
fn c_copies_a_long_line_whole_though_the_window_wraps_it() {
    let long = "word ".repeat(60);
    let source = format!("```\n{long}\n```\n");
    let mut harness = harness(&source, (40, 12), false);
    harness.keys(COPY);
    assert_eq!(harness.copied(), [long]);
}

#[test]
fn c_on_a_code_block_is_one_copy_of_one_sequence() {
    let mut harness = harness("```\none\n```\n", WINDOW, false);
    harness.keys(COPY);
    assert_eq!(harness.copied(), ["one"]);
    assert_eq!(
        harness
            .effects()
            .iter()
            .filter(|kind| **kind == "copy")
            .count(),
        1
    );
}

#[test]
fn c_copies_a_whole_file_alone_and_a_block_after_it_once_selected() {
    use crate::typeset::model::{Block, Document};
    let block = |code: &str, whole_file| Block::CodeBlock {
        language: None,
        code: code.into(),
        whole_file,
    };
    let document = Document::new(vec![
        block("file one\nfile two\n", true),
        block("block\n", false),
    ]);
    let mut harness = Harness::new("", WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .document(document);
    harness.seen();
    // Nothing selected: the whole file is the first code on the screen.
    harness.keys(COPY);
    assert_eq!(harness.copied(), ["file one\nfile two"]);
    // A whole file is no stop, so Tab selects the block, and `c` copies it.
    harness.keys(TAB);
    harness.keys(COPY);
    assert_eq!(harness.copied(), ["file one\nfile two", "block"]);
}

#[test]
fn c_over_the_limit_reports_it_and_copies_nothing() {
    let line = format!("{}\n", "x".repeat(63));
    let source = format!("```\n{}```\n", line.repeat(8193));
    let mut harness = harness(&source, WINDOW, false);
    harness.keys(COPY);
    assert!(harness.copied().is_empty());
    let told = status(&mut harness, WINDOW.1);
    assert!(told.contains("too long to copy (over 512 KiB)"), "{told:?}");
}

#[test]
fn c_in_the_search_prompt_is_a_letter() {
    let mut harness = harness(BETWEEN, WINDOW, false);
    harness.keys(TAB);
    harness.keys(TAB);
    harness.keys(b"/c");
    assert!(harness.copied().is_empty(), "{:?}", harness.copied());
    let frame = harness.seen().last().expect("a frame").text();
    assert!(frame.contains("/c"), "{frame:?}");
}

#[test]
fn c_with_the_contents_bar_focused_copies_as_in_the_document() {
    let mut harness = harness("# Head\n\n```\ncode\n```\n", WINDOW, false);
    harness.keys(b"T");
    harness.keys(b"t");
    // The bar does not take `c`: the document copies the first block on the screen.
    harness.keys(COPY);
    assert_eq!(harness.copied(), ["code"]);
}

#[test]
fn the_status_line_shows_the_first_line_after_a_long_run_of_blank_lines() {
    let source = format!("```\n{}after\n```\n", "\n".repeat(5000));
    let mut harness = harness(&source, (120, 12), false);
    harness.keys(TAB);
    let told = status(&mut harness, 12);
    assert!(told.contains("after"), "{told:?}");
}

#[test]
fn c_selects_the_first_code_block_it_copies_so_that_tab_goes_on_from_it() {
    for in_pages in [false, true] {
        let mut harness = harness(BETWEEN, WINDOW, in_pages);
        harness.keys(COPY);
        assert_eq!(harness.copied(), ["make build\nmake check"], "{in_pages}");
        let told = status(&mut harness, WINDOW.1);
        assert!(told.contains("make build"), "{in_pages}: {told:?}");
        harness.keys(TAB);
        let told = status(&mut harness, WINDOW.1);
        assert!(
            told.contains("https://two.example/"),
            "{in_pages}: {told:?}"
        );
    }
}

/// `lines` lines of code, each `name` and its number.
fn named(name: &str, lines: usize) -> String {
    (0..lines).map(|n| format!("{name} {n}\n")).collect()
}

/// What `c` copies after `keys`, in a document of `blocks`, each the code of
/// a block and whether it is a whole file, in text mode or reading mode.
fn copies_after(blocks: &[(String, bool)], keys: &[&[u8]], in_pages: bool) -> Vec<String> {
    use crate::typeset::model::{Block, Document};
    let document = Document::new(
        (blocks.iter())
            .map(|(code, whole_file)| Block::CodeBlock {
                language: None,
                code: code.clone().into(),
                whole_file: *whole_file,
            })
            .collect(),
    );
    let mut harness = Harness::new("", WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .document(document);
    if in_pages {
        harness = harness.reading(reading());
    }
    harness.seen();
    for keys in keys {
        harness.keys(keys);
        // Reading mode lays the far parts of a large document out later.
        for _ in 0..50 {
            harness.idle();
        }
    }
    harness.keys(COPY);
    harness.copied().to_vec()
}

#[test]
fn c_copies_a_large_whole_file_seen_at_its_top_middle_and_end() {
    let file = [(named("a", 6000), true)];
    for in_pages in [false, true] {
        for keys in [vec![], vec![b":3000\r".as_slice()], vec![b"G".as_slice()]] {
            let copied = copies_after(&file, &keys, in_pages);
            assert_eq!(copied.len(), 1, "{in_pages} {keys:?}");
            assert!(copied[0].starts_with("a 0\n"), "{in_pages} {keys:?}");
            assert!(copied[0].ends_with("a 5999"), "{in_pages} {keys:?}");
        }
    }
}

#[test]
fn c_copies_a_large_block_in_the_middle_of_the_document() {
    let source = format!("```\n{}```\n", named("line", 6000));
    for in_pages in [false, true] {
        let mut harness = harness(&source, WINDOW, in_pages);
        harness.keys(b":3000\r");
        harness.keys(COPY);
        let copied = harness.copied().to_vec();
        assert_eq!(copied.len(), 1, "{in_pages}");
        assert!(copied[0].starts_with("line 0\n"), "{in_pages}");
        assert!(copied[0].ends_with("line 5999"), "{in_pages}");
    }
}

#[test]
fn c_at_the_end_copies_the_whole_file_on_the_screen_among_several() {
    let files = [(named("a", 6000), true), (named("b", 6000), true)];
    for in_pages in [false, true] {
        let copied = copies_after(&files, &[b"G"], in_pages);
        assert_eq!(copied.len(), 1, "{in_pages}");
        assert!(copied[0].starts_with("b 0\n"), "{in_pages}");
        let copied = copies_after(&files, &[], in_pages);
        assert!(copied[0].starts_with("a 0\n"), "{in_pages}");
    }
}

#[test]
fn tab_shows_a_far_block_taller_than_the_window_from_its_top_row() {
    // The page of the block is let go: its rows stand in for it.
    for before in [300, 1500, 3000] {
        let source = around(before, 30);
        let mut harness = harness_on(&source, (80, 10), true, (8, 17));
        // Lets the far pages go.
        for _ in 0..50 {
            harness.idle();
        }
        harness.keys(TAB);
        for _ in 0..200 {
            harness.idle();
        }
        let reach = reach_of(&mut harness, before);
        assert_eq!(harness.view().top(), reach.start, "{before}: {reach:?}");
    }
}

#[test]
fn tab_to_a_far_block_shows_it_from_the_top_of_its_frame() {
    // In reading mode a long document is not laid out whole at once, so the
    // view waits for the layout and goes to the box when it has it.
    for lines in [30, 6000] {
        let mut harness = harness(&around(2000, lines), (80, 10), true);
        harness.keys(TAB);
        assert!(!harness.laid().is_whole(), "{lines}");
        for _ in 0..50 {
            harness.idle();
        }
        let reach = reach_of(&mut harness, 2000);
        assert_eq!(harness.view().top(), reach.start, "{lines}: {reach:?}");
    }
}

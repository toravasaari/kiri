//! A code block of many thousand lines in reading mode: what the reader
//! sees and finds in it, whether it is laid out whole or a stretch at a
//! time.

use super::reading::{WINDOW, band_at, percents_after_m, reading, reading_harness};
use super::*;
use crate::session::step::harness::Harness;
use crate::testing::RUST_OVER_LINES;
use crate::typeset::position::Pos;

/// How many lines the block of these tests has, and of the shorter one that
/// is enough, with a stretch or two before the line looked at, where the
/// test is of what a window or a zoom does.
const LINES: usize = 20_000;
const SHORT: usize = 8_000;

/// The lines of the block: a comment that goes on over three lines and a
/// string over two, in each nine, and in the last of the nine a word of its
/// own, `m{n}z`, to look for.
fn code(lines: usize) -> String {
    (0..lines)
        .map(|n| match n % 9 {
            8 => format!("// ends here: m{n}z\n"),
            at => format!("{}\n", RUST_OVER_LINES[at]),
        })
        .collect()
}

/// The document of the code in a fence, and the byte of its line `line`.
fn document(code: &str) -> String {
    format!("```rust\n{code}```\n")
}

fn byte_of(code: &str, line: usize) -> usize {
    code.split_inclusive('\n').take(line).map(str::len).sum()
}

#[test]
#[ignore = "slow"]
fn a_search_in_a_long_code_block_goes_to_each_match_and_shows_it() {
    let code = code(LINES);
    let mut harness = reading_harness(&document(&code));
    // Lines near where a cut of a thousand lines or so may fall, and far
    // from the top and from the end.
    for line in [8, 1007, 3005, 12_338, 19_997] {
        let word = format!("m{line}z");
        harness
            .keys(b"/")
            .keys(word.as_bytes())
            .keys(b"\r")
            .waited_out();
        let at = Pos::text(0, &[0], 0, byte_of(&code, line));
        let shown = harness.laid().map().line_of(&at).expect("a line shows it");
        assert!(
            harness.view().visible().contains(&shown),
            "{word}: line {shown} is not in {:?}",
            harness.view().visible()
        );
        let screen = harness.seen().last().unwrap().text();
        assert!(screen.contains("1/1"), "{word}: {screen}");
    }
}

/// The code with a line much wider than the window, in `WIDE`.
const WIDE: usize = 12_347;

fn banded_code() -> String {
    let mut lines: Vec<String> = code(LINES).lines().map(str::to_owned).collect();
    lines[WIDE] = format!("// {} tail12347x", "wide ".repeat(60));
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// The harness on `source` in reading mode where wide blocks scroll sideways.
fn scrolling_harness(source: &str) -> Harness {
    let wide = Reading {
        wide: crate::typeset::reading::page::Wide::Scroll,
        ..reading()
    };
    let mut harness = Harness::new(source, WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .reading(wide);
    harness.seen();
    harness
}

#[test]
#[ignore = "slow"]
fn a_long_block_is_one_band_that_scrolls_sideways_across_its_stretches() {
    let code = banded_code();
    let mut harness = scrolling_harness(&document(&code));
    let wide = Pos::text(0, &[0], 0, byte_of(&code, WIDE));
    harness
        .keys(b"/")
        .keys(b"tail12347x")
        .keys(b"\r")
        .waited_out();
    let (offset, selected) = band_at(&mut harness, &wide);
    assert!(offset > 0 && selected, "the match is scrolled to: {offset}");
    // The session has one band for the whole block.
    let (offsets, selected) = harness.state().document().bands.scrolled_and_selected();
    assert_eq!((offsets, selected), (vec![offset], true));
    // The key moves it once, not once for each stretch that is laid out.
    harness.keys(b"H").waited_out();
    let (moved, _) = band_at(&mut harness, &wide);
    let (offsets, _) = harness.state().document().bands.scrolled_and_selected();
    assert_eq!(offsets, vec![moved]);
    assert!(moved != offset, "the key scrolls: {offset} {moved}");
    // The stretch is let go far from the view and laid out again, a jump
    // to the end between: the band is where it was.
    harness.keys(b"G").waited_out();
    let (offsets, _) = harness.state().document().bands.scrolled_and_selected();
    assert_eq!(offsets, vec![moved], "the session's band");
    harness
        .keys(b"/")
        .keys(b"tail12347x")
        .keys(b"\r")
        .waited_out();
    let (again, _) = band_at(&mut harness, &wide);
    // The search shows the end of the line, as it did the first time.
    assert_eq!(again, offset, "the lines' band");
    let (offsets, _) = harness.state().document().bands.scrolled_and_selected();
    assert_eq!(offsets, vec![again], "the session's band");
}

/// Whether line `line` of the block is in the window, or a row off it.
fn shows(harness: &mut Harness, code: &str, line: usize) -> bool {
    let at = Pos::text(0, &[0], 0, byte_of(code, line));
    let shown = harness.laid().map().line_of(&at).expect("a line shows it");
    // A zoom puts the line where its rounding puts it, a row off at most:
    // the same with a block that is laid out whole.
    let visible = harness.view().visible();
    (visible.start.saturating_sub(1)..visible.end + 1).contains(&shown)
}

/// The numbers of the `[laying out: N%]` notes of the frames `seen`.
fn laying_percents(seen: &[Seen]) -> Vec<usize> {
    (seen.iter())
        .filter_map(|seen| {
            let text = seen.text();
            let rest = text.split("[laying out: ").nth(1)?;
            rest.split('%').next()?.parse().ok()
        })
        .collect()
}

#[test]
#[ignore = "slow"]
fn the_laying_out_note_of_a_one_block_document_is_the_place_in_the_block() {
    // The block is the whole document, so a share by top-level blocks is 0
    // all the way; the place of the layout is a byte of it. The harness draws
    // one note while it waits, so this tests that note, not a series.
    let mut harness = reading_harness(&document(&code(LINES)));
    let before = harness.seen().len();
    harness.keys(b"G");
    while harness.view().need().is_some() {
        harness.idle();
    }
    let shown = laying_percents(&harness.seen()[before..]);
    assert!(!shown.is_empty(), "a note while it waited");
    // The layout is laid some way into the block when a note is drawn.
    assert!(shown.iter().all(|&percent| percent > 0), "{shown:?}");
}

#[test]
#[ignore = "slow"]
fn the_view_in_a_long_block_stays_at_its_line_when_the_window_changes() {
    let code = code(SHORT);
    let mut harness = reading_harness(&document(&code));
    harness.keys(b"/").keys(b"m7010z").keys(b"\r").waited_out();
    assert!(shows(&mut harness, &code, 7_010), "found");
    harness.resize(100, 30).idle();
    harness.waited_out();
    assert!(shows(&mut harness, &code, 7_010), "after the resize");
}

#[test]
#[ignore = "slow"]
fn the_view_in_a_long_block_stays_at_its_line_when_the_zoom_changes() {
    let code = code(SHORT);
    let mut harness = reading_harness(&document(&code));
    harness.keys(b"/").keys(b"m7010z").keys(b"\r").waited_out();
    harness.keys(b"z").waited_out();
    assert!(shows(&mut harness, &code, 7_010), "zoomed in");
    harness.keys(b"Z").waited_out().keys(b"Z").waited_out();
    assert!(shows(&mut harness, &code, 7_010), "zoomed out");
}

#[test]
#[ignore = "slow"]
fn the_view_in_a_long_block_is_where_it_was_after_text_mode_and_back() {
    let code = code(SHORT);
    let mut harness = reading_harness(&document(&code));
    harness.keys(b"/").keys(b"m7010z").keys(b"\r").waited_out();
    harness.keys(b"M").waited_out();
    harness.keys(b"M").waited_out();
    assert!(shows(&mut harness, &code, 7_010), "back in reading mode");
}

#[test]
#[ignore = "slow"]
fn the_view_in_a_long_block_is_where_it_was_after_a_file_is_opened_and_left() {
    // A link just under the block, in the window with a line in the
    // block's last stretch: Tab selects the block and Tab again the link,
    // Enter opens its file over the view, and Backspace goes back.
    let code = code(7_015);
    let source = format!("{}\n[go](docs/other.md)\n", document(&code));
    let mut harness = Harness::new(&source, WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .reading(reading())
        .with_file("docs/other.md", "# Other\n\nRow a\n");
    harness.seen();
    harness.keys(b"/").keys(b"m7010z").keys(b"\r").waited_out();
    assert!(shows(&mut harness, &code, 7_010), "found");
    harness.keys(b"\t").waited_out();
    harness.keys(b"\t").waited_out();
    harness.keys(b"\r").waited_out();
    let opened = harness.seen().last().unwrap().text();
    // In reading mode the text is pictures: the status line names the file.
    assert!(opened.contains("› other.md"), "the file shows: {opened}");
    harness.keys(b"\x7f").waited_out();
    assert!(shows(&mut harness, &code, 7_010), "back in the block");
}

#[test]
#[ignore = "slow"]
fn the_percent_of_a_long_block_laid_to_a_place_is_the_place_in_the_document() {
    // The line 1997 is a tenth of the way down.
    let source = document(&code(LINES));
    let mut harness = Harness::new(&source, WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .reading_on_m(reading());
    let shown = percents_after_m(&mut harness, "m1997z");
    assert!(shown.len() > 1, "frames were drawn on the way: {shown:?}");
    assert!(
        shown.iter().all(|percent| (7..=13).contains(percent)),
        "every percent shown is about a tenth: {shown:?}"
    );
}

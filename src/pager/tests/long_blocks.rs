//! A code block of many thousand lines in reading mode: what the reader
//! sees and finds in it, whether it is laid out whole or a stretch at a
//! time.

use super::reading::reading;
use super::*;
use crate::session::step::harness::Harness;
use crate::typeset::position::Pos;

/// The window of these tests: wide enough for reading mode's text, 24 rows.
const WINDOW: (u16, u16) = (80, 24);

/// How many lines the block of these tests has.
const LINES: usize = 20_000;

/// The lines of the block: a comment that goes on over three lines and a
/// string over two, in each nine, and in the last of the nine a word of its
/// own, `m{n}z`, to look for.
fn code() -> String {
    let unit = [
        "/* a comment that",
        "   goes on for",
        "   three lines */",
        "fn f() -> &'static str {",
        "    let s = \"a string that",
        "goes on\";",
        "\ts",
        "}",
    ];
    (0..LINES)
        .map(|n| match n % 9 {
            8 => format!("// ends here: m{n}z\n"),
            at => format!("{}\n", unit[at]),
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

/// The harness on `source` in reading mode, the first frame drawn.
fn reading_harness(source: &str) -> Harness {
    let mut harness = Harness::new(source, WINDOW)
        .caps(Capabilities::kitty_with_cells(WINDOW.0))
        .reading(reading());
    harness.seen();
    harness
}

#[test]
fn a_search_in_a_long_code_block_goes_to_each_match_and_shows_it() {
    let code = code();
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

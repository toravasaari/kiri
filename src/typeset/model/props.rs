//! Property tests of where a place in a document is in its source: documents
//! joined from HTML lists, `<details>`, quotes, paragraphs split by display
//! math and notes at any place keep the rule of [`SourceMap::byte_at`].

use proptest::prelude::*;

use crate::testing::props_config;
use crate::typeset::model::{Block, List};
use crate::typeset::parse::parse;

/// The pieces a document is joined from: whole constructs, and the tags
/// alone, so that elements open and close at any place.
const FRAGMENTS: [&str; 34] = [
    "text",
    "a paragraph\nof three\nlines",
    "see[^a]",
    "see[^b] and[^c]",
    "[^a]: a note",
    "[^b]: another\n\n    of two paragraphs",
    "[^c]: <ul>\n    <li>in a note<ul><li>nested</li></ul></li>\n    </ul>",
    "> quoted",
    "> quoted\n>\n> [^a]: a note in a quote",
    "- item\n- [^b]: a note in a list",
    "before $$x$$ after",
    "$$x$$ first\nand a line $$y$$",
    "```\ncode\n```",
    "| head |\n|---|\n| cell |",
    "term\n\n: definition",
    "> [!NOTE]\n> an alert",
    "<p>one</p>\n<p>two</p>",
    "<div>\n<p>one</p>\n<ul><li>item</li></ul>\n<p>two</p>\n</div>",
    "<ul>\n<li>one<ul>\n<li>nested</li>\n</ul></li>\n<li>two</li>\n</ul>",
    "<details>\n<summary>s</summary>\n<p>a</p>\n<details><p>b</p></details>\n<p>c</p>\n</details>",
    "<dl>\n<dt>term</dt>\n<dd><ul><li>a</li></ul></dd>\n</dl>",
    "<table>\n<tr><td><p>cell</p></td></tr>\n</table>",
    "<blockquote>\n<p>a</p>\n<blockquote><p>b</p></blockquote>\n</blockquote>",
    "<details>",
    "<summary>s</summary>",
    "</details>",
    "<ul>",
    "<li>item",
    "</ul>",
    "<div align=\"center\">",
    "</div>",
    "<p>a</p>",
    "<h1 align=\"center\">head</h1>",
    "<x-y>unknown</x-y>",
];

/// A document of `pieces`, each a fragment, what it is in (nothing, a quote
/// or a list item) and whether a blank line follows it; below front matter
/// when `front`, and a line that refers to the notes when `refers`.
fn document(pieces: &[(usize, u8, bool)], front: bool, refers: bool) -> String {
    let mut source = String::new();
    if front {
        source.push_str("---\ntitle: a\n---\n");
    }
    if refers {
        source.push_str("x[^a] y[^b] z[^c]\n\n");
    }
    for &(fragment, container, blank) in pieces {
        for (at, line) in FRAGMENTS[fragment].lines().enumerate() {
            source.push_str(match (container, at) {
                (1, _) => "> ",
                (2, 0) => "- ",
                (2, _) => "  ",
                _ => "",
            });
            source.push_str(line);
            source.push('\n');
        }
        if blank {
            source.push('\n');
        }
    }
    source
}

fn documents() -> impl Strategy<Value = String> {
    // Mostly at the top.
    let container = prop_oneof![6 => Just(0u8), 1 => Just(1u8), 1 => Just(2u8)];
    let piece = (0..FRAGMENTS.len(), container, any::<bool>());
    let pieces = proptest::collection::vec(piece, 1..12);
    (pieces, any::<bool>(), any::<bool>())
        .prop_map(|(pieces, front, refers)| document(&pieces, front, refers))
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    fn going_down_a_document_no_block_starts_further_up_than_an_earlier_one(
        source in documents(),
    ) {
        let document = parse(&source);
        let mut last = 0;
        for (path, _) in document.blocks() {
            let start = document.places.byte_at(&path, 0).unwrap_or(0);
            prop_assert!(start >= last, "{path:?}: {start} after {last} of {source:?}");
            last = start;
        }
    }

    #[test]
    fn the_footnotes_are_never_further_up_than_the_end_of_a_block_before_them(
        source in documents(),
    ) {
        let document = parse(&source);
        let notes = matches!(
            document.blocks.last(),
            Some(Block::List(List { footnotes: true, .. }))
        );
        // Not rejected: too many documents have no notes for a deep run.
        if !notes {
            return Ok(());
        }
        // The rule and the list of the notes.
        let first = document.blocks.len() - 2;
        let mut reached = 0;
        for (path, _) in document.blocks() {
            if path[0] < first {
                let end = document.places.byte_at(&path, usize::MAX).unwrap_or(0);
                reached = reached.max(end);
                continue;
            }
            let start = document.places.byte_at(&path, 0).unwrap_or(0);
            prop_assert!(start >= reached, "{path:?}: {start} under {reached} of {source:?}");
        }
    }
}

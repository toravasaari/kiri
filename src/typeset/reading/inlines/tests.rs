use std::cell::Cell;

use crate::typeset::driver;
use crate::typeset::model::Block;
use crate::typeset::parse::parse;
use crate::typeset::reading::engine;
use crate::typeset::reading::page::Plain;
use crate::typeset::reading::testing::{inputs, kitty};
use crate::typeset::text::Cursor;

use super::{Ink, runs};

/// The text that `<mark>` holds in each of these, one paragraph each: plain,
/// a link, inline code, code in a link, emphasis, and the other styles that
/// nest in a mark.
const SOURCES: [&str; 8] = [
    "<mark>plain text</mark>\n",
    "<mark>[link](https://example.com)</mark>\n",
    "<mark>`code`</mark>\n",
    "<mark>[`code` in a link](https://example.com)</mark>\n",
    "<mark>*emphasis*</mark>\n",
    "<mark>**strong** <ins>inserted</ins> <del>deleted</del></mark>\n",
    "<mark><kbd>Ctrl</kbd> and <kbd>C</kbd></mark>\n",
    "<mark>[*link* with `code`](https://example.com)</mark>\n",
];

/// Lays out `source` on a terminal with `caps` and says what the page's
/// look is.
fn look_of(caps: &crate::typeset::caps::Capabilities) -> crate::typeset::reading::page::Look {
    let lines = driver::layout(&parse("a\n"), &inputs(caps.clone()));
    let pages = engine::pages(&lines);
    *pages[0].parts.page.look()
}

/// Every run that the paragraph `source` makes, with the colours it is
/// drawn in: its own text colour and the box behind it, each as the page
/// draws it where it has none.
fn drawn(
    source: &str,
    caps: &crate::typeset::caps::Capabilities,
) -> Vec<(String, [u8; 3], [u8; 3])> {
    let look = look_of(caps);
    let document = parse(source);
    let Block::Paragraph(content) = &document.blocks[0] else {
        panic!("{source:?} is not a paragraph");
    };
    let cursor = Cell::new(Cursor::off());
    let ink = Ink {
        pictures: &Plain,
        room: 800.0,
        cursor: &cursor,
    };
    runs(content, &look, ink)
        .into_iter()
        .filter(|run| !run.text.is_empty() && run.picture.is_none())
        .map(|run| {
            let text = run.color.unwrap_or(look.text);
            let behind = run.background.unwrap_or(look.page);
            (run.text, text, behind)
        })
        .collect()
}

#[test]
fn whatever_stands_in_a_mark_can_be_read_with_and_without_colours() {
    for caps in [
        kitty(80),
        crate::typeset::caps::Capabilities {
            color: false,
            ..kitty(80)
        },
    ] {
        for source in SOURCES {
            for (text, ink, behind) in drawn(source, &caps) {
                assert_ne!(
                    ink, behind,
                    "{text:?} in {source:?}, colour: {}",
                    caps.color
                );
            }
        }
    }
}

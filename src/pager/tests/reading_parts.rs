//! Reading mode lays out the first page first: the first frame of a long
//! document hands the layout of pages only what the view needs, and the rest
//! is laid out near the view, in idle time and on the way to a place.

use super::reading::reading;
use super::*;
use crate::session::step::harness::Harness;
use crate::typeset::parse::parse;
use crate::typeset::reading::pen::handed;

/// The window of these tests: wide enough for reading mode's text, 24 rows.
const WINDOW: (u16, u16) = (80, 24);

/// Kitty with the cells reading mode needs.
fn kitty() -> Capabilities {
    Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(WINDOW.0)
    }
}

/// `count` paragraphs, a few rows each, so that a document of some thousands
/// is many pages (a page ends after 3000 rows).
fn long(count: usize) -> String {
    (0..count)
        .map(|n| format!("Paragraph {n} of a long document, with words to wrap.\n\n"))
        .collect()
}

/// How many blocks laying out the first page of `source` hands to the layout
/// of pages, as the layout in steps does it.
fn first_page_costs(source: &str) -> usize {
    let document = parse(source);
    let inputs = Inputs {
        reading: Some(reading()),
        caps: kitty(),
        ..Inputs::new(kitty())
    };
    let before = handed();
    let mut laid = Laid::begin_measured(Content::Document(&document), 0, &inputs);
    laid.extend(Content::Document(&document), &inputs, 1);
    assert!(!laid.is_whole(), "the document is more than one page");
    handed() - before
}

#[test]
#[ignore = "fails until the first frame of reading mode lays out only the first page (G1.16.4 step 5)"]
fn the_first_frame_of_a_long_document_hands_only_the_first_window_of_blocks_to_the_page_layout() {
    let source = long(9000);
    let page = first_page_costs(&source);
    assert!(page > 0, "the first page hands blocks");
    let before = handed();
    let mut harness = Harness::new(&source, WINDOW)
        .caps(kitty())
        .reading(reading());
    assert_eq!(harness.seen().len(), 1, "the first frame is drawn");
    let given = handed() - before;
    assert!(
        given <= page,
        "{given} blocks handed for the first frame; the first page takes {page}"
    );
}

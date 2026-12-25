//! The links of a PDF's pages on the screen: they come with the page's
//! picture, and the reader's place stays on a row that has one. The worker's
//! handle is left out: each page comes at the next read with a picture and
//! its links.

use super::pdf_ahead::{A4_HEIGHT, COLUMNS, ROWS, drive_files, drive_window, pages_tall};
use super::pdf_place::{rested, top};
use super::pdf_zoom::text;
use super::*;
use crate::images::Source;
use crate::load::jobs::Loaded;
use crate::load::testing::Expecting;
use crate::present::seen::Seen;
use crate::typeset::images::page_links::{LinkTarget, PageLink, Piece};

/// Has each page that is asked for come at the next read, the first with a
/// link on columns 10 to 20 of its row 2, at 100 %.
fn links_come(terminal: &mut Fake, asked: &Expecting) {
    let asked = asked.clone();
    terminal.hook = Some(Box::new(move |_| {
        for (key, arrival) in asked.0.borrow_mut().drain(..) {
            if arrival.stopped() {
                continue;
            }
            let link = PageLink {
                pieces: vec![Piece {
                    left: 75.0,
                    top: 30.0,
                    right: 150.0,
                    bottom: 48.0,
                }],
                target: LinkTarget::Address("https://kiri.example/".to_owned()),
                frame: None,
            };
            let links = match super::pdf_ahead::number(&key) {
                1 => vec![link],
                _ => Vec::new(),
            };
            let picture = Source::Raster(image::RgbaImage::new(8, 8).into());
            arrival.come_as(Ok(Loaded::Page { picture, links }));
        }
    }));
}

/// The address of the hyperlink on the cell at `column` of row `row`, from 1.
fn link_at(seen: &Seen, row: usize, column: usize) -> Option<&str> {
    seen.rows[row - 1].cells.get(column)?.style.link.as_deref()
}

#[test]
fn the_links_of_a_page_are_on_the_screen_when_its_picture_has_come() {
    let document = pages_tall(1, A4_HEIGHT);
    let window = (text(COLUMNS), (COLUMNS, ROWS));
    let typed: [&[u8]; 4] = [b"x", b"x", b"x", b"q"];
    let (seen, _) = drive_window(&document, window, &typed, None, links_come, || {});
    let last = seen.last().unwrap();
    assert_eq!(
        link_at(last, 3, 10),
        Some("https://kiri.example/"),
        "{}",
        last.text()
    );
    assert_eq!(link_at(last, 3, 19), Some("https://kiri.example/"));
    assert_eq!(link_at(last, 3, 20), None);
    assert_eq!(link_at(last, 2, 10), None);
}

#[test]
fn a_reread_keeps_the_place_on_a_row_with_a_link_and_brings_the_link_again() {
    let document = pages_tall(3, A4_HEIGHT);
    let mut then = Then::new([Reloaded::Document(pages_tall(3, A4_HEIGHT))]);
    let typed = rested(&[b"j", b"j", b"r", b"z"]);
    let typed: Vec<&[u8]> = [b"x".as_slice()]
        .into_iter()
        .chain(typed)
        .chain([b"q".as_slice()])
        .collect();
    let window = (text(COLUMNS), (COLUMNS, ROWS));
    let files = Some(&mut then as &mut dyn SourceFiles);
    let (seen, _) = drive_files(&document, files, window, &typed, None, links_come, || {});
    assert_eq!(then.asked, 1);
    let mut tops: Vec<String> = seen.iter().filter_map(top).collect();
    tops.dedup();
    assert_eq!(tops, ["p1 r0", "p1 r1", "p1 r2"]);
    let last = seen.last().unwrap();
    // At 110 % the link is a column further on.
    assert_eq!(
        link_at(last, 1, 11),
        Some("https://kiri.example/"),
        "{}",
        last.text()
    );
}

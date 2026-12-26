//! The links of a PDF's pages on the screen: they come with the page's
//! picture, and the reader's place stays on a row that has one. The worker's
//! handle is left out: each page comes at the next read with a picture and
//! its links.

use super::pdf_ahead::{A4_HEIGHT, COLUMNS, ROWS, drive_files, drive_window, pages_tall};
use super::pdf_place::{arriving, rested, top};
use super::pdf_zoom::text;
use super::*;
use crate::images::Source;
use crate::load::jobs::Loaded;
use crate::load::testing::Expecting;
use crate::present::seen::Seen;
use crate::typeset::images::page_links::{LinkTarget, PageLink, Piece};

/// The link of page 1, on columns 10 to 20 of its row 2 at 100 %.
fn link() -> PageLink {
    PageLink {
        pieces: vec![Piece {
            left: 75.0,
            top: 30.0,
            right: 150.0,
            bottom: 48.0,
        }],
        target: LinkTarget::Address("https://kiri.example/".to_owned()),
        frame: None,
    }
}

/// Has each page that is asked for come at the next read, page 1 with its
/// link.
fn links_come(terminal: &mut Fake, asked: &Expecting) {
    let asked = asked.clone();
    terminal.hook = Some(Box::new(move |_| {
        for (key, arrival) in asked.0.borrow_mut().drain(..) {
            if arrival.stopped() {
                continue;
            }
            let links = match super::pdf_ahead::number(&key) {
                1 => vec![link()],
                _ => Vec::new(),
            };
            let picture = Source::Raster(image::RgbaImage::new(8, 8).into());
            arrival.come_as(Ok(Loaded::Page { picture, links }));
        }
    }));
}

/// The frames of a PDF in a window of 120 columns as the reader goes to its
/// row 2, zooms in twice, and the window then narrows to 60 columns.
fn zoomed_and_narrowed(pictures: fn(&mut Fake, &Expecting)) -> Vec<Seen> {
    let document = pages_tall(3, A4_HEIGHT);
    let wide = [b"x".as_slice()]
        .into_iter()
        .chain(rested(&[b"j", b"j", b"z", b"z"]))
        .collect::<Vec<_>>();
    let narrow = rested(&[b"x"]);
    let typed = [wide.clone(), narrow.clone(), vec![b"q".as_slice()]].concat();
    let window = (text(120), (120, ROWS));
    let (seen, _) = drive_window(
        &document,
        window,
        &typed,
        None,
        |terminal, asked| {
            pictures(terminal, asked);
            terminal.sizes = (wide.iter().map(|_| 120))
                .chain(narrow.iter().map(|_| 60))
                .map(|columns| super::window(columns, ROWS))
                .collect();
        },
        || {},
    );
    seen
}

#[test]
fn a_link_on_the_top_row_leaves_the_place_as_it_is_through_a_zoom_and_a_narrower_window() {
    let tops = |seen: &[Seen]| {
        let mut tops: Vec<String> = seen.iter().filter_map(top).collect();
        tops.dedup();
        tops
    };
    let linked = zoomed_and_narrowed(links_come);
    let on_link = (linked.iter())
        .find(|seen| top(seen).as_deref() == Some("p1 r2"))
        .unwrap();
    // The page is 80 columns in 120, so its column 10 is the window's 30.
    assert_eq!(link_at(on_link, 1, 30), Some("https://kiri.example/"));
    let plain = zoomed_and_narrowed(arriving);
    assert_eq!(tops(&linked), tops(&plain));
    assert_eq!(tops(&linked), ["p1 r0", "p1 r1", "p1 r2"]);
}

#[test]
fn a_page_narrower_than_the_window_after_a_resize_has_its_link_where_it_is() {
    let document = pages_tall(1, A4_HEIGHT);
    let typed = [
        vec![b"x".as_slice()],
        rested(&[b"x"]),
        vec![b"q".as_slice()],
    ]
    .concat();
    let window = (text(COLUMNS), (COLUMNS, ROWS));
    let (seen, _) = drive_window(
        &document,
        window,
        &typed,
        None,
        |terminal, asked| {
            links_come(terminal, asked);
            terminal.sizes = (0..typed.len())
                .map(|read| super::window(if read < 2 { COLUMNS } else { 120 }, ROWS))
                .collect();
        },
        || {},
    );
    let last = seen.last().unwrap();
    for (column, linked) in [
        (10, false),
        (29, false),
        (30, true),
        (39, true),
        (40, false),
    ] {
        let link = link_at(last, 3, column);
        assert_eq!(link.is_some(), linked, "{column}: {}", last.text());
    }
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
fn a_reread_keeps_the_place_on_a_row_with_a_link() {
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

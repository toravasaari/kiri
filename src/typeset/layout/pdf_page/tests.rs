use super::MOST_ON_ROWS;
use crate::images::Source;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver::{Content, content};
use crate::typeset::images::page_links::{LinkTarget, PageLink, Piece};
use crate::typeset::images::{ImageKey, Images};
use crate::typeset::inputs::{Inputs, NearPages};
use crate::typeset::locate::Map;
use crate::typeset::model::{Block, Document, PdfPage};
use crate::typeset::position::Pos;
use crate::typeset::style::Line;

/// Inputs for a window of 80 columns with cells of 10 by 20 pixels, where a
/// page of 600 points is 800 pixels wide at 100 %.
fn inputs(zoom: u16) -> Inputs {
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(80)
    };
    Inputs {
        zoom,
        ..Inputs::new(caps)
    }
}

/// `count` pages of 600 by 300 points.
fn pages(count: usize) -> Document {
    let page = |number| Block::PdfPage(PdfPage::new(number, 600.0, 300.0));
    Document::new((1..=count).map(page).collect())
}

fn key(inputs: &Inputs, number: usize) -> ImageKey {
    ImageKey::page(&PdfPage::new(number, 600.0, 300.0), inputs.page_room())
}

/// A link to page 2 on the rectangles `pieces`, each as left, top, right and
/// bottom in points.
fn link(pieces: &[(f32, f32, f32, f32)]) -> PageLink {
    let piece = |&(left, top, right, bottom)| Piece {
        left,
        top,
        right,
        bottom,
    };
    PageLink {
        pieces: pieces.iter().map(piece).collect(),
        target: LinkTarget::Page(2),
        frame: None,
    }
}

/// On the pixels 100..200 across and 40..64 down of a page shown 800 pixels
/// wide: columns 10..20 of row 2.
const WORD: (f32, f32, f32, f32) = (75.0, 30.0, 150.0, 48.0);

fn set(inputs: &mut Inputs, number: usize, links: Vec<PageLink>) {
    let key = key(inputs, number);
    inputs.images.set_page_links(&key, links);
}

fn laid(document: &Document, inputs: &Inputs) -> (Vec<Line>, Map) {
    let stream = content(Content::Document(document), inputs);
    let map = Map::new(&stream.lines, &stream.blocks);
    (stream.lines, map)
}

/// The link runs of the image rows of `lines`: the line, the columns and the
/// address.
fn runs(lines: &[Line]) -> Vec<(usize, std::ops::Range<u16>, String)> {
    (lines.iter().enumerate())
        .filter_map(|(at, line)| Some((at, line.image.as_ref()?)))
        .flat_map(|(at, image)| {
            (image.links.iter()).map(move |link| (at, link.columns.clone(), link.url.to_string()))
        })
        .collect()
}

/// The links that the lines carry: the line, the number, the row of the
/// page and the columns.
fn carried(lines: &[Line]) -> Vec<(usize, usize, u16, std::ops::Range<u16>)> {
    (lines.iter().enumerate())
        .flat_map(|(at, line)| {
            (line.page_links().iter())
                .map(move |link| (at, link.number, link.row, link.columns.clone()))
        })
        .collect()
}

/// The lines that show the link `number` of the first page.
fn shown(lines: &[Line], map: &Map, number: usize) -> Vec<usize> {
    let range = Pos::link_range(0, &[0], number);
    let parts = map.locate(lines, &range).unwrap();
    (parts.into_iter())
        .flat_map(|part| {
            let start = map.start(&part.piece).unwrap();
            part.rows.map(move |row| start + row)
        })
        .collect()
}

#[test]
fn a_link_of_a_page_is_on_its_cells_at_each_zoom() {
    // At 50 % the page is 40 columns wide, in the middle of 80.
    for (zoom, row, columns, padding) in [(100, 2, 10..20, 0), (50, 1, 5..10, 20)] {
        let mut inputs = inputs(zoom);
        set(&mut inputs, 1, vec![link(&[WORD])]);
        let (lines, map) = laid(&pages(1), &inputs);
        assert_eq!(
            runs(&lines),
            [(row, columns.clone(), "#page=2".to_owned())],
            "{zoom}"
        );
        assert_eq!(
            carried(&lines),
            [(row, 0, row as u16, columns.clone())],
            "{zoom}"
        );
        assert_eq!(shown(&lines, &map, 0), [row], "{zoom}");
        let range = Pos::link_range(0, &[0], 0);
        assert!(map.holds_cells(&range), "{zoom}");
        // A click counts the padding before the page.
        let column = |at: u16| usize::from(padding + at);
        for at in [columns.start, columns.end - 1] {
            assert_eq!(
                map.link_hit(&lines, row, column(at)),
                Some(range.start.clone()),
                "{zoom} {at}"
            );
        }
        // Beside the link a click is on the page.
        let page = Some(Pos::block(0, &[0]));
        for at in [columns.start - 1, columns.end] {
            assert_eq!(map.link_hit(&lines, row, column(at)), page, "{zoom} {at}");
        }
        assert_eq!(map.link_hit(&lines, row + 1, column(columns.start)), page);
    }
}

#[test]
fn a_row_with_a_link_keeps_the_place_of_the_page() {
    let mut inputs = inputs(100);
    let document = pages(1);
    let (lines, map) = laid(&document, &inputs);
    let page = Pos::block(0, &[0])..Pos::end(0, &[0]);
    let without = map.locate(&lines, &page).unwrap();
    set(&mut inputs, 1, vec![link(&[WORD])]);
    let (lines, map) = laid(&document, &inputs);
    let block = Pos::block(0, &[0])..Pos::link_range(0, &[0], 0).start;
    assert_eq!(map.locate(&lines, &block).unwrap(), without);
}

#[test]
fn a_cell_of_two_links_is_one_of_them_and_both_are_carried() {
    let mut inputs = inputs(100);
    // The first is a sliver of the column 10 that is over no middle, the
    // second is over the middles of 10..20.
    let sliver = (75.0, 30.0, 76.0, 48.0);
    // Another place, or the two would be one stop.
    let word = PageLink {
        target: LinkTarget::Page(3),
        ..link(&[WORD])
    };
    set(&mut inputs, 1, vec![link(&[sliver]), word]);
    let (lines, map) = laid(&pages(1), &inputs);
    assert_eq!(runs(&lines), [(2, 10..20, "#page=3".to_owned())]);
    assert_eq!(carried(&lines), [(2, 0, 2, 10..11), (2, 1, 2, 10..20)]);
    assert_eq!(
        map.link_hit(&lines, 2, 10),
        Some(Pos::link_range(0, &[0], 1).start)
    );
    assert_eq!(shown(&lines, &map, 0), [2]);
}

#[test]
fn a_stand_in_of_a_far_page_carries_its_links() {
    // Rows 12 and 13 of 21 at 100 %; at 50 %, where the page is 40 columns
    // and 11 rows, row 6.
    for (zoom, rows, claims) in [
        (100, 10, vec![(1, 0, 12, 10..20), (1, 0, 13, 10..20)]),
        (50, 4, vec![(1, 0, 6, 5..10)]),
    ] {
        let mut inputs = inputs(zoom);
        set(&mut inputs, 1, vec![link(&[(75.0, 180.0, 150.0, 210.0)])]);
        inputs.near_pages = Some(NearPages { pages: 2..=2, rows });
        let (lines, map) = laid(&pages(2), &inputs);
        assert_eq!(lines[1].stand_in, rows, "{zoom}");
        assert_eq!(carried(&lines), claims, "{zoom}");
        assert_eq!(shown(&lines, &map, 0), [1], "{zoom}");
    }
}

#[test]
fn a_link_stays_when_the_picture_of_its_page_is_let_go_of() {
    let mut inputs = inputs(100);
    let key = key(&inputs, 1);
    set(&mut inputs, 1, vec![link(&[WORD])]);
    let picture = image::RgbaImage::new(800, 400);
    inputs
        .images
        .insert(key.clone(), Ok(Source::Raster(picture.into())));
    assert!(inputs.images.evict(&key).is_some());
    let (lines, _) = laid(&pages(1), &inputs);
    assert_eq!(runs(&lines), [(2, 10..20, "#page=2".to_owned())]);
}

#[test]
fn a_page_of_many_large_links_has_no_more_of_them_on_its_rows_than_the_bound() {
    let mut inputs = inputs(100);
    let whole = link(&[(0.0, 0.0, 600.0, 300.0)]);
    set(&mut inputs, 1, vec![whole; 2_000]);
    let (lines, _) = laid(&pages(1), &inputs);
    assert_eq!(carried(&lines).len(), MOST_ON_ROWS);
}

#[test]
fn a_page_with_no_links_has_none_on_its_lines() {
    let inputs = inputs(100);
    assert!(Images::new().page_links(0, 1).is_empty());
    let (lines, _) = laid(&pages(1), &inputs);
    assert!(lines.iter().all(|line| line.page_links().is_empty()));
    assert_eq!(runs(&lines), []);
}

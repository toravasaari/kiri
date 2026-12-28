use super::MOST_ON_ROWS;
use crate::images::Source;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver::{Content, content};
use crate::typeset::images::page_links::{LinkFrame, LinkMarks, LinkTarget, PageLink, Piece};
use crate::typeset::images::size::{LinkFrameBox, LinkPlace};
use crate::typeset::images::{ImageKey, Images, Placeholder};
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
        spot: 0,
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
        spot: 0,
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
        inputs.near_pages = Some(NearPages {
            pages: (0, 2)..=(0, 2),
            rows,
        });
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

/// [`link`] with a frame of red, `width` points wide.
fn framed_link(pieces: &[(f32, f32, f32, f32)], width: f32) -> PageLink {
    let frame = LinkFrame {
        width,
        colour: [200, 0, 0],
    };
    PageLink {
        frame: Some(frame),
        ..link(pieces)
    }
}

/// The frames on the pictures of `lines`, once each.
fn frames(lines: &[Line]) -> Vec<LinkFrameBox> {
    let image = lines.iter().find_map(|line| line.image.as_ref());
    image.map_or_else(Vec::new, |image| image.placement.link_frames.to_vec())
}

/// Puts a picture of page 1 in, so that the page is shown with it.
fn drawn(inputs: &mut Inputs) {
    let key = key(inputs, 1);
    let picture = image::RgbaImage::new(800, 400);
    let picture = Ok(Source::Raster(picture.into()));
    inputs.images.insert(key, picture);
}

#[test]
fn the_frames_the_pdf_asks_for_are_on_the_picture_of_the_page() {
    let mut inputs = inputs(100);
    let below = (75.0, 60.0, 150.0, 78.0);
    let links = vec![framed_link(&[WORD, below], 3.0), link(&[WORD])];
    set(&mut inputs, 1, links);
    drawn(&mut inputs);
    let (lines, _) = laid(&pages(1), &inputs);
    let frame = |top| LinkFrameBox {
        at: (100, top),
        size: (100, 24),
        line: 4,
        colour: [200, 0, 0],
    };
    assert_eq!(frames(&lines), [frame(40), frame(80)]);
}

#[test]
fn a_thin_frame_of_the_pdf_is_a_pixel_wide_at_least() {
    let mut inputs = inputs(50);
    set(&mut inputs, 1, vec![framed_link(&[WORD], 0.1)]);
    let key = key(&inputs, 1);
    let picture = Ok(Source::Raster(image::RgbaImage::new(400, 200).into()));
    inputs.images.insert(key, picture);
    let (lines, _) = laid(&pages(1), &inputs);
    let lines: Vec<u32> = frames(&lines).iter().map(|frame| frame.line).collect();
    assert_eq!(lines, [1]);
}

#[test]
fn a_page_without_its_picture_has_no_frames() {
    let mut inputs = inputs(100);
    set(&mut inputs, 1, vec![framed_link(&[WORD], 3.0)]);
    let (lines, _) = laid(&pages(1), &inputs);
    assert_eq!(frames(&lines), []);
}

#[test]
fn all_marks_every_link_with_a_thin_frame_by_where_it_goes() {
    let mut inputs = inputs(100);
    inputs.link_marks = LinkMarks::All;
    let web = PageLink {
        target: LinkTarget::Address("https://kiri.example/".to_owned()),
        spot: 0,
        ..framed_link(&[WORD], 3.0)
    };
    set(
        &mut inputs,
        1,
        vec![web, link(&[(75.0, 60.0, 150.0, 78.0)])],
    );
    drawn(&mut inputs);
    let (lines, _) = laid(&pages(1), &inputs);
    let frame = |top, colour| LinkFrameBox {
        at: (100, top),
        size: (100, 24),
        line: 1,
        colour,
    };
    let expected = [frame(40, [9, 105, 218]), frame(80, [200, 30, 140])];
    assert_eq!(frames(&lines), expected);
}

#[test]
fn off_marks_no_link_even_where_the_pdf_asks_for_a_frame() {
    let mut inputs = inputs(100);
    inputs.link_marks = LinkMarks::Off;
    set(&mut inputs, 1, vec![framed_link(&[WORD], 3.0)]);
    drawn(&mut inputs);
    let (lines, _) = laid(&pages(1), &inputs);
    assert_eq!(frames(&lines), []);
}

#[test]
fn a_page_of_many_pieces_has_no_more_frames_than_the_bound() {
    let mut inputs = inputs(100);
    let link = framed_link(&[WORD; 100], 1.0);
    set(&mut inputs, 1, vec![link; 30]);
    drawn(&mut inputs);
    let (lines, _) = laid(&pages(1), &inputs);
    assert_eq!(
        frames(&lines).len(),
        crate::typeset::images::page_links::MOST_LINKS
    );
}

/// The place of the first link that the lines of page 1 carry.
fn first_place(pieces: &[(f32, f32, f32, f32)], zoom: u16) -> LinkPlace {
    let mut inputs = inputs(zoom);
    set(&mut inputs, 1, vec![link(pieces)]);
    let (lines, _) = laid(&pages(1), &inputs);
    let carried = lines.iter().find_map(|line| line.page_links().first());
    carried.unwrap().link.place.clone()
}

#[test]
fn a_link_has_its_pixels_and_every_cell_the_box_round_it_touches() {
    // The box reaches two pixels past the word to the sides, and one above
    // and below: a cell more than the link has, each way.
    let word = first_place(&[WORD], 100);
    let expected = LinkPlace {
        pieces: vec![((100, 40), (100, 24))],
        columns: 9..21,
        rows: 1..4,
    };
    assert_eq!(word, expected);
    // On two lines: the cells of both, and those between.
    let second = (15.0, 48.75, 30.0, 60.0);
    let both = first_place(&[WORD, second], 100);
    assert_eq!(both.pieces, [((100, 40), (100, 24)), ((20, 65), (20, 15))]);
    assert_eq!((both.columns, both.rows), (1..21, 1..5));
}

#[test]
fn the_cells_of_a_box_end_at_the_edges_of_the_page() {
    let whole = first_place(&[(0.0, 0.0, 600.0, 300.0)], 50);
    // 400 by 200 pixels, and the strip under the page.
    assert_eq!(whole.pieces, [((0, 0), (400, 200))]);
    assert_eq!((whole.columns, whole.rows), (0..40, 0..11));
}

/// Lays page 1 out at `zoom` with a framed link and `held` to say what the
/// images hold of its picture, and the frames on it.
fn frames_with(zoom: u16, held: impl FnOnce(&mut Images, ImageKey)) -> Vec<LinkFrameBox> {
    let mut inputs = inputs(zoom);
    set(&mut inputs, 1, vec![framed_link(&[WORD], 3.0)]);
    let key = key(&inputs, 1);
    held(&mut inputs.images, key);
    let (lines, _) = laid(&pages(1), &inputs);
    assert!(lines.iter().any(|line| line.image.is_some()), "a box");
    frames(&lines)
}

fn picture(width: u32, height: u32) -> Source {
    Source::Raster(image::RgbaImage::new(width, height).into())
}

#[test]
fn the_picture_of_the_width_before_has_no_frames() {
    let old = |images: &mut Images, key| {
        images.wait(key, Placeholder::Old(picture(400, 200)));
    };
    assert_eq!(frames_with(100, old), []);
}

#[test]
fn a_page_whose_picture_was_let_go_of_has_no_frames() {
    let evicted = |images: &mut Images, key: ImageKey| {
        images.insert(key.clone(), Ok(picture(800, 400)));
        assert!(images.evict(&key).is_some());
    };
    assert_eq!(frames_with(100, evicted), []);
}

#[test]
fn a_stand_in_of_a_far_page_has_no_frames() {
    let mut inputs = inputs(100);
    set(&mut inputs, 1, vec![framed_link(&[WORD], 3.0)]);
    drawn(&mut inputs);
    inputs.near_pages = Some(NearPages {
        pages: (0, 2)..=(0, 2),
        rows: 10,
    });
    let (lines, _) = laid(&pages(2), &inputs);
    assert!(lines[0].stand_in > 0);
    assert!(lines[0].image.is_none());
    assert_eq!(frames(&lines), []);
}

#[test]
fn a_frame_past_the_edge_of_the_page_ends_at_it() {
    let mut inputs = inputs(100);
    let past = (525.0, 270.0, 700.0, 330.0);
    set(&mut inputs, 1, vec![framed_link(&[past], 3.0)]);
    drawn(&mut inputs);
    let (lines, _) = laid(&pages(1), &inputs);
    let boxes: Vec<_> = (frames(&lines).iter())
        .map(|frame| (frame.at, frame.size))
        .collect();
    assert_eq!(boxes, [((700, 360), (100, 40))]);
}

/// Which line shows which row of the page: the line that `map` gives for each
/// row of page `page` of file 0, counted from 0.
fn lines_of_rows(lines: &[Line], map: &Map, page: usize, rows: u16) -> Vec<usize> {
    let shown = map.page_lines(lines, 0, page).expect("a page laid out");
    (0..rows).map(|row| shown.line(row)).collect()
}

#[test]
fn a_row_of_a_page_is_on_its_line_and_on_its_share_of_the_stand_ins() {
    // Pages of 400 pixels: 21 rows of 20 pixels, the strip with them.
    let document = pages(3);
    let mut inputs = inputs(100);
    let (lines, map) = laid(&document, &inputs);
    let rows = crate::typeset::images::size::page_rows((600.0, 300.0), inputs.page_room());
    assert_eq!(rows, 21);
    for page in 0..3 {
        let own: Vec<usize> = (0..rows).map(|row| page * rows + row).collect();
        assert_eq!(lines_of_rows(&lines, &map, page, 21), own, "{page}");
    }
    // Page 2 alone is its rows: the others are lines of 8, 8 and 5 rows.
    inputs.near_pages = Some(NearPages {
        pages: (0, 2)..=(0, 2),
        rows: 8,
    });
    let (lines, map) = laid(&document, &inputs);
    let far = |first: usize| -> Vec<usize> { (0..rows).map(|row| first + row / 8).collect() };
    assert_eq!(lines_of_rows(&lines, &map, 0, 21), far(0));
    let own: Vec<usize> = (0..rows).map(|row| 3 + row).collect();
    assert_eq!(lines_of_rows(&lines, &map, 1, 21), own);
    assert_eq!(lines_of_rows(&lines, &map, 2, 21), far(3 + rows));
    // No row is past the page's end, and no page past the last.
    let last = map.page_lines(&lines, 0, 2).unwrap();
    assert_eq!(last.line(u16::MAX), lines.len() - 1);
    assert_eq!(map.page_lines(&lines, 0, 3), None);
}

#[test]
fn every_row_of_a_page_that_failed_is_on_the_first_line_of_its_reason() {
    let mut inputs = inputs(100);
    let failed = crate::typeset::images::ImageError::PageLimit("too slow ".repeat(30));
    let key = key(&inputs, 2);
    inputs.images.insert(key, Err(failed));
    let (lines, map) = laid(&pages(3), &inputs);
    let first = map.start(&crate::typeset::block::BlockInfo::new(0, vec![1]));
    let first = first.expect("the page's first line");
    assert_eq!(lines_of_rows(&lines, &map, 1, 21), [first; 21]);
}

#[test]
fn a_place_on_a_page_is_on_the_row_that_has_its_pixels() {
    // 300 points are 400 pixels, 20 rows, at 100 %, and half of that at 50 %.
    let points = (600.0, 300.0);
    let rows = |zoom| {
        let row_of = super::rows_on_page(points, inputs(zoom).page_room());
        [0.0, 14.9, 15.1, 150.1, 299.9, 9000.0].map(row_of)
    };
    assert_eq!(rows(100), [0, 0, 1, 10, 19, 20]);
    assert_eq!(rows(50), [0, 0, 0, 5, 9, 10]);
    // A page of no size has the one row.
    let none = super::rows_on_page((0.0, 0.0), inputs(100).page_room());
    assert_eq!(none(100.0), 0);
}

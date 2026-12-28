use std::rc::Rc;

use image::Rgba;

use super::*;
use crate::present::adapter::{Identity, Sending};
use crate::present::encoder::tests::{caps, keys, sequences};
use crate::present::output::{Page, Writer};
use crate::present::presenter::Presenter;
use crate::present::scene::{Area, Scene, Surface};
use crate::typeset::images::page_links::LINK_BLUE;
use crate::typeset::images::size::{BoxKind, LinkFrameBox, PageBox, Size};
use crate::typeset::images::{ImageKey, Source};
use crate::typeset::style::Line;

/// A grey page of 12 × 4 cells of 10 × 20 pixels, which has the frames
/// `frames`.
fn page(frames: &[LinkFrameBox]) -> (Images, Placement) {
    let size = Size {
        width: 120,
        height: 80,
        columns: 12,
        rows: 4,
    };
    let mut images = Images::new();
    let pixels = RgbaImage::from_pixel(120, 80, Rgba([200, 200, 200, 255]));
    images.insert("p.png", Ok(Source::Raster(pixels.into())));
    let placement = Placement {
        link_frames: frames.into(),
        ..Placement::block(ImageKey::from("p.png"), size, Shows::Image)
    };
    (images, placement)
}

/// The boxes of a link of 24 × 14 pixels at `x` on row 1, and of one of
/// 14 × 14 on row 2.
fn two_lines(x: u32) -> PageBoxes {
    let first = (x / 10) as u16;
    let one = |at, size| PageBox {
        at,
        size,
        colour: LINK_BLUE,
        kind: BoxKind::Link,
    };
    PageBoxes {
        band: 0,
        boxes: vec![one((x, 23), (24, 14)), one((22, 43), (14, 14))],
        columns: first.min(2)..(x + 26).div_ceil(10) as u16,
        rows: 1..3,
    }
}

/// The pixels of `boxes` on `placement`, in cells of 10 × 20 pixels.
fn cut(placement: &Placement, boxes: &PageBoxes, images: &Images) -> RgbaImage {
    let page = BoxedPage::new(placement, images, (10, 20)).unwrap();
    page.cut(boxes)
}

/// Each second pixel across and each third down of `pixels`, as a letter for
/// what is there: the box's frame, its ground, the page, a frame of the page.
fn drawn(pixels: &RgbaImage) -> String {
    let letter = |pixel: &Rgba<u8>| match pixel.0 {
        [9, 105, 218, 255] => '#',
        [200, 200, 200, 255] => '.',
        [200, 0, 0, 255] => 'R',
        [151, 175, 204, 255] => '+',
        other => panic!("{other:?}"),
    };
    (0..pixels.height())
        .step_by(3)
        .map(|y| {
            let across = (0..pixels.width()).step_by(2);
            let row: String = across.map(|x| letter(pixels.get_pixel(x, y))).collect();
            row + "\n"
        })
        .collect()
}

#[test]
fn the_box_is_drawn_at_the_pieces_over_the_frames_of_the_page() {
    // A frame of the page, beside the link, that the box does not cover.
    let frame = LinkFrameBox {
        at: (40, 46),
        size: (30, 12),
        line: 2,
        colour: [200, 0, 0],
    };
    let (images, placement) = page(&[frame]);
    let pixels = cut(&placement, &two_lines(44), &images);
    assert_eq!(pixels.dimensions(), (50, 40), "five columns, two rows");
    insta::assert_snapshot!(drawn(&pixels));
}

/// The inset of `link` on `placement` as `encoder` gives it in a frame of its
/// own, and what was sent for it.
fn asked(
    encoder: &mut Encoder,
    (images, placement): (&Images, &Placement),
    link: &PageBoxes,
    caps: &Capabilities,
) -> (Option<Inset>, Vec<u8>) {
    encoder.start_frame();
    let mut out = Vec::new();
    let inset = encoder
        .boxed_inset(placement, link, images, caps, &mut out)
        .unwrap();
    (inset, out)
}

/// The controls of the sequences of `out` that delete, and of those that send.
fn deletes_and_sends(out: &[u8]) -> (usize, usize) {
    let all = sequences(out);
    let deletes = all.iter().filter(|one| keys(one).contains("a=d")).count();
    let sends = all.iter().filter(|one| keys(one).contains("s=")).count();
    (deletes, sends)
}

#[test]
fn only_the_cells_of_the_box_are_sent_once_for_all_their_rows() {
    let (images, placement) = page(&[]);
    let (caps, link) = (caps(), two_lines(44));
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let shown = (&images, &placement);
    let (inset, out) = asked(&mut encoder, shown, &link, &caps);
    let inset = inset.unwrap();
    assert_eq!((inset.columns.clone(), inset.rows.clone()), (2..7, 1..3));
    assert_eq!(deletes_and_sends(&out), (0, 1));
    let out = String::from_utf8(out).unwrap();
    assert!(out.contains("s=50,v=40"), "{out:?}");
    // The next row, and the next frame, ask again.
    let (again, out) = asked(&mut encoder, shown, &link, &caps);
    assert_eq!((again.unwrap(), out), (inset, Vec::new()));
}

#[test]
fn another_link_replaces_the_box_of_the_one_before() {
    let (images, placement) = page(&[]);
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let shown = (&images, &placement);
    let (first, _) = asked(&mut encoder, shown, &two_lines(44), &caps);
    let (second, out) = asked(&mut encoder, shown, &two_lines(64), &caps);
    assert_ne!(first.unwrap().image, second.unwrap().image);
    assert_eq!(deletes_and_sends(&out), (1, 1));
    assert_eq!(encoder.ledger.ids_of(&placement).count(), 1);
}

#[test]
fn a_lost_or_changed_page_has_its_box_sent_again_and_a_page_gone_has_it_deleted() {
    let (mut images, placement) = page(&[]);
    let (caps, link) = (caps(), two_lines(44));
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let (first, _) = asked(&mut encoder, (&images, &placement), &link, &caps);
    encoder.lost();
    let (again, out) = asked(&mut encoder, (&images, &placement), &link, &caps);
    assert_eq!(first, again);
    assert_eq!(deletes_and_sends(&out), (0, 1));
    let other = RgbaImage::from_pixel(120, 80, Rgba([255, 255, 255, 255]));
    images.insert("p.png", Ok(Source::Raster(other.into())));
    encoder.changed();
    let (changed, out) = asked(&mut encoder, (&images, &placement), &link, &caps);
    assert_ne!(first, changed);
    assert_eq!(deletes_and_sends(&out), (1, 1));
    encoder.keep(&[], &caps);
    let mut out = Vec::new();
    encoder.delete_unused(&mut out).unwrap();
    assert_eq!(deletes_and_sends(&out), (1, 0));
}

#[test]
fn a_page_whose_picture_is_not_there_has_no_box() {
    let (images, placement) = page(&[]);
    let (caps, link) = (caps(), two_lines(44));
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let old = Placement {
        shows: Shows::Placeholder,
        ..placement.clone()
    };
    let nothing = (None, Vec::new());
    assert_eq!(
        asked(&mut encoder, (&images, &old), &link, &caps),
        nothing.clone()
    );
    assert_eq!(
        asked(&mut encoder, (&Images::new(), &placement), &link, &caps),
        nothing
    );
}

#[test]
fn a_terminal_that_holds_no_images_is_offered_the_pixels_in_each_frame() {
    let (images, placement) = page(&[]);
    let link = two_lines(44);
    let expected = cut(&placement, &link, &images);
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::sixel(40)
    };
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut ids: Vec<Identity> = Vec::new();
    for _ in 0..2 {
        let (inset, out) = asked(&mut encoder, (&images, &placement), &link, &caps);
        assert!(out.is_empty(), "nothing is sent");
        let id = inset.unwrap().image;
        assert_eq!(*encoder.drawn_frames[&id], expected);
        ids.push(id);
    }
    assert_eq!(ids[0], ids[1]);
}

/// The rows of the page beside a bar of `bar` columns, with the link
/// selected, drawn on a terminal with `caps`.
fn beside_a_bar(bar: usize, caps: &Capabilities) -> String {
    let (images, placement) = page(&[]);
    let placement = Rc::new(placement);
    let link = Rc::new(two_lines(44));
    let lines: Vec<Line> = (0..4)
        .map(|row| {
            let mut line = Line::image(Rc::clone(&placement), row);
            let image = line.image.as_mut().unwrap();
            image.boxes = link.rows.contains(&row).then(|| Rc::clone(&link));
            line
        })
        .collect();
    let mut encoder = Encoder::with(Sending::default(), caps);
    let mut writer = Writer::new(&images, caps, Page::default(), &mut encoder);
    let area = Area {
        column: bar + 1,
        row: 1,
        columns: 40 - bar,
        rows: 4,
    };
    let scene = Scene {
        window: (40, 4),
        surfaces: vec![Surface::Lines {
            area,
            lines: &lines,
            dim: false,
        }],
    };
    let mut out = Vec::new();
    Presenter::default()
        .present(&scene, &mut writer, &mut out)
        .unwrap();
    String::from_utf8(out).unwrap()
}

#[test]
fn the_box_is_on_the_page_beside_the_contents_bar_too() {
    use crate::present::kitty::graphics::{DIACRITICS, PLACEHOLDER};
    // The first cell of row 0 of an image, and the cells of the page's row 1
    // right of the box, which name their column: 7.
    let first = format!("{PLACEHOLDER}{0}{0}", DIACRITICS[0]);
    let after = format!("{PLACEHOLDER}{}{}", DIACRITICS[1], DIACRITICS[7]);
    for bar in [0, 10] {
        let out = beside_a_bar(bar, &caps());
        // The page's own row 0 and the box's.
        assert_eq!(out.matches(&first).count(), 2, "{bar} {out:?}");
        assert!(out.contains(&after), "{bar} {out:?}");
        let sixel = Capabilities {
            cell_pixels: Some((10, 20)),
            ..Capabilities::sixel(40)
        };
        // Two rows of one sixel, and two of three.
        let out = beside_a_bar(bar, &sixel);
        assert_eq!(out.matches("\x1bP").count(), 8, "{bar} {out:?}");
    }
}

/// The boxes of a match of 24 × 14 pixels at `x` on row `band`, the band being
/// one row, the current one or not.
fn found(x: u32, band: u16, current: bool) -> PageBoxes {
    let kind = match current {
        true => BoxKind::Current,
        false => BoxKind::Match,
    };
    PageBoxes {
        band,
        columns: (x / 10) as u16..(x + 24).div_ceil(10) as u16,
        rows: band..band + 1,
        boxes: vec![PageBox {
            at: (x, u32::from(band) * 20 + 3),
            size: (24, 14),
            colour: [255, 255, 0],
            kind,
        }],
    }
}

#[test]
fn a_match_is_seen_through_and_the_current_one_has_a_frame() {
    let (images, placement) = page(&[]);
    let at = |current, x, y| {
        let pixels = cut(&placement, &found(42, 1, current), &images);
        assert_eq!(pixels.dimensions(), (30, 20));
        pixels.get_pixel(x, y).0
    };
    // The page is 200 grey: 96 of 255 of yellow over it.
    let (page, ground) = ([200, 200, 200, 255], [220, 220, 124, 255]);
    let frame = [255, 255, 0, 255];
    for current in [false, true] {
        assert_eq!(at(current, 14, 10), ground);
    }
    // The left edge of the match is at 2, and its frame at 0 and 1.
    assert_eq!((at(false, 1, 10), at(true, 1, 10)), (page, frame));
    assert_eq!((at(false, 2, 10), at(true, 2, 10)), (ground, ground));
}

#[test]
fn the_bands_of_a_page_are_held_side_by_side_and_only_those_that_change_are_sent() {
    let (images, placement) = page(&[]);
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut frame = |current: u16| {
        encoder.start_frame();
        let before = SCALED.with(Counter::get);
        let mut out = Vec::new();
        for band in 0..4 {
            let boxes = found(12 + 2 * u32::from(band), band, band == current);
            let inset = encoder.boxed_inset(&placement, &boxes, &images, &caps, &mut out);
            assert_eq!(inset.unwrap().unwrap().rows, band..band + 1);
        }
        let held = encoder.ledger.ids_of(&placement).count();
        let scaled = SCALED.with(Counter::get) - before;
        (deletes_and_sends(&out), held, scaled)
    };
    // The page is scaled once for all four.
    assert_eq!(frame(0), ((0, 4), 4, 1));
    // `n`: the bands of the two matches.
    assert_eq!(frame(1), ((2, 2), 4, 1));
    assert_eq!(frame(1), ((0, 0), 4, 0));
}

#[test]
fn matches_over_each_other_are_laid_on_the_page_once() {
    let (images, placement) = page(&[]);
    for current in [false, true] {
        let one = found(42, 1, current);
        // More of it to the right, over the edge of the cells asked for.
        let more = |nth: u32| PageBox {
            at: (42 + nth, 23),
            ..one.boxes[0].clone()
        };
        let stacked = PageBoxes {
            boxes: (0..5000).map(|nth| more(nth % 10)).collect(),
            ..one.clone()
        };
        let pixels = cut(&placement, &stacked, &images);
        // The text of the page is still seen through it.
        assert_eq!(pixels.get_pixel(20, 8).0, [220, 220, 124, 255], "{current}");
    }
}

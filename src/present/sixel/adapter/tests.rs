use std::cell::Cell;

use image::RgbaImage;

use super::*;
use crate::present::adapter::Identity;
use crate::present::sixel::Options;
use crate::typeset::images::size::{Placement, Shows, Size};
use crate::typeset::images::{ImageKey, Images};

const IMAGE: Identity = Identity::new(0x0102_0304);

/// A block of 2 × 3 cells of 10 × 20 pixels.
fn block() -> Placement {
    let size = Size {
        width: 20,
        height: 60,
        columns: 2,
        rows: 3,
    };
    Placement::block(ImageKey::from("r.png"), size, Shows::Image)
}

/// Its pixels: red over green over blue, a cell's height each.
fn picture() -> RgbaImage {
    RgbaImage::from_fn(20, 60, |_, y| match y / 20 {
        0 => image::Rgba([200, 0, 0, 255]),
        1 => image::Rgba([0, 200, 0, 255]),
        _ => image::Rgba([0, 0, 200, 255]),
    })
}

fn link(columns: Range<u16>) -> RowLink {
    RowLink {
        columns,
        url: Rc::from("https://l.example/"),
        link: (0, 0),
    }
}

/// The adapter with xterm's limits.
fn xterm() -> Sixel {
    Sixel::new(&SixelGraphics {
        terminal: Some("XTerm(407)".into()),
        max_width: 1000,
        registers: 256,
    })
}

/// What `sixel` writes for row `at` of the block on `background`, with
/// `asked` counting the times it asked for the pixels.
fn written(sixel: &mut Sixel, at: u16, background: Option<Rgb>, asked: &Cell<usize>) -> Vec<u8> {
    let (placement, images) = (block(), Images::new());
    let pixels = || {
        asked.set(asked.get() + 1);
        Ok(Rc::new(picture()))
    };
    let row = Row {
        image: IMAGE,
        placement: &placement,
        images: &images,
        row: at,
        columns: 0..2,
        frame: None,
        background,
        links: &[],
        inset: None,
        whole: false,
        last: false,
        cell: (10, 20),
        pixels: Some(&pixels),
    };
    let mut out = Vec::new();
    sixel.write_row(&row, &mut out).unwrap();
    out
}

#[test]
fn sixel_holds_nothing_draws_pixels_and_has_sixel_s_three_ways() {
    let mut sixel = xterm();
    let facts = sixel.facts();
    assert_eq!(facts.model, Model::Inline);
    assert!(!sixel.holds_images() && sixel.held().is_none());
    assert_eq!(facts.signal, FrameSignal::Nothing);
    assert_eq!(facts.playback, Playback::None);
    assert_eq!(facts.max_pixels_across, Some(1000));
    assert!(!facts.places);
    assert_eq!(facts.drawing, Drawing::Pixels);
    assert!(facts.scrolls_on_last_row && facts.draws_by_row && facts.redraws_on_focus);
}

#[test]
fn a_row_is_blank_cells_and_its_slice_between_saved_cursors() {
    let asked = Cell::new(0);
    let out = written(&mut xterm(), 1, None, &asked);
    let prepared = Prepared::new(&picture(), Options::new());
    let slice = prepared.slice(0, 20, 20, 20);
    let expected = [b"\x1b7  \x1b8".as_slice(), &slice, b"\x1b8\x1b[2C"].concat();
    assert_eq!(out, expected);
}

#[test]
fn a_row_asked_for_again_is_the_one_encoded_and_its_picture_is_prepared_once() {
    let mut sixel = xterm();
    let asked = Cell::new(0);
    let first = written(&mut sixel, 0, None, &asked);
    assert_eq!(written(&mut sixel, 0, None, &asked), first);
    assert_eq!(asked.get(), 1);
    // Another row is another slice of the same picture.
    let second = written(&mut sixel, 1, None, &asked);
    assert_ne!(first, second);
    assert_eq!(asked.get(), 1);
    // The same row on another colour is another picture.
    written(&mut sixel, 0, Some([1, 2, 3]), &asked);
    assert_eq!(asked.get(), 2);
    assert_eq!(sixel.kept(), 3);
    assert_eq!(sixel.prepared.len(), 2);
}

#[test]
fn what_is_kept_stays_past_a_frame_and_goes_as_the_pager_quits() {
    let mut sixel = xterm();
    let asked = Cell::new(0);
    let first = written(&mut sixel, 0, None, &asked);
    sixel.release_unused();
    assert_eq!(written(&mut sixel, 0, None, &asked), first);
    assert_eq!(asked.get(), 1);
    sixel.release_all();
    assert_eq!((sixel.kept(), sixel.prepared.len()), (0, 0));
    assert_eq!(written(&mut sixel, 0, None, &asked), first);
    assert_eq!(asked.get(), 2);
}

#[test]
fn a_row_whose_pixels_are_neither_kept_nor_offered_is_refused() {
    let (placement, images) = (block(), Images::new());
    let row = Row {
        image: IMAGE,
        placement: &placement,
        images: &images,
        row: 0,
        columns: 0..2,
        frame: None,
        background: None,
        links: &[link(0..1)],
        inset: None,
        whole: false,
        last: true,
        cell: (10, 20),
        pixels: None,
    };
    let error = xterm().write_row(&row, &mut Vec::new()).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn a_row_wider_than_the_terminal_takes_is_tiles_side_by_side() {
    let mut narrow = Sixel::new(&SixelGraphics {
        terminal: None,
        max_width: 10,
        registers: 256,
    });
    let out = written(&mut narrow, 2, None, &Cell::new(0));
    let prepared = Prepared::new(&picture(), Options::new());
    let (left, right) = (
        prepared.slice(0, 40, 10, 20),
        prepared.slice(10, 40, 10, 20),
    );
    let expected = [
        b"\x1b7  \x1b8".as_slice(),
        &left,
        b"\x1b8\x1b[1C",
        &right,
        b"\x1b8\x1b[2C",
    ]
    .concat();
    assert_eq!(out, expected);
}

#[test]
fn links_are_clipped_to_the_written_columns_and_counted_from_the_first() {
    let runs = |links: &[RowLink], written: Range<u16>| -> Vec<Range<u16>> {
        clip(links, &written)
            .into_iter()
            .map(|run| run.columns)
            .collect()
    };
    let written = 4..10;
    // Before, across the start, inside, across the end and after.
    assert_eq!(
        runs(&[link(0..3)], written.clone()),
        Vec::<Range<u16>>::new()
    );
    assert_eq!(runs(&[link(2..6)], written.clone()), vec![0..2]);
    assert_eq!(runs(&[link(5..8)], written.clone()), vec![1..4]);
    assert_eq!(runs(&[link(8..14)], written.clone()), vec![4..6]);
    assert_eq!(
        runs(&[link(10..12)], written.clone()),
        Vec::<Range<u16>>::new()
    );
    // Touching the edges leaves nothing, and a link over all of them
    // is all of them.
    assert_eq!(
        runs(&[link(0..4)], written.clone()),
        Vec::<Range<u16>>::new()
    );
    assert_eq!(runs(&[link(0..20)], written), vec![0..6]);
    // Several, in order, each by itself.
    assert_eq!(
        runs(&[link(0..5), link(6..7), link(9..12)], 4..10),
        [0..1, 2..3, 5..6]
    );
}

use std::cell::Cell;

use image::RgbaImage;

use super::*;
use crate::present::adapter::{Cells, Identity, Plan, RowPlan, Slices};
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
    let pixels = |_: Identity| {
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
    assert_eq!(facts.signal, FrameSignal::CursorQuery);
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

/// A plan for the block's three rows: the first two on the terminal's own
/// background and the last on `[1, 2, 3]`.
fn plan() -> Plan {
    let row = |row, background| RowPlan {
        row,
        columns: 0..2,
        background,
    };
    Plan {
        cells: Cells {
            columns: 2,
            rows: 3,
        },
        run: None,
        cell: (10, 20),
        rows: vec![row(0, None), row(1, None), row(2, Some([1, 2, 3]))],
        share: 1,
    }
}

/// A picture of the block's size in one colour, `n` telling which.
fn frame(n: u8) -> RgbaImage {
    RgbaImage::from_fn(20, 60, |x, y| {
        image::Rgba([n.wrapping_mul(40), (y * 4) as u8, (x * 9) as u8, 255])
    })
}

/// What `sixel` writes for row `at` of the block under `image`, with
/// `pixels` the picture to encode it from if it holds nothing of the row.
fn written_of(
    sixel: &mut Sixel,
    image: Identity,
    at: u16,
    background: Option<Rgb>,
    pixels: Option<&dyn Fn(Identity) -> io::Result<Rc<RgbaImage>>>,
) -> io::Result<Vec<u8>> {
    let (placement, images) = (block(), Images::new());
    let row = Row {
        image,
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
        pixels,
    };
    let mut out = Vec::new();
    sixel.write_row(&row, &mut out)?;
    Ok(out)
}

/// The identity of `frame` in the block's cells.
fn id_of(frame: &RgbaImage) -> Identity {
    let (width, height) = frame.dimensions();
    Identity::of(frame.as_raw(), width, height, plan().cells, None)
}

/// What the preparing part of `sixel` makes of `frame`.
fn prepared_ahead(sixel: &Sixel, frame: &RgbaImage) -> Slices {
    let prepare = sixel.preparing(plan()).expect("sixel prepares");
    prepare.prepare(frame, 0).expect("the frame is prepared")
}

#[test]
fn the_slices_made_ahead_are_the_bytes_the_adapter_writes_itself() {
    let picture = frame(1);
    let image = id_of(&picture);
    let ahead = prepared_ahead(&xterm(), &picture);
    assert_eq!(ahead.image, image);
    let mut adopter = xterm();
    adopter.adopt(vec![ahead], false);
    // The adapter that adopted them is given no pixels: it holds each row.
    let mut own = xterm();
    let pixels = |_: Identity| Ok(Rc::new(picture.clone()));
    for (at, background) in [(0, None), (1, None), (2, Some([1, 2, 3]))] {
        let adopted = written_of(&mut adopter, image, at, background, None).unwrap();
        let encoded = written_of(&mut own, image, at, background, Some(&pixels)).unwrap();
        assert_eq!(adopted, encoded, "row {at}");
    }
}

#[test]
fn rows_that_were_adopted_weigh_what_they_would_encoded_in_the_frame() {
    let picture = frame(2);
    let ahead = prepared_ahead(&xterm(), &picture);
    let weight = ahead.weight();
    let mut adopter = xterm();
    adopter.adopt(vec![ahead], false);
    assert_eq!(adopter.kept(), 3);
    assert_eq!(adopter.slices.weight(), weight);
    let mut own = xterm();
    let pixels = |_: Identity| Ok(Rc::new(picture.clone()));
    for (at, background) in [(0, None), (1, None), (2, Some([1, 2, 3]))] {
        written_of(&mut own, id_of(&picture), at, background, Some(&pixels)).unwrap();
    }
    assert_eq!(own.slices.weight(), weight);
}

#[test]
fn sixel_prepares_ahead_and_kitty_prepares_nothing() {
    // Only sixel prepares; the contract's default says none.
    assert!(xterm().preparing(plan()).is_some());
    let kitty = crate::present::chosen::Chosen::Kitty(Default::default());
    assert!(kitty.preparing(plan()).is_none());
}

#[test]
fn a_frame_is_not_prepared_once_the_frames_before_it_took_the_share_of_the_cache() {
    let picture = frame(3);
    let one = prepared_ahead(&xterm(), &picture).weight();
    let prepare = xterm().preparing(plan()).unwrap();
    // The pins may take half the cache's budget, 32 MiB.
    let half = SLICES / 2;
    assert!(prepare.prepare(&picture, 0).is_some());
    assert!(prepare.prepare(&picture, half - one).is_some(), "just fits");
    assert!(prepare.prepare(&picture, half - one + 1).is_none());
    assert!(prepare.prepare(&picture, half).is_none());
    // Two placements of the picture share it.
    let shared = xterm().preparing(Plan { share: 2, ..plan() }).unwrap();
    assert!(shared.prepare(&picture, half / 2 - one).is_some());
    assert!(shared.prepare(&picture, half / 2 - one + 1).is_none());
}

/// A sixel adapter whose slice cache holds `budget` bytes.
fn small(budget: usize) -> Sixel {
    Sixel::sized(
        &SixelGraphics {
            terminal: None,
            max_width: 1000,
            registers: 256,
        },
        budget,
    )
}

#[test]
fn the_first_frames_of_a_long_animation_stay_pinned_and_the_rest_are_encoded_in_the_frame() {
    let frames: Vec<RgbaImage> = (0..8).map(frame).collect();
    let weights: Vec<usize> = (frames.iter())
        .map(|picture| prepared_ahead(&xterm(), picture).weight())
        .collect();
    // The pins take half the budget: the first six frames and a byte more,
    // which is less than the seventh.
    let mut sixel = small(2 * weights[..6].iter().sum::<usize>() + 2);
    let ahead: Vec<Slices> = (frames.iter())
        .map(|picture| prepared_ahead(&sixel, picture))
        .collect();
    let ids: Vec<Identity> = ahead.iter().map(|slices| slices.image).collect();
    sixel.adopt(ahead, true);
    assert_eq!(sixel.slices.pinned(), weights[..6].iter().sum::<usize>());
    // Other rows are written meanwhile, more than the cache holds.
    let other = frame(100);
    let others = |_: Identity| Ok(Rc::new(other.clone()));
    for n in 0..80 {
        for at in 0..2 {
            written_of(&mut sixel, Identity::new(1000 + n), at, None, Some(&others)).unwrap();
        }
    }
    let asked = Cell::new(0);
    for round in 0..2 {
        for (n, picture) in frames.iter().enumerate() {
            let before = asked.get();
            let pixels = |_: Identity| {
                asked.set(asked.get() + 1);
                Ok(Rc::new(picture.clone()))
            };
            for (at, background) in [(0, None), (1, None), (2, Some([1, 2, 3]))] {
                written_of(&mut sixel, ids[n], at, background, Some(&pixels)).unwrap();
            }
            let pinned = n < 6;
            let encoded = asked.get() > before;
            // A frame that was not pinned and was lost is encoded in the
            // frame, and then it is kept as any other, so only the first
            // round tells for it.
            if pinned || round == 0 {
                assert_eq!(
                    encoded,
                    !pinned,
                    "frame {n} of round {round} is {}pinned, and pixels were {}asked for",
                    if pinned { "" } else { "not " },
                    if encoded { "" } else { "not " },
                );
            }
        }
    }
}

#[test]
fn what_was_unpinned_goes_when_the_cache_is_full_and_the_pins_can_be_given_again() {
    let frames: Vec<RgbaImage> = (0..2).map(frame).collect();
    let mut sixel = small(1 << 20);
    let ahead: Vec<Slices> = frames.iter().map(|f| prepared_ahead(&sixel, f)).collect();
    let weight: usize = ahead.iter().map(Slices::weight).sum();
    let ids: Vec<Identity> = ahead.iter().map(|slices| slices.image).collect();
    sixel.adopt(ahead, true);
    assert_eq!(sixel.slices.pinned(), weight);
    sixel.unpin(&ids);
    assert_eq!(sixel.slices.pinned(), 0);
    sixel.pin(&ids);
    assert_eq!(sixel.slices.pinned(), weight);
}

#[test]
fn the_page_s_stills_find_room_beside_a_full_pin_budget() {
    let frames: Vec<RgbaImage> = (0..40).map(frame).collect();
    let weights: Vec<usize> = (frames.iter())
        .map(|picture| prepared_ahead(&xterm(), picture).weight())
        .collect();
    // A cache of about ten frames, with as many frames as the pins take
    // (half of it) adopted and pinned, and a good many more that are over.
    let budget = 10 * weights.iter().sum::<usize>() / frames.len();
    let mut sixel = small(budget);
    let ahead: Vec<Slices> = frames.iter().map(|f| prepared_ahead(&sixel, f)).collect();
    sixel.adopt(ahead, true);
    let pinned = sixel.slices.pinned();
    assert!(
        pinned > budget / 2 - weights[0] * 2 && pinned <= budget / 2,
        "{pinned}"
    );
    // Stills are written, more than the room left, and each is found again
    // as long as it is among the last ones.
    let still = frame(200);
    let asked = Cell::new(0);
    let pixels = |_: Identity| {
        asked.set(asked.get() + 1);
        Ok(Rc::new(still.clone()))
    };
    for n in 0..60 {
        written_of(&mut sixel, Identity::new(500 + n), 0, None, Some(&pixels)).unwrap();
    }
    assert_eq!(sixel.slices.pinned(), pinned, "the pins stayed");
    assert!(sixel.slices.weight() <= budget);
    let before = asked.get();
    written_of(&mut sixel, Identity::new(559), 0, None, Some(&pixels)).unwrap();
    written_of(&mut sixel, Identity::new(558), 0, None, Some(&pixels)).unwrap();
    assert_eq!(asked.get(), before, "the last stills were found");
}

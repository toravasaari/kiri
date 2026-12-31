use image::RgbaImage;

use super::*;
use crate::present::adapter::{Prepare, Sending, Slices};
use crate::present::chosen::Chosen;
use crate::testing::cpu_of;
use crate::typeset::caps::{BlockGraphics, Depth, Graphics, Group, Set};
use crate::typeset::images::size::{Shows, Size};
use crate::typeset::images::{ImageKey, Source};
use crate::typeset::style::Line;

/// A red image of 2 × 3 cells of 10 × 20 pixels, named `name`.
fn red(name: &str) -> (Images, Placement) {
    let size = Size {
        width: 20,
        height: 60,
        columns: 2,
        rows: 3,
    };
    let mut images = Images::new();
    let pixels = RgbaImage::from_pixel(20, 60, image::Rgba([200, 0, 0, 255]));
    images.insert(
        name,
        Ok(crate::typeset::images::Source::Raster((pixels).into())),
    );
    (
        images,
        Placement::block(ImageKey::from(name), size, Shows::Image),
    )
}

/// An encoder for a terminal that draws sixel, 40 cells wide.
fn on_sixel() -> (Encoder, Capabilities) {
    let caps = Capabilities::sixel(40);
    (Encoder::with(Sending::default(), &caps), caps)
}

/// The row `row` of image `id` in `placement`, its whole width, as frame
/// `frame`, with no pixels offered: it is drawn from what the adapter holds.
fn row_of<'a>(
    id: Identity,
    placement: &'a Placement,
    images: &'a Images,
    caps: &Capabilities,
    row: u16,
    frame: Option<u32>,
    last: bool,
) -> Row<'a> {
    Row {
        image: id,
        placement,
        images,
        row,
        columns: 0..placement.size.columns,
        frame,
        background: None,
        links: &[],
        inset: None,
        whole: false,
        last,
        cell: cell_size(caps),
        pixels: None,
    }
}

/// The identity of the first row of `placement` and the bytes the
/// encoder's adapter writes for it, as the writer asks for them.
fn written(
    encoder: &mut Encoder,
    placement: &Placement,
    images: &Images,
    caps: &Capabilities,
) -> (Identity, Vec<u8>) {
    let mut sends = Vec::new();
    let id = encoder.id(placement, images, caps, &mut sends).unwrap();
    assert!(sends.is_empty(), "{sends:?}");
    let row = row_of(id, placement, images, caps, 0, None, false);
    let mut out = Vec::new();
    encoder.write_row(row, caps, &mut out).unwrap();
    (id, out)
}

/// How many slices the encoder's sixel adapter keeps.
fn kept(encoder: &Encoder) -> usize {
    match &encoder.adapter {
        Chosen::Sixel(sixel) => sixel.kept(),
        Chosen::Blocks(blocks) => blocks.kept(),
        Chosen::Kitty(_) | Chosen::Placed(_) => panic!("the encoder is not on sixel or blocks"),
    }
}

#[test]
fn a_terminal_that_holds_no_images_is_sent_nothing_and_holds_no_bytes() {
    let (images, placement) = red("r.png");
    let (mut encoder, caps) = on_sixel();
    let (_, out) = written(&mut encoder, &placement, &images, &caps);
    assert!(out.starts_with(b"\x1b7  \x1b8\x1bP"), "{out:?}");
    assert_eq!(encoder.image_bytes(), 0);
}

#[test]
fn pixels_that_change_are_sliced_again_and_those_that_do_not_are_not() {
    let (images, placement) = red("r.png");
    let (mut encoder, caps) = on_sixel();
    let (id, before) = written(&mut encoder, &placement, &images, &caps);
    // A reload that leaves the pixels as they were scales them again
    // and finds the same id, so the slice is the kept one.
    encoder.changed();
    assert_eq!(
        written(&mut encoder, &placement, &images, &caps),
        (id, before.clone())
    );
    assert_eq!(kept(&encoder), 1);
    let mut blue = Images::new();
    let pixels = RgbaImage::from_pixel(20, 60, image::Rgba([0, 0, 200, 255]));
    blue.insert("r.png", Ok(Source::Raster((pixels).into())));
    encoder.changed();
    let (other, after) = written(&mut encoder, &placement, &blue, &caps);
    assert_ne!(other, id);
    assert_ne!(before, after);
    assert_eq!(kept(&encoder), 2);
}

#[test]
fn the_rows_encoded_stay_from_frame_to_frame_until_the_pager_quits() {
    let (images, placement) = red("r.png");
    let (mut encoder, caps) = on_sixel();
    let first = written(&mut encoder, &placement, &images, &caps);
    assert_eq!(kept(&encoder), 1);
    // A frame ends: the lines still place the image, and its row is
    // the one encoded.
    encoder.keep(&[Line::image(Rc::new(placement.clone()), 0)], &caps);
    encoder.discard_unused();
    assert_eq!(kept(&encoder), 1);
    assert_eq!(written(&mut encoder, &placement, &images, &caps), first);
    assert_eq!(kept(&encoder), 1);
    // A frame whose lines place it no more lets go of its id, not of
    // what was encoded of it.
    encoder.keep(&[], &caps);
    encoder.discard_unused();
    assert_eq!(kept(&encoder), 1);
    // The pager quits: everything goes.
    encoder.discard_all();
    assert_eq!(kept(&encoder), 0);
    assert_eq!(written(&mut encoder, &placement, &images, &caps), first);
}

#[test]
fn pixels_scaled_before_the_last_are_scaled_anew_for_the_adapter() {
    let (images, placement) = red("r.png");
    let (mut encoder, caps) = on_sixel();
    let (id, offered) = written(&mut encoder, &placement, &images, &caps);
    assert!(matches!(encoder.last_scaled, Some((last, _)) if last == id));
    // Another image was scaled since, and nothing of this one is kept.
    encoder.last_scaled = None;
    encoder.adapter.release_all();
    assert_eq!(
        written(&mut encoder, &placement, &images, &caps),
        (id, offered)
    );
}

/// An animation of a red, a green and a blue frame, 20 × 20 pixels.
fn animation() -> Source {
    use crate::typeset::images::animation::{Animation, Frame, Plays};
    let frames = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]]
        .into_iter()
        .map(|rgba| Frame {
            image: RgbaImage::from_pixel(20, 20, image::Rgba(rgba)),
            gap: std::time::Duration::from_millis(100),
        })
        .collect();
    Source::Animated(std::sync::Arc::new(Animation {
        frames,
        plays: Plays::Forever,
        over_budget: false,
    }))
}

/// An animation of `frames` frames of `width` × `height` pixels, each one
/// shaded differently.
fn animation_of(width: u32, height: u32, frames: usize) -> Source {
    use crate::typeset::images::animation::{Animation, Frame, Plays};
    let frames = (0..frames)
        .map(|k| Frame {
            image: RgbaImage::from_fn(width, height, |x, y| {
                image::Rgba([
                    (x * 255 / width) as u8,
                    (y * 255 / height) as u8,
                    (k * 30) as u8,
                    255,
                ])
            }),
            gap: std::time::Duration::from_millis(100),
        })
        .collect();
    Source::Animated(std::sync::Arc::new(Animation {
        frames,
        plays: Plays::Forever,
        over_budget: false,
    }))
}

/// An animated image of 2 × 1 cells, named `name`.
fn gif(images: &mut Images, name: &str) -> Placement {
    images.insert(name, Ok(animation()));
    let size = Size {
        width: 20,
        height: 20,
        columns: 2,
        rows: 1,
    };
    Placement::block(ImageKey::from(name), size, Shows::Image)
}

/// The terminals the tests play pictures on: sixel, and block characters
/// with all their groups in true colour.
#[derive(Clone, Copy, Debug)]
enum Draws {
    Sixel,
    Blocks,
}

/// A sixel terminal that plays what it is shown, and an encoder for it
/// with every picture in `names` playing.
fn playing(names: &[&str]) -> (Encoder, Capabilities) {
    playing_on(Draws::Sixel, names)
}

/// [`playing`] on the terminal `draws` says.
fn playing_on(draws: Draws, names: &[&str]) -> (Encoder, Capabilities) {
    let (mut encoder, caps) = match draws {
        Draws::Sixel => {
            let mut caps = Capabilities::sixel(40);
            caps.playback = Playback::Redraw;
            (Encoder::with(Sending::default(), &caps), caps)
        }
        Draws::Blocks => blocks_playing(40, Set::ALL, Depth::True),
    };
    encoder.show_marks(
        names
            .iter()
            .map(|n| (ImageKey::from(*n), State::Playing))
            .collect(),
    );
    (encoder, caps)
}

fn shown(encoder: &mut Encoder, frames: &[(&str, usize)]) {
    encoder.show_frames(
        frames
            .iter()
            .map(|(n, k)| (ImageKey::from(*n), *k))
            .collect(),
    );
}

#[test]
fn a_sixel_picture_that_plays_writes_the_rows_of_its_frame() {
    let mut images = Images::new();
    let placement = gif(&mut images, "a.gif");
    let (mut encoder, caps) = playing(&["a.gif"]);
    shown(&mut encoder, &[("a.gif", 0)]);
    let first = written(&mut encoder, &placement, &images, &caps);
    shown(&mut encoder, &[("a.gif", 1)]);
    let second = written(&mut encoder, &placement, &images, &caps);
    assert_ne!(first.0, second.0);
    assert_ne!(first.1, second.1);
    // Back on the first frame: the row it had.
    shown(&mut encoder, &[("a.gif", 0)]);
    assert_eq!(written(&mut encoder, &placement, &images, &caps), first);
}

#[test]
fn two_sixel_pictures_that_play_at_once_each_write_their_own_frame() {
    let mut images = Images::new();
    let (a, b) = (gif(&mut images, "a.gif"), gif(&mut images, "b.gif"));
    let (mut encoder, caps) = playing(&["a.gif", "b.gif"]);
    shown(&mut encoder, &[("a.gif", 0), ("b.gif", 2)]);
    let mut alone = playing(&["a.gif"]);
    shown(&mut alone.0, &[("a.gif", 2)]);
    let blue = written(&mut alone.0, &a, &images, &alone.1);
    let mut alone = playing(&["a.gif"]);
    shown(&mut alone.0, &[("a.gif", 0)]);
    let red = written(&mut alone.0, &a, &images, &alone.1);
    assert_ne!(red, blue);
    // The two are drawn in turn, as the rows of a screen are.
    let first = written(&mut encoder, &a, &images, &caps);
    let second = written(&mut encoder, &b, &images, &caps);
    let again = written(&mut encoder, &a, &images, &caps);
    assert_eq!(first, red);
    assert_eq!(second, blue);
    assert_eq!(again, red);
}

#[test]
fn a_frame_built_off_the_loop_is_drawn_when_the_last_pixels_are_another() {
    let mut images = Images::new();
    let placement = gif(&mut images, "a.gif");
    let (mut encoder, caps) = playing(&["a.gif"]);
    let built: Vec<RgbaImage> = (0..3u8)
        .map(|k| RgbaImage::from_pixel(20, 20, image::Rgba([k * 90, 9, 9, 255])))
        .collect();
    encoder.install_frames(placement.clone(), ImageKey::from("a.gif"), built);
    shown(&mut encoder, &[("a.gif", 2)]);
    let (id, row) = written(&mut encoder, &placement, &images, &caps);
    let mut still = Encoder::with(Sending::default(), &caps);
    assert_ne!(row, written(&mut still, &placement, &images, &caps).1);
    // The adapter lost the row and the last pixels are another's.
    encoder.last_scaled = None;
    encoder.adapter.release_all();
    assert_eq!(written(&mut encoder, &placement, &images, &caps), (id, row));
}

#[test]
fn a_frame_asked_before_another_is_drawn_with_its_own_pixels() {
    let mut images = Images::new();
    let (a, b) = (gif(&mut images, "a.gif"), gif(&mut images, "b.gif"));
    let (mut encoder, caps) = playing(&["a.gif", "b.gif"]);
    shown(&mut encoder, &[("a.gif", 2), ("b.gif", 0)]);
    let mut sends = Vec::new();
    let first = encoder.id(&a, &images, &caps, &mut sends).unwrap();
    // Another picture's frame is asked before the row of the first is
    // written, and nothing of the first is built.
    encoder.id(&b, &images, &caps, &mut sends).unwrap();
    let row = Row {
        image: first,
        placement: &a,
        images: &images,
        row: 0,
        columns: 0..2,
        frame: None,
        background: None,
        links: &[],
        inset: None,
        whole: false,
        last: false,
        cell: cell_size(&caps),
        pixels: None,
    };
    let mut out = Vec::new();
    encoder.write_row(row, &caps, &mut out).unwrap();
    let (mut alone, caps) = playing(&["a.gif"]);
    shown(&mut alone, &[("a.gif", 2)]);
    let (_, blue) = written(&mut alone, &a, &images, &caps);
    assert_eq!(
        out, blue,
        "row for frame 2 under its id was another frame's"
    );
}

/// How many bytes of slices the encoder's sixel adapter has pinned.
fn pinned(encoder: &Encoder) -> usize {
    match &encoder.adapter {
        Chosen::Sixel(sixel) => sixel.pinned(),
        Chosen::Blocks(blocks) => blocks.pinned(),
        Chosen::Kitty(_) | Chosen::Placed(_) => panic!("the encoder is not on sixel or blocks"),
    }
}

/// How many pictures the encoder's sixel adapter had to make ready to
/// encode rows itself.
fn encoded_in_the_frame(encoder: &Encoder) -> usize {
    match &encoder.adapter {
        Chosen::Sixel(sixel) => sixel.encoded_pictures(),
        Chosen::Blocks(blocks) => blocks.encoded_pictures(),
        Chosen::Kitty(_) | Chosen::Placed(_) => panic!("the encoder is not on sixel or blocks"),
    }
}

/// An encoder on a sixel terminal that plays what it is shown, with
/// `a.gif` drawn once as a still (so that jobs can be made) and then
/// `state`, and the row 0 of it written on `background`.
fn drawn(background: Option<[u8; 3]>, state: State) -> (Encoder, Capabilities, Images, Placement) {
    drawn_on(Draws::Sixel, background, state)
}

/// [`drawn`] on the terminal `draws` says.
fn drawn_on(
    draws: Draws,
    background: Option<[u8; 3]>,
    state: State,
) -> (Encoder, Capabilities, Images, Placement) {
    let mut images = Images::new();
    let placement = gif(&mut images, "a.gif");
    let (mut encoder, caps) = playing_on(draws, &[]);
    let mut sends = Vec::new();
    let id = encoder.id(&placement, &images, &caps, &mut sends).unwrap();
    let row = |image| Row {
        image,
        placement: &placement,
        images: &images,
        row: 0,
        columns: 0..2,
        frame: None,
        background,
        links: &[],
        inset: None,
        whole: false,
        last: false,
        cell: cell_size(&caps),
        pixels: None,
    };
    encoder.write_row(row(id), &caps, &mut Vec::new()).unwrap();
    encoder.show_marks([(ImageKey::from("a.gif"), state)].into());
    (encoder, caps, images, placement)
}

/// The slices `prepare` makes of `picture`, after the `spent` bytes of the
/// frames before it, which it adds to.
fn made_ahead(prepare: &dyn Prepare, picture: &RgbaImage, spent: &mut usize) -> Slices {
    let made = prepare.prepare(picture, *spent).expect("room");
    *spent += made.weight();
    made
}

/// Builds the frames of `a.gif` as the lane does, and gives them to the
/// encoder with the slices prepared of them, a piece of `piece` frames
/// at a time.
fn built_ahead(
    encoder: &mut Encoder,
    caps: &Capabilities,
    images: &Images,
    piece: usize,
) -> Vec<RgbaImage> {
    built_ahead_selected(encoder, caps, images, piece, None)
}

/// [`built_ahead`] for frames with the frame round the picture that
/// marks it selected, which makes other frames of other signature.
fn built_ahead_selected(
    encoder: &mut Encoder,
    caps: &Capabilities,
    images: &Images,
    piece: usize,
    selected: Option<([u8; 3], std::ops::Range<u16>, u16)>,
) -> Vec<RgbaImage> {
    use crate::typeset::images::build::{FramesJob, frame};
    let picture = ImageKey::from("a.gif");
    let mut jobs = encoder.frame_jobs(&picture, images, caps);
    assert_eq!(jobs.len(), 1);
    if let (Some(chosen), FramesJob::Image { selected, .. }) = (selected, &mut jobs[0].1) {
        *selected = Some(chosen);
    }
    let ahead = encoder.preparing(&jobs, caps);
    let prepare = ahead.get(&jobs[0].0).expect("the placement is prepared");
    let (placement, job) = (jobs[0].0.clone(), &jobs[0].1);
    let all: Vec<RgbaImage> = (0..3).map(|k| frame(job, k)).collect();
    let (mut spent, mut at) = (0, 0);
    for frames in all.chunks(piece) {
        let slices: Vec<Slices> = frames
            .iter()
            .map(|picture| made_ahead(prepare.as_ref(), picture, &mut spent))
            .collect();
        assert!(encoder.append_frames(
            placement.clone(),
            picture.clone(),
            job.signature(),
            at,
            frames.to_vec(),
        ));
        encoder.adopt_slices(&placement, &picture, slices);
        at += frames.len();
    }
    all
}

#[test]
fn after_a_build_that_slices_ahead_writing_every_frame_encodes_nothing() {
    for draws in [Draws::Sixel, Draws::Blocks] {
        let (mut encoder, caps, images, placement) = drawn_on(draws, None, State::Playing);
        // The still was written before, which encoded a picture.
        let before = encoded_in_the_frame(&encoder);
        built_ahead(&mut encoder, &caps, &images, 2);
        assert_eq!(encoded_in_the_frame(&encoder), before, "{draws:?}");
        let mut plain = playing_on(draws, &["a.gif"]);
        for k in 0..3 {
            shown(&mut encoder, &[("a.gif", k)]);
            shown(&mut plain.0, &[("a.gif", k)]);
            let ahead = written(&mut encoder, &placement, &images, &caps);
            let own = written(&mut plain.0, &placement, &images, &plain.1);
            assert_eq!(ahead, own, "{draws:?}, frame {k}");
        }
        assert_eq!(
            encoded_in_the_frame(&encoder),
            before,
            "{draws:?}: no row was encoded in the frame"
        );
        assert_eq!(
            encoded_in_the_frame(&plain.0),
            3,
            "{draws:?}: the control encodes"
        );
    }
}

#[test]
fn the_rows_are_sliced_as_they_were_last_written() {
    let background = Some([10, 20, 30]);
    let (encoder, caps, images, placement) = drawn(background, State::Playing);
    let picture = ImageKey::from("a.gif");
    let jobs = encoder.frame_jobs(&picture, &images, &caps);
    let ahead = encoder.preparing(&jobs, &caps);
    let slices = ahead[&placement]
        .prepare(
            &RgbaImage::from_pixel(20, 20, image::Rgba([1, 2, 3, 255])),
            0,
        )
        .unwrap();
    let crate::present::adapter::Made::Rows(rows) = &slices.made else {
        panic!("sixel makes rows")
    };
    assert_eq!(rows.len(), 1, "the one row that was written");
    let row = &rows[0];
    assert_eq!((row.row, row.columns.clone()), (0, 0..2));
    assert_eq!(row.background, background);
    // What was never written has nothing to prepare, and a terminal that
    // plays the frames itself prepares nothing.
    let (other, _, _, _) = drawn(None, State::Playing);
    assert!(other.preparing(&[], &caps).is_empty());
    let mut terminal = caps.clone();
    terminal.playback = Playback::Terminal;
    assert!(encoder.preparing(&jobs, &terminal).is_empty());
}

#[test]
fn the_frames_prepared_stay_pinned_while_the_picture_plays_and_go_with_it() {
    for draws in [Draws::Sixel, Draws::Blocks] {
        pinned_frames_follow_the_picture(draws);
    }
}

/// [`the_frames_prepared_stay_pinned_while_the_picture_plays_and_go_with_it`] on the terminal `draws` says.
fn pinned_frames_follow_the_picture(draws: Draws) {
    let (mut encoder, caps, images, _) = drawn_on(draws, None, State::Waiting(0));
    built_ahead(&mut encoder, &caps, &images, 1);
    let pinned_while_waiting = pinned(&encoder);
    assert_ne!(pinned_while_waiting, 0, "waiting for the frames counts");
    let playing = [(ImageKey::from("a.gif"), State::Playing)];
    encoder.show_marks(playing.clone().into());
    assert_eq!(pinned(&encoder), pinned_while_waiting);
    // It ends, or is stopped: the pins go.
    for state in [State::Ended, State::Stopped] {
        encoder.show_marks([(ImageKey::from("a.gif"), state)].into());
        assert_eq!(pinned(&encoder), 0, "{state:?}");
        // And are given again when it plays again.
        encoder.show_marks(playing.clone().into());
        assert_eq!(pinned(&encoder), pinned_while_waiting, "{state:?}");
    }
    // Its picture leaves the layout.
    encoder.keep(&[], &caps);
    assert_eq!(pinned(&encoder), 0);
    encoder.show_marks(playing.into());
    assert_eq!(pinned(&encoder), 0, "nothing is pinned for a picture gone");
    assert_eq!(kept(&encoder), 3, "the slices stay as cache until evicted");
}

#[test]
fn frames_replaced_by_a_rebuild_are_not_pinned_beside_the_new_ones() {
    let marked = || Some(([200, 0, 0], 0..1, 10));
    // What the frames of the selected picture weigh, built alone.
    let (mut alone, caps, images, _) = drawn(None, State::Playing);
    built_ahead_selected(&mut alone, &caps, &images, 2, marked());
    let new = pinned(&alone);
    let (mut encoder, caps, images, _) = drawn(None, State::Playing);
    built_ahead(&mut encoder, &caps, &images, 2);
    assert_ne!(pinned(&encoder), 0);
    // Played again with the picture selected: other frames, built from
    // the first, replace the ones there were.
    built_ahead_selected(&mut encoder, &caps, &images, 2, marked());
    assert_eq!(pinned(&encoder), new, "the new frames' alone");
    // Pins let go for a stop and given again are the same.
    encoder.show_marks([(ImageKey::from("a.gif"), State::Stopped)].into());
    assert_eq!(pinned(&encoder), 0);
    encoder.show_marks([(ImageKey::from("a.gif"), State::Playing)].into());
    assert_eq!(pinned(&encoder), new);
}

#[test]
fn slices_that_come_for_a_picture_that_is_not_playing_are_kept_but_not_pinned() {
    for draws in [Draws::Sixel, Draws::Blocks] {
        kept_but_not_pinned_while_stopped(draws);
    }
}

fn kept_but_not_pinned_while_stopped(draws: Draws) {
    let (mut encoder, caps, images, _) = drawn_on(draws, None, State::Stopped);
    built_ahead(&mut encoder, &caps, &images, 3);
    assert_eq!((kept(&encoder), pinned(&encoder)), (3, 0));
    encoder.show_marks([(ImageKey::from("a.gif"), State::Playing)].into());
    assert_ne!(pinned(&encoder), 0);
}

#[test]
fn a_frame_whose_slices_were_evicted_is_drawn_right() {
    for draws in [Draws::Sixel, Draws::Blocks] {
        evicted_frame_is_drawn_right(draws);
    }
}

fn evicted_frame_is_drawn_right(draws: Draws) {
    let (mut encoder, caps, images, placement) = drawn_on(draws, None, State::Playing);
    let before = encoded_in_the_frame(&encoder);
    built_ahead(&mut encoder, &caps, &images, 3);
    shown(&mut encoder, &[("a.gif", 2)]);
    let (id, row) = written(&mut encoder, &placement, &images, &caps);
    assert_eq!(encoded_in_the_frame(&encoder), before);
    // The adapter lost everything, and the last pixels are another's.
    encoder.last_scaled = None;
    encoder.adapter.release_all();
    assert_eq!(written(&mut encoder, &placement, &images, &caps), (id, row));
    assert_ne!(encoded_in_the_frame(&encoder), 0, "encoded in the frame");
    assert_ne!(kept(&encoder), 0);
}

/// `written` for the first row of `placement` on a kitty terminal where
/// `playback` plays the animations: the rows an encoder noted.
fn noted_on_kitty(playback: Playback) -> usize {
    let (images, placement) = red("r.png");
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        playback,
        ..Capabilities::kitty(80)
    };
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let id = encoder
        .id(&placement, &images, &caps, &mut Vec::new())
        .unwrap();
    let row = Row {
        image: id,
        placement: &placement,
        images: &images,
        row: 0,
        columns: 0..2,
        frame: None,
        background: None,
        links: &[],
        inset: None,
        whole: false,
        last: false,
        cell: cell_size(&caps),
        pixels: None,
    };
    encoder.write_row(row, &caps, &mut Vec::new()).unwrap();
    encoder.written.values().map(|rows| rows.len()).sum()
}

#[test]
fn a_terminal_that_holds_its_images_has_no_rows_noted_for_a_preparation() {
    // Ghostty redraws, and nothing prepares there.
    for playback in [Playback::None, Playback::Terminal, Playback::Redraw] {
        assert_eq!(noted_on_kitty(playback), 0, "{playback:?}");
    }
}

#[test]
fn a_sixel_terminal_that_redraws_has_its_rows_noted_for_a_preparation() {
    let (images, placement) = red("r.png");
    let (mut encoder, mut caps) = on_sixel();
    caps.playback = Playback::Redraw;
    written(&mut encoder, &placement, &images, &caps);
    assert_eq!(encoder.written[&placement].len(), 1);
}

/// A terminal that draws pictures in block characters, `width` cells wide
/// with cells of 10 × 20 pixels, with the groups `set` and the colours
/// `depth`, and that plays what it is shown.
fn blocks_playing(width: u16, set: Set, depth: Depth) -> (Encoder, Capabilities) {
    let mut caps = Capabilities::blocks(width);
    caps.graphics = Graphics::Blocks(BlockGraphics {
        set,
        colours: depth,
        terminal: None,
    });
    caps.cell_pixels = Some((10, 20));
    caps.playback = Playback::Redraw;
    (Encoder::with(Sending::default(), &caps), caps)
}

/// The times of one animation of `cols` × `rows` cells, in milliseconds.
struct Holds {
    /// Building each frame, off the loop.
    build: Vec<f64>,
    /// Each step of the waiting mark: the time to write all its rows.
    waiting: Vec<f64>,
    /// Each frame of the first loop: the time to write all its rows.
    first: Vec<f64>,
    /// Each frame of the second loop.
    second: Vec<f64>,
    /// The longest single write of a row, over the steps and both loops.
    longest: f64,
}

/// Writes every row of an image of `placement` as frame `k`, and returns the
/// time of the whole and of the longest row.
fn write_rows(
    encoder: &mut Encoder,
    placement: &Placement,
    images: &Images,
    caps: &Capabilities,
    k: u32,
) -> (f64, f64) {
    let mut sends = Vec::new();
    let id = encoder.id(placement, images, caps, &mut sends).unwrap();
    let (mut total, mut worst) = (0.0, 0.0f64);
    for row in 0..placement.size.rows {
        let last = row + 1 == placement.size.rows;
        let r = row_of(id, placement, images, caps, row, Some(k), last);
        let t = cpu_of(|| encoder.write_row(r, caps, &mut std::io::sink()).unwrap());
        let t = t.as_secs_f64() * 1000.0;
        total += t;
        worst = worst.max(t);
    }
    (total, worst)
}

/// Starts an animation of `cols` × `rows` cells on a blocks terminal with
/// `set` and `depth`, as a manual measurement of its holds.
fn holds_of(cols: u16, rows: u16, set: Set, depth: Depth) -> Holds {
    use crate::typeset::images::build::frame;
    const FRAMES: usize = 8;
    const STEPS: u8 = 8;
    let picture = ImageKey::from("a.gif");
    let (mut encoder, caps) = blocks_playing(cols, set, depth);
    let mut images = Images::new();
    let (width, height) = (u32::from(cols) * 10, u32::from(rows) * 20);
    images.insert("a.gif", Ok(animation_of(width, height, FRAMES)));
    let placement = Placement::block(
        picture.clone(),
        Size {
            width,
            height,
            columns: cols,
            rows,
        },
        Shows::Image,
    );
    // The placement is seen once, as `drawn` does, so that jobs can be made.
    let mut sends = Vec::new();
    let id = encoder.id(&placement, &images, &caps, &mut sends).unwrap();
    let still = Row {
        image: id,
        placement: &placement,
        images: &images,
        row: 0,
        columns: 0..cols,
        frame: None,
        background: None,
        links: &[],
        inset: None,
        whole: false,
        last: false,
        cell: cell_size(&caps),
        pixels: None,
    };
    encoder
        .write_row(still, &caps, &mut std::io::sink())
        .unwrap();
    encoder.show_marks([(picture.clone(), State::Playing)].into());
    let jobs = encoder.frame_jobs(&picture, &images, &caps);
    assert_eq!(jobs.len(), 1);
    let (placement, job) = (jobs[0].0.clone(), &jobs[0].1);

    // The start: the waiting mark's steps, before any frame is given.
    let mut times = Holds {
        build: Vec::new(),
        waiting: Vec::new(),
        first: Vec::new(),
        second: Vec::new(),
        longest: 0.0,
    };
    for step in 0..STEPS {
        encoder.show_marks([(picture.clone(), State::Waiting(step))].into());
        let (total, worst) = write_rows(&mut encoder, &placement, &images, &caps, 0);
        times.waiting.push(total);
        times.longest = times.longest.max(worst);
    }

    // The frames, built off the loop as the lane builds them: each is made
    // and, where the adapter prepares ahead, its slices are made too.
    let ahead = encoder.preparing(&jobs, &caps);
    let prepare = ahead.get(&placement);
    let (mut built, mut slices, mut spent) = (Vec::new(), Vec::new(), 0);
    for k in 0..FRAMES {
        let mut pixels = None;
        let t = cpu_of(|| pixels = Some(frame(job, k)));
        let picture_k = pixels.unwrap();
        let p = match prepare {
            Some(prepare) => {
                let mut made = None;
                let t2 =
                    cpu_of(|| made = Some(made_ahead(prepare.as_ref(), &picture_k, &mut spent)));
                slices.push(made.expect("the frame is made"));
                t2
            }
            None => std::time::Duration::ZERO,
        };
        times.build.push((t + p).as_secs_f64() * 1000.0);
        built.push(picture_k);
    }
    assert!(encoder.append_frames(
        placement.clone(),
        picture.clone(),
        job.signature(),
        0,
        built,
    ));
    // Nothing is adopted where the adapter prepares nothing: no slices.
    encoder.adopt_slices(&placement, &picture, slices);
    encoder.show_marks([(picture.clone(), State::Playing)].into());

    // The first loop, then the second, one frame after another.
    for lap in 0..2 {
        for k in 0..FRAMES {
            shown(&mut encoder, &[("a.gif", k)]);
            let (total, worst) = write_rows(&mut encoder, &placement, &images, &caps, k as u32);
            if lap == 0 {
                times.first.push(total);
            } else {
                times.second.push(total);
            }
            times.longest = times.longest.max(worst);
        }
    }
    times
}

/// Prints the median and the longest of the times, as the table of the
/// manual measurement reads them.
fn print_holds(cols: u16, rows: u16, depth: &str, set: &str, mut times: Holds) {
    fn median(v: &mut [f64]) -> f64 {
        v.sort_by(f64::total_cmp);
        let n = v.len();
        if n % 2 == 1 {
            v[n / 2]
        } else {
            (v[n / 2 - 1] + v[n / 2]) / 2.0
        }
    }
    let start: f64 = times.waiting.iter().sum::<f64>() + times.first.iter().sum::<f64>();
    let first_longest = times.first.iter().copied().fold(0.0, f64::max);
    println!(
        "{cols}x{rows} | {depth} | {set} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1}",
        median(&mut times.build),
        median(&mut times.first),
        first_longest,
        median(&mut times.second),
        median(&mut times.waiting),
        start,
        times.longest,
    );
}

/// A manual measurement, not a test: how long the loop is held while an
/// animation of 80 × 22 or 120 × 34 cells starts in block characters.
///
/// The frames are built as the lane builds them, off the loop, and timed
/// there. The waiting mark's eight steps are each a picture made on the
/// loop, so they come first, before the frames are given to the encoder;
/// then the first loop and the second loop of the frames, one frame at a
/// time, each frame's rows written in turn. Every write is timed with the
/// processor time of its thread. The blocks adapter prepares each frame's
/// cells on the thread that builds the frames, so the build time includes
/// them, and the frames are handed over before the first loop. The longest hold
/// is the longest single write of a row, over the steps and both loops; the
/// start is the waiting steps and the first loop.
///
/// ```sh
/// cargo test --release --lib how_long_a_frame -- --ignored --nocapture
/// ```
#[test]
#[ignore = "a measurement to run by hand, see the module's comment"]
fn how_long_a_frame_holds_the_loop__manual() {
    println!(
        "cells | colours | groups | build median | loop 1 median | loop 1 longest frame | loop 2 median | \
         waiting median | start | longest hold (all ms)"
    );
    let depths = [("true colour", Depth::True), ("16 colours", Depth::C16)];
    let sets = [
        ("half and quadrants", Set::of(&[Group::Half, Group::Quad])),
        ("all groups", Set::ALL),
    ];
    for (cols, rows) in [(80u16, 22u16), (120, 34)] {
        for (depth, colours) in depths {
            for (set, groups) in sets {
                let times = holds_of(cols, rows, groups, colours);
                print_holds(cols, rows, depth, set, times);
            }
        }
    }
}

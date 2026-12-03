//! The encoder's side of an Inline adapter: the identity of the image a row
//! shows, and the pixels the adapter asks for to draw the row itself.
//!
//! Nothing is sent, so what the terminal holds is not tracked: the ledger
//! keeps its table of placements to identities, which tells whether a
//! placement's pixels are still the ones scaled, and the adapter keeps what
//! it makes of the pixels (sixel's slices, `crate::present::sixel::adapter`).

use std::collections::HashMap;
use std::io::{self, Write};
use std::rc::Rc;

use image::RgbaImage;

use super::frames::Frames;
use super::{Encoder, Scaled, cells_of_size, frame_of, no_frames};
use crate::present::adapter::{Adapter as _, Identity, Row};
use crate::present::ledger::Held;
use crate::typeset::caps::{Capabilities, Playback};
use crate::typeset::images::ImageKey;
use crate::typeset::images::Images;
use crate::typeset::images::marks::State;
use crate::typeset::images::size::{Placement, cell_size};

/// The frame of `placement` among the `built` ones that has the identity
/// `image`: the pixels of a frame, which the still's are not.
fn built_frame(
    built: &HashMap<(Placement, ImageKey), Rc<Vec<RgbaImage>>>,
    placement: &Placement,
    image: Identity,
    run: Option<u64>,
) -> Option<Rc<RgbaImage>> {
    let cells = cells_of_size(placement.size);
    (built.iter())
        .filter(|((at, _), _)| at == placement)
        .flat_map(|(_, frames)| frames.iter())
        .find(|pixels| {
            let (width, height) = pixels.dimensions();
            Identity::of(pixels.as_raw(), width, height, cells, run) == image
        })
        .map(|pixels| Rc::new(pixels.clone()))
}

impl Encoder {
    /// The identity of the pixels `placement` shows, from `images`, on a
    /// terminal with `caps` that holds no images: the ledger's, while they
    /// are the ones scaled, and otherwise they are scaled again and kept for
    /// the adapter to ask for. Nothing is sent anywhere, so a terminal that
    /// lost what it drew changes nothing here.
    pub(super) fn inline_id(
        &mut self,
        placement: &Placement,
        images: &Images,
        caps: &Capabilities,
    ) -> io::Result<Identity> {
        if let Some(frame) = self.playing_frame(placement, images, caps) {
            return self.inline_frame_id(placement, frame, images, caps);
        }
        let cell = cell_size(caps);
        let states = self.state_hash(placement, images, &self.marks);
        let current = (self.ledger.still(placement))
            .filter(|held| held.cell == cell && held.checked && held.states == states);
        if let Some(held) = current {
            return Ok(held.id);
        }
        let scaled = Scaled::new(
            placement,
            images,
            (&self.pages, &self.overlays),
            cell,
            self.sending.image_run,
            frame_of(placement, caps),
            &self.marks,
        )?;
        let held = Held {
            id: scaled.id,
            cell,
            checked: true,
            sent: true,
            states,
        };
        self.ledger.put_still(placement.clone(), held);
        self.last_scaled = Some((scaled.id, Rc::new(scaled.pixels)));
        Ok(scaled.id)
    }

    /// The picture `placement` shows, when kiri plays it and it plays now,
    /// and the number of the frame it is on. A part of a page has no inset
    /// on a terminal that holds no images: it stands as a still.
    fn playing_frame(
        &self,
        placement: &Placement,
        images: &Images,
        caps: &Capabilities,
    ) -> Option<(ImageKey, usize)> {
        if caps.playback != Playback::Redraw || matches!(placement.key, ImageKey::Page { .. }) {
            return None;
        }
        let (picture, _) = (self.states_in(placement, images).into_iter())
            .find(|(_, state)| *state == State::Playing)?;
        let index = self.shown_frames.get(&picture).copied().unwrap_or(0);
        Some((picture, index))
    }

    /// [`Encoder::inline_id`] for frame `index` of `picture`: its identity
    /// comes from the frame's pixels, taken from the frames built off the
    /// loop or drawn now. The ledger holds it by placement, picture and
    /// frame, apart from the still.
    fn inline_frame_id(
        &mut self,
        placement: &Placement,
        (picture, index): (ImageKey, usize),
        images: &Images,
        caps: &Capabilities,
    ) -> io::Result<Identity> {
        let cell = cell_size(caps);
        let at = (placement.clone(), picture.clone(), index);
        let states = self.state_hash(placement, images, &self.marks);
        // The pixels are offered to the adapter, so they are kept while the
        // frame is the last one asked.
        let last = self.last_scaled.as_ref().map(|(id, _)| *id);
        let current = (self.ledger.frame(&at)).filter(|held| {
            held.cell == cell && held.checked && held.states == states && last == Some(held.id)
        });
        if let Some(held) = current {
            return Ok(held.id);
        }
        let pages = (&self.pages, &self.overlays);
        let driver = (Some(&picture), &self.marks);
        let frames = Frames::of(placement, images, pages, cell, caps, driver)
            .ok_or_else(|| no_frames(&picture))?;
        let last = frames.animation.frames.len() - 1;
        let index = index.min(last);
        let built = self.built.get(&(placement.clone(), picture.clone()));
        let pixels = match built.and_then(|built| built.get(index)) {
            Some(pixels) => pixels.clone(),
            None => frames.pixels(index),
        };
        let scaled = Scaled::of_frame(
            cells_of_size(placement.size),
            pixels,
            self.sending.image_run,
        );
        let held = Held {
            id: scaled.id,
            cell,
            checked: true,
            sent: true,
            states,
        };
        self.ledger.put_frame(at, held);
        let pixels = Rc::new(scaled.pixels);
        self.drawn_frames.insert(scaled.id, Rc::clone(&pixels));
        self.last_scaled = Some((scaled.id, pixels));
        Ok(scaled.id)
    }

    /// Writes `row` through the adapter, on a terminal with `caps`, with the
    /// pixels of its image offered to an adapter that draws them itself:
    /// those scaled last, when they are the image's, or else scaled anew.
    pub fn write_row(
        &mut self,
        row: Row<'_>,
        caps: &Capabilities,
        mut out: &mut impl Write,
    ) -> io::Result<()> {
        let (image, placement, images) = (row.image, row.placement, row.images);
        let Self {
            ref mut adapter,
            ref last_scaled,
            ref built,
            ref drawn_frames,
            ref pages,
            ref overlays,
            ref marks,
            ref sending,
            ..
        } = *self;
        let pixels = || match last_scaled {
            Some((id, pixels)) if *id == image => Ok(Rc::clone(pixels)),
            // A frame of the picture that plays is never the still's pixels.
            _ => match (drawn_frames.get(&image).map(Rc::clone))
                .or_else(|| built_frame(built, placement, image, sending.image_run))
            {
                Some(pixels) => Ok(pixels),
                None => Scaled::new(
                    placement,
                    images,
                    (pages, overlays),
                    cell_size(caps),
                    sending.image_run,
                    frame_of(placement, caps),
                    marks,
                )
                .map(|scaled| Rc::new(scaled.pixels)),
            },
        };
        let row = Row {
            pixels: Some(&pixels),
            ..row
        };
        adapter.write_row(&row, &mut out)
    }

    /// Lets go of the ids the lines no longer place, which the terminal
    /// holds nothing of; their sizes go with them, and the adapter lets go
    /// of what it keeps for them.
    pub fn discard_unused(&mut self) {
        self.end_frame();
        for id in self.ledger.take_unused() {
            self.ledger.forget(id);
        }
        self.adapter.release_unused();
    }

    /// Lets go of everything, as when the pager quits, with nothing to
    /// delete from the terminal.
    pub fn discard_all(&mut self) {
        self.end_frame();
        self.ledger.drain();
        self.adapter.release_all();
        self.last_scaled = None;
    }
}

#[cfg(test)]
mod tests {
    use image::RgbaImage;

    use super::*;
    use crate::present::adapter::Sending;
    use crate::present::chosen::Chosen;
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
        images.insert(name, Ok(crate::typeset::images::Source::Raster(pixels)));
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
        let row = Row {
            image: id,
            placement,
            images,
            row: 0,
            columns: 0..2,
            frame: None,
            background: None,
            links: &[],
            inset: None,
            whole: false,
            last: false,
            cell: cell_size(caps),
            pixels: None,
        };
        let mut out = Vec::new();
        encoder.write_row(row, caps, &mut out).unwrap();
        (id, out)
    }

    /// How many slices the encoder's sixel adapter keeps.
    fn kept(encoder: &Encoder) -> usize {
        match &encoder.adapter {
            Chosen::Sixel(sixel) => sixel.kept(),
            Chosen::Kitty(_) => panic!("the encoder is not on sixel"),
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
        blue.insert("r.png", Ok(Source::Raster(pixels)));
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

    /// A sixel terminal that plays what it is shown, and an encoder for it
    /// with every picture in `names` playing.
    fn playing(names: &[&str]) -> (Encoder, Capabilities) {
        let mut caps = Capabilities::sixel(40);
        caps.playback = Playback::Redraw;
        let mut encoder = Encoder::with(Sending::default(), &caps);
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
}

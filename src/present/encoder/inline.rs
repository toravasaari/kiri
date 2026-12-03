//! The encoder's side of an Inline adapter: the identity of the image a row
//! shows, and the pixels the adapter asks for to draw the row itself.
//!
//! Nothing is sent, so what the terminal holds is not tracked: the ledger
//! keeps its table of placements to identities, which tells whether a
//! placement's pixels are still the ones scaled, and the adapter keeps what
//! it makes of the pixels (sixel's slices, `crate::present::sixel::adapter`).
//! The rows a placement was last written with are noted here too, so that the
//! thread that builds an animation's frames can slice them ahead
//! (`Encoder::preparing`, in `frames.rs`); what it makes comes back with the
//! frames and goes to the adapter.

use std::collections::HashMap;
use std::io::{self, Write};
use std::rc::Rc;

use image::RgbaImage;

use super::frames::Frames;
use super::{Encoder, Scaled, cells_of, cells_of_size, frame_of, no_frames, still_marks_of};
use crate::present::adapter::{Adapter as _, Identity, Inset, Model, Row};
use crate::present::ledger::Held;
use crate::typeset::caps::{Capabilities, Playback};
use crate::typeset::images::ImageKey;
use crate::typeset::images::Images;
use crate::typeset::images::marks::State;
use crate::typeset::images::size::{Placement, cell_size};
use crate::typeset::reading::animated::Rect;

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
        // A part of a page stands as it would with its picture stopped; the
        // picture that plays is an inset over it.
        let marks = self.still_marks(placement);
        let states = self.state_hash(placement, images, &marks);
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
            &marks,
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

    /// The frame, counted from 0, that row `row` of `placement` shows on a
    /// terminal with `caps`, when kiri plays the picture by writing its
    /// rows again and it plays now: the row is then a frame of a stream,
    /// [`Row::frame`]. In a part of a page, those are the rows `inset`, the
    /// picture's, lies on. `None` for any other row, and for every row an
    /// adapter of the Held model writes.
    pub fn row_frame(
        &self,
        placement: &Placement,
        (row, inset): (u16, Option<&Inset>),
        images: &Images,
        caps: &Capabilities,
    ) -> Option<u32> {
        if self.adapter.facts().model != Model::Inline {
            return None;
        }
        let (_, index) = self.playing_picture(placement, images, caps)?;
        let page = matches!(placement.key, ImageKey::Page { .. });
        if page && !inset.is_some_and(|inset| inset.rows.contains(&row)) {
            return None;
        }
        u32::try_from(index).ok()
    }

    /// The picture `placement` shows as an image, when kiri plays it and it
    /// plays now, and the number of the frame it is on. A part of a page
    /// has none: its picture is an inset over it
    /// ([`Encoder::playing_picture`]).
    fn playing_frame(
        &self,
        placement: &Placement,
        images: &Images,
        caps: &Capabilities,
    ) -> Option<(ImageKey, usize)> {
        match placement.key {
            ImageKey::Page { .. } => None,
            _ => self.playing_picture(placement, images, caps),
        }
    }

    /// The picture that plays now in `placement`, an image or a part of a
    /// page, when kiri plays it, and the number of the frame it is on.
    fn playing_picture(
        &self,
        placement: &Placement,
        images: &Images,
        caps: &Capabilities,
    ) -> Option<(ImageKey, usize)> {
        match caps.playback {
            Playback::Redraw => self.playing_now(placement, images),
            _ => None,
        }
    }

    /// The picture that plays now in `placement`, whoever plays it, and the
    /// number of the frame kiri shows of it: the first when kiri does not
    /// tell. The one place that says which picture plays.
    pub(super) fn playing_now(
        &self,
        placement: &Placement,
        images: &Images,
    ) -> Option<(ImageKey, usize)> {
        let (picture, _) = (self.states_in(placement, images).into_iter())
            .find(|(_, state)| *state == State::Playing)?;
        let index = self.shown_frames.get(&picture).copied().unwrap_or(0);
        Some((picture, index))
    }

    /// [`Encoder::part_id`] for a terminal that holds no images: the id of
    /// the pixels the cells show, and for a part of a page with a picture
    /// that plays and a terminal where kiri plays it, the picture's frame
    /// as an inset, which the adapter draws over the part's cells.
    pub(super) fn inline_part_id(
        &mut self,
        placement: &Placement,
        images: &Images,
        caps: &Capabilities,
    ) -> io::Result<(Identity, Option<Inset>)> {
        let id = self.inline_id(placement, images, caps)?;
        let page = matches!(placement.key, ImageKey::Page { .. });
        let playing = self.playing_picture(placement, images, caps);
        let Some((picture, index)) = playing.filter(|_| page) else {
            return Ok((id, None));
        };
        let Some(rect) = self.rect_of(placement, &picture, images) else {
            return Ok((id, None));
        };
        let image = self.inline_inset_id(placement, (picture, index), &rect, images, caps)?;
        let (columns, rows) = (rect.columns, rect.rows);
        let inset = Inset {
            image,
            columns,
            rows,
        };
        Ok((id, Some(inset)))
    }

    /// The pixels of frame `index` of `picture` in `placement`, a frame
    /// past the last being the last: those built off the loop, or else
    /// drawn now. `None` when the placement has no frames of the picture.
    /// The one place that says how a frame's pixels are found.
    pub(super) fn frame_pixels(
        &self,
        placement: &Placement,
        (picture, index): (&ImageKey, usize),
        images: &Images,
        caps: &Capabilities,
    ) -> Option<RgbaImage> {
        let pages = (&self.pages, &self.overlays);
        let driver = (Some(picture), &self.marks);
        let frames = Frames::of(placement, images, pages, cell_size(caps), caps, driver)?;
        let index = index.min(frames.animation.frames.len() - 1);
        let built = self.built.get(&(placement.clone(), picture.clone()));
        Some(match built.and_then(|built| built.get(index)) {
            Some(pixels) => pixels.clone(),
            None => frames.pixels(index),
        })
    }

    /// The identity of frame `index` of `picture`, an inset over the cells
    /// `rect` of the part of a page `placement` shows, from the frames
    /// built off the loop or drawn now. The ledger holds it by placement,
    /// picture and frame, and the pixels are kept for the adapter to ask
    /// for until the next draw, not as the last scaled: the part's own are.
    fn inline_inset_id(
        &mut self,
        placement: &Placement,
        (picture, index): (ImageKey, usize),
        rect: &Rect,
        images: &Images,
        caps: &Capabilities,
    ) -> io::Result<Identity> {
        let cell = cell_size(caps);
        let at = (placement.clone(), picture.clone(), index);
        let states = self.state_hash(placement, images, &self.marks);
        let current = (self.ledger.frame(&at)).filter(|held| {
            let kept = self.drawn_frames.contains_key(&held.id);
            held.cell == cell && held.checked && held.states == states && kept
        });
        if let Some(held) = current {
            return Ok(held.id);
        }
        let pixels = (self.frame_pixels(placement, (&picture, index), images, caps))
            .ok_or_else(|| no_frames(&picture))?;
        let scaled = Scaled::of_frame(cells_of(rect), pixels, self.sending.image_run);
        let held = Held {
            id: scaled.id,
            cell,
            checked: true,
            sent: true,
            states,
        };
        self.ledger.put_frame(at, held);
        self.drawn_frames.insert(scaled.id, Rc::new(scaled.pixels));
        Ok(scaled.id)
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
        let pixels = (self.frame_pixels(placement, (&picture, index), images, caps))
            .ok_or_else(|| no_frames(&picture))?;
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
        if caps.playback == Playback::Redraw {
            self.note_row(&row);
        }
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
        let pixels = |wanted: Identity| match last_scaled {
            Some((id, pixels)) if *id == wanted => Ok(Rc::clone(pixels)),
            // A frame of the picture that plays is never the still's pixels.
            _ => match (drawn_frames.get(&wanted).map(Rc::clone))
                .or_else(|| built_frame(built, placement, wanted, sending.image_run))
            {
                Some(pixels) => Ok(pixels),
                // The pixels of the row's own image: the part of a page as
                // it stands, with its picture stopped.
                None if wanted == image => Scaled::new(
                    placement,
                    images,
                    (pages, overlays),
                    cell_size(caps),
                    sending.image_run,
                    frame_of(placement, caps),
                    &still_marks_of(marks, placement),
                )
                .map(|scaled| Rc::new(scaled.pixels)),
                None => Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("no pixels for the image {}", wanted.value()),
                )),
            },
        };
        let row = Row {
            pixels: Some(&pixels),
            ..row
        };
        adapter.write_row(&row, &mut out)
    }

    /// Notes the columns and the colour `row` is written with, which the
    /// adapter prepares the frames' rows with. For a part of a page, whose
    /// picture's frames are an inset, only the colour under the cells is
    /// noted, and only where the adapter draws pixels itself: the inset's
    /// rows are the picture's own.
    fn note_row(&mut self, row: &Row<'_>) {
        if matches!(row.placement.key, ImageKey::Page { .. }) {
            if !self.adapter.holds_images() {
                match self.part_backgrounds.get_mut(row.placement) {
                    Some(noted) => *noted = row.background,
                    None => {
                        let at = row.placement.clone();
                        self.part_backgrounds.insert(at, row.background);
                    }
                }
            }
            return;
        }
        let rows = match self.written.get_mut(row.placement) {
            Some(rows) => rows,
            None => self.written.entry(row.placement.clone()).or_default(),
        };
        rows.insert(row.row, (row.columns.clone(), row.background));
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

    /// How many bytes of slices the encoder's sixel adapter has pinned.
    fn pinned(encoder: &Encoder) -> usize {
        match &encoder.adapter {
            Chosen::Sixel(sixel) => sixel.pinned(),
            Chosen::Kitty(_) => panic!("the encoder is not on sixel"),
        }
    }

    /// How many pictures the encoder's sixel adapter had to make ready to
    /// encode rows itself.
    fn encoded_in_the_frame(encoder: &Encoder) -> usize {
        match &encoder.adapter {
            Chosen::Sixel(sixel) => sixel.encoded_pictures(),
            Chosen::Kitty(_) => panic!("the encoder is not on sixel"),
        }
    }

    /// An encoder on a sixel terminal that plays what it is shown, with
    /// `a.gif` drawn once as a still (so that jobs can be made) and then
    /// `state`, and the row 0 of it written on `background`.
    fn drawn(
        background: Option<[u8; 3]>,
        state: State,
    ) -> (Encoder, Capabilities, Images, Placement) {
        let mut images = Images::new();
        let placement = gif(&mut images, "a.gif");
        let (mut encoder, caps) = playing(&[]);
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
            let mut slices = Vec::new();
            for picture in frames {
                let made = prepare.prepare(picture, spent).expect("room");
                spent += made.weight();
                slices.push(made);
            }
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
        let (mut encoder, caps, images, placement) = drawn(None, State::Playing);
        // The still was written before, which encoded a picture.
        let before = encoded_in_the_frame(&encoder);
        built_ahead(&mut encoder, &caps, &images, 2);
        assert_eq!(encoded_in_the_frame(&encoder), before);
        let mut plain = playing(&["a.gif"]);
        for k in 0..3 {
            shown(&mut encoder, &[("a.gif", k)]);
            shown(&mut plain.0, &[("a.gif", k)]);
            let ahead = written(&mut encoder, &placement, &images, &caps);
            let own = written(&mut plain.0, &placement, &images, &plain.1);
            assert_eq!(ahead, own, "frame {k}");
        }
        assert_eq!(
            encoded_in_the_frame(&encoder),
            before,
            "no row was encoded in the frame"
        );
        assert_eq!(encoded_in_the_frame(&plain.0), 3, "the control encodes");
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
        assert_eq!(slices.rows.len(), 1, "the one row that was written");
        let row = &slices.rows[0];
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
        let (mut encoder, caps, images, _) = drawn(None, State::Waiting(0));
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
        let (mut encoder, caps, images, _) = drawn(None, State::Stopped);
        built_ahead(&mut encoder, &caps, &images, 3);
        assert_eq!((kept(&encoder), pinned(&encoder)), (3, 0));
        encoder.show_marks([(ImageKey::from("a.gif"), State::Playing)].into());
        assert_ne!(pinned(&encoder), 0);
    }

    #[test]
    fn a_frame_whose_slices_were_evicted_is_drawn_right() {
        let (mut encoder, caps, images, placement) = drawn(None, State::Playing);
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
}

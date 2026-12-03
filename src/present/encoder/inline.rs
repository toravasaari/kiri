//! The encoder's side of an Inline adapter: the identity of the image a row
//! shows, and the pixels the adapter asks for to draw the row itself.
//!
//! Nothing is sent, so what the terminal holds is not tracked: the ledger
//! keeps its table of placements to identities, which tells whether a
//! placement's pixels are still the ones scaled, and the adapter keeps what
//! it makes of the pixels (sixel's slices, `crate::present::sixel::adapter`).

use std::io::{self, Write};
use std::rc::Rc;

use super::{Encoder, Scaled, frame_of};
use crate::present::adapter::{Adapter as _, Identity, Row};
use crate::present::ledger::Held;
use crate::typeset::caps::Capabilities;
use crate::typeset::images::Images;
use crate::typeset::images::size::{Placement, cell_size};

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
            ref pages,
            ref overlays,
            ref marks,
            ref sending,
            ..
        } = *self;
        let pixels = || match last_scaled {
            Some((id, pixels)) if *id == image => Ok(Rc::clone(pixels)),
            _ => Scaled::new(
                placement,
                images,
                (pages, overlays),
                cell_size(caps),
                sending.image_run,
                frame_of(placement, caps),
                marks,
            )
            .map(|scaled| Rc::new(scaled.pixels)),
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
}

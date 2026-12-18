//! An image scaled to the cells it covers, as the encoder sends it: its id, its
//! pixels, and for an animation the frames and how long each stays.
//!
//! `Scaled::new` scales a placement's picture, `of_frame` takes the first frame
//! of an animation, and `send` hands the result to the held part of the
//! adapter; `outgoing` says what each frame is sent as, for the effort the
//! terminal can take.

use std::collections::HashMap;
use std::io::{self, Write};
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use image::RgbaImage;

use super::frames::{self, Frames};
use super::{Overlays, Pages, fit, fit_frame, line_of, selected_number};
use crate::present::adapter::{
    self, Body, Cells, Identity, Kind, Outgoing, PrepareStill, PreparedStill,
};
use crate::typeset::caps::{Capabilities, Effort};
use crate::typeset::images::build::framed;
use crate::typeset::images::marks::{self, State};
use crate::typeset::images::size::{Placement, Shows};
use crate::typeset::images::{ImageKey, Images, Placeholder, ReadingKey, Source};
use crate::typeset::loading;
use crate::typeset::reading::animated::Pic;

/// An image scaled to the cells it covers, and its id.
pub(super) struct Scaled {
    pub(super) id: Identity,
    /// Empty for a still prepared off the loop, which is sent as prepared.
    pub(super) pixels: RgbaImage,
    /// The still made ready to send, for a held adapter: what is sent
    /// instead of `pixels`.
    prepared: Option<PreparedStill>,
    pub(super) cells: Cells,
    /// For an animation the terminal plays: how long the first frame
    /// stays, and the frames after it, each with how long it stays.
    first_gap: Duration,
    pub(super) later: Vec<(RgbaImage, Duration)>,
}

impl Scaled {
    /// The image `placement` shows, from `images`, scaled to its size in
    /// cells of `cell` pixels, with an id of `run`'s own when given.
    pub(super) fn new(
        placement: &Placement,
        images: &Images,
        (pages, overlays): (&Pages, &Overlays),
        cell: (u16, u16),
        run: Option<u64>,
        frame: Option<([u8; 3], Range<u16>)>,
        marks: &HashMap<ImageKey, State>,
    ) -> io::Result<Self> {
        let key = &placement.key;
        let size = placement.size;
        let mut outlined = false;
        let drawn = match key.reading() {
            Some(&ReadingKey::Page {
                page,
                slice,
                overlay,
                ..
            }) => (pages.get(&page)).map(|parts| {
                let overlay = overlays.get(&(page, overlay)).map(Rc::as_ref);
                // A part with animated pictures has each in the state it is in:
                // the first frame with a play button, its last with a replay
                // icon, or, for one that plays, its first; and the frame
                // round the picture.
                let pictures = parts.animated(images);
                // The frame goes round the picture that is selected.
                let chosen = selected_number(placement, &parts.in_part(slice, &pictures));
                let outline = (frame.as_ref().zip(chosen))
                    .map(|((rgb, _), number)| (number, *rgb, line_of(cell)));
                outlined = outline.is_some() && !parts.in_part(slice, &pictures).is_empty();
                match parts.in_part(slice, &pictures).is_empty() {
                    true => parts.draw(slice, overlay),
                    false => {
                        let drawn = |pic: &Pic| frames::static_look(marks, pic);
                        parts.draw_frame(slice, overlay, &pictures, &drawn, outline)
                    }
                }
            }),
            Some(&ReadingKey::Band {
                page,
                band,
                slice,
                offset,
                selected,
                overlay,
                ..
            }) => (pages.get(&page)).map(|parts| {
                let over = overlays.get(&(page, overlay)).map(Rc::as_ref);
                parts.draw_band(band, slice, offset, selected, over)
            }),
            None => None,
        };
        let image = key.image();
        let loaded = image.and_then(|key| images.get(key));
        let standing_in = image.and_then(|key| images.placeholder(key));
        let pixels = match (placement.shows, loaded, standing_in) {
            _ if let Some(pixels) = drawn => pixels,
            (Shows::Image, Some(Ok(source)), _) => fit(source, size, placement.at, cell),
            (Shows::Placeholder, _, Some(Placeholder::Dimmed(old))) => {
                loading::dimmed(fit(old, size, placement.at, cell))
            }
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("no pixels for image {key}"),
                ));
            }
        };
        let mut pixels = pixels;
        // A picture that is an animation shows the frame of its state, and
        // the mark over it.
        if let (Shows::Image, Some(Ok(Source::Animated(animation))), Some(state)) = (
            placement.shows,
            loaded,
            image.and_then(|key| marks.get(key)),
        ) {
            let (width, height) = (size.width, size.height);
            let big = marks::is_big(width, height);
            let (index, mark) = marks::drawn(*state, animation.frames.len(), big);
            if index > 0 {
                pixels = fit_frame(animation, index, placement, cell);
            }
            if let Some(mark) = mark {
                let (x, y) = (i64::from(placement.at.0), i64::from(placement.at.1));
                marks::draw(&mut pixels, (x, y, width, height), mark);
            }
        }
        if let Some(frame) = frame.filter(|_| !outlined) {
            framed(&mut pixels, cell.1, frame);
        }
        let cells = Cells {
            columns: placement.size.columns,
            rows: placement.size.rows,
        };
        let (width, height) = pixels.dimensions();
        // The terminal scales an image whose pixels are not its cells'.
        debug_assert_eq!(
            (width, height),
            (
                u32::from(cells.columns) * u32::from(cell.0),
                u32::from(cells.rows) * u32::from(cell.1)
            ),
            "the pixels of {key} are not its {}×{} cells",
            cells.columns,
            cells.rows,
        );
        let id = Identity::of(pixels.as_raw(), width, height, cells, run);
        Ok(Self {
            id,
            pixels,
            prepared: None,
            cells,
            first_gap: Duration::ZERO,
            later: Vec::new(),
        })
    }

    /// The image made ready to send by `maker`, when it is a still: the
    /// pixels are scanned and compressed once, here, and sent as they are
    /// made. An animation, or an adapter that has no maker, is left as it is.
    pub(super) fn prepared(
        mut self,
        maker: Option<&dyn PrepareStill>,
        effort: Effort,
    ) -> io::Result<Self> {
        if let (Some(maker), true) = (maker, self.later.is_empty()) {
            self.prepared = Some(maker.prepare(&self.pixels, effort)?);
        }
        Ok(self)
    }

    /// The still `still`, prepared off the loop with the id `id` for an
    /// image over `cells`: what is sent is that, and no pixels are kept.
    pub(super) fn prepared_off_the_loop(id: Identity, cells: Cells, still: PreparedStill) -> Self {
        Self {
            id,
            pixels: RgbaImage::new(0, 0),
            prepared: Some(still),
            cells,
            first_gap: Duration::ZERO,
            later: Vec::new(),
        }
    }

    /// The pixels of a frame, drawn for the image over `cells`.
    pub(super) fn of_frame(cells: Cells, pixels: RgbaImage, run: Option<u64>) -> Self {
        let (width, height) = pixels.dimensions();
        let id = Identity::of(pixels.as_raw(), width, height, cells, run);
        Self {
            id,
            pixels,
            prepared: None,
            cells,
            first_gap: Duration::ZERO,
            later: Vec::new(),
        }
    }

    /// Takes the frames after the first when `placement` shows an
    /// animation, scaled as the first is. The id then tells the animation
    /// from a still image that has the same first frame.
    pub(super) fn add_frames(
        &mut self,
        placement: &Placement,
        images: &Images,
        pages: (&Pages, &Overlays),
        cell: (u16, u16),
        (caps, run): (&Capabilities, Option<u64>),
        (driver, marks, built): (
            Option<&ImageKey>,
            &HashMap<ImageKey, State>,
            Option<&[RgbaImage]>,
        ),
    ) {
        let Some(frames) = Frames::of(placement, images, pages, cell, caps, (driver, marks)) else {
            return;
        };
        let animation = &frames.animation;
        if placement.shows != Shows::Image || animation.frames.len() < 2 {
            return;
        }
        self.first_gap = animation.frames[0].gap;
        for (at, frame_of) in animation.frames.iter().enumerate().skip(1) {
            let pixels = (built.and_then(|built| built.get(at)).cloned())
                .unwrap_or_else(|| frames.pixels(at));
            self.later.push((pixels, frame_of.gap));
        }
        // Every frame that is sent is in the id, so that animations that
        // differ only after the first frame are not one image; the frames
        // are hashed where they are, not copied together.
        let gaps: Vec<[u8; 16]> = (animation.frames.iter())
            .map(|frame| frame.gap.as_millis().to_le_bytes())
            .collect();
        let first = std::iter::once(self.pixels.as_raw().as_slice());
        let later = self
            .later
            .iter()
            .map(|(pixels, _)| pixels.as_raw().as_slice());
        let pieces = first.chain(later).chain(gaps.iter().map(|gap| &gap[..]));
        let (width, height) = self.pixels.dimensions();
        self.id = Identity::of_pieces(pieces, width, height, self.cells, run);
    }

    /// What the terminal is sent of the image, with `effort`: the image
    /// alone, or the root of an animation and each of its frames after it,
    /// the last marked so.
    fn outgoing(&self, effort: Effort) -> Vec<Outgoing<'_>> {
        let (image, cells) = (self.id, self.cells);
        let root = match self.later.is_empty() {
            true => Kind::Image(cells),
            false => Kind::Animated {
                cells,
                first_gap: self.first_gap,
            },
        };
        let last = self.later.len().saturating_sub(1);
        let frames = (self.later.iter().enumerate()).map(|(at, (pixels, gap))| Outgoing {
            image,
            body: Body::Pixels(pixels),
            kind: Kind::Frame {
                gap: *gap,
                last: at == last,
            },
            effort,
        });
        let body = match &self.prepared {
            Some(prepared) => prepared.body(),
            None => Body::Pixels(&self.pixels),
        };
        let root = Outgoing {
            image,
            body,
            kind: root,
            effort,
        };
        std::iter::once(root).chain(frames).collect()
    }

    /// The bytes the terminal keeps of the image as `held` sends it: those
    /// of the first frame and of every frame after it.
    pub(super) fn bytes(&self, held: &dyn adapter::Held) -> usize {
        let outgoing = self.outgoing(Effort::DEFAULT);
        outgoing.iter().map(|image| held.kept_bytes(image)).sum()
    }

    /// Sends the image through `held`, with every frame after it.
    pub(super) fn send(
        &self,
        held: &mut dyn adapter::Held,
        out: &mut impl Write,
        effort: Effort,
    ) -> io::Result<()> {
        for image in self.outgoing(effort) {
            held.send(&image, out)?;
        }
        Ok(())
    }
}

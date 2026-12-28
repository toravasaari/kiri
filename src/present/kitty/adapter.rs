//! kitty's graphics protocol behind the adapter contract, in the Held model.
//!
//! Images are sent once and shown by Unicode placeholders; the loading bands
//! and the help shade are placed images; kitty answers checks.
//!
//! Each method is the call of `graphics` that the encoder, the writer and
//! the presenter made themselves before, so that the bytes are the same.
//! What is kitty's alone stays here: which terminals take a placeholder's
//! place from the cell on its left, and that the first frame's gap is sent
//! after the frames.

use std::io::{self, Write};
use std::sync::Arc;
use std::time::Duration;

use image::RgbaImage;

use crate::present::adapter::{
    Adapter, Answer, Body, Cells, Drawing, Facts, FrameSignal, Held, Identity, Kind, Model,
    Outgoing, Placing, Play, PrepareStill, Prepared, Row,
};
use crate::present::cells::clip;
use crate::present::kitty::graphics::{self, Form, Pixels};
use crate::present::kitty::query;
use crate::present::kitty::still::Still;
use crate::typeset::caps::{Capabilities, Effort, Graphics};

#[cfg(test)]
mod tests;

/// kitty's graphics protocol, as kitty, Ghostty and the terminals that
/// follow it speak it.
#[derive(Debug, Clone, Default)]
pub struct Kitty {
    /// Whether the terminal takes a placeholder's place in the image from
    /// the cell on its left, so that a row names it on its first cell only.
    short: bool,
    /// The image whose root was sent with frames to follow, and how long
    /// its first frame stays: kitty takes that once the frames are in.
    first_gap: Option<(Identity, Duration)>,
}

impl Kitty {
    /// The adapter for a terminal with `caps`: its name tells the form of
    /// the placeholders.
    pub fn new(caps: &Capabilities) -> Self {
        let terminal = match &caps.graphics {
            Graphics::Kitty(kitty) => kitty.terminal.as_deref(),
            _ => None,
        };
        Self {
            short: query::infers_positions(terminal),
            first_gap: None,
        }
    }

    /// How the placeholders of a row are written: short on a terminal known
    /// to take a cell's place from the cell on its left, unless the row is
    /// to be `whole`.
    fn form(&self, whole: bool) -> Form {
        match !whole && self.short {
            true => Form::Short,
            false => Form::Whole,
        }
    }
}

impl Adapter for Kitty {
    fn facts(&self) -> Facts {
        Facts {
            model: Model::Held,
            frame_gap: None,
            signal: FrameSignal::Answer,
            max_cells: Some(graphics::MAX_CELLS),
            max_pixels_across: None,
            drawing: Drawing::Characters,
            rows_moved_by_picture: 0,
            draws_by_row: false,
            redraws_on_focus: false,
            stores_at_most: None,
            loses_on_resize: false,
            erase_keeps_pictures: false,
        }
    }

    /// The placeholders of the row, with the links over them, and where a
    /// picture plays over a part of a page, its inset over the cells it
    /// lies on.
    fn write_row(&mut self, row: &Row<'_>, mut out: &mut dyn Write) -> io::Result<()> {
        let form = self.form(row.whole);
        let (image, at, columns) = (row.image, row.row, row.columns.clone());
        let Some(inset) = row.inset.filter(|inset| inset.rows.contains(&at)) else {
            let runs = clip(row.links, &columns);
            return graphics::write_row_linked(&mut out, image, at, columns, &runs, form);
        };
        // A part of a page is written whole, so the inset's columns are the
        // part's.
        debug_assert_eq!(columns.start, 0, "a part written whole");
        let over = inset.columns.clone();
        let pieces = [
            (image, at, columns.start..over.start.max(columns.start), 0),
            (inset.image, at - inset.rows.start, over.clone(), over.start),
            (image, at, over.end.min(columns.end)..columns.end, 0),
        ];
        // From left to right, each naming its first cell and setting its
        // colour, with the links over it.
        for (image, at, written, from) in pieces {
            if written.is_empty() {
                continue;
            }
            let runs = clip(row.links, &written);
            let cells = written.start - from..written.end - from;
            graphics::write_row_linked(&mut out, image, at, cells, &runs, form)?;
        }
        Ok(())
    }

    /// The terminal holds the images: there is nothing of kiri's to let go.
    fn release_unused(&mut self) {}

    fn release_all(&mut self) {}

    fn held(&mut self) -> Option<&mut dyn Held> {
        Some(self)
    }

    fn preparing_still(&self) -> Option<Arc<dyn PrepareStill>> {
        Some(Arc::new(Still))
    }
}

impl Held for Kitty {
    /// A still image goes as RGB when it is opaque; the root of an
    /// animation as RGBA, as the terminal widens it for the frames; the
    /// first frame's gap after the last frame, as kitty gives the root no
    /// gap of its own when it is sent.
    fn send(&mut self, image: &Outgoing<'_>, mut out: &mut dyn Write) -> io::Result<()> {
        let (id, effort) = (image.image, image.effort);
        let pixels = match image.body {
            Body::Pixels(pixels) => pixels,
            Body::Prepared(ready) => return send_prepared(&mut out, id, image.kind, ready),
        };
        let sent = self::pixels(pixels);
        match image.kind {
            Kind::Image(cells) => graphics::transmit(&mut out, id, &sent, cells, effort),
            Kind::Animated { cells, first_gap } => {
                self.first_gap = Some((id, first_gap));
                graphics::transmit_rgba(&mut out, id, &sent, cells, effort)
            }
            Kind::Frame { gap, last } => {
                graphics::transmit_frame(&mut out, id, &sent, gap, effort)?;
                match self.first_gap.take_if(|(root, _)| last && *root == id) {
                    Some((_, first_gap)) => graphics::first_frame_gap(&mut out, id, first_gap),
                    None => Ok(()),
                }
            }
            Kind::Bare => graphics::transmit_only(&mut out, id, &sent, effort),
        }
    }

    fn delete(&mut self, image: Identity, mut out: &mut dyn Write) -> io::Result<()> {
        graphics::delete(&mut out, image)
    }

    fn check(
        &mut self,
        image: Identity,
        cells: Cells,
        mut out: &mut dyn Write,
    ) -> io::Result<bool> {
        graphics::check(&mut out, image, cells)?;
        Ok(true)
    }

    fn read_answer(&self, bytes: &[u8]) -> Option<Answer> {
        let (image, held) = graphics::checked(bytes)?;
        Some(Answer { image, held })
    }

    fn nudge(&mut self, mut out: &mut dyn Write) -> io::Result<()> {
        graphics::nudge(&mut out)
    }

    fn control(&mut self, image: Identity, play: Play, mut out: &mut dyn Write) -> io::Result<()> {
        graphics::control(&mut out, image, play)
    }

    fn place(&mut self, placing: Placing, mut out: &mut dyn Write) -> io::Result<()> {
        graphics::place(&mut out, placing.image, placing.down)
    }

    fn send_shade(&mut self, alpha: u8, effort: Effort, mut out: &mut dyn Write) -> io::Result<()> {
        graphics::send_shade(&mut out, alpha, effort)
    }

    fn place_shade(
        &mut self,
        number: u32,
        area: (usize, usize),
        mut out: &mut dyn Write,
    ) -> io::Result<()> {
        graphics::place_shade(&mut out, number, area)
    }

    fn delete_shade(&mut self, mut out: &mut dyn Write) -> io::Result<()> {
        graphics::delete_shade(&mut out)
    }

    /// An opaque still is kept at three bytes a pixel, as it is sent.
    fn kept_bytes(&self, image: &Outgoing<'_>) -> usize {
        kept_bytes(image)
    }
}

/// How many bytes the terminal keeps of `image`: three a pixel for an
/// opaque still, which goes as RGB, and four for anything else.
pub(super) fn kept_bytes(image: &Outgoing<'_>) -> usize {
    let (width, height) = image.body.dimensions();
    let bytes = width as usize * height as usize * 4;
    let opaque = match (image.kind, image.body) {
        (Kind::Image(_), Body::Pixels(pixels)) => graphics::is_opaque(&self::pixels(pixels)),
        (Kind::Image(_), Body::Prepared(ready)) => ready.opaque,
        _ => false,
    };
    match opaque {
        true => bytes / 4 * 3,
        false => bytes,
    }
}

/// Writes a still that was prepared: the only kind that goes so.
fn send_prepared(
    out: &mut impl Write,
    id: Identity,
    kind: Kind,
    ready: Prepared<'_>,
) -> io::Result<()> {
    let Kind::Image(cells) = kind else {
        return Err(not_a_still());
    };
    let size = (ready.width, ready.height);
    graphics::transmit_prepared(out, id, size, (cells, ready.opaque), ready.payload)
}

/// The error of a prepared form that is not a still.
pub(super) fn not_a_still() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "only a still is sent as prepared",
    )
}

/// `image` as the pixels `graphics` sends.
pub(super) fn pixels(image: &RgbaImage) -> Pixels<'_> {
    let (width, height) = image.dimensions();
    Pixels {
        width,
        height,
        rgba: image.as_raw(),
    }
}

//! Test helpers that the tests of reading mode's parts share. They make a
//! terminal of cells of 10 by 20 pixels and the inputs of a layout, the
//! pictures and animation the tests show, the id of a page from its lines,
//! and the picture cache of the inputs.

use std::cell::RefCell;
use std::rc::Rc;

use image::RgbaImage;

use crate::typeset::caps::Capabilities;
use crate::typeset::images::animation::{Animation, Frame, Plays};
use crate::typeset::images::{PlacedKey, ReadingKey, Source};
use crate::typeset::inputs::Inputs;
use crate::typeset::reading::copies::PictureCache;
use crate::typeset::reading::engine::Reading;
use crate::typeset::reading::page::Wide;
use crate::typeset::reading::text::Brush;
use crate::typeset::style::Line;

/// The colour of a warning on a dark page.
pub(in crate::typeset) const WARNING: Brush = [0xd2, 0x99, 0x22];

/// A kitty terminal of `width` cells, whose cells are 10 by 20 pixels.
pub(in crate::typeset) fn kitty(width: u16) -> Capabilities {
    Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(width)
    }
}

/// Inputs for a terminal of `caps` in reading mode, with the fixture fonts
/// and no images.
pub(in crate::typeset) fn inputs(caps: Capabilities) -> Inputs {
    Inputs {
        reading: Some(Reading::fixture()),
        ..Inputs::new(caps)
    }
}

/// Reading mode of the tests, with code blocks and tables wider than the area
/// as `wide` says; the fixture fonts, and nothing kept between layouts.
pub(super) fn reading(wide: Wide) -> Reading {
    Reading {
        wide,
        ..Reading::fixture()
    }
}

/// A raster image of `width` × `height` pixels, all of `colour`.
pub(in crate::typeset) fn raster(width: u32, height: u32, colour: [u8; 3]) -> Source {
    Source::Raster(
        (RgbaImage::from_pixel(
            width,
            height,
            image::Rgba([colour[0], colour[1], colour[2], 255]),
        ))
        .into(),
    )
}

/// An animation of two red frames of 20 × 20 pixels, which plays forever.
pub(super) fn animation() -> Animation {
    let frame = Frame {
        image: RgbaImage::from_pixel(20, 20, image::Rgba([255, 0, 0, 255])),
        gap: std::time::Duration::from_millis(100),
    };
    Animation {
        frames: vec![frame; 2],
        plays: Plays::Forever,
        over_budget: false,
    }
}

/// The id of the page that `lines` show, from the key of the first row.
pub(super) fn page_id(lines: &[Line]) -> u64 {
    match lines[0].image.as_ref().expect("a row").placement.key {
        PlacedKey::Reading(ReadingKey::Page { page, .. }) => page,
        ref key => panic!("a page's key: {key:?}"),
    }
}

/// The picture cache of `inputs`' reading mode.
pub(super) fn cache(inputs: &Inputs) -> Rc<RefCell<PictureCache>> {
    Rc::clone(&inputs.reading.as_ref().expect("reading mode").pictures)
}

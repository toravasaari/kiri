//! What kitty's adapters make of a still ahead of its sending: its payload,
//! compressed, and whether it is opaque.
//!
//! Both held adapters send a still through `graphics`, which writes the
//! payload made here as it is; nobody outside this directory reads its bytes.

use std::io;

use image::RgbaImage;

use crate::present::adapter::{Identity, PrepareStill, PreparedStill};
use crate::present::kitty::adapter::pixels;
use crate::present::kitty::graphics;
use crate::typeset::caps::Effort;

/// kitty's way of making a still ready to send, the same for [`Kitty`] and
/// [`Placed`] as both send a still as `graphics::prepared` makes it.
///
/// [`Kitty`]: crate::present::kitty::adapter::Kitty
/// [`Placed`]: crate::present::kitty::placed::Placed
#[derive(Debug)]
pub struct Still;

impl PrepareStill for Still {
    fn prepare(
        &self,
        image: Identity,
        canvas: &RgbaImage,
        effort: Effort,
    ) -> io::Result<PreparedStill> {
        let (opaque, payload) = graphics::prepared(&pixels(canvas), effort)?;
        let (width, height) = canvas.dimensions();
        Ok(PreparedStill {
            image,
            width,
            height,
            opaque,
            payload,
        })
    }
}

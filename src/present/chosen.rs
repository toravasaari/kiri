//! The adapter of the terminal kiri draws on, chosen once by its graphics.
//!
//! The encoder owns it for as long as it lives, as an adapter may keep what
//! it made between frames, and lends it to the writer, which writes the rows
//! of images through it, and to the presenter, which places the help's shade
//! through it. Which adapter a terminal gets is decided here alone.

use std::io::{self, Write};
use std::sync::Arc;

use crate::present::adapter::{Adapter, Facts, Held, Identity, Piece, Plan, Prepare, Row, Slices};
use crate::present::kitty::adapter::Kitty;
use crate::present::sixel::adapter::Sixel;
use crate::typeset::caps::{Capabilities, Graphics};

#[cfg(test)]
mod tests;

/// The adapter of a terminal.
#[derive(Debug)]
pub enum Chosen {
    /// kitty's graphics protocol.
    Kitty(Kitty),
    /// Sixel, where the terminal draws it and kiri may write it there.
    Sixel(Sixel),
}

impl Default for Chosen {
    /// kitty's adapter with no terminal's facts: a placeholder that names its
    /// position on every cell, and no first frame's gap yet.
    fn default() -> Self {
        Self::Kitty(Kitty::default())
    }
}

impl Chosen {
    /// The adapter of the terminal that `caps` tell: sixel's where sixel is
    /// drawn, and kitty's on every other, also where no image is drawn, so
    /// that a terminal holds images unless it draws sixel.
    pub fn for_terminal(caps: &Capabilities) -> Self {
        // No run keeps the tiles back from the cells yet.
        Self::with_tiles_kept_back(caps, false)
    }

    /// [`Chosen::for_terminal`], where sixel's adapter keeps the tiles of
    /// its rows back from the cells when `keep_tiles`, for the writer to
    /// place ([`Adapter::take_tiles`]).
    pub fn with_tiles_kept_back(caps: &Capabilities, keep_tiles: bool) -> Self {
        match &caps.graphics {
            Graphics::Sixel(limits) if caps.draws_sixel() => {
                Self::Sixel(Sixel::new(limits, keep_tiles))
            }
            _ => Self::Kitty(Kitty::new(caps)),
        }
    }

    fn adapter(&self) -> &dyn Adapter {
        match self {
            Self::Kitty(kitty) => kitty,
            Self::Sixel(sixel) => sixel,
        }
    }

    fn adapter_mut(&mut self) -> &mut dyn Adapter {
        match self {
            Self::Kitty(kitty) => kitty,
            Self::Sixel(sixel) => sixel,
        }
    }
}

impl Adapter for Chosen {
    fn facts(&self) -> Facts {
        self.adapter().facts()
    }

    fn write_row(&mut self, row: &Row<'_>, out: &mut dyn Write) -> io::Result<()> {
        self.adapter_mut().write_row(row, out)
    }

    fn take_tiles(&mut self) -> Vec<Piece> {
        self.adapter_mut().take_tiles()
    }

    fn release_unused(&mut self) {
        self.adapter_mut().release_unused();
    }

    fn release_all(&mut self) {
        self.adapter_mut().release_all();
    }

    fn held(&mut self) -> Option<&mut dyn Held> {
        self.adapter_mut().held()
    }

    fn holds_images(&self) -> bool {
        self.adapter().holds_images()
    }

    fn preparing(&self, plan: Plan) -> Option<Arc<dyn Prepare>> {
        self.adapter().preparing(plan)
    }

    fn adopt(&mut self, slices: Vec<Slices>, pinned: bool) {
        self.adapter_mut().adopt(slices, pinned);
    }

    fn pin(&mut self, images: &[Identity]) {
        self.adapter_mut().pin(images);
    }

    fn unpin(&mut self, images: &[Identity]) {
        self.adapter_mut().unpin(images);
    }
}

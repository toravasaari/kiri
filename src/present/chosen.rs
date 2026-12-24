//! The adapter of the terminal kiri draws on, chosen once by its graphics.
//!
//! The encoder owns it for as long as it lives, as an adapter may keep what
//! it made between frames, and lends it to the writer, which writes the rows
//! of images through it, and to the presenter, which places the help's shade
//! through it. Which adapter a terminal gets is decided here alone.

use std::io::{self, Write};
use std::sync::Arc;

use crate::present::adapter::{
    Adapter, Facts, Held, Identity, Kept, Plan, Prepare, PrepareStill, Row, Sending, Slices,
};
use crate::present::blocks::adapter::Blocks;
use crate::present::kitty::adapter::Kitty;
use crate::present::kitty::placed::Placed;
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
    /// kitty's graphics protocol with each row of an image placed over
    /// blank cells, where the terminal draws no Unicode placeholders.
    Placed(Placed),
    /// Block characters, where the capabilities say so: pictures made of
    /// characters and their colours, and nothing held.
    Blocks(Blocks),
}

#[cfg(test)]
impl Default for Chosen {
    /// kitty's adapter with no terminal's facts: a placeholder that names its
    /// position on every cell, and no first frame's gap yet.
    fn default() -> Self {
        Self::Kitty(Kitty::default())
    }
}

impl Chosen {
    /// The adapter of the terminal that `caps` tell: sixel's where sixel is
    /// drawn, block characters where blocks are, the placed one where
    /// images are placed without placeholders, and kitty's on every other,
    /// also where no image is drawn, so that a terminal holds images unless
    /// it draws sixel. The adapters that read the terminal's facts, sixel's
    /// and the placed one, take them from `sending`.
    pub fn for_terminal(caps: &Capabilities, sending: Sending) -> Self {
        match &caps.graphics {
            // Behind a carrier that wraps graphics the tiles are kept back
            // from the cells, for the presenter to place after the frame
            // ([`Adapter::take_kept`]).
            Graphics::Sixel(limits) if caps.draws_sixel() => {
                Self::Sixel(Sixel::new(limits, caps.carrier.wraps_graphics, sending))
            }
            // Never behind a carrier that wraps graphics: the placements
            // would land at the terminal's cursor, not the pane's.
            Graphics::Kitty(_) if caps.places_images() && !caps.carrier.wraps_graphics => {
                Self::Placed(Placed::new(sending))
            }
            Graphics::Blocks(blocks) => Self::Blocks(Blocks::new(blocks, caps)),
            _ => Self::Kitty(Kitty::new(caps)),
        }
    }

    fn adapter(&self) -> &dyn Adapter {
        match self {
            Self::Kitty(kitty) => kitty,
            Self::Sixel(sixel) => sixel,
            Self::Placed(placed) => placed,
            Self::Blocks(blocks) => blocks,
        }
    }

    fn adapter_mut(&mut self) -> &mut dyn Adapter {
        match self {
            Self::Kitty(kitty) => kitty,
            Self::Sixel(sixel) => sixel,
            Self::Placed(placed) => placed,
            Self::Blocks(blocks) => blocks,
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

    fn take_kept(&mut self) -> Vec<Kept> {
        self.adapter_mut().take_kept()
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

    fn preparing_still(&self) -> Option<Arc<dyn PrepareStill>> {
        self.adapter().preparing_still()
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

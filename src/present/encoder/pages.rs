//! The pages of reading mode as the encoder sends them: a part of a page as an
//! image, the overlay drawn over it and the bands of a picture that is loading.
//!
//! A page is kept under its id with its parts; what is drawn over a part, the
//! picture the reader has started and the marks of its pictures, is kept under
//! the page and the hash of the part. `band` gives the strip of an image that
//! is still loading, and `cleared` and `has_bands` tell when the bands must go.

use std::io::{self, Write};
use std::rc::Rc;
use std::time::Duration;

use super::{BAND, Encoder, held_of};
use crate::present::adapter::{Body, Cells, Identity, Kind, Outgoing};
use crate::typeset::caps::Effort;
use crate::typeset::images::{PlacedKey, ReadingKey};
use crate::typeset::loading::{self, Ink};
use crate::typeset::reading::engine::Parts;
use crate::typeset::reading::page::Overlay;

impl Encoder {
    /// Takes `parts` as the page that draws the parts of reading mode's
    /// text that `key` names, for [`Encoder::id`] to send.
    pub fn page(&mut self, key: &PlacedKey, parts: &Rc<Parts>, overlay: Option<&Rc<Overlay>>) {
        let Some(key) = key.reading() else {
            return;
        };
        self.pages
            .entry(key.page())
            .or_insert_with(|| Rc::clone(parts));
        if let (
            ReadingKey::Page {
                page,
                overlay: hash,
                ..
            }
            | ReadingKey::Band {
                page,
                overlay: hash,
                ..
            },
            Some(overlay),
        ) = (key, overlay)
        {
            // By page too: two pages may have the same marks in a part.
            self.drawn.insert((*page, *hash));
            self.overlays
                .entry((*page, *hash))
                .or_insert_with(|| Rc::clone(overlay));
        }
    }

    /// The overlay named by `hash` on page `page`.
    #[cfg(test)]
    pub(super) fn overlay_of(&self, page: u64, hash: u64) -> Option<&Rc<Overlay>> {
        self.overlays.get(&(page, hash))
    }

    /// The id of the band `columns` cells of `cell` pixels wide, in
    /// `ink`, which is on the screen until it is next cleared: sent to
    /// `out` first, as it is `elapsed` after its start, unless the
    /// terminal holds it since the screen was last cleared. A band moves
    /// on as each frame sends it anew: its pixels cannot be changed where
    /// it is placed, as the terminal blends new pixels over the old ones.
    pub fn band(
        &mut self,
        columns: u16,
        cell: (u16, u16),
        ink: Ink,
        elapsed: Duration,
        effort: Effort,
        out: &mut impl Write,
    ) -> io::Result<Identity> {
        if let Some(id) = self.ledger.band(columns, cell) {
            return Ok(id);
        }
        let band = loading::band(columns, cell, ink, elapsed);
        let cells = Cells { columns, rows: 1 };
        // Under tmux, where ids are a run's own, no band is drawn.
        let id = Identity::of(BAND, band.width(), band.height(), cells, None);
        let bare = Outgoing {
            image: id,
            body: Body::Pixels(&band),
            kind: Kind::Bare,
            effort,
        };
        held_of(&mut self.adapter)?.send(&bare, out)?;
        self.ledger.put_band(columns, cell, id);
        Ok(id)
    }

    /// Tells the encoder that the screen was cleared: no band is on it
    /// until one is drawn again, and the terminal no longer holds the
    /// bands, which nothing places any more.
    pub fn cleared(&mut self) {
        self.ledger.cleared();
    }

    /// Whether a band is on the screen.
    pub fn has_bands(&self) -> bool {
        self.ledger.has_bands()
    }
}

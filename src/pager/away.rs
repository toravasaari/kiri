//! The pager's side of a pane that tmux hid: the loop tells the encoder's ledger, which knows what may be lost meanwhile, and draws again when something was.
//!
//! The state engine (`src/session/step.rs`) decides from focus reporting
//! when the pane went and when it came back, and names no image. Which
//! images tmux may have dropped, those kitty had not confirmed when the
//! pane went and those sent while it was away, is the ledger's record
//! (`src/present/ledger.rs`), and this is where the loop asks it. When
//! nothing was sent while the pane was away, nothing is lost and the frame
//! is not drawn again, so that the pane coming back writes nothing.

use crate::present::output::Writer;
use crate::present::presenter::Presenter;
use crate::session::step::{Effect, Pager};

/// Carries out `effect`, [`Effect::Away`] or [`Effect::LoseAway`], for
/// `pager` through `writer` and `presenter`.
pub(super) fn carry(
    effect: Effect,
    pager: &mut Pager,
    writer: &mut Writer,
    presenter: &mut Presenter,
) {
    match effect {
        Effect::Away => writer.went_away(),
        // The frame that `window()` draws next is drawn whole.
        Effect::LoseAway => {
            if presenter.lost_away(writer) {
                pager.draw_again();
            }
        }
        _ => unreachable!("an effect that is not of the pane going or coming back"),
    }
}

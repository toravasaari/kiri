//! The pager's side of a pane that tmux hid: the loop notifies the encoder's
//! ledger, which knows what may be lost meanwhile, and draws again when
//! something was.
//!
//! The state engine (`src/session/step.rs`) decides from focus reporting
//! when the pane came back, and names no image. Which images tmux may have
//! dropped, those kitty had not confirmed when the pane went and those sent
//! while it was away, is the ledger's record (`src/present/ledger.rs`), and
//! this is where the loop asks it. When kitty confirmed everything sent,
//! nothing is lost and the frame is not drawn again, so that the pane
//! coming back writes nothing.

use std::io::{self, Write};

use crate::present::adapter::Identity;
use crate::present::output::Writer;
use crate::present::presenter::Presenter;
use crate::session::step::Pager;

/// Carries out [`Effect::LoseAway`](crate::session::step::Effect::LoseAway)
/// for `pager` through `writer` and `presenter`: the frame that `window()`
/// draws next is drawn whole when something was lost.
pub(super) fn lose(pager: &mut Pager, writer: &mut Writer, presenter: &mut Presenter) {
    if presenter.lost_away(writer) {
        pager.draw_again();
    }
}

/// Carries out [`Effect::Resend`](crate::session::step::Effect::Resend) of
/// the image `id` for `pager` through `writer`. What only a draw sends, such
/// as the box of a selected link, would else wait for the frame to change: the
/// frame is drawn again for it.
pub(super) fn resend(
    id: Identity,
    pager: &mut Pager,
    writer: &mut Writer,
    out: &mut impl Write,
) -> io::Result<()> {
    if writer.send_again(id, out)? {
        pager.draw_again();
    }
    out.flush()
}

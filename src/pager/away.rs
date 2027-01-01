//! The pager's side of images the terminal lost, as when tmux hid the pane:
//! the loop notifies the encoder's ledger and draws again when something was.
//!
//! The state engine (`src/session/step.rs`) decides from focus reporting
//! when the pane came back, and names no image. Which images tmux may have
//! dropped, those kitty had not confirmed when the pane went and those sent
//! while it was away, is the ledger's record (`src/present/ledger.rs`), and
//! this is where the loop asks it. When kitty confirmed everything sent,
//! nothing is lost and the frame is not drawn again, so that the pane
//! coming back writes nothing.
//!
//! Behind tmux an answer is typed into the pane that is active when it comes,
//! whichever pane asked. So `ask` is the gate that every such question goes
//! through: it asks tmux about the pane first, and what may not be asked now
//! waits in the ledger for a later rest (`src/session/rest.rs`).

use std::io::{self, Write};

use crate::present::adapter::Identity;
use crate::present::output::Writer;
use crate::present::presenter::Presenter;
use crate::session::frame::Frame;
use crate::session::rest::Rest;
use crate::session::step::Pager;

use super::{PaneAsk, Terminal};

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
    sent(pager, writer);
    out.flush()
}

/// After a draw or a send: the images it sent through tmux, if any, are
/// asked about when the reader has rested.
pub(super) fn sent(pager: &mut Pager, writer: &mut Writer) {
    if writer.take_sent_lately() {
        pager.state.rest.start(pager.now());
    }
}

/// Carries out [`Effect::CheckView`](crate::session::step::Effect::CheckView)
/// of the frame `view`, or
/// [`Effect::CheckSent`](crate::session::step::Effect::CheckSent) without one:
/// asks the terminal about the images it may have lost, behind tmux when
/// `place` lets it.
pub(super) fn ask(
    view: Option<&Frame>,
    pager: &mut Pager,
    writer: &mut Writer,
    place: Option<&PaneAsk<'_>>,
    terminal: &mut impl Terminal,
) -> io::Result<()> {
    let now = terminal.now();
    // The lines as drawn: a part with a highlight is another image.
    let lines = view.map(|frame| &*frame.lines);
    if !writer.through_tmux() {
        if let Some(lines) = lines {
            writer.check_view(lines, now, terminal)?;
        }
        return terminal.flush();
    }
    if let Some(lines) = lines {
        writer.ask_about_view(lines);
    }
    let rest = &mut pager.state.rest;
    if rest.take_at_pane() {
        writer.ask_anew();
    }
    if writer.has_to_ask(now) && answers_come(rest, place) {
        writer.ask_waiting(now, terminal)?;
    }
    rest.asked(writer.unanswered(now));
    terminal.flush()
}

/// Whether what the terminal answers now comes to kiri, as tmux says when
/// `place` asks it. With the focus known to be elsewhere it is not asked: it
/// calls the pane under a popup or a menu the active one. No answer in time
/// means no, and where there is no pane to ask about, as in a popup, the
/// focus alone decides.
fn answers_come(rest: &Rest, place: Option<&PaneAsk<'_>>) -> bool {
    !rest.is_away() && place.is_none_or(|ask| ask(true).is_some_and(|view| view.active))
}

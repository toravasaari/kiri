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
//! waits in the ledger for a later rest (`src/session/rest.rs`). The size of
//! the cells goes through it too (`ask_cells`), when tmux does not know it.

use std::io::{self, Write};

use crate::present::adapter::Identity;
use crate::present::cell_query;
use crate::present::output::Writer;
use crate::present::presenter::Presenter;
use crate::session::frame::Frame;
use crate::session::rest::Rest;
use crate::session::step::Pager;
use crate::typeset::caps::Carrier;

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
    let cells = rest.wants_cells(now);
    // With the focus known to be elsewhere tmux is not asked about images: it
    // calls the pane under a popup or a menu the active one.
    if cells || writer.has_to_ask(now) && !rest.is_away() {
        let (told, comes) = look(rest, place);
        if cells && let Some(cell) = told {
            rest.told_cells();
            pager.state.cell = Some(cell);
        } else if cells && comes {
            query_cells(pager, true, terminal)?;
        }
        if comes {
            writer.ask_waiting(now, terminal)?;
        }
    }
    pager.state.rest.asked(writer.unanswered(now), now);
    terminal.flush()
}

/// Carries out [`Effect::AskCells`](crate::session::step::Effect::AskCells)
/// on a terminal behind `carrier`: gives the size of the cells when tmux
/// knows it, as `place` asks. Otherwise the terminal is asked, whose answer
/// comes among the keys; behind tmux at once only when that answer arrives,
/// and else at a later rest.
pub(super) fn ask_cells(
    pager: &mut Pager,
    carrier: &Carrier,
    place: Option<&PaneAsk<'_>>,
    terminal: &mut impl Terminal,
) -> io::Result<Option<(u16, u16)>> {
    if carrier.guesses_cells {
        let rest = &mut pager.state.rest;
        let (told, comes) = look(rest, place);
        if told.is_some() {
            rest.told_cells();
            return Ok(told);
        }
        // Without the passthrough tmux answers itself, to kiri's pane.
        if carrier.wraps_graphics {
            rest.want_cells(terminal.now());
            if !comes {
                return Ok(None);
            }
        }
    }
    query_cells(pager, carrier.wraps_graphics, terminal)?;
    terminal.flush()?;
    Ok(None)
}

/// Writes the question for the size of the cells, `wrapped` for tmux to pass
/// on, whose answer is owed.
fn query_cells(pager: &mut Pager, wrapped: bool, terminal: &mut impl Terminal) -> io::Result<()> {
    cell_query::ask(wrapped, terminal)?;
    let now = terminal.now();
    pager.state.decoder.owe_cells(now);
    pager.state.rest.asked_cells(now);
    Ok(())
}

/// What tmux says now when `place` asks it: the size of the cells, if it
/// knows that, and whether what the terminal answers comes to kiri. No answer
/// in time means no, and where there is no pane to ask about, as in a popup,
/// the focus alone decides.
fn look(rest: &Rest, place: Option<&PaneAsk<'_>>) -> (Option<(u16, u16)>, bool) {
    let here = !rest.is_away();
    match place.map(|ask| ask(true)) {
        None => (None, here),
        Some(view) => (
            view.and_then(|view| view.cells),
            here && view.is_some_and(|view| view.active),
        ),
    }
}

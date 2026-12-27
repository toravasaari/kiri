//! The idle work of a layout: what the loop does while no key waits.
//!
//! A layout that measures has stretches that are not laid out yet, and it
//! colours the stretches near its view in the background; a layout of
//! reading mode that is not whole is laid out a page at a time. Before the loop
//! waits for keys, the layout does a piece of that work, and it does so
//! only while no key is waiting: a key that is there comes first. When the
//! piece changes a line, the layout is drawn again, and when it does not,
//! the wait goes on where it was. `before_wait` is the hook that `show`
//! calls before each wait: it decides whether the layout has work left and
//! no key waits (`Before`). The loop then does a piece of the work with
//! `extend::went_on`, and `turn_after` says
//! how the layout is shown again (`Again`).
//!
//! The documents that came late for files of the stream are taken in at the
//! same place, before a piece of the layout's work, when they are due and no
//! key waits (`src/session/arrivals.rs`): they end the layout.

use std::io;
use std::time::{Duration, Instant};

use super::{Ended, Origin, Terminal, extend};
use crate::session::replaced::Replaced;
use crate::session::state::State;
use crate::session::step::{Effect, Msg, Pager, step};
use crate::typeset::laid::Laid;

/// How a layout is shown again after its lines were laid out or a piece of
/// its work was done.
#[derive(Clone, Copy)]
pub(crate) enum Again {
    /// Its lines changed: it is drawn.
    Drawn,
    /// No line changed, and less than a poll has passed since the pager
    /// last took a turn: it goes on waiting for keys.
    Wait,
    /// No line changed, and a poll has passed: the pager takes a turn, as
    /// after a wait that ran out.
    Tick,
}

/// What the layout's work comes to before a wait for keys.
pub(super) enum Before {
    /// The effect is carried out as it is: it is no wait for keys, or the
    /// layout has no work left.
    Carry,
    /// No key waits and the layout has work left: the layout ends, and the
    /// loop does a piece of the work once it is shown again.
    Idle,
    /// No key waits and documents came for these files of the stream: the
    /// layout ends, for the next one to show them ([`taken_in`]).
    Files(Vec<Replaced>),
    /// A key waits: it is the next message, and the effect is not carried
    /// out.
    Keys(Msg),
}

/// Whether `laid`, the layout of the view whose top line is `top` in a
/// window of `rows` rows, has work left to do in the background: colouring,
/// or lines that are not laid out yet. That is the work
/// [`extend::went_on`] does when the layout is idle.
pub(crate) fn pending(laid: &Laid, (top, rows): (usize, usize)) -> bool {
    !laid.is_whole() || laid.pending(extend::near(top, rows), extend::COLOUR_BUDGET)
}

/// Before the wait for keys that `effect` asks for, the files that came for
/// the stream of `state` are taken in, and the layout does what it has left to
/// do, a piece at a time, as long as no key waits. `laid` is the layout of the
/// view whose top line is `top`, in a window of `rows` rows.
pub(super) fn before_wait(
    effect: &Effect,
    laid: &Laid,
    (top, rows): (usize, usize),
    state: &mut State,
    terminal: &mut impl Terminal,
) -> io::Result<Before> {
    if !matches!(effect, Effect::Read) {
        return Ok(Before::Carry);
    }
    let now = terminal.now();
    state.arrivals.shown(now);
    let came = state.arrivals_left(now) == Some(Duration::ZERO);
    if !came && !pending(laid, (top, rows)) {
        return Ok(Before::Carry);
    }
    let bytes = terminal.read(Duration::ZERO)?;
    if !bytes.is_empty() {
        return Ok(Before::Keys(Msg::Input(bytes, terminal.now())));
    }
    Ok(match came {
        true => Before::Files(state.take_arrivals(now)),
        false => Before::Idle,
    })
}

/// The layout of `pager` ends for `files`, which `source` has the next one
/// show.
pub(super) fn taken_in(files: Vec<Replaced>, pager: &mut Pager, source: &mut Origin) -> Ended {
    source.replaced.clone_from(&files);
    Ended::Effects(step(pager, Msg::Replaced(files)))
}

/// How a layout is shown again at `now`, after its lines `changed` or did
/// not: `ticked` is when the pager last took a turn, and is moved on when
/// it takes one now.
pub(crate) fn turn_after(changed: bool, ticked: &mut Instant, now: Instant) -> Again {
    let due = now.saturating_duration_since(*ticked) >= crate::session::state::POLL;
    if changed || due {
        *ticked = now;
    }
    match (changed, due) {
        (true, _) => Again::Drawn,
        (false, true) => Again::Tick,
        (false, false) => Again::Wait,
    }
}

//! Making a layout ready to show: what is done to the state, the lines and
//! the view between the document being laid out and its first frame.
//!
//! The functions here do no I/O, so that the loop and a test that has no
//! terminal make a layout ready the same way: the loop calls them between
//! its own reads of the terminal, the encoder and the loads.

use std::ops::Range;
use std::time::Instant;

use super::idle::{Again, turn_after};
use super::layouts;
use super::{animate, fit};
use crate::present::output;
use crate::session::settings::{Follow, PagerSettings};
use crate::session::sources::Session;
use crate::session::state::{Backgrounds, NOTHING_TO_FOLLOW, State, Told};
use crate::session::view::View;
use crate::term::WindowSize;
use crate::typeset::caps::Capabilities;
use crate::typeset::diagnostic::Diagnostic;
use crate::typeset::driver::Content;
use crate::typeset::inputs::Inputs;
use crate::typeset::laid::Laid;
use crate::typeset::reading::DEFAULT_ZOOM;
use crate::typeset::reading::engine::Reading;

/// The state a run starts with, for `settings` and `inputs`: animation, the
/// background and reading mode's snap and zoom as they are, `warnings` told
/// at `now`, and following when `reads`, that is when the document has a
/// file to read again. `reading` is the reading mode that `M` turns on, when
/// `inputs` have none. The cell layout of the pager shows every row of a
/// long table, in stretches, as the layout made before it does, so `inputs`
/// get tables to keep what is measured of them.
pub(crate) fn state_for(
    settings: &PagerSettings,
    inputs: &mut Inputs,
    (reading, warnings, reads): (Option<&Reading>, Vec<Diagnostic>, bool),
    now: Instant,
) -> State {
    inputs.tables.get_or_insert_with(Default::default);
    let mut state = State::with(settings);
    animate::begin(&mut state, settings.animation, &inputs.caps);
    let (theme, reported) = (inputs.theme.background, inputs.caps.background);
    state.background = Backgrounds::new(theme, reported, settings.background_offset);
    let reading = inputs.reading.as_ref().or(reading);
    state.snap = reading.is_some_and(|reading| reading.snap);
    state.zoom = reading.map_or(DEFAULT_ZOOM, |reading| reading.zoom);
    state.document_mut().warn(warnings, now);
    if reads {
        state.follow.mode = settings.follow;
    } else if settings.follow != Follow::Off {
        state.told = Some(Told::new(NOTHING_TO_FOLLOW));
    }
    state
}

/// The lines of `range` in `laid` that are taller than a window of `rows`
/// rows, on a terminal with `caps`, drawn at normal size: the text sizing
/// protocol cannot draw part of a line.
pub(crate) fn to_window(laid: &mut Laid, range: Range<usize>, caps: &Capabilities, rows: usize) {
    let Some(lines) = laid.lines_mut().get_mut(range) else {
        return;
    };
    for line in lines {
        if usize::from(output::rows(line, caps)) > rows {
            line.to_normal_size();
        }
    }
}

/// Whether the view comes to lines of `laid` that are only measured: those
/// are laid out before the view is drawn.
pub(crate) fn only_measured(view: &View, laid: &Laid) -> bool {
    let (visible, measured) = (view.visible(), laid.measured());
    let first = measured.partition_point(|lines| lines.end <= visible.start);
    (measured.get(first)).is_some_and(|lines| lines.start < visible.end)
}

/// What a layout does when its view came to lines that are only measured,
/// or, when `idle`, when no key waits and it has work left in the
/// background: the lines are laid out or a piece of the work is done for the
/// view whose top line is `top`, in a window of `rows` rows, and the state
/// takes the lines that came. `now` is the clock, and `ticked` when the
/// pager last took a turn. How the layout is shown again.
pub(crate) fn inner_turn(
    state: &mut State,
    laid: &mut Laid,
    idle: bool,
    (content, inputs): (Content, &Inputs),
    (top, rows): (usize, usize),
    (now, ticked): (&dyn Fn() -> Instant, &mut Instant),
) -> Again {
    let changed = layouts::went_on(laid, idle, (content, inputs), (top, rows), now);
    state.extended((laid.map(), laid.lines()));
    turn_after(changed.is_some(), ticked, now())
}

/// The first half of making a layout of `content` ready: the state takes
/// the edition of it, and the capabilities `caps` are fitted to a window of
/// `size`, with the layout `width` columns wide when it is given, and the
/// columns of the contents bar, which the edition's headings decide, left
/// out. Gives the bar's columns. `window_cell` is the cells the window told
/// before.
pub(crate) fn window_fitted(
    (state, session): (&mut State, &Session),
    content: Content,
    (size, width): (Option<WindowSize>, Option<u16>),
    (caps, window_cell): (&mut Capabilities, &mut Option<(u16, u16)>),
) -> u16 {
    // Whether the bar shows depends on the headings of the document, which
    // the edition has: it is taken before the layout, which is as wide as
    // the window leaves it.
    state.show(content, session);
    let bar = size.map_or(0, |size| state.bar_columns(size.columns));
    fit(caps, size, (width, bar), window_cell);
    bar
}

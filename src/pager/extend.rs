//! How a layout goes on after it was made: near the view, in idle time, and to
//! a place.
//!
//! A layout that measures has lines that stand in the place of others, the
//! stretches of a large code block and the pages of reading mode that were
//! let go, and the lines near the view are laid out as the view comes to
//! them. When the layout is idle, a piece of the work it has left is done,
//! and a line taller than the window is drawn at normal size, as it is when
//! the layout is made. A view that waits for lines that are not laid is
//! served a piece at a time too (a few pages, [`PIECE_PAGES`], or what takes
//! [`PIECE_TIME`]): the loop reads the terminal and draws between two pieces.

use std::ops::Range;
use std::time::Instant;

use super::ready;
use crate::present::output;
use crate::session::pages;
use crate::session::reveal;
use crate::session::view::{Anchor, Need, View};
use crate::typeset::driver::{Colouring, Content};
use crate::typeset::inputs::Inputs;
use crate::typeset::laid::Laid;
use crate::typeset::position::Pos;

/// How many lines above and below the view the stretches of a large block
/// are laid out, when a layout is made or its view has come to lines that
/// are only measured.
pub(super) const NEAR: usize = 256;

/// The lines near a view of `rows` rows whose top line is `top`: the
/// stretches of a large block that hold one of them are laid out.
pub(super) fn near(top: usize, rows: usize) -> Range<usize> {
    top.saturating_sub(NEAR)..top.saturating_add(rows + NEAR)
}

/// How many pages of reading mode a layout lays out in one piece of work, at
/// most, between two reads of the terminal.
const PIECE_PAGES: usize = 4;

/// How long a piece of work goes on once it has laid a page out: a page is
/// laid out at least, and another while this much time has not passed, so
/// that a keypress waits for one piece and not for a whole layout.
const PIECE_TIME: std::time::Duration = std::time::Duration::from_millis(30);

/// The time a layout spends taking the highlighting of a large block on
/// from its top, in the background.
pub(super) const COLOUR_BUDGET: std::time::Duration = std::time::Duration::from_secs(5);

/// The budget of one piece of work: pages are laid out one at a time while
/// it has some of it left, and the first is always laid out. A piece with no
/// clock has no limit: it goes on until what was wanted is there.
struct Piece<'c> {
    clock: Option<(&'c dyn Fn() -> Instant, Instant)>,
    pages: usize,
}

impl<'c> Piece<'c> {
    /// A piece that is spent by [`PIECE_PAGES`] and [`PIECE_TIME`] on `now`.
    fn new(now: &'c dyn Fn() -> Instant) -> Self {
        Piece {
            clock: Some((now, now())),
            pages: 0,
        }
    }

    /// A piece that is never spent.
    fn unlimited() -> Self {
        Piece {
            clock: None,
            pages: 0,
        }
    }

    fn spent(&self) -> bool {
        let Some((now, start)) = self.clock else {
            return false;
        };
        self.pages > 0
            && (self.pages >= PIECE_PAGES || now().saturating_duration_since(start) >= PIECE_TIME)
    }

    /// Lays pages out until `done` says what was wanted is there, the layout
    /// is whole or the piece is spent. Whether `done` was reached.
    fn lay(
        &mut self,
        laid: &mut Laid,
        (content, inputs): (Content, &Inputs),
        done: impl Fn(&Laid) -> bool,
    ) -> bool {
        loop {
            if done(laid) {
                return true;
            }
            if laid.is_whole() || self.spent() {
                return false;
            }
            laid.extend(content, inputs, laid.len() + 1);
            self.pages += 1;
        }
    }
}

/// Goes on with `laid`, the layout of `content` with `inputs`, whose `view`
/// shows its lines, with the clock `now`: when the pager was `idle`, a
/// piece of the work the layout has left is done, and otherwise the view
/// came to lines that are only measured or waits for lines that are not
/// laid: a piece of them is laid out, and the view goes where it waited to
/// go once they are there. The lines that came go to the view as rows. The lines that changed, by
/// stretch, if any did, and the lines the view shows if it moved: a line
/// among them taller than the window is drawn at normal size, as it is when
/// the layout is made.
pub(super) fn went_on(
    laid: &mut Laid,
    idle: bool,
    (content, inputs): (Content, &Inputs),
    view: &mut View,
    now: &dyn Fn() -> Instant,
) -> Vec<Range<usize>> {
    let rows = view.rows();
    let near = near(view.top(), rows);
    let colouring = Colouring {
        budget: COLOUR_BUDGET,
        now,
    };
    let mut changed: Vec<Range<usize>> = match idle {
        true => laid
            .work(content, inputs, near.clone(), colouring)
            .into_iter()
            .collect(),
        false => laid.show(content, inputs, near.clone()),
    };
    for lines in &changed {
        ready::to_window(laid, lines.clone(), &inputs.caps, rows);
    }
    let before = laid.len();
    let waited = view.need().is_some();
    laid.keeps_near(near.clone());
    // A piece at a time, so that a key that comes is read between two, and
    // a frame can tell that the layout goes on.
    match view.need().cloned() {
        Some(need) => reach(laid, (content, inputs), &need, rows, Some(now)),
        None if idle && !laid.is_whole() => {
            Piece::new(now).lay(laid, (content, inputs), |_| false);
        }
        None => {}
    }
    // The lines that came are of their heights before the view takes them.
    ready::to_window(laid, before..laid.len(), &inputs.caps, rows);
    let caps = &inputs.caps;
    let heights = (laid.lines()[before..].iter()).map(|line| usize::from(output::rows(line, caps)));
    let need = view.need().cloned();
    view.stop_at(pages::last_stop(content, inputs, laid.map(), rows));
    view.grown(heights, laid.is_whole());
    // The place the view waited for, which the lines may hold now, with a
    // window of lines past it: a piece of work may have laid out less.
    if let Some((need, place)) = need.as_ref().and_then(|need| Some((need, need.place()?))) {
        // A page laid out far from the view is let go at once: the place in
        // it is its real line only once the pages near it are laid out.
        if let Some(line) = line_at(laid, place) {
            let shown = laid.show(content, inputs, self::near(line, rows));
            for lines in &shown {
                ready::to_window(laid, lines.clone(), &inputs.caps, rows);
            }
            changed.extend(shown);
        }
        arrived(laid, view, (need, place), rows);
    }
    if waited && view.need().is_none() {
        changed.push(view.visible());
    }
    changed
}

/// What the status line says while the view waits for the layout: how far
/// through the document it is, when that is known: the share of the source
/// the first place not laid out is at, and where the blocks have no places,
/// the share of the blocks or of the files before it.
pub(crate) fn laying_out(laid: &Laid, content: Content) -> String {
    let frontier = laid.progress().and_then(|progress| progress.frontier());
    let share = frontier.and_then(|pos| {
        if let Some(percent) = content.share_at(pos) {
            return Some(usize::from(percent));
        }
        let (at, of) = match content {
            Content::Document(document) => (pos.top_block()?, document.blocks.len()),
            Content::Files(files) => (pos.file, files.len()),
        };
        (at * 100).checked_div(of)
    });
    match share {
        Some(percent) => format!("[laying out: {percent}%]"),
        None => "[laying out…]".to_owned(),
    }
}

/// Brings the view to the place or range it waited for, as the jump that set
/// it would have, when the lines show it with a window of lines past it, or
/// the layout is whole.
fn arrived(laid: &Laid, view: &mut View, (need, place): (&Need, (&Pos, isize)), rows: usize) {
    let Some(line) = line_at(laid, place) else {
        return;
    };
    if !laid.is_whole() && laid.len() < line.saturating_add(rows + NEAR) {
        return;
    }
    match need {
        Need::Reveal(range, show) => {
            match laid.map().drawn_rows(laid.lines(), range) {
                Ok((_, lines)) => reveal::bring(view, *show, lines, laid.len()),
                Err(_) => view.go_to(line),
            }
            view.settled();
        }
        _ => view.go_to(line),
    }
}

/// The line `lines` below that of `pos`, or above it when negative, when a
/// line shows the place.
fn line_at(laid: &Laid, (pos, lines): (&Pos, isize)) -> Option<usize> {
    let line = laid.map().line_of(pos)?;
    Some(line.saturating_add_signed(lines))
}

/// Lays `laid`, which was just made or kept, out as far as the first frame
/// of a view needs, in a window of `rows` rows: the view's top line `top`
/// and a window of lines past it, or, for a layout that is new and replaces
/// one whose view was at `anchor`, as far as that place or the end of the
/// document, as the relayout then restores the view there. A layout that is
/// whole is left as it is. The pages that hold the lines near the view are
/// laid out once, not let go and laid again. Gives the line the view's top
/// is at, which the lines near the view are those around.
pub(super) fn first_frame(
    laid: &mut Laid,
    (content, inputs): (Content, &Inputs),
    (top, rows): (usize, usize),
    anchor: Option<&Anchor>,
) -> usize {
    if laid.is_whole() {
        return top;
    }
    let top = match anchor {
        None => top,
        Some(Anchor::Start) => 0,
        Some(Anchor::End) => {
            reach(laid, (content, inputs), &Need::End, rows, None);
            laid.len().saturating_sub(rows)
        }
        Some(Anchor::At { pos, lines }) => {
            let place = (pos, *lines);
            reach_place(laid, (content, inputs), place, rows, Piece::unlimited());
            line_at(laid, place).unwrap_or(top)
        }
    };
    laid.keeps_near(near(top, rows));
    laid.extend(content, inputs, top.saturating_add(rows + NEAR));
    top
}

/// Lays `laid` out as far as `need` asks, a window of lines past it when it
/// is a line or a place: the whole of what is left for the end; a page at a
/// time until a line shows the place, or the layout is whole. With a `clock`
/// it lays out one piece of that, which is what the budget allows,
/// and the need stays until a piece reaches it; without, all at once.
pub(super) fn reach(
    laid: &mut Laid,
    (content, inputs): (Content, &Inputs),
    need: &Need,
    rows: usize,
    clock: Option<&dyn Fn() -> Instant>,
) {
    let at = (content, inputs);
    let mut piece = clock.map_or_else(Piece::unlimited, Piece::new);
    match need {
        // Without a limit the end is one call, not a page at a time.
        Need::End | Need::KeptEnd if clock.is_none() => {
            laid.extend(content, inputs, usize::MAX);
        }
        Need::End | Need::KeptEnd => {
            piece.lay(laid, at, |_| false);
        }
        Need::Line(line) => {
            let until = line.saturating_add(rows + NEAR);
            piece.lay(laid, at, |laid| laid.len() >= until);
        }
        Need::Place { pos, lines } => reach_place(laid, at, (pos, *lines), rows, piece),
        // A range is reached when its start is.
        Need::Reveal(range, _) => reach_place(laid, at, (&range.start, 0), rows, piece),
    }
}

/// Lays `laid` out until a line shows the place of `place`, and a window of
/// lines past the top it wants with the pages that hold the lines near that
/// kept, as far as `piece` allows.
fn reach_place(
    laid: &mut Laid,
    at: (Content, &Inputs),
    place: (&Pos, isize),
    rows: usize,
    mut piece: Piece,
) {
    let pos = place.0;
    // No line shows `pos` or a place after it while the layout's first place
    // not laid out is before `pos`: `line_of` is not asked, which builds the
    // map's tables again after each page.
    let passed = |laid: &Laid| !laid.map().past_laid(pos);
    if !piece.lay(laid, at, |laid| {
        passed(laid) && laid.map().line_of(pos).is_some()
    }) {
        return;
    }
    let Some(line) = line_at(laid, place) else {
        return;
    };
    laid.keeps_near(near(line, rows));
    let until = line.saturating_add(rows + NEAR);
    piece.lay(laid, at, |laid| laid.len() >= until);
}

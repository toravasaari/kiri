//! Making a layout ready to show, and what the effects that end it do before
//! the next one.
//!
//! What is done to the state, the lines and the view between the document
//! being laid out and its first frame is here too.
//!
//! The functions here do no I/O, so that the loop and a test that has no
//! terminal make a layout ready the same way: the loop calls them between
//! its own reads of the terminal, the encoder and the loads.

use std::ops::Range;
use std::path::Path;
use std::time::Instant;

use super::idle::{Again, turn_after};
use super::layouts::{self, Layouts, RoundEnd, Views};
use super::{animate, extend, fit};
use crate::present::output;
use crate::session::animation;
use crate::session::deck::Sheet;
use crate::session::edition::Held;
use crate::session::eviction::{Copies, Note};
use crate::session::far_pages;
use crate::session::files::Files;
use crate::session::follow::Left;
use crate::session::frame::{Chrome, Layout, Shown, Status};
use crate::session::history::Ahead;
use crate::session::look::Look;
use crate::session::pages;
use crate::session::settings::{Follow, PagerSettings};
use crate::session::sources::{Session, Source, SourceId, ViewId};
use crate::session::state::{Backgrounds, NOTHING_TO_FOLLOW, State, Told};
use crate::session::step::{Effect, Reply};
use crate::session::view::View;
use crate::term::WindowSize;
use crate::typeset::caps::{Capabilities, Playback};
use crate::typeset::color::Rgb;
use crate::typeset::diagnostic::Diagnostic;
use crate::typeset::driver::Content;
use crate::typeset::images::ImageKey;
use crate::typeset::inputs::Inputs;
use crate::typeset::laid::Laid;
use crate::typeset::layers::Reach;
use crate::typeset::layout::layers::Marks;
use crate::typeset::model::Document;
use crate::typeset::reading::engine::Reading;
use crate::typeset::reading::page::Wide;

/// The state a run starts with, for `settings` and `inputs`: animation, the
/// background, reading mode's snap and the zoom as they are, `warnings` told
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
    state.zoom = inputs.zoom;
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
/// protocol cannot draw part of a line. A range that runs past the last
/// line is cut there.
pub(crate) fn to_window(laid: &mut Laid, range: Range<usize>, caps: &Capabilities, rows: usize) {
    let lines = laid.lines_mut();
    let end = range.end.min(lines.len());
    let Some(lines) = lines.get_mut(range.start..end) else {
        return;
    };
    for line in lines {
        if usize::from(output::rows(line, caps)) > rows {
            line.to_normal_size();
        }
    }
}

/// Whether the view comes to lines of `laid` that are only measured: those
/// are laid out before the view is drawn. A view that waits for lines that
/// are not laid yet is drawn as it is, with a note that the layout goes on.
pub(crate) fn needs_laying(view: &View, laid: &Laid) -> bool {
    let (visible, measured) = (view.visible(), laid.measured());
    let first = measured.partition_point(|lines| lines.end <= visible.start);
    (measured.get(first)).is_some_and(|lines| lines.start < visible.end)
}

/// What a layout does when its view came to lines that are only measured or
/// waits for lines that are not laid, or, when `idle`, when no key waits and
/// it has work left in the background: the lines are laid out or a piece of
/// the work is done for `view`, which takes the rows of the lines that came,
/// and the state takes the lines too. `now` is the clock, and `ticked` when
/// the pager last took a turn. How the layout is shown again.
pub(crate) fn inner_turn(
    state: &mut State,
    (laid, view): (&mut Laid, &mut View),
    idle: bool,
    (content, inputs): (Content, &Inputs),
    (now, ticked): (&dyn Fn() -> Instant, &mut Instant),
) -> Again {
    let before = laid.len();
    let was_whole = laid.is_whole();
    let waited = view.need().cloned();
    let changed = extend::went_on(laid, idle, (content, inputs), view, now);
    // The state has the lines that came and those that changed; a turn that
    // did neither has nothing for it.
    if laid.len() != before || !changed.is_empty() {
        state.extended((laid.map(), laid.lines()));
    }
    if let Some(need) = waited
        && view.need().is_none()
    {
        let came = (need.place()).is_none_or(|(pos, _)| laid.map().line_of(pos).is_some());
        state.landed(view, &need, came);
    }
    // The animations among the lines that came, and those of a page laid out
    // again, are known as those laid before are: `animate::plan` scans the
    // lines there are at a round's start, and this scans the ones laid
    // since, each turn. A page laid and let go in the same turn was never in
    // view, and is scanned when it is laid again, near the view.
    if inputs.caps.playback != Playback::None {
        let came = (laid.len() > before).then_some(before..laid.len());
        for lines in came.iter().chain(&changed) {
            let clips = animation::clips(&laid.lines()[lines.clone()], &inputs.images);
            state.document_mut().animation.know_more(clips);
        }
    }
    // A page laid out again has its bands as the session has them.
    if !changed.is_empty() {
        bands_applied(state, laid);
    }
    // A view that waits for the layout is drawn after each piece of it, to
    // show that the layout goes on. A layout that became whole is drawn too:
    // the status line counts by its rows from then on, not by the bytes of
    // the source.
    let whole_now = !was_whole && laid.is_whole();
    turn_after(
        !changed.is_empty() || view.need().is_some() || whole_now,
        ticked,
        now(),
    )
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

/// The layout of the document of `sheet`, whose images' keys carry the
/// numbers from `first`, for a window of `rows` rows with the view at
/// `place`: the layouts are made ready, the long tables get what they were
/// measured to ask for, and the layout is the one kept when it is still good
/// and a new one otherwise. Gives what the document shows, and the layout.
pub(crate) fn laid_in<'v>(
    (layouts, views): (&mut Layouts, &'v mut Views<'_>),
    state: &State,
    (sheet, first): (Sheet, usize),
    inputs: &mut Inputs,
    (rows, place): (usize, &Option<View>),
) -> (Content<'v>, Laid) {
    layouts.ready(state.deck.sheets(), views, inputs);
    let content = views.lend_tables(sheet, inputs);
    let anchor = state.document().next.place();
    // The pages of a PDF near the view are its rows; a layout that goes on
    // keeps the choice it was made with.
    inputs.near_pages = layouts.near_kept(sheet, &inputs.caps).unwrap_or_else(|| {
        let need = state.document().next.need.as_ref().map(Held::value);
        far_pages::near_of(content, (anchor, need), (inputs, first), rows)
    });
    let laid = layouts.laid(sheet, content, first, inputs, (rows, place, anchor));
    (content, laid)
}

/// Reading mode's bands of `laid` scrolled and selected as `state` has them.
pub(crate) fn bands_applied(state: &State, laid: &mut Laid) {
    let (lines, map) = laid.parts_mut();
    state.document().apply_bands(lines, map);
}

/// The state takes the edition of the new `laid` of `content`, and the
/// bands of reading mode are scrolled and selected as they were.
pub(crate) fn banded((state, session): (&mut State, &Session), content: Content, laid: &mut Laid) {
    state.show(content, session);
    bands_applied(state, laid);
}

/// Whether the terminal of `inputs` can tint the lines of a change.
fn tintable(inputs: &Inputs) -> bool {
    Rgb::new(&inputs.theme, &inputs.caps).is_some_and(|rgb| rgb.tinted(None, 0.0).is_some())
        && inputs.caps.styling
        && inputs.caps.truecolor()
}

/// What a frame of a layout borrows, besides its lines and its view: the
/// look of a search's marks, the colours a fade mixes, the chrome's looks,
/// the status line's names and what the lines show.
pub(crate) struct Ready<'a> {
    marks: Marks,
    rgb: Option<Rgb>,
    /// How far a tint reaches.
    reach: Reach,
    shown: Shown<'a>,
    /// What a lone document is called.
    name: &'a str,
    /// The files shown, each named after itself.
    sources: Vec<&'a Source>,
    /// The names of the views on the deck.
    path: Vec<&'a str>,
    /// The look of the status line, the contents bar and the panels.
    chrome: Chrome,
}

/// The second half of making the layout `laid` of `content`, which the
/// session's `view` shows, ready: its lines are of their heights in a window
/// of `rows` rows, and the view is the one at `place`, kept in its place,
/// or a new one, at `now`. The topmost band on the screen is selected before
/// the first frame, which then shows it so. Gives the view.
pub(crate) fn viewed(
    (state, session): (&mut State, &Session),
    (view, content): (ViewId, Content),
    laid: &mut Laid,
    inputs: &Inputs,
    (rows, place, now): (usize, Option<View>, Instant),
) -> View {
    let caps = &inputs.caps;
    let heights = (laid.lines().iter())
        .map(|line| usize::from(output::rows(line, caps)))
        .collect();
    let sized = (heights, (laid.lines(), laid.map()), (rows, laid.is_whole()));
    let (_, sources) = layouts::named(session, view, content);
    let files = Files::new(&sources, laid.map(), laid.len());
    let held = (
        state.covers(&files),
        pages::last_stop(content, inputs, laid.map(), rows),
    );
    let shown = state.view_for(place, sized, (tintable(inputs), now), held);
    let document = state.document_mut();
    let moved = std::mem::take(&mut document.bands_moved);
    if document.refresh_bands(laid.map(), shown.uncovered()) || moved {
        bands_applied(state, laid);
    }
    shown
}

impl<'a> Ready<'a> {
    /// What a frame of the layout of `content`, which `view` shows, borrows:
    /// made again whenever it is wanted, as it changes only with a new
    /// layout.
    pub(crate) fn new(
        (state, session): (&State, &'a Session),
        (view, content): (ViewId, Content<'a>),
        inputs: &Inputs,
    ) -> Self {
        let caps = &inputs.caps;
        let (name, sources) = layouts::named(session, view, content);
        let links = caps.hyperlinks || inputs.reading.is_some();
        Ready {
            marks: Marks::new(&inputs.theme, caps),
            rgb: Rgb::new(&inputs.theme, caps),
            reach: Reach {
                columns: usize::from(caps.width),
                behind_images: caps.shows_cells_behind_images(),
            },
            shown: Shown::new(content, links).with_pages(inputs),
            name,
            sources,
            path: layouts::path(session, state),
            chrome: Chrome::new(inputs),
        }
    }

    /// The status line of `laid`, in the reading mode of `inputs`, with `loading` in place of the
    /// name while images load, in a window of `columns` that has a row for it
    /// when `bar`, with a contents bar of `contents` columns.
    pub(crate) fn status<'s>(
        &'s self,
        loading: Option<String>,
        laid: &'s Laid,
        inputs: &Inputs,
        window: (u16, bool, u16),
    ) -> Status<'s> {
        let files = Files::new(&self.sources, laid.map(), laid.len());
        Status::new(
            self.name,
            loading,
            (files, self.path.clone()),
            &self.chrome,
            inputs.reading.is_some(),
            window,
        )
    }

    /// The layout a frame is made of: `laid`, `view` and `status`, the
    /// help's `panel` when the deck lists it.
    pub(crate) fn layout<'s>(
        &'s self,
        laid: &'s Laid,
        status: &'s Status<'s>,
        view: &'s mut View,
    ) -> Layout<'s> {
        let looks = (&self.marks, self.rgb.as_ref(), self.reach);
        Layout::new((laid.lines(), laid.map()), self.shown, looks, status, view)
    }
}

/// The layout of the round that ended, `laid` for `caps`, is kept or let go
/// as `end` says, and the view of it, `shown`, is kept to come back to. The
/// view notes its pictures first, from the lines it had, with those of its
/// plan that `may_go`, as far as a `budget` of bytes for the pictures and
/// reading mode's copies `copies` needs: the next round starts with no
/// lines. A view none of whose pictures may go, as one of text, notes
/// nothing and walks no line.
pub(crate) fn ended(
    (layouts, views): (&mut Layouts, &mut Views),
    (sheet, (may_go, budget, copies)): (Sheet, (Vec<ImageKey>, u64, Copies)),
    (caps, laid, shown): (Capabilities, Laid, View),
    (end, inputs): (RoundEnd, &Inputs),
) {
    let note = match may_go.is_empty() {
        true => Note::default(),
        false => {
            let weigh = (&inputs.images, &copies, budget);
            Note::of(laid.lines(), shown.visible(), may_go, weigh)
        }
    };
    views.noted(sheet, note);
    layouts.end_round(sheet, (caps, laid), end, inputs);
    views.left_at(sheet, shown);
}

/// Runs `change` on the reading mode in use and on the one set aside.
fn in_both(pair: [&mut Option<Reading>; 2], change: impl FnMut(&mut Reading)) {
    pair.into_iter().flatten().for_each(change);
}

/// Carries out `effect` when it changes the reading mode or the background,
/// which every layout is laid out by, on `inputs` and on `other`, the
/// reading mode that `M` turns to. Whether it did.
pub(crate) fn set_mode(effect: &Effect, inputs: &mut Inputs, other: &mut Option<Reading>) -> bool {
    match effect {
        // Laid out again with wide blocks the other way, in reading mode as
        // it is and as `M` would turn it on.
        Effect::FlipWide => in_both([&mut inputs.reading, other], |reading| {
            reading.wide = match reading.wide {
                Wide::Wrap => Wide::Scroll,
                Wide::Scroll => Wide::Wrap,
            };
        }),
        // Laid out again with headings on rows or off, in both modes.
        Effect::SetSnap(snap) => in_both([&mut inputs.reading, other], |r| r.snap = *snap),
        Effect::SetZoom(zoom) => inputs.zoom = *zoom,
        Effect::SetLinkMarks(marks) => inputs.link_marks = *marks,
        Effect::SwapReading => std::mem::swap(&mut inputs.reading, other),
        Effect::SetBackground(background) => inputs.theme.background = *background,
        _ => return false,
    }
    true
}

/// What reading the document again came to when it was read, as the step
/// takes it: the `warnings` about the `new` document, how it differs from
/// `old`, the content that was shown, when that is a document, and its
/// hashes, made once. `state` has the hashes of the old one.
pub(crate) fn reply_for(
    state: &State,
    old: Content,
    new: &Document,
    warnings: Vec<Diagnostic>,
) -> Reply {
    let hashes = vec![new.hashes()];
    let changes = match old {
        Content::Document(old) => Some(state.document().compared(old, new, &hashes[0])),
        Content::Files(_) => None,
    };
    Reply::read(warnings, changes, hashes)
}

/// The sheet of the document on top of the deck of `state`, and its view.
pub(crate) fn top(state: &State, session: &Session) -> (Sheet, ViewId) {
    let sheet = state.deck.document_sheet();
    match sheet {
        Sheet::View(view) => (sheet, view),
        Sheet::Base => (sheet, session.base().id()),
        Sheet::Panel(_) => unreachable!("the sheet of a document is never a panel"),
    }
}

/// The reread of the layout that closed came to `document`, if it read one,
/// and the file looked as `look` says, if it was tried at all: the source
/// takes the next version, or only the look. With `widths`, the long tables
/// of the document, read again or not, are fitted to all their rows, as `r`
/// asks. Whether the document only grew at its end and its layout can go on,
/// which it does not after `r`.
pub(crate) fn read_again(
    (views, session): (&mut Views, &mut Session),
    sheet: Sheet,
    document: Option<Document>,
    (reread, widths): (Option<(SourceId, Option<Look>)>, bool),
    inputs: &Inputs,
) -> bool {
    let mut grown = false;
    if let Some((source, look)) = reread {
        match document {
            Some(document) => {
                grown = views.read(sheet, document) && !widths;
                session.reload(source, look);
            }
            None => session.looked(source, look),
        }
    }
    if widths {
        views.fit(sheet, inputs);
    }
    grown
}

/// The files of the views that going back closes, with where each was
/// left, for going forward, the one that leaves first first. Taken before
/// the views are closed; a view with no path has nothing to open again.
pub(crate) fn ahead_of(session: &Session, left: Vec<Left>) -> Vec<Ahead> {
    let path = |view| {
        let sources = session.sources_of(view);
        sources.first()?.path().map(Path::to_path_buf)
    };
    (left.into_iter())
        .filter_map(|Left { view, place }| {
            Some(Ahead {
                path: path(view)?,
                place,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typeset::driver;
    use crate::typeset::parse::parse;

    /// The rows each line of `laid` takes on a terminal with `caps`.
    fn heights(laid: &Laid, caps: &Capabilities) -> Vec<u8> {
        laid.lines()
            .iter()
            .map(|line| output::rows(line, caps))
            .collect()
    }

    #[test]
    fn lines_in_the_range_taller_than_the_window_are_drawn_at_normal_size_and_others_stay() {
        let caps = Capabilities {
            cell_pixels: Some((10, 20)),
            ..Capabilities::kitty(60)
        };
        let document = parse("# One\n\n# Two\n\n# Three\n");
        let mut laid = driver::laid(Content::Document(&document), &Inputs::new(caps.clone()));
        let before = heights(&laid, &caps);
        let tall: Vec<usize> = (0..before.len()).filter(|at| before[*at] > 1).collect();
        assert!(tall.len() >= 3, "three large headings: {before:?}");
        let middle = tall[1];
        // Only the second heading is in the range, in a window of one row.
        to_window(&mut laid, middle..middle + 1, &caps, 1);
        let after = heights(&laid, &caps);
        assert_eq!(after[middle], 1, "{after:?}");
        for at in tall.iter().filter(|at| **at != middle) {
            assert_eq!(after[*at], before[*at], "line {at} is outside the range");
        }
        // A window that holds the line leaves it as it is.
        let mut laid = driver::laid(Content::Document(&document), &Inputs::new(caps.clone()));
        to_window(&mut laid, 0..before.len(), &caps, 4);
        assert_eq!(heights(&laid, &caps), before);
        // A range past the end changes nothing and does not panic.
        to_window(&mut laid, before.len()..before.len() + 5, &caps, 1);
        assert_eq!(heights(&laid, &caps), before);
    }

    #[test]
    fn a_range_that_runs_past_the_end_changes_the_lines_inside_it() {
        let caps = Capabilities {
            cell_pixels: Some((10, 20)),
            ..Capabilities::kitty(60)
        };
        let document = parse("# One\n\n# Two\n\n# Three\n");
        let mut laid = driver::laid(Content::Document(&document), &Inputs::new(caps.clone()));
        let before = heights(&laid, &caps);
        let tall: Vec<usize> = (0..before.len()).filter(|at| before[*at] > 1).collect();
        let (first, last) = (tall[0], *tall.last().unwrap());
        assert!(first < last, "two large headings: {before:?}");
        // From the last heading to well past the end, in a window of one row.
        to_window(&mut laid, last..before.len() + 50, &caps, 1);
        let after = heights(&laid, &caps);
        assert_eq!(
            after[last], 1,
            "the last heading is in the range: {after:?}"
        );
        assert_eq!(after[first], before[first], "the first is not: {after:?}");
    }
}

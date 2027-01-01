//! The pager's step: one message in, the effects it asks for out.
//!
//! The loop in `src/pager/` waits for something to come in, such as keys,
//! the answer of a poll or the result of a reload, steps the [`Pager`] with
//! it as a [`Msg`], and carries out the [`Effect`]s the step returns, in
//! order. The step does no I/O and reads no clock: the time comes in with
//! the message, and what an effect finds out comes back as the next
//! message. So a test can drive it without a terminal.
//!
//! The entry point is `step(&mut Pager, Msg) -> Vec<Effect>`. A [`Msg`] is
//! what comes in: keys read, what the looks at the watches found, and a
//! reload's result. An [`Effect`] is what goes out: draw, poll, reload,
//! quit, lay out again, open a view or go back to one.
//! [`Effect::PollWatches`] is the point in a turn, after the keys, where the
//! loop delivers what the session's watches found; the model says when, and
//! the loop's `Watcher` says which and how often. A configuration file or a
//! theme file that changed asks for [`Effect::CheckSettings`]: the loop
//! resolves the settings again, which comes back as [`Msg::Settings`].

use std::ffi::OsString;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::present::adapter::{Facts, Identity};
use crate::present::encoder::Command;
use crate::present::keys::Key;
use crate::session::animation;
use crate::session::far_pages;
use crate::session::follow::Turn;
use crate::session::frame::{Frame, Layout};
use crate::session::look::Change;
use crate::session::polls::Polled;
use crate::session::replaced::Replaced;
use crate::session::search::Search;
use crate::session::settings::Checked;
use crate::session::settings_change;
use crate::session::sources::{Looked, Watched};
use crate::session::state::{FRAME, Focus, LOAD, MIN_GAP, NUDGE, POLL, State, Told};
use crate::typeset::caps::Carrier;
use crate::typeset::color::Color;
use crate::typeset::compare::Comparison;
use crate::typeset::diagnostic::{Code, Diagnostic};
use crate::typeset::images::ImageKey;
use crate::typeset::images::page_links::LinkMarks;
use crate::typeset::model::Hashes;

/// What the pager knows of the run that does not change while it shows a
/// document.
#[derive(Debug, Clone)]
pub(crate) struct Run {
    /// Whether there is a source to read the document again from, for `r`
    /// and for following.
    pub(crate) can_reload: bool,
    /// What the terminal's adapter does, of which the step reads whether
    /// the terminal may lose the images it drew when it draws its window
    /// again, as xterm does sixels (`redraws_on_focus`), and whether it
    /// lets go of those it stores on a resize, as zellij does
    /// (`loses_on_resize`).
    pub(crate) adapter: Facts,
    /// What sits between kiri and the terminal, of which the step reads
    /// whether it drops images while kiri's pane is not shown and whether
    /// the window's cells may be its guess, as tmux does both.
    pub(crate) carrier: Carrier,
    /// When the pager started, from when the bands below the images that
    /// load move.
    pub(crate) started: Instant,
    /// Whether the pictures are fine enough for reading mode, which needs
    /// them.
    pub(crate) fine_images: bool,
    /// Whether the run shows a PDF, which `A` marks the links of.
    pub(crate) pdf: bool,
    /// How the links of a PDF are marked now, which `A` changes.
    pub(crate) link_marks: LinkMarks,
}

impl Run {
    /// Whether the pane's place is asked again when it may have moved: the
    /// carrier knows it, and the adapter is the one that draws pictures by
    /// position on its own and redraws the screen when the focus comes back,
    /// as sixel's does. kitty's pictures follow their cells, wherever the
    /// pane is.
    pub(crate) fn wants_place(&self) -> bool {
        self.carrier.place.is_some() && self.adapter.redraws_on_focus
    }
}

/// A pager showing one layout of the document: the state that stays from
/// one layout to the next, and the layout.
pub(crate) struct Pager<'a, 'b> {
    pub(crate) state: &'a mut State,
    pub(crate) layout: &'a mut Layout<'b>,
    pub(crate) run: Run,
    /// The cells, width and height in pixels, that this layout was made
    /// for.
    pub(crate) cells: Option<(u16, u16)>,
    /// The time of the turn: when the layout was shown, or when the last
    /// read of keys ended. A reread does not move it.
    now: Instant,
    /// The frame last drawn.
    shown: Option<Rc<Frame>>,
    /// When it was drawn: the bands move on a [`FRAME`] later.
    drawn: Option<Instant>,
    /// What the keys of the last read asked, until the turn is over.
    pending: Pending,
}

impl<'a, 'b> Pager<'a, 'b> {
    /// A pager that shows `layout` in `state`, for cells of `cells`
    /// pixels, as the run `run` is, at `now`.
    pub(crate) fn new(
        state: &'a mut State,
        layout: &'a mut Layout<'b>,
        run: Run,
        cells: Option<(u16, u16)>,
        now: Instant,
    ) -> Self {
        Self {
            state,
            layout,
            run,
            cells,
            now,
            shown: None,
            drawn: None,
            pending: Pending::default(),
        }
    }
}

/// What the keys of a read leave for the rest of its turn.
#[derive(Debug, Default)]
struct Pending {
    /// Whether the frame is drawn again even if it has not changed.
    again: bool,
    /// Whether a key scrolled a band or selected another.
    bands: bool,
}

/// What comes in.
pub(crate) enum Msg {
    /// A layout was just made, and is to be shown at `now`.
    Shown(Instant),
    /// The bytes of the keys that a read gave, none when the wait ran out,
    /// at `now`.
    Input(Vec<u8>, Instant),
    /// What the looks at the watches that were due found, none when nothing
    /// was due, which [`Effect::PollWatches`] asked for.
    Changed(Vec<Looked>),
    /// Whether loads came, and which pictures had their frames built, with
    /// whether they could be, which [`Effect::PollLoads`] asked for; and
    /// the pictures whose frames come a piece at a time, with how many
    /// frames there are for all their places now; and whether a still
    /// prepared off the loop came while a placement in view waits for its
    /// still.
    Loads {
        came: bool,
        built: Vec<(ImageKey, bool)>,
        there: Vec<(ImageKey, usize)>,
        stills: bool,
    },
    /// Whether the window changed size, which [`Effect::PollWindow`] asked
    /// for, and whether the frame has bands, which move with each draw.
    Window {
        resized: Option<Resized>,
        bands: bool,
    },
    /// tmux told that the pane may have moved or lost its pictures, as a
    /// hook of kiri's runs `kill -USR1`: [`Effect::PollWindow`] found it
    /// with the window's size unchanged. Handled as Ctrl+L is.
    Moved,
    /// The terminal is back from the lend that [`Effect::Lend`] asked for,
    /// with what came of the work, at `now`.
    Returned(Done, Instant),
    /// What reading the document again came to, which [`Effect::Reload`]
    /// asked for, at `now`.
    Reloaded(Reply, Instant),
    /// The answer of a reread that the files gave later came, and the
    /// layout that is on takes it in: the reread goes on as one that is
    /// asked for does.
    Answered,
    /// These files of the stream show other documents from the next layout on:
    /// the loop puts them in once this layout has ended.
    Replaced(Vec<Replaced>),
    /// What resolving the settings again found, which
    /// [`Effect::CheckSettings`] asked for.
    Settings(Checked),
}

/// The window is of another size.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Resized {
    /// Whether the window has a size at all.
    pub(crate) known: bool,
    /// Whether it tells the pixels of its cells.
    pub(crate) tells_cells: bool,
}

/// What reading the document again came to.
pub(crate) enum Reply {
    /// The document could not be read again: why, as the status line says
    /// it.
    Failed(String),
    /// It was read, with these warnings about it, and how it differs from
    /// the one before when that is known. The loop keeps the document.
    Read {
        warnings: Vec<Diagnostic>,
        changes: Option<Comparison>,
        /// The hashes of the blocks of the document, made once.
        hashes: Vec<Hashes>,
    },
}

impl Reply {
    /// The document was read, with `warnings`, `changes` from the one before
    /// when that is known, and its `hashes`.
    pub(crate) fn read(
        warnings: Vec<Diagnostic>,
        changes: Option<Comparison>,
        hashes: Vec<Hashes>,
    ) -> Self {
        Self::Read {
            warnings,
            changes,
            hashes,
        }
    }
}

/// What the terminal is given away for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Work {
    /// Stop kiri, as Ctrl+Z stops a program.
    Stop,
    /// Run the reader's editor.
    Edit(Edit),
}

/// What the editor is to open, and which editor.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Edit {
    /// The command as the reader's environment has it, with its arguments.
    pub editor: OsString,
    /// The file to open.
    pub file: PathBuf,
    /// The line to open it at, from 1.
    pub line: usize,
}

/// What came of a [`Work`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Done {
    /// Whether kiri was stopped: not when no shell could continue it.
    Stopped(bool),
    /// The status the editor ended with, 127 when it did not start.
    Edited(i32),
}

/// What goes out. The loop carries the effects out in order. The last one
/// either asks for the next message, or ends the layout, which the loop
/// then makes again: the ones that end it are those [`Effect::ends`] tells.
pub(crate) enum Effect {
    /// Wait for keys, at most as long as [`Pager::wait`] says. The keys
    /// come back as [`Msg::Input`].
    Read,
    /// Look at what the session watches, those watches that are due, which
    /// comes back as [`Msg::Changed`].
    PollWatches,
    /// Resolve the settings again, as the configuration file changed, and
    /// compare them with those in effect, which comes back as
    /// [`Msg::Settings`].
    CheckSettings,
    /// Take what loads have come, which comes back as [`Msg::Loads`].
    PollLoads,
    /// Look at the window's size, which comes back as [`Msg::Window`].
    PollWindow,
    /// Draw the frame, at this time since the start unless that is not
    /// asked, and flush. Images it sends through tmux start the rest, after
    /// which the terminal is asked about them.
    Draw(Rc<Frame>, Option<Duration>),
    /// The reader has stopped since images were sent through tmux: ask the
    /// terminal whether it holds them, and flush.
    CheckSent,
    /// The reader has stopped after a move: ask the terminal whether it still
    /// holds the images of the frame last drawn, as well as those of
    /// [`Effect::CheckSent`], and flush.
    CheckView(Rc<Frame>),
    /// kitty answered the check of this image, which it holds or not. An
    /// image it holds starts its tries anew.
    Answered(Identity, bool),
    /// Every query for the cursor's position is answered: tmux has taken in
    /// the cells of the frames before, so the images they replaced can go.
    CellsTaken,
    /// The terminal dropped this image, whose placeholders are on the
    /// screen: send it again.
    Resend(Identity),
    /// Move the cursor where it is, in a write of its own when it is due,
    /// after images sent again or after a layout where placements draw
    /// late: kitty shows them only after more output, 20 ms later or more.
    Nudge,
    /// The terminal lost the images it was sent, as when the reader asked
    /// for them again, as `less` repaints.
    Lose,
    /// The pane is back: the terminal lost what was sent while it was away,
    /// if anything, and the frame is then drawn again.
    LoseAway,
    /// Put this on the clipboard.
    Copy(String),
    /// Tell the terminal to start, stop or replay these animations.
    Animate(Vec<Command>),
    /// Stop the loads, take the images off the screen, and quit.
    Quit,
    /// The terminal answered that its cells are of this size: use it.
    SetCells((u16, u16)),
    /// Ask the terminal for the size of its cells, as the window changed.
    AskCells,
    /// Ask tmux for the place of kiri's pane again, as it may have moved:
    /// the window changed, the focus came back, or the reader pressed
    /// Ctrl+L. A place that tmux does not tell stays as it was.
    AskPlace,
    /// Sets how the links of a PDF are marked, from the run on.
    SetLinkMarks(LinkMarks),
    /// Turn reading mode on or off.
    SwapReading,
    /// Switch wide blocks between wrapping and scrolling, in reading mode
    /// as it is and as `M` would turn it on.
    FlipWide,
    /// Start headings on whole rows, or stop, in reading mode as it is
    /// and as `M` would turn it on.
    SetSnap(bool),
    /// Set how large reading mode shows text and pictures, in whole percent,
    /// in reading mode as it is and as `M` would turn it on, and the pages of
    /// a PDF.
    SetZoom(u16),
    /// Set the page's background colour, or none for the terminal's own.
    SetBackground(Option<Color>),
    /// Read the document again, or, when `answer`, take in what a reread
    /// that waited was answered; what it came to is [`Msg::Reloaded`]. Only
    /// [`Msg::Answered`] takes the answer in: a reread asked for once it came
    /// drops it, as the file may have changed since, and asks the files again.
    Reload { answer: bool },
    /// Fit the columns of the long tables of the document, once it is read,
    /// to all their rows: the next layout's widths come from them.
    Widths,
    /// Make the layout again, with `lines`.
    Relayout { lines: Lines },
    /// Open a Markdown file as a view over the top one, or go back to a
    /// view below, between layouts.
    Turn(Turn),
    /// Give the terminal away for this work, between layouts, and take it
    /// back; what came of it is [`Msg::Returned`].
    Lend(Work),
}

/// The lines of the layout that follows one that ended.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lines {
    /// The same lines.
    Same,
    /// New lines for the files whose pictures came or went, or whose pages
    /// near the view are others, as after a jump to a page, and the same lines
    /// for the rest. A document alone is laid out anew.
    Pictures,
    /// New lines.
    #[default]
    Anew,
}

impl Effect {
    /// Whether the effect ends the layout: it is carried out when nothing
    /// is drawn any more.
    pub(crate) fn ends(&self) -> bool {
        matches!(
            self,
            Self::Quit
                | Self::SetCells(_)
                | Self::AskCells
                | Self::AskPlace
                | Self::SwapReading
                | Self::FlipWide
                | Self::SetSnap(_)
                | Self::SetZoom(_)
                | Self::SetLinkMarks(_)
                | Self::SetBackground(_)
                | Self::Reload { .. }
                | Self::Widths
                | Self::Relayout { .. }
                | Self::Turn(_)
                | Self::Lend(_)
        )
    }

    /// The kind of the effect, for the lists that tests compare and for
    /// panics: `Reload`, `Relayout` and `Turn` are one kind each.
    #[cfg(test)]
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Effect::Read => "read",
            Effect::PollWatches => "poll watches",
            Effect::CheckSettings => "check settings",
            Effect::PollLoads => "poll loads",
            Effect::PollWindow => "poll window",
            Effect::Draw(..) => "draw",
            Effect::CheckSent => "check sent",
            Effect::CheckView(_) => "check view",
            Effect::Answered(..) => "answered",
            Effect::CellsTaken => "cells taken",
            Effect::Resend(_) => "resend",
            Effect::Nudge => "nudge",
            Effect::Lose => "lose",
            Effect::LoseAway => "lose away",
            Effect::Copy(_) => "copy",
            Effect::Animate(_) => "animate",
            Effect::Quit => "quit",
            Effect::SetCells(_) => "set cells",
            Effect::AskCells => "ask cells",
            Effect::AskPlace => "ask place",
            Effect::SwapReading => "swap reading",
            Effect::FlipWide => "flip wide",
            Effect::SetSnap(_) => "set snap",
            Effect::SetZoom(_) => "set zoom",
            Effect::SetLinkMarks(_) => "set link marks",
            Effect::SetBackground(_) => "set background",
            Effect::Reload { .. } => "reload",
            Effect::Widths => "widths",
            Effect::Relayout { .. } => "relayout",
            Effect::Turn(_) => "turn",
            Effect::Lend(_) => "lend",
        }
    }
}

/// Takes `msg` in `pager`, and says what is to be done.
pub(crate) fn step(pager: &mut Pager, msg: Msg) -> Vec<Effect> {
    let effects = take(pager, msg);
    // Whatever the message did, it may have replaced that of a click's copy.
    pager.state.settle_click();
    effects
}

/// [`step`] before the selection is matched to what the status line shows.
fn take(pager: &mut Pager, msg: Msg) -> Vec<Effect> {
    match msg {
        Msg::Shown(now) => shown(pager, now),
        Msg::Input(bytes, now) => input(pager, &bytes, now),
        Msg::Changed(looks) => changed(pager, looks),
        Msg::Loads {
            came,
            built,
            there,
            stills,
        } => {
            // Frames that are ready start their play, from now: the first
            // frame is enough for what kiri plays itself.
            let mut effects = Vec::new();
            let now = pager.now();
            let animation = &mut pager.state.document_mut().animation;
            let mut commands: Vec<_> = (there.iter())
                .flat_map(|(picture, count)| animation.frames_there(picture, *count, now))
                .collect();
            commands.extend(
                (built.iter()).flat_map(|(picture, ok)| animation.built(picture, *ok, now)),
            );
            // A frame that was due and came is drawn, and so is a picture
            // that waited for its still.
            if !built.is_empty() || !there.is_empty() || stills {
                pager.pending.again = true;
            }
            if !commands.is_empty() {
                effects.push(Effect::Animate(commands));
            }
            let followed = follow_search(pager);
            let grew = std::mem::take(&mut pager.state.outline_grew);
            effects.extend(if came {
                loaded(pager)
            } else {
                pager.state.document_mut().next.keep_top |= followed.is_some();
                // New lines for the bar are also those that the move needs.
                let opens = if grew { outline_grew(pager) } else { None };
                match opens.or(followed) {
                    Some(lines) => finish(pager, vec![Effect::Relayout { lines }]),
                    None => vec![Effect::PollWindow],
                }
            });
            effects
        }
        Msg::Window { resized, bands } => window(pager, resized, bands),
        Msg::Moved => moved(pager),
        Msg::Returned(done, now) => returned(pager, done, now),
        Msg::Reloaded(reply, now) => reloaded(pager, reply, now),
        // What ends the layout for any reload: the tint of a change is
        // cleared, the place is kept, and the watches start afresh.
        Msg::Answered => finish(pager, vec![Effect::Reload { answer: true }]),
        Msg::Replaced(files) => replaced(pager, &files),
        Msg::Settings(checked) => settings_checked(pager, checked),
    }
}

/// More of the outline came: the bar that it opens takes its columns from
/// the document, which is laid out anew; a bar that is there shows it in the
/// next frame. Gives the lines of the layout that this needs, if it needs
/// another.
fn outline_grew(pager: &mut Pager) -> Option<Lines> {
    let status = &pager.layout.status;
    if pager.state.bar_columns(status.width) != status.contents {
        return Some(Lines::Anew);
    }
    pager.state.settle_bar(pager.layout);
    pager.pending.again = true;
    None
}

/// Texts of pages came: the search makes the move that waited for them, and
/// its count grows. Gives the lines of the layout that the move needs, if it
/// needs another.
fn follow_search(pager: &mut Pager) -> Option<Lines> {
    let top = pager.layout.view.top();
    let effects = pager.state.follow_search(pager.now, pager.layout)?;
    pager.state.document_mut().moved(pager.layout.view);
    pager.state.settle_bar(pager.layout);
    if pager.layout.view.top() != top {
        pager.state.rest.moved(pager.now);
    }
    pager.pending.again = true;
    // The same lines, with the band of the match shown anew.
    let bands = std::mem::take(&mut pager.state.document_mut().bands_moved);
    let lines = effects.iter().find_map(|effect| match effect {
        Effect::Relayout { lines } => Some(*lines),
        _ => None,
    });
    lines.or(bands.then_some(Lines::Same))
}

/// The first turn of a layout: the frame is drawn.
fn shown(pager: &mut Pager, now: Instant) -> Vec<Effect> {
    pager.now = now;
    // A layout made anew starts the rest time; a piece of its idle work
    // that shows it again does not move it.
    if std::mem::take(&mut pager.state.anew) {
        pager.state.rest.moved(now);
        // A terminal that lets go of its images on a resize draws the
        // placements of the frame that sends them again, whole, only
        // after a write that comes later: a nudge is due after the frame.
        if pager.run.adapter.loses_on_resize {
            pager.state.nudge = Some(now + NUDGE);
            pager.state.nudge_first = true;
        }
    }
    if let Some(id) = pager.state.document_mut().arrive.take() {
        pager.state.arrive(&id, pager.layout);
    }
    if let Some(anchor) = pager.state.document_mut().arrive_at.take() {
        pager.layout.view.restore(&anchor, pager.layout.map, true);
    }
    // A wait that ended may have left the view on a page that stands in, as a
    // `G` past laid-out text does: it is laid out before it is drawn.
    if pager.layout.view.need().is_none()
        && let Some(effects) = lay_far_pages(pager)
    {
        return effects;
    }
    pager.state.settle_bar(pager.layout);
    let frame = pager.layout.frame(pager.state, now);
    let mut effects = vec![pager.draw(frame)];
    effects.extend(animate(pager, now));
    effects.push(Effect::Read);
    effects
}

/// What the view is, as far as an animation that plays is concerned: it
/// stops when this changes, by a scroll or a jump, a resize, a search, or a
/// panel that opens.
fn view_stamp(pager: &Pager) -> u64 {
    use std::hash::{Hash, Hasher};
    let (layout, state) = (&*pager.layout, &*pager.state);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (layout.view.top(), layout.view.rows(), layout.reach.columns).hash(&mut hasher);
    layout.lines.len().hash(&mut hasher);
    (
        state.deck.panel().map(|open| open.sheet),
        state.deck.prompt().is_some(),
    )
        .hash(&mut hasher);
    let search = state.document().search.as_ref();
    search.map(|search| search.term()).hash(&mut hasher);
    // Not how many there are: pages are read while an animation plays.
    search.map(Search::stand).hash(&mut hasher);
    hasher.finish()
}

/// What the animations in view ask at `now`: the commands that start and
/// stop those a terminal plays itself.
fn animate(pager: &mut Pager, now: Instant) -> Option<Effect> {
    let layout = &*pager.layout;
    let visible = layout.view.uncovered();
    let lines = layout.lines.get(visible).unwrap_or_default();
    let in_view = animation::keys_in(lines, &pager.state.document().animation);
    let stamp = view_stamp(pager);
    let commands = pager.state.document_mut().animation.tick(now, stamp);
    // What kiri plays itself is drawn again with each frame, and a picture
    // whose state changed has another mark.
    let marks = pager.state.document_mut().animation.marks_changed(now);
    let pill = pager.state.document_mut().animation.pill_changed(now);
    let frames = pager.state.document_mut().animation.redraws()
        && pager.state.document_mut().animation.changed(now, &in_view);
    if marks || pill || frames {
        pager.pending.again = true;
    }
    // Builds to start or to stop, as well as what the terminal is told.
    let mut commands = commands;
    commands.extend(pager.state.document_mut().animation.pending());
    (!commands.is_empty()).then_some(Effect::Animate(commands))
}

impl Pager<'_, '_> {
    /// The time of the turn: when the layout was shown, or when the last
    /// read of keys ended.
    pub(crate) fn now(&self) -> Instant {
        self.now
    }

    /// Draws the frame of this turn again even if it has not changed, as
    /// the terminal lost some of what it showed: for the loop, which
    /// alone knows that when the terminal layer finds it out.
    pub(crate) fn draw_again(&mut self) {
        self.pending.again = true;
    }

    /// The effect that draws `frame`, which is then the one shown.
    fn draw(&mut self, frame: Frame) -> Effect {
        let at = self.now.saturating_duration_since(self.run.started);
        let frame = Rc::new(frame);
        self.shown = Some(Rc::clone(&frame));
        self.drawn = Some(self.now);
        Effect::Draw(frame, Some(at))
    }

    /// How long the pager waits for keys from now, which is when it next
    /// has something to do without any: a [`LOAD`] while the view waits for a
    /// picture that is `loading`, which is drawn as soon as it comes; a
    /// [`FRAME`] while something fades or `bands` move, as each frame draws a
    /// step of it; otherwise a [`POLL`]. The loop waits this long, and a
    /// simulated one moves its clock on by it.
    pub(crate) fn wait(&self, bands: bool, loading: bool) -> Duration {
        let mut wait = match (loading, self.layout.fades(self.state, self.now)) {
            (true, _) => LOAD,
            (false, true) => FRAME,
            (false, false) => POLL,
        };
        if bands {
            wait = shorter(wait, self.bands_rest());
        }
        // Texts of pages that come are not left waiting for a poll.
        if let Some(texts) = self.state.texts_wait() {
            wait = shorter(wait, texts);
        }
        // The wait ends when the reader has rested long enough to check.
        if let Some(left) = self.state.rest.left(self.now) {
            wait = shorter(wait, left);
        }
        // So does the end of the hold on the pages' new widths.
        if let Some(end) = self.state.settling {
            wait = shorter(wait, end.saturating_duration_since(self.now));
        }
        // So does the gap before files that came are taken in.
        if let Some(left) = self.state.arrivals_left(self.now) {
            wait = shorter(wait, left);
        }
        // So does the cursor move that is due.
        if let Some(nudge) = self.state.nudge {
            wait = shorter(wait, nudge.saturating_duration_since(self.now));
        }
        // An animation that starts, ends or shows another frame is not
        // left waiting for a poll.
        let redraws = self.state.document().animation.redraws();
        match self.state.document().animation.due(self.now, redraws) {
            Some(due) => shorter(wait, due),
            None => wait,
        }
    }

    /// How long is left until the bands on the screen move on. The loop may
    /// look for a picture more often than that, and drawing them anew each
    /// time would send their images as often.
    fn bands_rest(&self) -> Duration {
        self.drawn.map_or(Duration::ZERO, |drawn| {
            (drawn + FRAME).saturating_duration_since(self.now)
        })
    }
}

/// `wait`, or `left` when that is shorter: the time until a deadline. A
/// deadline that has passed still waits for at least 1 ms, so that the
/// loop does not spin.
fn shorter(wait: Duration, left: Duration) -> Duration {
    wait.min(left.max(Duration::from_millis(1)))
}

/// Ends the layout with `effects`: what the pending cell size answer asks
/// goes first among the ones that end it, so that they use the new cells,
/// the pane's place, when it is wanted, is asked before them, and a reload
/// starts from a view that shows no tint.
fn finish(pager: &mut Pager, mut effects: Vec<Effect>) -> Vec<Effect> {
    let reload = effects
        .iter()
        .any(|effect| matches!(effect, Effect::Reload { .. }));
    if reload {
        pager.state.document_mut().changed = None;
        pager.state.polls.reread();
    }
    // The pane's place, which the next layout is drawn at, is asked before
    // the effects that end this one; where none of them closes it, a layout
    // of the same lines does.
    if std::mem::take(&mut pager.state.place) {
        let closes = |effect: &Effect| {
            matches!(
                effect,
                Effect::Relayout { .. }
                    | Effect::Turn(_)
                    | Effect::Reload { .. }
                    | Effect::Quit
                    | Effect::Lend(_)
            )
        };
        match effects.iter().position(Effect::ends) {
            Some(at) if effects.iter().any(closes) => effects.insert(at, Effect::AskPlace),
            _ => effects.extend([Effect::AskPlace, Effect::Relayout { lines: Lines::Same }]),
        }
    }
    if effects.iter().any(Effect::ends) {
        pager.state.note_end(pager.layout);
    }
    // The place in the document is kept as a place, not as lines, for any
    // layout that follows this one.
    if reload || (effects.iter()).any(|effect| matches!(effect, Effect::Relayout { .. })) {
        pager.state.document_mut().keep_place(pager.layout, reload);
    }
    if let Some(cell) = pager.state.cell.take() {
        let at = effects
            .iter()
            .position(Effect::ends)
            .unwrap_or(effects.len());
        effects.insert(at, Effect::SetCells(cell));
    }
    effects
}

/// A read's turn: its keys, then the cells the terminal answered, and on
/// to the look at what is watched.
fn input(pager: &mut Pager, bytes: &[u8], now: Instant) -> Vec<Effect> {
    pager.now = now;
    // Nothing more came for a key the last read cut off.
    let keys = match bytes.is_empty() {
        true => pager.state.decoder.flush(),
        false => pager.state.decoder.keys(bytes),
    };
    pager.state.tick(now);
    pager.state.rest.tick(now);
    pager.pending = Pending::default();
    // A nudge is due after images were sent again, or after a layout on a
    // terminal that draws placements late: a cursor move that makes kitty
    // show them, a write of its own and a read later. The first turn after
    // a frame may come late, with the frame's last write just behind it:
    // the move then waits the time kitty needs.
    if let (true, Some(due)) = (
        std::mem::take(&mut pager.state.nudge_first),
        pager.state.nudge.as_mut(),
    ) {
        *due = (*due).max(now + MIN_GAP);
    }
    let mut nudge = Vec::new();
    if pager.state.nudge.is_some_and(|due| due <= now) {
        pager.state.nudge = None;
        nudge.push(Effect::Nudge);
    }
    let (quiet, stamp) = (bytes.is_empty() && keys.is_empty(), view_stamp(pager));
    let mut effects = keys_in(pager, keys, now);
    effects.splice(0..0, nudge);
    if effects.last().is_some_and(Effect::ends) {
        return effects;
    }
    // The focus came back or Ctrl+L was pressed where the pane's place
    // counts: with the read's keys taken, the layout ends to ask for it,
    // and stops what plays first, as one that keeps its lines does.
    if pager.state.place {
        effects.extend(animate(pager, now));
        return finish(pager, effects);
    }
    // The pages that wait for the window to rest are laid out anew at their
    // widths and asked for when their time has come, whatever the reader
    // did meanwhile; the top line is kept, where the reader is now.
    if pager.state.settling.is_some_and(|end| now >= end) {
        pager.state.settling = None;
        pager.state.document_mut().next.keep_top = true;
        effects.push(Effect::Relayout { lines: Lines::Anew });
        return finish(pager, effects);
    }
    // Keys that moved the view start the rest again; with none, the check
    // is due when the time has come.
    if view_stamp(pager) != stamp {
        pager.state.rest.moved(now);
    } else if quiet && let Some(view) = pager.state.rest.take(now) {
        effects.push(match pager.shown.clone().filter(|_| view) {
            Some(frame) => Effect::CheckView(frame),
            None => Effect::CheckSent,
        });
    }
    effects.extend(animate(pager, now));
    if let Some(new) = pager.state.cell.take()
        && Some(new) != pager.cells
    {
        effects.push(Effect::SetCells(new));
        effects.push(Effect::Relayout { lines: Lines::Anew });
        return finish(pager, effects);
    } else {
        effects.push(Effect::PollWatches);
    }
    effects
}

/// The looks at the watches that were due found `looks`, each of which goes
/// by the kind of its watch. With none, as the watches were looked at a
/// moment ago, the debounce is left as it is.
fn changed(pager: &mut Pager, looks: Vec<Looked>) -> Vec<Effect> {
    let (mut reload, mut gone, mut settings) = (false, None, Vec::new());
    let mut taken_in = Vec::new();
    for Looked { what, change } in looks {
        let polls = &mut pager.state.polls;
        let seen = match &change {
            Change::Changed(look) => Some(*look),
            _ => None,
        };
        let unchanged = matches!(change, Change::Unchanged);
        let polled = match what {
            Watched::Source(_) => polls.poll(&what, change, pager.now),
            Watched::Image(_) => polls.poll_image(&what, change, pager.now),
            Watched::Settings | Watched::Theme(_) => polls.poll_settings(&what, change, pager.now),
        };
        match polled {
            Polled::Nothing => {}
            Polled::Reload => {
                reload = true;
                taken_in.push((what, seen));
            }
            Polled::Settings => settings.push((what, seen, unchanged)),
            Polled::Gone(why) => gone = gone.or(Some(why)),
        }
    }
    if reload {
        for (what, look) in taken_in {
            pager.state.polls.taken_in(&what, look);
        }
        // The file of the settings, if it is still as it is, calls again.
        return finish(pager, vec![Effect::Reload { answer: false }]);
    }
    if let Some(why) = gone {
        pager.state.told = Some(Told::new(why));
    }
    if !settings.is_empty() {
        // The settings are resolved once for what the files look like now,
        // however many of them changed. A file that is as it was at the
        // start has nothing to take in: what was taken in before is
        // forgotten, now that it is resolved.
        for (what, look, unchanged) in settings {
            match unchanged {
                true => pager.state.polls.forget_taken(&what),
                false => pager.state.polls.taken_in(&what, look),
            }
        }
        return vec![Effect::CheckSettings];
    }
    let mut effects = Vec::new();
    settle(pager, &mut effects);
    effects
}

/// The settings were resolved again: what differs from those in effect is
/// told, and the turn goes on.
fn settings_checked(pager: &mut Pager, checked: Checked) -> Vec<Effect> {
    let now = pager.now;
    match settings_change::told(&checked) {
        Some(warning) => pager.state.warn_everywhere(&warning, now),
        // Nothing differs now: what was told of the file before is not true.
        None => pager
            .state
            .take_back_everywhere(Code::Config, settings_change::SUBJECT, now),
    }
    let mut effects = Vec::new();
    settle(pager, &mut effects);
    effects
}

/// Goes on from the look at the watches: the bands, and then the loads
/// that came.
fn settle(pager: &mut Pager, effects: &mut Vec<Effect>) {
    // The band selected scrolled away: the topmost on the screen takes its
    // place.
    let layout = &*pager.layout;
    let refreshed = pager
        .state
        .document_mut()
        .refresh_bands(layout.map, layout.view.uncovered());
    if pager.pending.bands || refreshed {
        // The same lines, with the band shown anew.
        pager.state.document_mut().next.keep_top = true;
        effects.extend(finish(pager, vec![Effect::Relayout { lines: Lines::Same }]));
    } else {
        effects.push(Effect::PollLoads);
    }
}

/// Images that were loading came: the next layout, which takes them in
/// first, keeps its top line.
fn loaded(pager: &mut Pager) -> Vec<Effect> {
    pager.state.document_mut().next.keep_top = true;
    let lines = Lines::Pictures;
    finish(pager, vec![Effect::Relayout { lines }])
}

/// Files of the stream get other documents: the next layout has new lines for
/// those files alone, and keeps its top line.
fn replaced(pager: &mut Pager, files: &[Replaced]) -> Vec<Effect> {
    let effects = loaded(pager);
    pager.state.replace_files(files, pager.layout);
    effects
}

/// If the view came near a far page of a PDF, which is only stand-in lines, a
/// layout that has the pages near it as their rows, as at an arrival.
fn lay_far_pages(pager: &mut Pager) -> Option<Vec<Effect>> {
    far_pages::reaches_stand_in(pager.layout).then(|| loaded(pager))
}

/// The last turn: if the window changed size the layout ends, and
/// otherwise the frame is drawn, if it differs from the one shown or has
/// bands that are due to move on.
fn window(pager: &mut Pager, resized: Option<Resized>, bands: bool) -> Vec<Effect> {
    if let Some(resized) = resized {
        let mut effects = Vec::new();
        // A terminal that lets go of its images on a resize, as zellij,
        // has them sent again by the frame drawn whole after it.
        if pager.run.adapter.loses_on_resize {
            effects.push(Effect::Lose);
        }
        // A new font size changes the cells, which the window does not
        // always tell: it tells none, or inside tmux it may tell tmux's
        // guess. tmux is asked first, and the terminal when tmux does not
        // know: its answer comes among the keys, and until then the cells
        // known are used.
        if resized.known && (pager.run.carrier.guesses_cells || !resized.tells_cells) {
            effects.push(Effect::AskCells);
        }
        if pager.run.wants_place() {
            effects.push(Effect::AskPlace);
        }
        effects.push(Effect::Relayout { lines: Lines::Anew });
        return finish(pager, effects);
    }
    if let Some(effects) = lay_far_pages(pager) {
        return effects;
    }
    let now = pager.now;
    pager.state.settle_bar(pager.layout);
    let frame = pager.layout.frame(pager.state, now);
    let mut effects = Vec::new();
    // A band on the screen moves on with each frame drawn.
    let moves = bands && pager.bands_rest().is_zero();
    if pager.shown.as_deref() != Some(&frame) || moves || pager.pending.again {
        effects.push(pager.draw(frame));
    }
    effects.push(Effect::Read);
    effects
}

/// The pane may have moved, or tmux redrew it and its pictures are gone: as
/// Ctrl+L brings them back, they are lost, and the place is asked once, with
/// the layout of the same lines made for it.
fn moved(pager: &mut Pager) -> Vec<Effect> {
    if !pager.run.wants_place() {
        return window(pager, None, false);
    }
    let mut effects = vec![Effect::Lose];
    pager.state.place = true;
    effects.extend(animate(pager, pager.now));
    finish(pager, effects)
}

/// The terminal is back from a lend, at `now`, with what came of the work.
/// It has nothing of what kiri drew, and the next layout is drawn on it: what
/// played stands on its first frame, and where the focus is is not known, as
/// behind a tmux pane that comes back. The file is read again after the
/// editor, also after one that ended with an error, which may have saved.
fn returned(pager: &mut Pager, done: Done, now: Instant) -> Vec<Effect> {
    pager.now = now;
    let edited = matches!(done, Done::Edited(_));
    let word = match done {
        Done::Stopped(true) => None,
        Done::Stopped(false) => Some("no shell to go back to".to_owned()),
        Done::Edited(0) if pager.run.can_reload => None,
        // Several files, which are not read again while kiri runs.
        Done::Edited(0) => Some("restart kiri to see the changes".to_owned()),
        Done::Edited(status) => Some(format!("the editor ended with an error ({status})")),
    };
    let state = &mut *pager.state;
    state.told = word.map(Told::new);
    state.focus = Focus::Unknown;
    state.rest.forget_focus();
    state.place |= pager.run.wants_place();
    state.document_mut().animation.reset();
    let mut effects = Vec::new();
    // The font may have changed while the window kept its size.
    if pager.run.carrier.guesses_cells {
        effects.push(Effect::AskCells);
    }
    if edited && pager.run.can_reload {
        state.after_reload = state.told.clone();
        effects.push(Effect::Reload { answer: false });
    } else {
        // The top line stays, a blank one too.
        state.document_mut().next.keep_top = true;
        effects.push(Effect::Relayout { lines: Lines::Same });
    }
    finish(pager, effects)
}

/// The document was read again, or could not be, at `now`.
fn reloaded(pager: &mut Pager, reply: Reply, now: Instant) -> Vec<Effect> {
    match reply {
        Reply::Failed(why) => {
            pager.state.after_reload = None;
            pager.state.told = Some(Told::new(why));
        }
        Reply::Read {
            warnings,
            changes,
            hashes,
        } => {
            // A page of the same size counts as unchanged in a PDF, and the
            // link of the same number on it may be another one.
            if pager.layout.shown.pages.is_some() {
                pager.state.document_mut().stop_selection.clear();
                pager.state.document_mut().bar.forget_link();
            }
            pager.state.document_mut().next.changes = changes;
            pager.state.document_mut().next.hashes = Some(hashes);
            pager.state.document_mut().warn(warnings, now);
            let word = pager.state.after_reload.take();
            pager.state.told = word.or_else(|| Some(Told::fading("reloaded", now)));
            // Every animation goes back to its first frame, ended ones too.
            pager.state.document_mut().animation.reset();
        }
    }
    vec![Effect::Relayout { lines: Lines::Anew }]
}

/// The effects of `keys`, read at `now`, in the order of the keys. A key
/// that ends the layout ends them: the keys after it are dropped, but the
/// last cell size answer among them is kept, and so are the answers about
/// images and the end of a drag of the contents bar's border.
fn keys_in(pager: &mut Pager, keys: Vec<Key>, now: Instant) -> Vec<Effect> {
    let mut effects = Vec::new();
    let mut keys = keys.into_iter();
    while let Some(key) = keys.next() {
        let reported = report(pager, key, &mut effects);
        if !reported {
            if key.is_typed() {
                pager.state.rest.typed(now);
            }
            let waited = pager.state.place_of_wait(pager.layout);
            let pressed = (pager.state).press(key, now, pager.layout, &pager.run);
            // A move that waits is not made once the reader has gone elsewhere.
            if waited.is_some()
                && (pager.state.place_of_wait(pager.layout) != waited
                    || (pressed.iter()).any(|effect| matches!(effect, Effect::Turn(_))))
            {
                pager.state.stays();
            }
            if std::mem::take(&mut pager.state.document_mut().bands_moved) {
                pager.pending.bands = true;
            }
            pager.pending.again |=
                (pressed.iter()).any(|e| matches!(e, Effect::Lose | Effect::Animate(_)));
            effects.extend(pressed);
        }
        if effects.last().is_some_and(Effect::ends) {
            // A layout that ends with the same lines, as the help's does,
            // stops what plays before it ends: the next one draws first.
            if let Some(Effect::Relayout { lines: Lines::Same }) = effects.last()
                && let Some(stop) = animate(pager, now)
            {
                effects.insert(effects.len() - 1, stop);
            }
            // The keys after it in the same read are dropped.
            pager.state.keep_answer(keys.as_slice());
            pager
                .state
                .keep_drag(keys.as_slice(), pager.layout.status.width);
            let quit = matches!(effects.last(), Some(Effect::Quit));
            // What the terminal answered about its images and its cursor has
            // come, and is not waited for; the pager that quits sends none
            // again.
            let mut answers = Vec::new();
            for key in keys {
                match key {
                    Key::Checked(..) | Key::CursorReport { .. } => {
                        report(pager, key, &mut answers);
                    }
                    // Where the focus is decides what may be asked later.
                    Key::FocusIn | Key::FocusOut => {
                        pager.state.rest.focus(key == Key::FocusIn, now);
                    }
                    _ if key.is_typed() => pager.state.rest.typed(now),
                    _ => {}
                }
            }
            answers.retain(|answer| !quit || !matches!(answer, Effect::Resend(_)));
            // Before the first effect that ends the layout, as several may.
            let ends = effects.iter().position(Effect::ends);
            let at = ends.unwrap_or(effects.len());
            effects.splice(at..at, answers);
            return if quit {
                effects
            } else {
                finish(pager, effects)
            };
        }
        if !reported {
            pager.state.document_mut().moved(pager.layout.view);
            pager.state.settle_bar(pager.layout);
        }
    }
    effects
}

/// Takes in what the terminal reports in `key`, if it is that and not a
/// key pressed: whether it was.
fn report(pager: &mut Pager, key: Key, effects: &mut Vec<Effect>) -> bool {
    // The focus coming back starts the rest, with tmux or without, whether
    // or not the arms below find anything lost.
    if matches!(key, Key::FocusIn | Key::FocusOut) {
        pager.state.rest.focus(key == Key::FocusIn, pager.now);
    }
    match key {
        // xterm keeps only some of the sixels it drew when it redraws its
        // own window, as after it was minimised, and may report the focus
        // after that: the whole screen is drawn again. Behind tmux this
        // comes before the arm below, which for a focus that was never out
        // loses what the terminal layer sent but draws nothing of the
        // sixels, and the pane may have moved, so with a place it is asked
        // again once the read's keys are taken, and the layout comes with it.
        Key::FocusIn if pager.run.adapter.redraws_on_focus => {
            pager.state.focus = Focus::In;
            effects.push(Effect::Lose);
            pager.state.place |= pager.run.wants_place();
            pager.pending.again = true;
        }
        // tmux passed no images while the pane was not shown: those sent
        // since the focus went, or any when it is not known when that was.
        Key::FocusIn if pager.run.carrier.drops_while_hidden => {
            // kitty paused what played while the pane was hidden: it is
            // stopped on its first frame, not started again.
            pager.state.document_mut().animation.back();
            match std::mem::replace(&mut pager.state.focus, Focus::In) {
                // Everything is lost, and so is what the terminal layer
                // kept of what was sent since the start: an id kitty never
                // answers must not stay to be lost again.
                Focus::Unknown => {
                    effects.extend([Effect::Lose, Effect::LoseAway]);
                    pager.pending.again = true;
                }
                // The terminal layer knows what was sent meanwhile, and
                // draws again when there was anything.
                Focus::Out => effects.push(Effect::LoseAway),
                Focus::In => {}
            }
        }
        // tmux may drop the images not yet confirmed and those sent while
        // away, which the terminal layer keeps until kitty confirms them.
        Key::FocusOut => {
            pager.state.focus = Focus::Out;
            if pager.run.carrier.drops_while_hidden {
                pager.state.document_mut().animation.away();
            }
        }
        // Without tmux nothing was lost while away: the focus is in.
        Key::FocusIn => pager.state.focus = Focus::In,
        // It holds the image: it was not cut, nor dropped before.
        Key::Checked(id, true) => effects.push(Effect::Answered(id, true)),
        // The last answer of the read is the cells now; the keys after it
        // still count.
        Key::CellSize(width, height) => {
            pager.state.cell = Some((width, height));
            (pager.state.rest).answered_cells(pager.state.decoder.owes_cells());
        }
        // The answer for the frame in flight, the last asked: the newest
        // frame due is drawn. An answer that was owed before it is late,
        // as the wait for it ended, and says nothing of this frame.
        Key::CursorReport { owed: 0 } => {
            pager.state.document_mut().animation.answered();
            effects.push(Effect::CellsTaken);
        }
        Key::CursorReport { .. } => {}
        // tmux dropped it: its placeholders are on the screen.
        Key::Checked(id, false) => {
            effects.push(Effect::Answered(id, false));
            effects.push(Effect::Resend(id));
            pager.state.nudge = Some(pager.now + NUDGE);
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
pub(crate) mod harness;
#[cfg(test)]
mod tests;

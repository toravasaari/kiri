//! The state of one document, which each view has of its own: its edition,
//! its search, the selected stop, its bands, its warnings and its
//! animations. What the views share, such as the message on the status
//! line, stays in the state engine's `State`.
//!
//! The state is `DocumentState`, which also holds what the next layout keeps.
//! `State` holds the first document's as `base`, and the deck holds those of
//! the views opened over it.

use std::borrow::Cow;
use std::ops::Range;
use std::time::Instant;

use crate::session::animation::Animator;
use crate::session::bands;
use crate::session::edition::{self, Edition, Held, Moves};
use crate::session::fade::{Fade, HIGHLIGHT_FADE, HIGHLIGHT_SHARE, HIGHLIGHT_STAY};
use crate::session::far_pages;
use crate::session::files::Files;
use crate::session::frame::{Layout, Shown};
use crate::session::history::Spot;
use crate::session::layers::{self, Highlights};
use crate::session::links::{self, Placed, StopSelection};
use crate::session::page_texts::PageTexts;
use crate::session::reader_place::ReaderPlace;
use crate::session::reveal::Seen;
use crate::session::search::Search;
use crate::session::settings_change;
use crate::session::sources::ViewId;
use crate::session::view::{Anchor, Need, View};
use crate::typeset::color::Rgb;
use crate::typeset::compare::{self, Comparison};
use crate::typeset::diagnostic::{Code, Diagnostic};
use crate::typeset::images::ImageKey;
use crate::typeset::layers::Paint;
use crate::typeset::locate::{Map, Part};
use crate::typeset::model::{Document, Hashes};
use crate::typeset::position::Pos;
use crate::typeset::style::Line;
use crate::typeset::text::DocumentText;

/// The state of one document, which each view has of its own: what the
/// reader searched for in it, the link selected, where its bands are
/// scrolled, its warnings and its animations. The state shared by the
/// views, such as the status line's message and the settings, is
/// [`State`](crate::session::state::State)'s.
#[derive(Debug)]
pub(crate) struct DocumentState {
    /// The view the document is of.
    pub(crate) view: ViewId,
    /// The versions of the documents shown and what is worked out of them
    /// once for each version; `None` until the first layout.
    pub(crate) edition: Option<Edition>,
    /// The last search.
    pub(crate) search: Option<Search>,
    /// The texts of the pages of its PDFs, for the search.
    pub(crate) texts: PageTexts,
    /// The selected stop.
    pub(crate) stop_selection: StopSelection,
    /// Whether a jump to a match scrolled or selected a band, which is
    /// shown anew once the key is done.
    pub(crate) bands_moved: bool,
    /// Whether the last search is shown; Escape hides it until `n` or
    /// `N`.
    pub(crate) shown: bool,
    /// The last jump to a match, while its fade is under way.
    pub(crate) jumped: Option<Jump>,
    /// The last move to a file, while the view stays where it took it.
    pub(crate) went: Option<Went>,
    /// The contents bar's place in the view: where its list starts, where
    /// the reader scrolled it, the heading the last jump from it reached
    /// and the view its focus keeps for Escape.
    pub(crate) bar: BarPlace,
    /// The lines of the change auto-follow went to, while they are
    /// tinted.
    pub(crate) changed: Option<Changed>,
    /// The warnings about the document shown.
    pub(crate) warnings: Vec<Diagnostic>,
    /// What the last layout says of the pictures it leaves on their first
    /// frame, shown with the warnings and replaced at each layout.
    pub(crate) notes: Vec<Diagnostic>,
    /// When the warning line was last told, while it stays and fades.
    pub(crate) noticed: Option<Instant>,
    /// When the number of warnings last changed, while the number of the
    /// mark on the status line flashes.
    pub(crate) counted: Option<Instant>,
    /// How far reading mode's bands are scrolled, and which is selected.
    pub(crate) bands: bands::Bands,
    /// What the next layout keeps from this one.
    pub(crate) next: Next,
    /// The reader's place, kept from layout to layout while the reader does
    /// not move (`src/session/reader_place.rs`).
    pub(crate) place: Option<Held<ReaderPlace>>,
    /// The animated images of the layout shown.
    pub(crate) animation: Animator,
    /// The pictures whose frames were to be built before the places they
    /// are shown at were drawn: built after the next draw, also when that
    /// draw is of the next layout.
    pub(crate) deferred: Vec<ImageKey>,
    /// The anchor that a view opened by a link goes to in its first
    /// layout, taken then.
    pub(crate) arrive: Option<String>,
    /// The place that a view opened by going forward goes to in its first
    /// layout, taken then.
    pub(crate) arrive_at: Option<Anchor>,
    /// The place at the top of the last page, as the last whole layout of a
    /// stream had it: where the end is for a reader who saw it, once files are
    /// replaced (`src/session/replaced.rs`).
    pub(crate) end: Option<Spot>,
}

/// What the next layout keeps from the one before it.
#[derive(Debug, Default)]
pub(crate) struct Next {
    /// Whether the next layout keeps the view's top line, as when an image
    /// came in its placeholder's place.
    pub(crate) keep_top: bool,
    /// How the reloaded document differs from the one before it, until the
    /// view has found its place in the new lines.
    pub(crate) changes: Option<Comparison>,
    /// The hashes of the reloaded document, made when it was compared with
    /// the one before it, until the edition of the new version takes them.
    pub(crate) hashes: Option<Vec<Hashes>>,
    /// The files of a stream that show other documents in the next layout,
    /// until the edition of the new versions is made.
    pub(crate) replaced: Vec<usize>,
    /// Where the view was when the document was read again, until the view
    /// of the new layout is put there.
    pub(crate) anchor: Option<Held<Anchor>>,
    /// The range of the search's current match then, until the search is
    /// made again.
    pub(crate) current: Option<Held<Range<Pos>>>,
    /// What the view waited for then, a place or the end and not a line,
    /// until the view of the new layout waits for it.
    pub(crate) need: Option<Held<Need>>,
    /// Whether the view waited on a page of a PDF with no place of it kept,
    /// which following leaves as it is.
    pub(crate) on_page: bool,
}

impl Next {
    /// Where the view was, as the new layout is to reach it, in the version
    /// the document was then, which is the best guess when it was read
    /// again.
    pub(crate) fn place(&self) -> Option<&Anchor> {
        self.anchor.as_ref().map(Held::value)
    }
}

/// The change auto-follow moved the view to.
#[derive(Debug, Clone)]
pub(crate) struct Changed {
    pub(crate) at: Instant,
    /// What it is of the document, which is the same in any layout of this
    /// version of it.
    pub(crate) range: Held<Range<Pos>>,
}

/// A move to the start of a file with `:n` or `:p`. The view may stop
/// short of the start, at the last page, so the file the move went to is
/// kept until the view moves on.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Went {
    pub(crate) file: usize,
    /// The top of the view after the move; `None` while the view waits for
    /// the file's start to be laid out.
    pub(crate) top: Option<usize>,
    /// Whether files of the stream were replaced since, as in [`Reached`].
    pub(crate) replaced: bool,
}

/// A jump to a heading from the contents bar. The view may stop short of
/// putting the heading at its top, so the heading is the current one until
/// the view moves on.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Reached {
    /// The heading, as an index of the contents' entries.
    pub(crate) entry: usize,
    /// The top of the view after the jump; `None` while the view waits for
    /// the heading to be laid out.
    pub(crate) top: Option<usize>,
    /// Whether files of the stream were replaced since: the next layout that
    /// has the view in its place lets go of a heading they put off the screen
    /// ([`DocumentState::leave_unseen`]).
    pub(crate) replaced: bool,
}

/// Whether a jump whose top is `top` still stands in `view`: one that waits
/// for its place (`None`) while the view still waits for it, and one that
/// has its top while the view is on it and waits for nothing. A jump takes
/// its top when the view lands (see [`DocumentState::land`]).
fn stands(top: Option<usize>, view: &View) -> bool {
    match top {
        Some(top) => view.need().is_none() && top == view.top(),
        None => view.waits_for_place(),
    }
}

/// The contents bar's list scrolled by the reader with the wheel, apart
/// from the selection and the entry the reader is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Scrolled {
    /// The listed row, from 0, that is at the top of the bar.
    pub(crate) first: usize,
    /// The line at the top of the view when the bar was scrolled: once the
    /// view moves from it, the bar shows the entry the reader is in again.
    pub(crate) top: usize,
}

/// The view before the contents bar's selection moved it, while the bar
/// has the focus and `toc_preview` is on: Esc puts the view back on its
/// place, and Enter goes on from the view as it is.
#[derive(Debug, Clone)]
pub(crate) struct Preview {
    /// Where the view was when the focus came to the bar, as going back
    /// keeps it: a page that stands in does not move it.
    pub(crate) place: Spot,
    /// What a hidden bar puts back in a PDF alone instead: the view's
    /// anchor, which the layout on the screen takes at once.
    anchored: Option<Spot>,
    /// The heading the reader was in then, as it was marked.
    pub(crate) reached: Option<Reached>,
    /// The last move to a file, as it was then.
    pub(crate) went: Option<Went>,
    /// The link that was selected then.
    pub(crate) link: Option<Held<Range<Pos>>>,
    /// The top of the view, while nothing has moved the view since the focus
    /// came: a new layout is no move, a preview and a scroll are.
    unmoved: Option<usize>,
}

/// The contents bar's place in a view, which each view has of its own: where
/// its list starts, where the reader scrolled it, the heading the last jump
/// from it reached and the view that its focus keeps for Escape. What the
/// bar shows of the session, such as the folds and the selection, is
/// [`Sidebar`](crate::session::sidebar::Sidebar)'s.
///
/// The parts are read through the fields and written through the methods,
/// so that what a move of the view, a jump or a reload does to the bar's place
/// is said in one place.
#[derive(Debug, Default)]
pub(crate) struct BarPlace {
    /// The listed row, from 0, at the top of the contents bar, as the last
    /// frame had it: the bar moves from here by the least that an event
    /// needs, and the wheel moves it freely.
    pub(crate) first: usize,
    /// Where the reader scrolled the contents bar's list with the wheel,
    /// while the view stays where it was then.
    pub(crate) scrolled: Option<Scrolled>,
    /// The last jump to a heading from the contents bar, while the view
    /// stays where it took it.
    pub(crate) reached: Option<Reached>,
    /// The view before the bar's selection moved it, while the bar has the
    /// focus and the preview is on; the jump it keeps is the one `reached`
    /// had then.
    pub(crate) before: Option<Preview>,
}

/// What the view had before the bar's selection moved it, but the jump:
/// [`BarPlace::restore_view`] puts that back itself.
pub(crate) struct Restored {
    /// Where the view was, of the version that is shown.
    pub(crate) place: Spot,
    /// What a hidden bar puts back instead, in a PDF alone.
    pub(crate) anchored: Option<Spot>,
    /// The last move to a file, as it was.
    pub(crate) went: Option<Went>,
    /// The link that was selected.
    pub(crate) link: Option<Held<Range<Pos>>>,
}

impl BarPlace {
    /// Settles the first listed row at the top of the bar at `first`.
    pub(crate) fn settle(&mut self, first: usize) {
        self.first = first;
    }

    /// Ends the reader's own scroll of the list: the bar shows the heading
    /// the reader is in again.
    pub(crate) fn clear_free_scroll(&mut self) {
        self.scrolled = None;
    }

    /// Puts the list at the row `first` as the reader's own scroll, while
    /// the view's top stays on the line `top`.
    pub(crate) fn scroll_free(&mut self, first: usize, top: usize) {
        self.scrolled = Some(Scrolled { first, top });
    }

    /// Notes that a new layout has the view's top on the line `top`: that is
    /// not a scroll of the document, so the reader's own scroll of the list
    /// goes on.
    pub(crate) fn note_view_top(&mut self, top: usize) {
        if let Some(scrolled) = &mut self.scrolled {
            scrolled.top = top;
        }
        if let Some(before) = &mut self.before {
            before.unmoved = before.unmoved.map(|_| top);
        }
    }

    /// Forgets what the move of `view` ends: the last jump, which makes the
    /// heading it reached the current one while the view stays, and the
    /// reader's scroll of the list.
    pub(crate) fn moved(&mut self, view: &View) {
        self.reached = (self.reached).filter(|reached| stands(reached.top, view));
        self.scrolled = self.scrolled_at(view.top());
        if let Some(before) = &mut self.before {
            before.unmoved = (before.unmoved).filter(|&top| stands(Some(top), view));
        }
    }

    /// Keeps the last jump only while the view's top, now on the line `top`,
    /// is where it left it, or while it waits for its place.
    pub(crate) fn keep_reached(&mut self, top: usize) {
        self.reached = self.reached_at(top);
    }

    /// Notes that the view of a new layout, put at the reader's place, has its
    /// top on the line `top`: that is no move, so the entry the last jump
    /// reached stays the current one. What moves the view
    /// ends the jump before that ([`BarPlace::keep_reached`],
    /// [`BarPlace::leave_reached`]).
    pub(crate) fn note_place_top(&mut self, top: Option<usize>) {
        if let Some(reached) = &mut self.reached {
            reached.top = top;
        }
    }

    /// Forgets the last jump: the view is going elsewhere, in the next layout.
    pub(crate) fn leave_reached(&mut self) {
        self.reached = None;
    }

    /// Entries came into the contents: `renumbered` gives the number each of
    /// the ones there was has now.
    pub(crate) fn renumber(&mut self, renumbered: impl Fn(usize) -> usize) {
        let before = self.before.as_mut().map(|before| &mut before.reached);
        for reached in ([Some(&mut self.reached), before].into_iter().flatten()).flatten() {
            reached.entry = renumbered(reached.entry);
        }
    }

    /// Notes a jump to the heading `entry`, which left the view's top on the
    /// line `top`.
    pub(crate) fn reach(&mut self, entry: usize, top: Option<usize>) {
        self.reached = Some(Reached {
            entry,
            top,
            replaced: false,
        });
    }

    /// The last jump, while the view's top is still on the line `top` it
    /// left it on, or while it waits for its place.
    pub(crate) fn reached_at(&self, top: usize) -> Option<Reached> {
        self.reached
            .filter(|reached| reached.top.is_none_or(|left| left == top))
    }

    /// The reader's own scroll of the list, while the view's top is still on
    /// the line `top` it was made on.
    pub(crate) fn scrolled_at(&self, top: usize) -> Option<Scrolled> {
        self.scrolled.filter(|scrolled| scrolled.top == top)
    }

    /// Keeps the view as the focus comes to the bar: its `place` and
    /// `anchored`, the line `top` at the top, the last move to a file, `went`, and the
    /// selected `link`, with the last jump the bar has now.
    pub(crate) fn save_view(
        &mut self,
        (place, anchored, top): (Spot, Option<Spot>, usize),
        went: Option<Went>,
        link: Option<Held<Range<Pos>>>,
    ) {
        self.before = Some(Preview {
            place,
            anchored,
            reached: self.reached,
            went,
            link,
            unmoved: Some(top),
        });
    }

    /// Notes that the view moved, or moves in the next layout, while the bar
    /// has the focus: by the bar's selection, or by a jump that goes
    /// through a new layout, which ends before the move is seen.
    pub(crate) fn note_move(&mut self) {
        if let Some(before) = &mut self.before {
            before.unmoved = None;
        }
    }

    /// Drops the kept view when nothing has moved the view since it was
    /// kept: there is nothing to put back.
    pub(crate) fn forget_unmoved(&mut self) {
        self.before = self.before.take().filter(|before| before.unmoved.is_none());
    }

    /// Drops the link that was selected from the kept view, so that Esc
    /// puts the view back with none selected.
    pub(crate) fn forget_link(&mut self) {
        if let Some(before) = &mut self.before {
            before.link = None;
        }
    }

    /// Takes the kept view back, and with it the last jump that it kept,
    /// which is the last jump again. Gives the rest to put back, as it is
    /// in the version of `edition`; gives `None` when no view is kept, or
    /// its place is gone, and then what was kept is dropped and the last
    /// jump stays as it is.
    pub(crate) fn restore_view(&mut self, edition: &Edition) -> Option<Restored> {
        let before = self.before.take()?;
        if !before.place.is_of(edition) {
            return None;
        }
        self.reached = before.reached;
        Some(Restored {
            place: before.place,
            anchored: before.anchored,
            went: before.went,
            link: before.link,
        })
    }

    /// Moves what is kept with its version to `edition` by `moves`: the last
    /// jump is forgotten in a document read again, since an index of the old
    /// contents names another entry in the new; the kept view is moved,
    /// knowing no jump and no move to a file then, and is gone when its place
    /// cannot be. When files of a stream were replaced, the jumps and the move
    /// stay, and take their top from the view of the new layout. Where the
    /// list starts and the reader's scroll of it stay as they are.
    pub(crate) fn realigned(&mut self, moves: &Moves, edition: &Edition) {
        let reached = |reached: Reached| {
            let entry = moves.entry(reached.entry)?;
            Some(Reached {
                entry,
                top: None,
                replaced: true,
            })
        };
        self.reached = self.reached.and_then(reached);
        self.before = self.before.take().and_then(|before| {
            let place = before.place.align(moves, edition)?;
            let went = before.went.filter(|_| moves.replaces());
            Some(Preview {
                place,
                anchored: before
                    .anchored
                    .and_then(|place| place.align(moves, edition)),
                reached: before.reached.and_then(reached),
                went: went.map(|went| Went {
                    top: None,
                    replaced: true,
                    ..went
                }),
                link: before.link.and_then(|link| link.align(moves, edition)),
                unmoved: before.unmoved,
            })
        });
    }
}

/// A jump to a search match.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Jump {
    pub(crate) at: Instant,
    /// Whether the search went around an end of the document to it.
    pub(crate) around: bool,
}

impl DocumentState {
    /// The state of the document of `view`, with nothing done yet, as a
    /// document starts, whose images animate as `animation` does.
    pub(crate) fn new(view: ViewId, animation: Animator) -> Self {
        Self {
            view,
            edition: None,
            search: None,
            texts: PageTexts::default(),
            stop_selection: StopSelection::default(),
            bands_moved: false,
            shown: false,
            jumped: None,
            went: None,
            bar: BarPlace::default(),
            changed: None,
            warnings: Vec::new(),
            notes: Vec::new(),
            noticed: None,
            counted: None,
            bands: bands::Bands::default(),
            next: Next::default(),
            place: None,
            animation,
            deferred: Vec::new(),
            arrive: None,
            arrive_at: None,
            end: None,
        }
    }

    /// Notes where the view of `layout` is, and the search's current match,
    /// as places in the version shown, to be put in the layout of the next
    /// version of the document.
    pub(crate) fn keep_place(&mut self, layout: &Layout, reload: bool) {
        let held = self.hold_place(layout);
        // While the view waits for a place or the end, the new layout puts it
        // on the row on the screen, where it waits on: the end as an anchor
        // would lay a long document out whole at once.
        let waits = layout.view.need().is_some_and(Need::outlasts_layout);
        self.next.on_page = waits && held.is_none() && ReaderPlace::on_row(layout).is_some();
        // The same content again, as when a picture comes, keeps the row on
        // the screen in text, so that nothing moves under the reader's eyes;
        // the place stays, and a later layout goes back to it. On a page of a
        // PDF the place is used, also a place in text that a layout with the
        // pages drawn has put on one.
        let row =
            waits || self.next.keep_top && !self.on_page() && ReaderPlace::on_row(layout).is_none();
        let anchor = (held.filter(|_| !row))
            .unwrap_or_else(|| far_pages::anchor_of(layout, self.next.keep_top || waits));
        let Some(edition) = &self.edition else {
            return;
        };
        self.next.anchor = Some(Held::new(edition, anchor));
        // A line of the old layout names no place in the new one: the anchor
        // keeps the top, and the other needs name places.
        self.next.need = (layout.view.need().cloned())
            .filter(Need::outlasts_layout)
            .map(|need| Held::new(edition, need));
        // The search finds its matches again in a layout of the same
        // version, and only a new version needs its current match kept.
        if reload {
            let current = self.search.as_ref().and_then(Search::current);
            self.next.current = current.map(|found| Held::new(edition, found.range.clone()));
        }
    }

    /// Takes `warnings`, about the document as read at `now`, in place of
    /// the ones before that are about the document. What is told of the
    /// settings stays first, since a reload does not change it: it goes
    /// when the settings are resolved again. The number of them flashes when
    /// it differs.
    pub(crate) fn warn(&mut self, warnings: Vec<Diagnostic>, now: Instant) {
        let before = self.warnings.len() + self.notes.len();
        let mut kept: Vec<Diagnostic> = (self.warnings.iter())
            .filter(|other| settings_change::is_told(other))
            .cloned()
            .collect();
        kept.extend(warnings);
        self.warnings = kept;
        self.warned(before, now);
    }

    /// Tells `warning` first at `now`, in place of the one before it that is
    /// about the same subject, if there is one: a change of the settings
    /// told again is not told twice.
    pub(crate) fn warn_again(&mut self, warning: Diagnostic, now: Instant) {
        let before = self.warnings.len() + self.notes.len();
        let same = |other: &Diagnostic| about_the_same(other, &warning);
        self.warnings.retain(|other| !same(other));
        self.warnings.insert(0, warning);
        self.warned(before, now);
    }

    /// Tells `warning` at `now` as [`DocumentState::warn_again`] does, but
    /// only when none about its subject is told: then nothing changes, and
    /// the warning line does not show anew.
    pub(crate) fn warn_once(&mut self, warning: Diagnostic, now: Instant) {
        let told = (self.warnings.iter()).any(|other| about_the_same(other, &warning));
        if !told {
            self.warn_again(warning, now);
        }
    }

    /// Takes the warning about `subject` with `code` back, as one that is no
    /// longer true: a configuration file that was mended, or that was put back
    /// as it was, is not told as changed or broken any more. Nothing happens
    /// when there is none.
    pub(crate) fn take_back(&mut self, code: Code, subject: &str, now: Instant) {
        let before = self.warnings.len() + self.notes.len();
        (self.warnings)
            .retain(|other| !(other.code == code && other.subject.as_deref() == Some(subject)));
        if self.warnings.len() + self.notes.len() != before {
            self.warned(before, now);
        }
    }

    /// Takes `notes`, which the last layout makes, in place of those of the
    /// layout before: what is told of the document stays as it is.
    pub(crate) fn note(&mut self, notes: Vec<Diagnostic>, now: Instant) {
        if notes == self.notes {
            return;
        }
        let before = self.warnings.len() + self.notes.len();
        self.notes = notes;
        self.warned(before, now);
    }

    /// The warnings and the notes together, as the status line tells them.
    pub(crate) fn all_warnings(&self) -> Vec<Diagnostic> {
        self.warnings.iter().chain(&self.notes).cloned().collect()
    }

    /// Flashes the number of warnings and notes when it is not `before`, and
    /// notices them when there are any.
    fn warned(&mut self, before: usize, now: Instant) {
        let count = self.warnings.len() + self.notes.len();
        if count != before {
            self.counted = Some(now);
        }
        self.noticed = (count > 0).then_some(now);
    }

    /// Shows the bands of reading mode in `lines`, as scrolled and selected.
    pub(crate) fn apply_bands(&self, lines: &mut [Line], map: &Map) {
        if let Some(edition) = &self.edition {
            self.bands.apply(edition, lines, map);
        }
    }

    /// Selects the topmost band in `visible` when none that shows is
    /// selected; whether that changed the selection.
    pub(crate) fn refresh_bands(&mut self, map: &Map, visible: Range<usize>) -> bool {
        let edition = self.edition.as_ref();
        edition.is_some_and(|edition| self.bands.refresh(edition, map, visible))
    }

    /// The text of what `shown` shows: the edition's, which is made once
    /// for each version, and when there is no edition yet, as in a test
    /// that does not lay a document out through the pager, made now.
    pub(crate) fn text(&self, shown: &Shown) -> Cow<'_, DocumentText> {
        match &self.edition {
            Some(edition) => Cow::Borrowed(&edition.text),
            None => Cow::Owned(DocumentText::new(edition::documents(shown.content))),
        }
    }

    /// How the document `new`, whose hashes are `hashes`, differs from `old`
    /// as shown, by hashes that were made once for each version.
    pub(crate) fn compared(&self, old: &Document, new: &Document, hashes: &Hashes) -> Comparison {
        match self.edition.as_ref().and_then(|edition| edition.hashes(0)) {
            Some(before) => compare::hashed(old, before, new, hashes),
            None => compare::compare(old, new),
        }
    }

    /// Lets go of the change when no line of the layout `seen` shows it, but
    /// not when the layout has not laid it out: it is in its place in the
    /// document until it has lines.
    pub(crate) fn keep_change(&mut self, seen: Seen) {
        let (Some(changed), Some(edition)) = (&self.changed, &self.edition) else {
            return;
        };
        let range = changed.range.get(edition);
        if !range.is_some_and(|range| seen.shows(range)) {
            self.changed = None;
        }
    }

    /// The tint at `now`: the range of the change and how much of the text
    /// colour to mix into its background: all of [`HIGHLIGHT_SHARE`] while
    /// the tint stays, then less as it fades out.
    pub(crate) fn tint(&self, now: Instant) -> Option<(Range<Pos>, f32)> {
        let changed = self.changed.as_ref()?;
        let range = changed.range.get(self.edition.as_ref()?)?;
        let elapsed = now.saturating_duration_since(changed.at);
        let left = match elapsed.checked_sub(HIGHLIGHT_STAY) {
            None => 1.0,
            Some(faded) => 1.0 - faded.as_secs_f32() / HIGHLIGHT_FADE.as_secs_f32(),
        };
        Some((range.clone(), HIGHLIGHT_SHARE * left.max(0.0)))
    }

    /// The flash of the warning count under way at `now`, mixing colours
    /// with `rgb`.
    pub(crate) fn count_fade<'a>(&self, now: Instant, rgb: Option<&'a Rgb>) -> Option<Fade<'a>> {
        let at = self.counted?;
        Some(Fade {
            elapsed: now.saturating_duration_since(at),
            rgb,
        })
    }

    /// The fade under way at `now`, mixing colours with `rgb`.
    pub(crate) fn fade<'a>(&self, now: Instant, rgb: Option<&'a Rgb>) -> Option<Fade<'a>> {
        let jump = self.jumped?;
        Some(Fade {
            elapsed: now.saturating_duration_since(jump.at),
            rgb,
        })
    }

    /// The last search while its matches are shown.
    pub(crate) fn shown_search(&self) -> Option<&Search> {
        self.search.as_ref().filter(|_| self.shown)
    }

    /// The lines `window` of `layout` with the highlights over them: the
    /// matches of the last search while it is shown, the current one faded
    /// by `fade`, the range of the change tinted at `now`, and the
    /// `selected` link or block of code, its range and paint.
    pub(crate) fn marked(
        &self,
        layout: &Layout,
        window: Range<usize>,
        (now, fade): (Instant, Option<Fade>),
        selected: Option<(Range<Pos>, Paint)>,
    ) -> Vec<Line> {
        let highlights = Highlights {
            tint: layout.rgb.and_then(|_| self.tint(now)),
            search: self.shown_search(),
            fade,
            selected,
        };
        let map = layout.map;
        let set = layers::stack(&highlights, map, window.clone());
        let look = crate::typeset::layers::Look {
            marks: layout.marks,
            rgb: layout.rgb,
            reach: layout.reach,
        };
        crate::typeset::layers::paint(layout.lines, window, map, &set, &look)
    }

    /// The file the reader is in, of `files`, with the view's top on the
    /// line `top`: the one the last move to a file went to, or else the
    /// one at the top.
    pub(crate) fn file(&self, files: &Files, top: usize) -> Option<usize> {
        self.went.map(|went| went.file).or_else(|| files.at(top))
    }

    /// [`Self::file`], and the first file where there is none.
    pub(crate) fn file_or_first(&self, files: &Files, top: usize) -> usize {
        self.file(files, top).unwrap_or(0)
    }

    /// Keeps `file` as the one the reader went to, with the top `view` came
    /// to, until the view moves on.
    pub(crate) fn went_to(&mut self, file: usize, view: &View) {
        self.went = Some(Went {
            file,
            top: view.top_once_landed(),
            replaced: false,
        });
    }

    /// Forgets the last move to a file, and lets go of the reader's place,
    /// once `view` has moved from where each of them left it.
    pub(crate) fn moved(&mut self, view: &View) {
        self.went = self.went.filter(|went| stands(went.top, view));
        self.place = (self.place.take()).filter(|held| held.value().stays_in(view));
        self.bar.moved(view);
    }

    /// Gives the jumps that waited for their place the top of the view, when
    /// it waits for none any more: they are then as jumps made with the
    /// place laid out.
    pub(crate) fn land(&mut self, view: &View) {
        let Some(top) = view.top_once_landed() else {
            return;
        };
        if let Some(went) = &mut self.went {
            went.top.get_or_insert(top);
        }
        if let Some(reached) = &mut self.bar.reached {
            reached.top.get_or_insert(top);
        }
    }

    /// Forgets the last move to a file, and the last jump to an entry of the
    /// contents, once files that were replaced have put it off the screen: a
    /// move may stop short of the top, on the last page. A window of another
    /// size and a zoom keep both until the reader moves, though the file or
    /// the heading may then be off the screen.
    pub(crate) fn leave_unseen(&mut self, layout: &Layout) {
        if layout.view.waits_for_place() {
            return;
        }
        let shown = layout.view.visible();
        if let Some(went) = self.went.filter(|went| went.replaced) {
            let on = |line| layout.map.first_on(line);
            let seen = (shown.clone().filter_map(on)).any(|pos| pos.file == went.file);
            self.went = seen.then_some(Went {
                replaced: false,
                ..went
            });
        }
        if let Some(reached) = self.bar.reached.filter(|reached| reached.replaced)
            && let Some(edition) = &self.edition
        {
            let entry = edition.contents.entries().get(reached.entry);
            let start = entry.and_then(|entry| entry.start.as_ref());
            let line = start.and_then(|start| layout.map.line_of(start));
            let seen = line.is_some_and(|line| shown.contains(&line));
            self.bar.reached = seen.then_some(Reached {
                replaced: false,
                ..reached
            });
        }
    }

    /// The stops of the layout, in the order of the document: the links, the
    /// animations that no link has and the blocks of code, which some line
    /// shows.
    pub(crate) fn stops(&self, layout: &Layout) -> Vec<Placed> {
        let seen = layout.seen();
        links::placed(self.unplaced_stops(layout), seen)
    }

    /// The stops of [`DocumentState::stops`], with the ones that no line shows
    /// too, before the lines that show each are looked for.
    fn unplaced_stops(&self, layout: &Layout) -> Vec<links::Stop> {
        let Some(edition) = &self.edition else {
            return Vec::new();
        };
        let seen = layout.seen();
        let mut all = links::of_document(edition, &self.animation, seen, layout.shown.links);
        // The links of the pages come with their pictures, and join those of
        // the documents in their order: a PDF alone has no others, a stream
        // has those of its other files too.
        if layout.shown.pages.is_some() {
            all.extend(links::page_stops(seen));
            all.sort_by(|a, b| a.range.start.cmp(&b.range.start));
        }
        all
    }

    /// The selected stop, when it is on the screen. A link without an
    /// address is never one, so a link has one to copy.
    pub(crate) fn stop_on_screen(&self, layout: &Layout) -> Option<Placed> {
        let edition = self.edition.as_ref()?;
        self.stop_selection.selected.as_ref()?;
        // Only the selected stop's lines are looked for: this is asked at
        // every frame, and a PDF may have thousands of links.
        let all = self.unplaced_stops(layout);
        let found = self
            .stop_selection
            .selected_of(edition, all, layout.seen())?;
        if !found.is_on(&layout.view.uncovered()) {
            return None;
        }
        // The box of a block of code shows at any offset of a band it is in.
        if found.stop.kind == links::Kind::Code {
            return Some(found);
        }
        // In a band that is scrolled clear of it, a stop has nothing to show.
        let seen = layout.seen();
        let (parts, _) = seen.shown(&found.stop.range).ok()?;
        let shown = |part: &Part| {
            let (Some(across), Some(start)) = (&part.band, seen.map.start(&part.piece)) else {
                return true;
            };
            let line = start + part.rows.start;
            let at = layout.map;
            self.bands.shows(edition, at, line, &across.pixels)
        };
        parts.iter().any(shown).then_some(found)
    }
}

/// Whether the warning `other` is about what `warning` is about: the same
/// subject, and for a missing font the same file too, as each PDF among
/// several files lacks its own.
fn about_the_same(other: &Diagnostic, warning: &Diagnostic) -> bool {
    other.code == warning.code
        && other.subject == warning.subject
        && (warning.code != Code::MissingFont || other.file == warning.file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::settings::SearchCase;
    use crate::session::state::State;
    use crate::typeset::fonts::Region;
    use std::time::Duration;

    fn diagnostic(text: &str) -> Diagnostic {
        Diagnostic::new(Code::Image, text)
    }

    #[test]
    fn a_warning_told_once_is_not_told_again() {
        let (t0, t1) = (Instant::now(), Instant::now() + Duration::from_secs(5));
        let mut state = State::new(SearchCase::Smart);
        let document = state.document_mut();
        let about = |subject: &str| diagnostic("lacking").about(subject);
        document.warn_once(about("one"), t0);
        document.warn_once(about("one"), t1);
        assert_eq!(document.all_warnings(), [about("one")]);
        // Neither the line nor the count starts again.
        assert_eq!((document.noticed, document.counted), (Some(t0), Some(t0)));
        document.warn_once(about("two"), t1);
        assert_eq!(document.all_warnings(), [about("two"), about("one")]);
        assert_eq!(document.counted, Some(t1));
    }

    #[test]
    fn a_warning_told_of_one_file_is_told_of_another_too() {
        let t0 = Instant::now();
        let mut state = State::new(SearchCase::Smart);
        let document = state.document_mut();
        let of = |file: &str| Diagnostic::missing_font(Region::Japan).in_file(file);
        document.warn_once(of("a.pdf"), t0);
        document.warn_once(of("b.pdf"), t0);
        document.warn_once(of("a.pdf"), t0);
        assert_eq!(document.all_warnings(), [of("b.pdf"), of("a.pdf")]);
    }

    #[test]
    fn a_reread_of_the_document_does_not_flash_the_count_of_warnings_the_layout_adds_to() {
        let (t0, t1) = (Instant::now(), Instant::now() + Duration::from_secs(5));
        let mut state = State::new(SearchCase::Smart);
        let document = state.document_mut();
        document.warn(vec![diagnostic("document")], t0);
        document.note(vec![diagnostic("note")], t0);
        assert_eq!(document.all_warnings().len(), 2);
        document.counted = None;
        // A reload reads the same document again: the same count, no flash,
        // and the layout's note is not touched.
        document.warn(vec![diagnostic("document")], t1);
        assert_eq!(document.counted, None);
        assert_eq!(document.all_warnings().len(), 2);
        // The same note from the next layout changes nothing.
        document.note(vec![diagnostic("note")], t1);
        assert_eq!(document.counted, None);
        // A layout that leaves no note takes it back, and the count flashes.
        document.note(Vec::new(), t1);
        assert_eq!(document.counted, Some(t1));
        assert_eq!(document.all_warnings(), [diagnostic("document")]);
    }

    #[test]
    fn a_warning_told_again_takes_the_place_of_the_one_about_the_same_subject() {
        let (t0, t1) = (Instant::now(), Instant::now() + Duration::from_secs(5));
        let mut state = State::new(SearchCase::Smart);
        let document = state.document_mut();
        let about = |text: &str| Diagnostic {
            subject: Some("settings".to_owned()),
            ..Diagnostic::new(Code::Config, text)
        };
        document.warn(vec![diagnostic("document")], t0);
        document.warn_again(about("one"), t0);
        // The first of the warnings, with the document's after it.
        assert_eq!(
            document.all_warnings(),
            [about("one"), diagnostic("document")]
        );
        document.counted = None;
        // Told again, it is the same count: no flash, but noticed anew.
        document.warn_again(about("two"), t1);
        assert_eq!(
            document.all_warnings(),
            [about("two"), diagnostic("document")]
        );
        assert_eq!(document.counted, None);
        assert_eq!(document.noticed, Some(t1));
    }

    #[test]
    fn a_reload_keeps_the_warning_of_the_settings_first() {
        let (t0, t1) = (Instant::now(), Instant::now() + Duration::from_secs(5));
        let mut state = State::new(SearchCase::Smart);
        let document = state.document_mut();
        let settings = Diagnostic {
            subject: Some(settings_change::SUBJECT.to_owned()),
            ..Diagnostic::new(Code::Config, "toc changed")
        };
        document.warn_again(settings.clone(), t0);
        // A reload gives the document its warnings again: the settings'
        // message is still true, so it stays on top of them.
        document.warn(vec![diagnostic("document")], t1);
        assert_eq!(document.all_warnings(), [settings, diagnostic("document")]);
    }

    #[test]
    fn a_warning_taken_back_leaves_the_others_and_flashes_the_count() {
        let (t0, t1) = (Instant::now(), Instant::now() + Duration::from_secs(5));
        let mut state = State::new(SearchCase::Smart);
        let document = state.document_mut();
        let about = Diagnostic {
            subject: Some("settings".to_owned()),
            ..Diagnostic::new(Code::Config, "one")
        };
        document.warn(vec![diagnostic("document")], t0);
        document.warn_again(about, t0);
        document.counted = None;
        // None about another subject: nothing happens.
        document.take_back(Code::Config, "theme", t1);
        assert_eq!(document.all_warnings().len(), 2);
        assert_eq!(document.counted, None);
        document.take_back(Code::Config, "settings", t1);
        assert_eq!(document.all_warnings(), [diagnostic("document")]);
        assert_eq!(document.counted, Some(t1));
    }

    #[test]
    fn every_field_of_the_document_state_starts_as_the_state_did() {
        let document = DocumentState::new(ViewId::BASE, State::new(SearchCase::Smart).animator());
        assert_eq!(document.view, ViewId::BASE);
        assert!(document.edition.is_none());
        assert!(document.search.is_none());
        assert!(document.stop_selection.selected.is_none());
        assert!(!document.bands_moved && !document.shown);
        assert!(document.jumped.is_none() && document.went.is_none());
        assert!(document.changed.is_none());
        assert!(document.warnings.is_empty() && document.notes.is_empty());
        assert!(document.noticed.is_none() && document.counted.is_none());
        let next = &document.next;
        assert!(!next.keep_top && next.changes.is_none() && next.hashes.is_none());
        assert!(next.anchor.is_none() && next.current.is_none());
        assert!(next.need.is_none() && !next.on_page);
        assert!(document.deferred.is_empty());
        // What `State::new` started these with on the base branch: nothing
        // set, and the animator of the quick pacing.
        let debug = |value: &dyn std::fmt::Debug| format!("{value:?}");
        assert_eq!(debug(&document.bands), debug(&bands::Bands::default()));
        assert_eq!(
            debug(&document.stop_selection),
            debug(&StopSelection::default())
        );
        let quick = Animator::new(crate::session::animation::Pacing::quick());
        assert_eq!(debug(&document.animation), debug(&quick));
        let state = State::new(SearchCase::Smart);
        assert_eq!(debug(&state.base.animation), debug(&quick));
    }
}

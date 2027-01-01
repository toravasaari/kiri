//! What the reader does in the pager besides scrolling, which stays when
//! the window changes size: the state, and its answers to keys and to the
//! passing of time.
//!
//! The state is `State`. It holds the first document's state as `base`; the
//! deck holds those of the views opened over it, and the state holds what the
//! views share: the status line's message, the follow mode, the history, the
//! settings and the terminal's state.

use std::ops::Range;
use std::time::{Duration, Instant};

use crate::present::encoder::Command;
use crate::present::keys::{Decoder, Key};
use crate::session::animation::{self, Animator, Pacing, Pause};
use crate::session::areas::{self, Areas, Role, Route};
use crate::session::arrivals::Arrivals;
use crate::session::commands::Topic;
use crate::session::commands::{self, Action, ZoomTo};
use crate::session::deck::{Card, Deck, Routed};
use crate::session::document::{Changed, DocumentState, Jump, Next};
use crate::session::edit;
use crate::session::edition::{self, Edition, Held, Moves, documents};
use crate::session::fade::{
    FADE, FADE_OUT, Fade, HIGHLIGHT_FADE, HIGHLIGHT_STAY, STAY, WARNING_STAY,
};
use crate::session::follow::{self, Left, Opening, Return, Turn};
use crate::session::frame::Layout;
use crate::session::history::{Ahead, Back, History, Spot};
use crate::session::links::{Kind, StopSelection};
use crate::session::page_texts::{NO_TEXT, UNREAD, from_top, in_view};
use crate::session::pages::zoom_said;
use crate::session::panels::Pressed;
use crate::session::polls::Polls;
use crate::session::prompt::Prompt;
use crate::session::reveal::{Seen, Show, land, reveal};
use crate::session::search::{InView, Moved, Search};
use crate::session::settings;
use crate::session::settings::{FollowJump, PagerSettings, SearchCase};
use crate::session::settings_change;
use crate::session::sidebar::Sidebar;
use crate::session::sources::{FileKind, Session, ViewId};
use crate::session::step::{Effect, Lines, Run, Work};
use crate::session::view::{Anchor, Motion, Need, View};
use crate::session::{changes, status};
use crate::typeset::align::Align;
use crate::typeset::color::{Color, Rgb};
use crate::typeset::diagnostic::{Code, Diagnostic};
use crate::typeset::driver::Content;
use crate::typeset::hidden::disarmed;
use crate::typeset::images::page_links::LinkMarks;
use crate::typeset::images::size::{PageRoom, page_zoom_step};
use crate::typeset::locate::{Hidden, Map};
use crate::typeset::model::PdfPage;
use crate::typeset::position::Pos;
use crate::typeset::reading::{DEFAULT_ZOOM, zoom_step};
use crate::typeset::style::Line;
use std::ffi::OsString;
use std::path::PathBuf;
use std::rc::Rc;

/// How long the pager waits for a key before it looks at the window size
/// again.
pub const POLL: Duration = Duration::from_millis(100);

/// How long the reader must rest, with no key and no new layout, before the
/// pager asks the terminal whether it still holds the images in view.
pub const REST: Duration = Duration::from_millis(300);

/// How long after a frame, or after images sent again, the cursor move
/// comes that makes kitty draw them: it draws a new placement only on a
/// write 20 ms or more after it, and an image sent again only on a later
/// write.
pub const NUDGE: Duration = Duration::from_millis(100);

/// The least time kitty needs between a write that places an image and
/// the one that makes it draw.
pub const MIN_GAP: Duration = Duration::from_millis(20);

/// How long the pager waits for a key while a fade is under way, so that
/// it draws a step of it each time.
pub const FRAME: Duration = Duration::from_millis(50);

/// What the status line says when there is no file to follow.
pub const NOTHING_TO_FOLLOW: &str = "nothing to follow";

/// What the status line says of a reread: once `r` asks for it, and for as
/// long as its answer is awaited or not yet taken in.
pub const RELOADING: &str = "reloading…";

/// Why `M` does not turn reading mode on.
pub const NEEDS_IMAGES: &str = "reading mode needs pictures fine enough for text";

/// Why `B` does nothing: neither the theme nor the terminal gave a colour.
pub const NO_BACKGROUND: &str = "background colour not known";

/// Told by `A` when no PDF is in the run.
pub const NO_PDF_HERE: &str = "no PDF here";

/// Where a reread that the files answer later stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Waiting {
    /// None waits.
    #[default]
    No,
    /// The files were asked, and have not answered.
    Asked,
    /// The answer came, and the next poll of the loads that does not end the
    /// layout by itself takes it in, unless a newer reread is asked for first.
    Came,
}

/// What the reader does in the pager besides scrolling, which stays when
/// the window changes size.
#[derive(Debug)]
pub(crate) struct State {
    /// How a search treats case.
    pub(crate) case: SearchCase,
    /// The help, the search prompt, the colon and the number, while they are open.
    pub(crate) deck: Deck,
    /// The state of the first document, which the deck's cards of
    /// documents are on top of.
    pub(crate) base: DocumentState,
    /// Whether the status line tells that the last search found nothing,
    /// which it does until the next key.
    pub(crate) nowhere: bool,
    /// The places the reader jumped from, which Backspace goes back to.
    pub(crate) history: History,
    /// The files going back left, which going forward opens again, the
    /// last to leave last.
    pub(crate) ahead: Vec<Ahead>,
    /// What the status line tells about the last key until the next one,
    /// such as that there is no next file, or until it has faded out.
    pub(crate) told: Option<Told>,
    /// What the status line tells once the document has been read again, in
    /// place of `reloaded`: how the editor failed.
    pub(crate) after_reload: Option<Told>,
    /// Whether a reread waits for the files' answer (`pager/reread.rs`).
    pub(crate) rereading: Waiting,
    /// The reader's editor, from `VISUAL` or else `EDITOR`, as the platform
    /// gives it; `None` when neither is set. `E` starts it.
    pub(crate) editor: Option<OsString>,
    /// The files of the stream that came late and are not taken in yet.
    pub(crate) arrivals: Arrivals,
    /// Whether more of the outline of a PDF came since the step last looked.
    pub(crate) outline_grew: bool,
    /// Following the documents as they change.
    pub(crate) follow: Follow,
    /// What the looks at the session's watches have seen.
    pub(crate) polls: Polls,
    /// Where the focus is, as the terminal last told.
    pub(crate) focus: Focus,
    /// The docked area that takes keys when no card of the deck does.
    pub(crate) key_area: Role,
    /// Whether the contents bar shows, and which of its entries are folded:
    /// kept for the session, by the file's name and the heading's id.
    pub(crate) sidebar: Sidebar,
    /// The keys read, with what a read cut off waiting for the rest,
    /// also when a layout ends between the two reads.
    pub(crate) decoder: Decoder,
    /// The cells the terminal last answered, until the step asks for them
    /// to be set (`Effect::SetCells`).
    pub(crate) cell: Option<(u16, u16)>,
    /// Whether tmux is to be asked where kiri's pane is, once the keys of
    /// the read are taken (`Effect::AskPlace`): the focus came back, or
    /// the reader pressed Ctrl+L, and the pane may have moved.
    pub(crate) place: bool,
    /// When the reader has rested for [`REST`], if the view has not been
    /// checked since: the images in view are then asked about.
    pub(crate) rest: Option<Instant>,
    /// When a cursor move is due, which makes a terminal show what was
    /// placed or sent again: [`NUDGE`] after images were sent again, as
    /// kitty ignores a move that follows them at once, and after a layout
    /// shown on a terminal that draws a placement only on a write that
    /// comes later than that.
    pub(crate) nudge: Option<Instant>,
    /// Whether the next turn is the first after the frame whose nudge is
    /// set: it may come late, so it holds the nudge back by [`MIN_GAP`]
    /// from its own time.
    pub(crate) nudge_first: bool,
    /// Whether the next layout shown is a new one, which starts the rest
    /// time, and not a piece of the same layout's idle work.
    pub(crate) anew: bool,
    /// When the hold on the pages of a PDF ends, while the window's size has
    /// given them new widths that are not asked for yet: the pages keep the
    /// pictures they have, scaled, and the worker is asked at that time. It
    /// is [`REST`] after the last change of the window's room, whatever the
    /// reader does in between; another change of the room moves it.
    pub(crate) settling: Option<Instant>,
    /// Which change following on auto moves the view to.
    pub(crate) jump: FollowJump,
    /// The page's background in use, and the one `B` turns to.
    pub(crate) background: Backgrounds,
    /// Whether reading mode starts headings on whole rows, as `:s` turns it.
    pub(crate) snap: bool,
    /// Whether, with several files, the view has a sticky row over its top,
    /// as the `sticky_header` setting asks.
    pub(crate) sticky_header: bool,
    /// How large reading mode shows text and pictures, and a PDF its pages,
    /// in whole percent: the setting, until `z`, `Z`, `V` and `v` change it
    /// for the run.
    pub(crate) zoom: u16,
    /// How the animations play, and whether a terminal that plays them
    /// by redrawing is on: what the animator of each document is made
    /// with.
    pub(crate) pacing: (Pacing, bool),
}

/// The page's background as `B` turns it on and off. kitty shows its own
/// background, which may be translucent or an image, in a cell painted in
/// the very same colour, so the terminal's is painted one shade off.
#[derive(Debug, Default)]
pub(crate) struct Backgrounds {
    shown: Option<Color>,
    other: Option<Color>,
}

impl Backgrounds {
    /// For a theme whose background is `theme`, on a terminal whose
    /// background is `terminal`: `B` takes the theme's away, and gives a
    /// theme without one the terminal's, one shade off when `offset`.
    pub(crate) fn new(theme: Option<Color>, terminal: Option<Color>, offset: bool) -> Self {
        let shade = |color| match color {
            Color::Rgb(red, green, blue) if offset => {
                let off = |c: u8| if c < 128 { c + 1 } else { c - 1 };
                Color::Rgb(off(red), off(green), off(blue))
            }
            color => color,
        };
        let other = if theme.is_some() {
            None
        } else {
            terminal.map(shade)
        };
        Self {
            shown: theme,
            other,
        }
    }

    /// Whether there is a background to turn to.
    fn known(&self) -> bool {
        self.shown.is_some() || self.other.is_some()
    }

    /// Turns to the other background, and gives it.
    fn flip(&mut self) -> Option<Color> {
        std::mem::swap(&mut self.shown, &mut self.other);
        self.shown
    }
}

/// A layout as the view is made for it: the heights of its lines, the lines
/// and their map, and the window's rows.
pub(crate) type Laid<'a> = (Vec<usize>, (&'a [Line], &'a Map), (usize, bool));

/// Where the focus is, as the terminal tells with focus reporting: under
/// tmux, whether the pane is in the window shown.
#[derive(Debug)]
pub(crate) enum Focus {
    /// Not told yet, as when kiri started in a pane not shown.
    Unknown,
    In,
    /// Gone: tmux may drop what is sent until it comes back, which the
    /// terminal layer notes, as it does what kitty has not confirmed.
    Out,
}

/// Following the documents: reading one again whenever it changes. The
/// mode is the reader's, one for all views.
#[derive(Debug, Default)]
pub(crate) struct Follow {
    pub(crate) mode: settings::Follow,
}

impl Follow {
    /// Whether the documents are followed, on or auto.
    pub(crate) fn on(&self) -> bool {
        self.mode != settings::Follow::Off
    }
}

/// The state of the document on top of `deck`, or `base` when the deck
/// has none; the other fields of the `State` stay free to borrow.
pub(super) fn top<'a>(deck: &'a mut Deck, base: &'a mut DocumentState) -> &'a mut DocumentState {
    deck.document_mut().unwrap_or(base)
}

/// A message on the status line.
#[derive(Debug, Clone)]
pub(crate) struct Told {
    pub(crate) message: String,
    /// When it was told, for a message that fades out.
    pub(crate) fades: Option<Instant>,
    /// The view whose selected block of code the message reports as copied,
    /// while it is one.
    pub(crate) copied_in: Option<ViewId>,
    /// Whether it reports what a click on a block of code copied, or did
    /// not: the click's selection lasts as long as the message.
    pub(crate) of_click: bool,
}

impl Told {
    /// `message`, which stays until the next key. It may quote a document
    /// or a path, so it is shown with no direction control or tag character.
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            message: disarmed(&message.into()).into_owned(),
            fades: None,
            copied_in: None,
            of_click: false,
        }
    }

    /// `message`, told at `at`, which stays for [`STAY`] and then fades
    /// out over [`FADE_OUT`], unless a key clears it before.
    pub(crate) fn fading(message: impl Into<String>, at: Instant) -> Self {
        Self {
            fades: Some(at),
            ..Self::new(message)
        }
    }
}

/// Why a place that a link names is not reached.
pub(super) enum Missing {
    /// The file has no such place.
    Named,
    /// The place is not shown, so the view cannot go to it.
    Shown,
}

/// What the status line says of a zoom of `percent`.
pub(crate) fn zoom_words(percent: u16) -> String {
    format!("zoom: {percent} %")
}

/// Brings the view to the start of file `file`, as a jump to a place does,
/// and waits for the layout when the view is not whole.
///
/// The rule this holds: a jump that waited for its target ends in the same
/// state as the same jump made with everything laid out: the top row, the
/// status line's file, the contents bar, and what every later input does. It
/// is the same when a new layout, whole or not, takes over the wait
/// ([`land`]). So a jump has no top while the view waits, and gets it in the
/// round that lays the place out (see [`DocumentState::land`]).
fn go_to_file(file: usize, layout: &mut Layout) {
    let files = layout.status.files;
    // A start that is laid goes to now, but with lines of its window not laid
    // yet the view also waits, so that the top is set again once they are.
    if let Some(line) = files.start(file) {
        layout.view.go_to(line);
    }
    layout.view.wait_for_place(files.start_pos(file));
}

impl State {
    /// Nothing done yet, with `settings` taken up.
    pub(crate) fn with(settings: &PagerSettings) -> Self {
        let mut state = Self::new(settings.case);
        state.apply(settings);
        state
    }

    /// Takes up what `settings` ask of the bar, the sticky header and the
    /// follow jump. The search case stays as it is, and so does the rest of
    /// the bar (its selection, the drag and the grip). It overwrites what
    /// the reader toggled, such as the bar with `T`.
    pub(crate) fn apply(&mut self, settings: &PagerSettings) {
        self.sidebar.visibility = settings.sidebar;
        self.sidebar.preview = settings.toc_preview;
        self.sticky_header = settings.sticky_header;
        self.jump = settings.jump;
    }

    /// Nothing done yet, with searches that treat case as `case` says.
    pub(crate) fn new(case: SearchCase) -> Self {
        let pacing = (Pacing::quick(), false);
        Self {
            case,
            deck: Deck::default(),
            base: DocumentState::new(ViewId::BASE, Animator::new(pacing.0)),
            nowhere: false,
            history: History::default(),
            ahead: Vec::new(),
            told: None,
            after_reload: None,
            rereading: Waiting::No,
            editor: None,
            arrivals: Arrivals::default(),
            outline_grew: false,
            follow: Follow::default(),
            polls: Polls::default(),
            focus: Focus::Unknown,
            key_area: Role::Document,
            sidebar: Sidebar::default(),
            decoder: Decoder::default(),
            cell: None,
            place: false,
            rest: None,
            nudge: None,
            nudge_first: false,
            anew: true,
            settling: None,
            jump: FollowJump::First,
            background: Backgrounds::default(),
            snap: false,
            sticky_header: false,
            zoom: DEFAULT_ZOOM,
            pacing,
        }
    }

    /// The animator of a document: the way animations play, as the
    /// pager began.
    pub(crate) fn animator(&self) -> Animator {
        let mut animator = Animator::new(self.pacing.0);
        animator.redraw(self.pacing.1);
        animator
    }

    /// The state of the document on top: the base until the deck has
    /// documents.
    pub(crate) fn document(&self) -> &DocumentState {
        self.deck.document().unwrap_or(&self.base)
    }

    /// The state of the document on top, to change.
    pub(crate) fn document_mut(&mut self) -> &mut DocumentState {
        top(&mut self.deck, &mut self.base)
    }

    /// Tells `warning` on the base and on every document of the deck, in
    /// place of the one before it about the same subject: what is told of
    /// the settings is true of all of them, and the one on top may not be the
    /// one that is on top when the reader looks at the line next.
    pub(crate) fn warn_everywhere(&mut self, warning: &Diagnostic, now: Instant) {
        let documents = std::iter::once(&mut self.base).chain(self.deck.documents_mut());
        for document in documents {
            document.warn_again(warning.clone(), now);
        }
    }

    /// Takes the warning about `subject` with `code` back from the base and
    /// from every document of the deck.
    pub(crate) fn take_back_everywhere(&mut self, code: Code, subject: &str, now: Instant) {
        let documents = std::iter::once(&mut self.base).chain(self.deck.documents_mut());
        for document in documents {
            document.take_back(code, subject, now);
        }
    }

    /// A view is opened over the document on top: the animations under it
    /// stop, and the builds of frames it waits for are given up, and its
    /// state, with `warnings` told at `now` after what is told of the
    /// settings, goes on the deck. Gives the commands that stop the
    /// animations, for the loop to send.
    pub(crate) fn push_view(
        &mut self,
        view: ViewId,
        warnings: Vec<Diagnostic>,
        now: Instant,
    ) -> Vec<Command> {
        let below = doc!(self);
        let mut commands = below.animation.stop();
        commands.extend(below.animation.pending());
        below.deferred.clear();
        let mut document = DocumentState::new(view, self.animator());
        // What is told of the settings is true of every view; the base has
        // it, as `warn_everywhere` tells it there.
        let mut told: Vec<Diagnostic> = (self.base.warnings.iter())
            .filter(|warning| settings_change::is_told(warning))
            .cloned()
            .collect();
        told.extend(warnings);
        document.warn(told, now);
        // The view has a bar of its own, and starts with the focus in the document.
        self.key_area = Role::Document;
        self.deck.push_document(Box::new(document));
        commands
    }

    /// The reader goes back to `view`, or to the base when it is the base:
    /// the documents above it leave the deck. Gives their views, the one
    /// that was on top first.
    pub(crate) fn back_to(&mut self, view: ViewId) -> Vec<ViewId> {
        let target = (view != self.base.view).then_some(view);
        // The view that was left had the focus in its bar, perhaps.
        self.key_area = Role::Document;
        let gone = self.deck.back_to(target);
        gone.into_iter().map(|document| document.view).collect()
    }

    /// The lines a sticky row covers, as `files` say: none unless the reader
    /// asked for the sticky row, and then the view acts as it did without.
    pub(crate) fn covers(&self, files: &crate::session::files::Files) -> Vec<Range<usize>> {
        match self.sticky_header {
            true => files.covers(),
            false => Vec::new(),
        }
    }

    /// The view of a new layout, of lines with these `heights` and this
    /// map, in a window of `rows`, and whether the layout is `whole` or goes
    /// on: `view` as it was, kept in its place,
    /// or a new one when there was none. After a reload the view stays on
    /// the block it was on, and following on auto moves on from there to a
    /// change, whose lines are tinted at `now` when the colours allow it.
    /// The view has a sticky row over its top where `covers` say, and goes no
    /// further down than line `stop`, when there is one.
    pub(crate) fn view_for(
        &mut self,
        view: Option<View>,
        (heights, (lines, map), (rows, whole)): Laid,
        (tintable, now): (bool, Instant),
        (covers, stop): (Vec<Range<usize>>, Option<usize>),
    ) -> View {
        let doc = doc!(self);
        let need = (doc.edition.as_ref())
            .zip(doc.next.need.take())
            .and_then(|(edition, held)| held.get(edition).cloned());
        let Some(old) = view else {
            let mut view = View::new(heights, rows).covering(covers);
            view.stop_at(stop);
            view.set_whole(whole);
            return view;
        };
        let same_content = std::mem::take(&mut doc.next.keep_top);
        let waited_on_page = std::mem::take(&mut doc.next.on_page);
        let anchor = (doc.edition.as_ref())
            .zip(doc.next.anchor.take())
            .and_then(|(edition, held)| held.get(edition).cloned());
        // Without an anchor, as in a step test that did not lay the
        // document out through the pager, the top line stays the same line.
        let mut view = View::at(heights.clone(), rows, old.top()).covering(covers);
        view.stop_at(stop);
        view.set_whole(whole);
        if let Some(anchor) = anchor {
            // A blank line at the top stays there.
            view.restore(&anchor, map, true);
        }
        let put = view.top();
        // A jump the layout was still reaching names a place, which the old
        // lines do not say: it goes on in the new one, and ends here when
        // that is whole, as it will not be laid out further.
        let seen = Seen { map, lines };
        // Whether the view is where the wait goes, or is still on its way.
        let mut came = true;
        if let Some(need) = &need {
            match whole {
                true => came = land(&mut view, need, seen),
                false => view.carry(need.clone()),
            }
        }
        doc.put_at(&view, put, need.as_ref().filter(|_| came));
        if same_content {
            doc.drop_pushed_end(&view, lines.len());
        }
        // The band of a place jumped to is scrolled to it once it has lines:
        // a whole layout does not go on to do it.
        if let Some(edition) = &doc.edition {
            doc.bands_moved |= doc.bands.show_waiting(edition, (map, lines));
        }
        let Some(changes) = doc.next.changes.take() else {
            return view;
        };
        // Following on auto moves on from the place kept to a change, but not
        // in a PDF, whose pages say nothing of what changed but their number
        // and size: the reader's place in its pages is kept.
        let Some(edition) = &doc.edition else {
            return view;
        };
        if self.follow.mode != settings::Follow::Auto || doc.on_page() || waited_on_page {
            return view;
        }
        let align = Align::new(0, &changes, &edition.text);
        let ranges = changes::ranges(0, &changes, &align, &edition.text);
        let rows = |range: &Range<Pos>| {
            let lines = seen.shown(range).map(|(_, lines)| lines);
            lines.map_or(0, |lines| heights[lines].iter().sum())
        };
        let Some(change) = changes::choose(&ranges, rows, self.jump) else {
            return view;
        };
        let bands = (&mut doc.bands, edition);
        let top = view.top();
        // A change the layout has not laid out has no lines to go to yet, and
        // is kept without them, to be tinted when it has some.
        if let Err(why) = reveal(change, Show::Change, seen, &mut view, bands)
            && why != Hidden::NotLaidOut
        {
            return view;
        }
        // Following moved the reader: the place kept is where they were, and
        // the next layout would jump back to it.
        if view.top() != top {
            doc.place = None;
        }
        // The tint is of what the change is of the document: a removal has
        // no lines to tint, and the colours may not allow a tint at all. Its
        // lines are found by `lay_out`, for this layout and each after it.
        if tintable && change.start < change.end && seen.shows(change) {
            doc.changed = Some(Changed {
                at: now,
                range: Held::new(edition, change.clone()),
            });
        }
        view
    }

    /// Keeps the last cell size answer among the keys a read still has
    /// behind a key that ends the frame. The other keys behind it are
    /// dropped, but the answer says what the terminal is, so the next layout
    /// applies it.
    pub(crate) fn keep_answer(&mut self, rest: &[Key]) {
        let last = rest.iter().rev().find_map(|key| match key {
            Key::CellSize(width, height) => Some((*width, *height)),
            _ => None,
        });
        self.cell = last.or(self.cell);
    }

    /// Takes what a drag of the contents bar's border needs from the keys
    /// `rest` of a read that a layout ended: where the pointer was last
    /// while the button was held, and whether it was let go. The layout
    /// that is pending reads the width when it is made, so one layout serves
    /// all of them.
    pub(crate) fn keep_drag(&mut self, rest: &[Key], columns: u16) {
        for key in rest {
            match key {
                // The help holds the pointer: its motion is not the border's.
                Key::Drag { column, .. }
                    if self.sidebar.dragging && self.deck.panel().is_none() =>
                {
                    self.sidebar.drag(*column, columns);
                }
                Key::Click { .. } | Key::Release { .. } => self.end_drag(*key),
                _ => {}
            }
        }
    }

    /// The reader is at rest from `now` on: the view is checked [`REST`]
    /// later, unless something moves it before.
    pub(crate) fn rest_from(&mut self, now: Instant) {
        self.rest = Some(now + REST);
    }

    /// Whether the rest time has come at `now`, which it does only once.
    pub(crate) fn rested(&mut self, now: Instant) -> bool {
        let due = self.rest.is_some_and(|rest| now >= rest);
        if due {
            self.rest = None;
        }
        due
    }

    /// Does what `key`, pressed at `now`, asks in `layout` of a pager that
    /// is `run`, and tells what is left for the loop to do, if anything.
    pub(crate) fn press(
        &mut self,
        key: Key,
        now: Instant,
        layout: &mut Layout,
        run: &Run,
    ) -> Vec<Effect> {
        let effects = self.pressed(key, now, layout, run);
        self.settle_click();
        effects
    }

    /// [`State::press`] before the selection is matched to the message.
    fn pressed(&mut self, key: Key, now: Instant, layout: &mut Layout, run: &Run) -> Vec<Effect> {
        self.end_drag(key);
        if self.panel_pointer(key, layout) {
            return Vec::new();
        }
        let mut action = commands::action(key);
        // A click and the wheels act on the band under them; the wheel with
        // Shift away from a band falls back to a move, and with Ctrl in
        // reading mode to the zoom. The help and the prompt hold the
        // pointer, so there it does nothing.
        if let Some(pointer) = action.filter(|action| action.is_pointer()) {
            match self.pointed(pointer, now, layout) {
                Ok(effect) => return effect,
                Err(fallback) => action = Some(fallback),
            }
        }
        // Motion and the button let go drag the contents bar's border, when
        // it was pressed; any other mouse event does nothing at all.
        if matches!(key, Key::Mouse | Key::Drag { .. } | Key::Release { .. }) {
            return self.dragged(key, layout);
        }
        self.nowhere = false;
        self.told = None;
        self.click_selection_at_key(action, layout);
        if let Some(effects) = self.first_answer(action, layout) {
            return effects;
        }
        // A card on the deck answers the key first. The key after a colon
        // is a command's. A lone document has no files to move between, so
        // after its colon only the commands that are not about files act,
        // and any other key acts as it would alone: `:n` is `n`, and
        // Ctrl+C quits.
        let several = layout.status.files.several();
        let colon = matches!(self.deck.top(), Some(Card::Colon));
        let routed = match self.offer(key, layout) {
            Ok(routed) => routed,
            Err(effects) => return effects,
        };
        match routed {
            Routed::Taken if colon && !several && !self.deck.number_open() => {}
            Routed::Taken => return Vec::new(),
            Routed::Find(term) => {
                // The reader chose the document by searching it.
                self.key_area = Role::Document;
                return self.find(&term, now, layout);
            }
            Routed::Act(card_action) if colon && !several => {
                action = card_action
                    .filter(|action| !action.is_file_move())
                    .or(action);
            }
            Routed::Act(card_action) => action = card_action,
            Routed::Scroll(motion) => {
                if let (Some(help), Some(panel)) = (self.deck.panel_mut(), layout.panel) {
                    help.scroll(motion, panel.len(), layout.view.rows());
                }
                return Vec::new();
            }
            // The colon, like the help and the prompt, needs the status line.
            Routed::Document if key == commands::COMMAND && layout.status.bar => {
                self.deck.open(Card::Colon);
                return Vec::new();
            }
            Routed::Document => {}
        }
        match action {
            Some(Action::Quit) => return vec![Effect::Quit],
            // Enter copies the link selected on the screen, and otherwise
            // goes down a line.
            Some(Action::Enter) => match self.enter(layout, now) {
                Some(effects) => return effects,
                None => layout.view.scroll(Motion::Down(1)),
            },
            Some(Action::Move(motion)) => {
                // Also where the view is at that end and does not move.
                if matches!(motion, Motion::Start | Motion::End) {
                    self.stays();
                }
                self.travel(motion, layout);
            }
            // The help and the prompt need a row besides the status line's.
            Some(Action::Help | Action::Search) if !layout.status.bar => {}
            // The document stays where it is while the help is laid out.
            Some(Action::Help) => {
                self.deck.open(Card::help(self.help_topic(layout)));
                doc!(self).next.keep_top = true;
                return vec![Effect::Relayout { lines: Lines::Same }];
            }
            Some(Action::Search) => self.deck.open(Card::Prompt(Prompt::default())),
            Some(Action::GoTo(number)) => return self.go_to_number(number, layout, now),
            Some(Action::Next) => return self.step(Search::forward, now, layout),
            Some(Action::Previous) => return self.step(Search::backward, now, layout),
            Some(Action::NextFile) => self.step_file(true, layout),
            Some(Action::PreviousFile) => self.step_file(false, layout),
            Some(Action::Reload) => return self.reload(layout, run, now),
            Some(Action::Edit) => return self.edit(layout),
            // As `less` repaints, also the images, which the terminal may
            // have lost.
            Some(Action::Redraw) => return self.redraw(run),
            Some(Action::Follow) => self.cycle_follow(run),
            Some(Action::Reading) => return self.reading(run),
            Some(Action::Pause) => return self.pause(now, layout),
            Some(Action::Copy) => return self.copy(layout, now),
            Some(Action::Wide) => return self.flip_wide(),
            Some(Action::Snap) => return self.flip_snap(now),
            Some(Action::FitPage) => return self.zoom_to_page(layout, now),
            Some(Action::Zoom(to)) => return self.step_zoom(to, layout, run, now),
            Some(Action::Widths) => return self.widths(layout, now),
            Some(Action::Background) => return self.flip_background(),
            Some(Action::PdfLinks) => return self.cycle_pdf_links(run, now),
            Some(Action::Sideways(step)) => self.sideways(step, layout),
            Some(Action::SelectLink { back }) => self.select_stop(layout, back),
            Some(Action::Back) => return self.back(layout),
            Some(Action::Forward) => return self.forward(layout, now),
            Some(
                action @ (Action::ToggleContents | Action::FocusContents | Action::FocusDocument),
            ) => return self.contents_action(action, layout),
            // Answered above, or in `pointed`.
            Some(Action::Dismiss | Action::Bar | Action::Suspend) | None => {}
            Some(Action::Click { .. } | Action::Scroll { .. } | Action::Wheel { .. }) => {}
        }
        Vec::new()
    }

    /// What the key that asks `action` does to a click's selection, before
    /// it is answered: it goes with its message, unless the key uses or
    /// moves it, which Enter and `c` do only to a block on the screen. Esc
    /// takes any selection itself.
    fn click_selection_at_key(&mut self, action: Option<Action>, layout: &Layout) {
        match action {
            Some(Action::SelectLink { .. }) => doc!(self).stop_selection.keep(),
            Some(Action::Enter | Action::Copy) if doc!(self).stop_on_screen(layout).is_some() => {
                doc!(self).stop_selection.keep();
            }
            Some(Action::Dismiss) => {}
            _ => self.settle_click(),
        }
    }

    /// Scrolls a wide block sideways, as the bands of the layout allow.
    fn sideways(&mut self, step: crate::session::bands::Step, layout: &Layout) {
        let doc = doc!(self);
        if let Some(edition) = &doc.edition {
            let shown = layout.map;
            doc.bands_moved |= doc.bands.scroll(edition, shown, step);
        }
    }

    /// Answers Enter on the stop selected on the screen: an animation
    /// starts or stops, a link to a place in a file shown goes there, a
    /// link to a Markdown file that is not shown opens it as a view, and
    /// the address of any other link is copied, and a block of code is copied
    /// (`copy_code.rs`). `None` when no stop is selected on the screen, so
    /// that Enter goes down a line.
    fn enter(&mut self, layout: &mut Layout, now: Instant) -> Option<Vec<Effect>> {
        let doc = doc!(self);
        let at = doc.stop_on_screen(layout)?;
        Some(match at.stop.kind {
            Kind::Code => self.copy_stop(at, now),
            Kind::Picture { key, .. } => self.press_animation(&key, now),
            Kind::Link { url, goes, .. } => {
                let from = at.stop.range.start.file;
                let paths = doc
                    .edition
                    .as_ref()
                    .map_or(&[][..], |edition| edition.paths());
                match follow::follow((&url, &goes), from, paths) {
                    follow::Follow::Copy(address) => self.send(address, "link copied", None, now),
                    follow::Follow::Jump { file, id } => {
                        self.go_to_target((file, id.as_deref()), from, layout);
                        Vec::new()
                    }
                    follow::Follow::Open { path, id } => self.open((path, id), from, layout, now),
                    follow::Follow::Page(page) => self.jump_to_page(page, layout),
                }
            }
        })
    }

    /// Follows the link at column `column`, counted from 1, of line `line`,
    /// as Enter follows a link selected: the link is selected and the
    /// answer is Enter's. `None` when no link is there.
    fn click_link(
        &mut self,
        line: usize,
        column: u16,
        layout: &mut Layout,
        now: Instant,
    ) -> Option<Vec<Effect>> {
        let doc = doc!(self);
        let edition = doc.edition.as_ref()?;
        let seen = layout.seen();
        let place = (seen.map).link_hit(seen.lines, line, usize::from(column).checked_sub(1)?)?;
        let at = (doc.stops(layout).into_iter()).find(|at| {
            matches!(at.stop.kind, Kind::Link { .. }) && at.stop.range.contains(&place)
        })?;
        doc.stop_selection.select(Held::new(edition, at.stop.range));
        self.enter(layout, now)
    }

    /// Starts or stops the animation on line `line`, as a click there does.
    /// `None` when no animation is on the line, or the click does nothing to
    /// it.
    fn click_animation(
        &mut self,
        line: usize,
        layout: &mut Layout,
        now: Instant,
    ) -> Option<Vec<Effect>> {
        let key = (doc!(self).stops(layout).into_iter()).find_map(|at| match at.stop.kind {
            Kind::Picture { key, .. }
                if (at.lines.as_ref()).is_some_and(|lines| lines.contains(&line)) =>
            {
                Some(key)
            }
            _ => None,
        })?;
        let effects = self.press_animation(&key, now);
        (!effects.is_empty()).then_some(effects)
    }

    /// Moves the view to the place named `id` in file `file`, as a browser
    /// goes to an anchor: the place is on the top line. Without an `id`
    /// it goes to the start of the file. The place the reader left is
    /// added to the history once the view got there; where it cannot go,
    /// the status line tells why and the view stays.
    pub(super) fn go_to_target(
        &mut self,
        (file, id): (usize, Option<&str>),
        from: usize,
        layout: &mut Layout,
    ) {
        let Some(back) = self.here(from, layout) else {
            return;
        };
        match self.move_to((file, id), layout) {
            // A jump ends the reader's own scroll of the bar, also when the
            // view stays on the same line.
            Ok(()) => doc!(self).bar.clear_free_scroll(),
            Err(Missing::Named) => {
                let several = layout.status.files.several();
                let id = id.unwrap_or_default();
                let place = match several {
                    true => format!(" in {}", layout.status.files.name(file)),
                    false => " here".to_owned(),
                };
                self.told = Some(Told::new(format!("no #{id}{place}")));
                return;
            }
            Err(Missing::Shown) => {
                let id = id.unwrap_or_default();
                self.told = Some(Told::new(format!("#{id} is not shown")));
                return;
            }
        }
        self.history.push(back);
    }

    /// Moves the view to the place named `id` in file `file`, or to the start
    /// of the file without an `id`, without a place in the history: the
    /// contents bar's preview moves the view so, and Enter then adds the
    /// place the reader left.
    pub(super) fn move_to(
        &mut self,
        (file, id): (usize, Option<&str>),
        layout: &mut Layout,
    ) -> Result<(), Missing> {
        let Some(id) = id else {
            match layout.status.files.several() {
                true => go_to_file(file, layout),
                false => layout.view.go_to(0),
            }
            self.arrived(file, layout);
            return Ok(());
        };
        self.reach(file, id, layout)
    }

    /// Brings the view to the place named `id` in file `file`, on its top
    /// line, and says why it cannot when it cannot.
    fn reach(&mut self, file: usize, id: &str, layout: &mut Layout) -> Result<(), Missing> {
        let doc = doc!(self);
        let edition = doc.edition.as_ref().ok_or(Missing::Named)?;
        let named = edition.targets.named(file, id).ok_or(Missing::Named)?;
        let range = named.range.clone();
        // No other kind of `Hidden` reaches this today: a named range is
        // a heading or an HTML block, whole, a heading inside an HTML
        // block, or an empty place in a text, and the lines show
        // those also when a heading is drawn as an image
        // (`a_heading_drawn_as_an_image_is_a_target_too`) or an
        // `<a id>` is in the alt text of a picture. The branch keeps
        // the view and the history as they are if one does.
        (self.move_to_range(file, &range, layout)).map_err(|_| Missing::Shown)
    }

    /// Brings the view to `range` of file `file`, on its top line, and says
    /// why it cannot when it cannot. A layout that is not whole goes on to the
    /// place, and the view with it.
    pub(super) fn move_to_range(
        &mut self,
        file: usize,
        range: &Range<Pos>,
        layout: &mut Layout,
    ) -> Result<(), Hidden> {
        let doc = doc!(self);
        if let Some(edition) = &doc.edition {
            let bands = (&mut doc.bands, edition);
            let seen = Seen {
                map: layout.map,
                lines: layout.lines,
            };
            match reveal(range, Show::Top, seen, layout.view, bands) {
                Ok(scrolled) => doc.bands_moved |= scrolled,
                Err(Hidden::NotLaidOut) => {}
                Err(why) => return Err(why),
            }
        }
        self.arrived(file, layout);
        Ok(())
    }

    /// What a jump to a place in file `file` leaves behind it: no selected
    /// link, and the file the reader went to, with the top it keeps (none
    /// while the view waits for the place).
    pub(super) fn arrived(&mut self, file: usize, layout: &Layout) {
        // As in a browser, Tab goes on from the target, not from the link
        // that was followed: the first stop on the screen is the next.
        let doc = doc!(self);
        doc.stop_selection.clear();
        // Nor is a place kept for the next layout, as Esc from a preview
        // keeps one: this is where the reader is now.
        doc.place = None;
        if layout.status.files.several() {
            doc.went_to(file, layout.view);
        }
    }

    /// Answers Enter on a link to a Markdown file that is not shown: the
    /// reader sees that the pager is busy, as with `r`, and the loop opens
    /// the file between layouts. The place the reader leaves comes with
    /// it, and is added to the history once the view is open.
    fn open(
        &mut self,
        (path, id): (PathBuf, Option<String>),
        from: usize,
        layout: &Layout,
        now: Instant,
    ) -> Vec<Effect> {
        let Some(back) = self.here(from, layout) else {
            return Vec::new();
        };
        let opening = Opening {
            path,
            id,
            at: None,
            forward: false,
            back,
        };
        self.opening(opening, layout, now)
    }

    /// Answers going forward: opens again the file that going back left
    /// last, at the place it was left at, as following a link to it does.
    /// Nothing happens when no file is left to go forward to.
    fn forward(&mut self, layout: &mut Layout, now: Instant) -> Vec<Effect> {
        // A view of several files has the file that is at its top.
        let from = layout.status.files.at(layout.view.top()).unwrap_or(0);
        let Some(back) = self.here(from, layout) else {
            return Vec::new();
        };
        let Some(Ahead { path, place }) = self.ahead.pop() else {
            return Vec::new();
        };
        let opening = Opening {
            path,
            id: None,
            at: place,
            forward: true,
            back,
        };
        self.opening(opening, layout, now)
    }

    /// Where the reader is in file `from` of the view on top, as a place to
    /// come back to: on a page of a PDF the place in its pages, which a
    /// layout with the page standing in or at another zoom puts back on it,
    /// and elsewhere the view's anchor. While the view waits for a place, it
    /// is the place it goes to.
    pub(super) fn here(&self, from: usize, layout: &Layout) -> Option<Back> {
        let doc = self.deck.document().unwrap_or(&self.base);
        let edition = doc.edition.as_ref()?;
        // A view that waits for a place is read as that place, and one that
        // waits for the end has kept the end as its place.
        let aims = layout.view.waits_for_place();
        let place = match doc
            .place_held(layout)
            .filter(|page| page.value().is_on_page() && !aims)
        {
            Some(page) => Spot::Page(page),
            None => Spot::Anchor(Held::new(edition, layout.view.aim(layout.map))),
        };
        Some(Back {
            view: doc.view,
            file: from,
            place,
        })
    }

    /// Tells that the pager is busy and asks the loop to open `opening`.
    fn opening(&mut self, opening: Opening, layout: &Layout, now: Instant) -> Vec<Effect> {
        self.told = Some(Told::new(format!("opening {}…", opening.path.display())));
        let frame = layout.frame(self, now);
        vec![
            Effect::Draw(Rc::new(frame), None),
            Effect::Turn(Turn::Open(Box::new(opening))),
        ]
    }

    /// The loop tried to open the view of `opening`: the view is on the
    /// deck and the place to come back to is in the history, or the status
    /// line tells why not, with nothing added.
    pub(crate) fn opened(&mut self, opening: Opening, result: Result<ViewId, String>) {
        match result {
            Ok(_) => {
                self.told = None;
                self.history.push(opening.back);
                // A link goes on from here: what was ahead is no more.
                if !opening.forward {
                    self.ahead.clear();
                }
                let doc = doc!(self);
                doc.arrive = opening.id;
                doc.arrive_at = opening.at;
            }
            Err(why) => {
                // What is left to go forward to was ahead of the file that
                // would not open: the reader has not come to it in order.
                if opening.forward {
                    self.ahead.clear();
                }
                let path = opening.path.display();
                self.told = Some(Told::new(format!("cannot open {path}: {why}")));
            }
        }
    }

    /// The loop went back to a view, where `place` says when the history
    /// had it: the next layout puts the view there, on the line it was
    /// on, also when that is a blank one between blocks.
    pub(crate) fn returned(&mut self, place: Option<Held<Anchor>>) {
        if place.is_some() {
            let doc = doc!(self);
            doc.next.anchor = place;
            doc.next.keep_top = true;
            // The history's place is not the one the reader was at here.
            doc.place = None;
        }
    }

    /// The first layout of a view that a link opened at `id`: the place is
    /// on the top line. What is not there is told, and the view stays at
    /// the start. The place the reader left was added when the view opened.
    pub(crate) fn arrive(&mut self, id: &str, layout: &mut Layout) {
        let name = layout.status.name;
        match self.reach(0, id, layout) {
            Ok(()) => {}
            Err(Missing::Named) => self.told = Some(Told::new(format!("no #{id} in {name}"))),
            Err(Missing::Shown) => self.told = Some(Told::new(format!("#{id} is not shown"))),
        }
    }

    /// Answers Backspace: goes back to the place the last jump was made
    /// from, in this view or in one below, and tells when there is none. A
    /// place in another view is the loop's to go to.
    fn back(&mut self, layout: &mut Layout) -> Vec<Effect> {
        let top = doc!(self).view;
        let mut passed = Vec::new();
        // A place of a view that is no more on the deck is passed over.
        while let Some(back) = self.history.pop() {
            if back.view == top {
                return self.back_here(back.place, layout);
            }
            if back.view == self.base.view || self.deck.holds(back.view) {
                let left = self.leaving(back.view, &passed, layout);
                let place = Some(back.place.anchor());
                let view = back.view;
                return vec![Effect::Turn(Turn::Back(Return { view, place, left }))];
            }
            passed.push(back);
        }
        // The history has run out, as it does when it keeps the last
        // hundred: an opened view goes back to the view below.
        if self.deck.document().is_some() {
            let view = self.deck.view_below().unwrap_or(self.base.view);
            let left = self.leaving(view, &passed, layout);
            let back = Return {
                view,
                place: None,
                left,
            };
            return vec![Effect::Turn(Turn::Back(back))];
        }
        self.told = Some(Told::new("nothing to go back to"));
        Vec::new()
    }

    /// The views that going back to `target` closes, the one on top first,
    /// and where each was left: the view on top where it is now, a view
    /// under it at the place the link to the next view was followed from,
    /// which is the last of `passed`, the places taken off the history, that
    /// is of it.
    fn leaving(&self, target: ViewId, passed: &[Back], layout: &Layout) -> Vec<Left> {
        let base = self.base.view;
        let views: Vec<ViewId> = self.deck.views(base).collect();
        let Some(at) = views.iter().position(|&view| view == target) else {
            return Vec::new();
        };
        let top = views.len() - 1;
        (at + 1..views.len())
            .rev()
            .map(|index| {
                let view = views[index];
                let place = match index == top {
                    true => Some(layout.view.anchor(layout.map, false)),
                    false => passed
                        .iter()
                        .find(|back| back.view == view)
                        .map(|back| back.place.anchor().value().clone()),
                };
                Left { view, place }
            })
            .collect()
    }

    /// The loop closed the views of `left`: their files are where going
    /// forward goes, the one nearest the view the reader came back to
    /// last.
    pub(crate) fn went_back(&mut self, left: impl IntoIterator<Item = Ahead>) {
        self.ahead.extend(left);
    }

    /// Goes back to `place` in the view on top, for Backspace.
    fn back_here(&mut self, place: Spot, layout: &mut Layout) -> Vec<Effect> {
        let on_page = matches!(place, Spot::Page(_));
        match self.put_place(place, layout) {
            Some(effects) => {
                let doc = doc!(self);
                if on_page {
                    doc.bar.leave_reached();
                }
                doc.went = None;
                doc.bar.clear_free_scroll();
                effects
            }
            None => {
                self.told = Some(Told::new("nothing to go back to"));
                Vec::new()
            }
        }
    }

    /// Puts the view at `place`, where the reader was in this view: an anchor
    /// in the layout on the screen, and the reader's place on a page of a PDF
    /// in the next layout, which shows the page at the place as `v` does, so
    /// that the effects ask for it. The view is settled first, so a `G` that
    /// waits does not win over it. `None` when the place is gone.
    pub(super) fn put_place(&mut self, place: Spot, layout: &mut Layout) -> Option<Vec<Effect>> {
        let doc = doc!(self);
        match place {
            Spot::Anchor(held) => {
                let anchor = doc.edition.as_ref().and_then(|edition| held.get(edition));
                anchor.map(|anchor| {
                    layout.view.restore(anchor, layout.map, true);
                    doc.go_back_to(&held, layout);
                    Vec::new()
                })
            }
            Spot::Page(held) => {
                let page = doc
                    .edition
                    .as_ref()
                    .and_then(|edition| held.get(edition))
                    .cloned();
                page.map(|mut page| {
                    // A move: a `G` that still waits for pages is done waiting.
                    layout.view.settled();
                    page.put(layout.view, layout.view.top());
                    doc.place = Some(held.map(|_| page));
                    doc.bar.note_move();
                    vec![Effect::Relayout {
                        lines: Lines::Pictures,
                    }]
                })
            }
        }
    }

    /// Answers Tab, or Shift+Tab when `back`: selects the next stop, shows
    /// it whole and scrolls the band it is in to it.
    fn select_stop(&mut self, layout: &mut Layout, back: bool) {
        let doc = doc!(self);
        let all = doc.stops(layout);
        let Some(edition) = &doc.edition else {
            return;
        };
        let visible = layout.view.uncovered();
        doc.stop_selection.select_next(edition, &all, visible, back);
        let stop = (doc.stop_selection.selected(edition, &all)).map(|at| at.stop.clone());
        if let Some(stop) = stop {
            doc.show_stop(&stop.range, stop.kind.show(), layout);
        }
    }

    /// Answers `r`: the reader sees that the pager is busy before it is,
    /// as the frame says it is reading.
    fn reload(&mut self, layout: &Layout, run: &Run, now: Instant) -> Vec<Effect> {
        if !run.can_reload {
            self.told = Some(Told::new("nothing to reload"));
            return Vec::new();
        }
        self.told = Some(Told::new(RELOADING));
        let frame = layout.frame(self, now);
        // The columns of a long table are fitted to all the rows read.
        vec![
            Effect::Draw(Rc::new(frame), None),
            Effect::Widths,
            Effect::Reload { answer: false },
        ]
    }

    /// Answers `:w`: the columns of the long tables are fitted to all their
    /// rows. The reader sees that the pager is busy before it is.
    fn widths(&mut self, layout: &Layout, now: Instant) -> Vec<Effect> {
        // Reading mode lays every table out whole.
        if layout.status.reading {
            self.told = Some(Told::fading("nothing to fit in reading mode", now));
            return Vec::new();
        }
        self.told = Some(Told::fading("fitting the columns to every row…", now));
        let frame = layout.frame(self, now);
        vec![
            Effect::Draw(Rc::new(frame), None),
            Effect::Widths,
            Effect::Relayout { lines: Lines::Anew },
        ]
    }

    /// Answers `p`: the animation selected, link or not, starts or stops.
    fn pause(&mut self, now: Instant, layout: &mut Layout) -> Vec<Effect> {
        let doc = doc!(self);
        let selected = doc.stop_on_screen(layout);
        let key = match selected.map(|found| (found.stop.kind, found.lines)) {
            Some((Kind::Picture { key, .. }, _)) => Some(key),
            // A picture in a link: the link is the stop, and the animation
            // is on its lines.
            Some((Kind::Link { .. }, lines)) => (lines.and_then(|lines| layout.lines.get(lines)))
                .and_then(|lines| (animation::keys_in(lines, &doc.animation).into_iter()).next()),
            // Nothing selected, or a block of code, which is no picture: the
            // first animation on the screen, or else the one the pill tells
            // of, which the window then goes to.
            Some((Kind::Code, _)) | None => {
                let lines = layout
                    .lines
                    .get(layout.view.uncovered())
                    .unwrap_or_default();
                match animation::keys_in(lines, &doc.animation).into_iter().next() {
                    Some(key) => Some(key),
                    None => self.go_to_pill(layout),
                }
            }
        };
        match key {
            Some(key) => self.press_animation(&key, now),
            None => {
                self.told = Some(Told::fading("Tab selects an animation first", now));
                Vec::new()
            }
        }
    }

    /// The file of the base view that the link was followed in, which
    /// opened the views over it: the file kept with the last place of the
    /// base in the history. `None` when there is none.
    pub(crate) fn base_file(&self) -> Option<usize> {
        Some(self.history.last_of(self.base.view)?.file)
    }

    /// Answers a click at column `column`, counted from 1, of the status
    /// line when it tells a path of views: a click on a name below the last
    /// goes back to that view, as Backspace pressed again and again would;
    /// one on the last name does nothing. `None` for a click that is on no
    /// name.
    fn click_path(
        &mut self,
        column: u16,
        layout: &mut Layout,
        now: Instant,
    ) -> Option<Vec<Effect>> {
        let base = self.base.view;
        let views: Vec<ViewId> = self.deck.views(base).collect();
        // What is drawn tells the names, whatever it left out for room.
        let names = layout.frame(self, now).path;
        let column = usize::from(column);
        let at = names.iter().find(|name| name.cells.contains(&column))?.view;
        let target = *views.get(at)?;
        if at + 1 == views.len() {
            return Some(Vec::new());
        }
        // The place is the one Backspace would come to: the history is
        // taken off down to the first place of that view, and what the views
        // above it had is passed over.
        let mut place = None;
        let mut passed = Vec::new();
        while let Some(back) = self.history.pop() {
            if back.view == target {
                place = Some(back.place.anchor());
                break;
            }
            passed.push(back);
        }
        let left = self.leaving(target, &passed, layout);
        let back = Return {
            view: target,
            place,
            left,
        };
        Some(vec![Effect::Turn(Turn::Back(back))])
    }

    /// Scrolls to the picture of the animation the pill tells of, and selects
    /// it: the animation, if there is one.
    fn go_to_pill(&mut self, layout: &mut Layout) -> Option<crate::typeset::images::ImageKey> {
        let doc = doc!(self);
        let key = doc.animation.last()?.clone();
        let line = animation::first_line_of(layout.lines, &doc.animation, &key)?;
        let all = doc.stops(layout);
        let range = doc.edition.as_ref().and_then(|edition| {
            let selected = doc
                .stop_selection
                .select_picture(edition, &all, (line, &key));
            let at = doc
                .stop_selection
                .selected(edition, &all)
                .filter(|_| selected)?;
            Some(at.stop.range.clone())
        });
        match (range, &doc.edition) {
            (Some(range), Some(edition)) => {
                let seen = Seen {
                    map: layout.map,
                    lines: layout.lines,
                };
                let bands = (&mut doc.bands, edition);
                let shown = reveal(&range, Show::Line, seen, layout.view, bands);
                doc.bands_moved |= shown == Ok(true);
            }
            _ => layout.view.reveal(line),
        }
        doc.animation.view_moved_to_a_picture();
        Some(key)
    }

    /// Starts the animation `key`, or stops it when it plays.
    fn press_animation(
        &mut self,
        key: &crate::typeset::images::ImageKey,
        now: Instant,
    ) -> Vec<Effect> {
        let (mut commands, did) = doc!(self).animation.press(key, now);
        commands.extend(doc!(self).animation.pending());
        self.told = Some(Told::fading(
            match did {
                Pause::Stopped => "stopped",
                Pause::Played => "playing",
                Pause::Nothing => "no animation there",
            },
            now,
        ));
        match commands.is_empty() {
            true => Vec::new(),
            false => vec![Effect::Animate(commands)],
        }
    }

    /// Answers Ctrl+L: as `less` repaints, the images are lost and drawn
    /// again. Where the adapter is placed by the pane's place
    /// (`Run::wants_place`), the pane may have moved without a word, so the
    /// place is asked again once the read's keys are taken.
    fn redraw(&mut self, run: &Run) -> Vec<Effect> {
        self.place |= run.wants_place();
        vec![Effect::Lose]
    }

    /// Answers the keys that come before the deck's cards: Escape closes the
    /// innermost thing open, and Ctrl+Z stops kiri, the help and the prompt
    /// open or not. `None` for any other action.
    fn first_answer(&mut self, action: Option<Action>, layout: &mut Layout) -> Option<Vec<Effect>> {
        match action {
            Some(Action::Dismiss) => Some(self.dismiss_key(layout)),
            Some(Action::Suspend) => Some(vec![Effect::Lend(Work::Stop)]),
            _ => None,
        }
    }

    /// Answers `E`: gives the terminal to the editor at the first line of the
    /// view that can be seen, in the file the status line names, or tells why that cannot be
    /// done, with nothing else.
    fn edit(&mut self, layout: &Layout) -> Vec<Effect> {
        let file = (self.document()).file_or_first(&layout.status.files, layout.view.top());
        // The line under a sticky file name is not seen.
        let top = layout.view.uncovered().start;
        let document = documents(layout.shown.content)[file];
        let edition = self.document().edition.as_ref();
        let path =
            (edition.and_then(|edition| edition.paths().get(file))).and_then(Option::as_deref);
        let kind = edition.map_or(FileKind::default(), |edition| edition.kind(file));
        let request = edit::request(
            self.editor.as_deref(),
            path,
            kind,
            document,
            (layout.map, top, file),
        );
        match request {
            Ok(edit) => vec![Effect::Lend(Work::Edit(edit))],
            Err(message) => {
                self.told = Some(Told::new(message));
                Vec::new()
            }
        }
    }

    /// Answers `M`: reading mode goes on or off. The loop loads what it
    /// shows that the text does not once it lays the document out again.
    fn reading(&mut self, run: &Run) -> Vec<Effect> {
        if !run.fine_images {
            self.told = Some(Told::new(NEEDS_IMAGES));
            return vec![Effect::Relayout { lines: Lines::Anew }];
        }
        vec![Effect::SwapReading, Effect::Relayout { lines: Lines::Anew }]
    }

    /// Switches wide blocks between wrapping and scrolling, and lays the
    /// document out again.
    fn flip_wide(&self) -> Vec<Effect> {
        vec![Effect::FlipWide, Effect::Relayout { lines: Lines::Anew }]
    }

    /// Answers `:s`: headings on whole rows in reading mode, or off them,
    /// and a word on the status line for a while about which it is now.
    fn flip_snap(&mut self, now: Instant) -> Vec<Effect> {
        self.snap = !self.snap;
        let said = if self.snap { "on" } else { "off" };
        self.told = Some(Told::fading(format!("headings on rows: {said}"), now));
        vec![
            Effect::SetSnap(self.snap),
            Effect::Relayout { lines: Lines::Anew },
        ]
    }

    /// Answers `z`, `Z` and `V`: reading mode's text and pictures, or the
    /// pages of a PDF, one step larger or smaller, or at 100 %, for the run.
    fn step_zoom(&mut self, to: ZoomTo, layout: &Layout, run: &Run, now: Instant) -> Vec<Effect> {
        if !self.can_zoom(layout, run) {
            return Vec::new();
        }
        let larger = to == ZoomTo::Larger;
        let zoom = match (to, layout.top_page()) {
            (ZoomTo::Normal, _) => DEFAULT_ZOOM,
            (_, Some((page, room))) => page_zoom_step(page.points(), room, larger),
            (_, None) => zoom_step(self.zoom, larger),
        };
        self.set_zoom(zoom, layout.top_page(), layout, now)
    }

    /// Whether a zoom is one the reader can see, and says why not when it is
    /// not. Text mode takes the zoom too, for when reading mode comes back;
    /// without images there is no reading mode. A PDF needs only pictures of
    /// any kind.
    fn can_zoom(&mut self, layout: &Layout, run: &Run) -> bool {
        let can = run.fine_images || layout.shown.pages.is_some();
        if !can {
            self.told = Some(Told::new(NEEDS_IMAGES));
        }
        can
    }

    /// Makes `zoom` the run's, with a word on the status line for a while
    /// about how large the document is now. On a PDF the word is of the page
    /// `said_of`, with a star when the window holds it below the zoom.
    pub(crate) fn set_zoom(
        &mut self,
        zoom: u16,
        said_of: Option<(&PdfPage, PageRoom)>,
        layout: &Layout,
        now: Instant,
    ) -> Vec<Effect> {
        self.zoom = zoom;
        let said = if let Some((page, room)) = said_of {
            zoom_said(page.points(), PageRoom { zoom, ..room })
        } else {
            let later = match layout.shows_zoom() {
                true => "",
                false => " (reading mode)",
            };
            zoom_words(zoom) + later
        };
        self.told = Some(Told::fading(said, now));
        vec![
            Effect::SetZoom(self.zoom),
            Effect::Relayout { lines: Lines::Anew },
        ]
    }

    /// Answers `A`: the next way of marking the links of a PDF, for this run,
    /// with a word for a moment; or that no PDF is in the run.
    fn cycle_pdf_links(&mut self, run: &Run, now: Instant) -> Vec<Effect> {
        if !run.pdf {
            self.told = Some(Told::new(NO_PDF_HERE));
            return Vec::new();
        }
        let next = match run.link_marks {
            LinkMarks::Off => LinkMarks::Document,
            LinkMarks::Document => LinkMarks::All,
            LinkMarks::All => LinkMarks::Off,
        };
        self.told = Some(Told::fading(format!("PDF links: {}", next.name()), now));
        vec![
            Effect::SetLinkMarks(next),
            Effect::Relayout { lines: Lines::Anew },
        ]
    }

    /// Answers `F`: the next way of following the document, or nothing to
    /// follow when there is no file to read again.
    fn cycle_follow(&mut self, run: &Run) {
        if !run.can_reload {
            self.told = Some(Told::new(NOTHING_TO_FOLLOW));
            return;
        }
        self.follow.mode = match self.follow.mode {
            settings::Follow::Off => settings::Follow::On,
            settings::Follow::On => settings::Follow::Auto,
            settings::Follow::Auto => settings::Follow::Off,
        };
        self.polls.forget_followed();
    }

    /// Offers `key` to the deck, then to the focused area: what is left of
    /// it for the document, or the effects the area answered it with.
    fn offer(&mut self, key: Key, layout: &mut Layout) -> Result<Routed, Vec<Effect>> {
        // What is left of a notch of the wheel is the document's, or the
        // help's: the keys that answer it have no place to look at.
        let key = commands::notch(key);
        match areas::route(&mut self.deck, self.key_area, key) {
            Route::Deck(routed) => Ok(routed),
            Route::Area(role) => match self.area_key(role, key, layout) {
                Some(effects) => Err(effects),
                None => Ok(Routed::Document),
            },
            Route::Document => Ok(Routed::Document),
        }
    }

    /// Answers `B`: the page's background colour on or off, when the
    /// terminal has told it.
    fn flip_background(&mut self) -> Vec<Effect> {
        if !self.background.known() {
            self.told = Some(Told::new(NO_BACKGROUND));
            return Vec::new();
        }
        let background = self.background.flip();
        vec![
            Effect::SetBackground(background),
            Effect::Relayout { lines: Lines::Anew },
        ]
    }

    /// The topic the help opens at: the one for what is on the screen.
    fn help_topic(&self, layout: &Layout) -> Topic {
        if self.key_area == Role::Contents && layout.status.contents > 0 {
            Topic::Contents
        } else if self.document().shown {
            Topic::Searching
        } else if self.document().stop_selection.selected.is_some() {
            Topic::Links
        } else if layout.status.files.several() {
            Topic::Files
        } else {
            Topic::Moving
        }
    }

    /// Answers Escape with `dismiss`, and when the contents bar gave the focus
    /// back, puts the view back where the focus came to the bar.
    fn dismiss_key(&mut self, layout: &mut Layout) -> Vec<Effect> {
        match self.dismiss() {
            true => self.restore_place(layout),
            false => Vec::new(),
        }
    }

    /// Answers Escape: closes what is open, the innermost first, and when
    /// nothing is open takes away the search's marks and the selected link.
    /// The jump mark, the colouring after a reload and `went` stay. Returns
    /// whether the contents bar gave the focus back to the document, which
    /// the caller then undoes the bar's preview for.
    pub(crate) fn dismiss(&mut self) -> bool {
        if self.deck.dismiss() {
            return false;
        }
        // The contents bar, when it has the focus, gives it back before
        // the document is asked to let go of its marks.
        if self.key_area != Role::Document {
            self.key_area = Role::Document;
            return true;
        }
        // The marks and the selection go first; with neither there to
        // go, the pill goes off the status line.
        let marked = std::mem::take(&mut doc!(self).shown);
        if marked {
            self.stop_search();
        }
        let selected = doc!(self).stop_selection.clear();
        if !marked && !selected {
            doc!(self).animation.hide_pill();
        }
        false
    }

    /// The left button's press, motion and release while a panel is open:
    /// the panel's bar and frame answer them, and a press outside the
    /// frame closes the panel and does nothing else. `false` for any
    /// other key, and with no panel open.
    fn panel_pointer(&mut self, key: Key, layout: &Layout) -> bool {
        let Some(shape) = layout.panel_shape().filter(|_| self.deck.panel().is_some()) else {
            return false;
        };
        let Some(help) = self.deck.panel_mut() else {
            return false;
        };
        match key {
            Key::Click { column, row } => {
                let at = (usize::from(column), usize::from(row));
                if help.press(&shape, at) == Pressed::Outside {
                    self.deck.dismiss();
                }
            }
            Key::Drag { row, .. } => help.drag(&shape, usize::from(row)),
            Key::Release { .. } => help.release(),
            _ => return false,
        }
        self.nowhere = false;
        self.told = None;
        true
    }

    /// A click or a notch of the wheel: the answer, or for the sideways
    /// wheel (the wheel with Shift) and the wheel away from a band the
    /// wheel's action, which is a zoom for Ctrl in reading mode. While the
    /// help or the prompt is open these do nothing here; the help's frame
    /// answers the left button first (`panel_pointer`).
    fn pointed(
        &mut self,
        action: Action,
        now: Instant,
        layout: &mut Layout,
    ) -> Result<Vec<Effect>, Action> {
        let areas = Areas::of(layout.window(), layout.status.docks());
        self.pointed_in(&areas, action, now, layout)
    }

    /// [`State::pointed`] with the window's areas as `areas` says.
    pub(crate) fn pointed_in(
        &mut self,
        areas: &Areas,
        action: Action,
        now: Instant,
        layout: &mut Layout,
    ) -> Result<Vec<Effect>, Action> {
        let through = self.deck.lets_pointer_through();
        // The area under the pointer answers; the document gets the
        // column and the row in its own area.
        let mut under = match action {
            Action::Click { column, row }
            | Action::Scroll { column, row, .. }
            | Action::Wheel { column, row, .. } => {
                areas.under(usize::from(column), usize::from(row))
            }
            _ => None,
        };
        let on_status = under.is_some_and(|under| under.role == Role::Status);
        // A click on a name of the path of views goes back to that view;
        // any other click on the status line, where the pill is, goes to
        // its picture.
        if on_status && through && matches!(action, Action::Click { .. }) {
            if let Action::Click { column, .. } = action
                && let Some(effects) = self.click_path(column, layout, now)
            {
                return Ok(effects);
            }
            self.go_to_pill(layout);
            return Ok(Vec::new());
        }
        // The sideways wheel on the status row beside the bar is the
        // document's, as it is on any row of it; over the bar's columns it
        // does nothing.
        let bar = areas.area(Role::Contents).map_or(0, |area| area.columns);
        if let Action::Wheel { column, .. } = action
            && on_status
            && usize::from(column) > bar
        {
            under = None;
        }
        if let Action::Scroll { down, ctrl, .. } = action {
            return self.wheeled((down, ctrl), (under, through), layout);
        }
        let moved = match action {
            _ if !through => false,
            Action::Click { .. } | Action::Wheel { .. }
                if under.is_some_and(|under| under.role != Role::Document) =>
            {
                // A click on the contents bar is its own; the sideways wheel
                // does nothing there. A pointer in no area goes to the
                // document, with the window's cell.
                return Ok(match (action, under) {
                    (Action::Click { .. }, Some(under)) => self.click_bar(under, layout),
                    _ => Vec::new(),
                });
            }
            Action::Click { column, row } => {
                // A click in the document chooses it; a view kept for Escape
                // goes, as the previewed place is the one the reader keeps.
                if self.key_area == Role::Contents {
                    doc!(self).bar.before = None;
                }
                self.key_area = Role::Document;
                let (column, row) = Self::in_area(under, column, row);
                let raw = Self::row_line(row, layout);
                let line = raw.filter(|line| layout.lines.len() > *line);
                // A link under the click is followed, as Enter follows it:
                // the column decides, also on the row of an animation.
                if let Some(line) = line
                    && let Some(effects) = self.click_link(line, column, layout, now)
                {
                    return Ok(effects);
                }
                // An animation on the row starts, or stops.
                if let Some(line) = line
                    && let Some(effects) = self.click_animation(line, layout, now)
                {
                    return Ok(effects);
                }
                // A click in the box of a code block copies it, and selects
                // the band the block is in, as any click on a band does.
                let copied = line.and_then(|line| self.click_code(line, column, layout, now));
                let doc = doc!(self);
                let edition = doc.edition.as_ref();
                let shown = layout.map;
                let banded = edition.is_some_and(|edition| doc.bands.click(edition, shown, raw));
                if let Some(effects) = copied {
                    doc.bands_moved |= banded;
                    return Ok(effects);
                }
                banded
            }
            Action::Wheel {
                right,
                shift,
                column,
                row,
            } => {
                let (_, row) = Self::in_area(under, column, row);
                let doc = doc!(self);
                match (doc.edition.as_ref()).and_then(|edition| {
                    let shown = layout.map;
                    doc.bands
                        .wheel(edition, shown, Self::row_line(row, layout), right)
                }) {
                    Some(moved) => moved,
                    None if shift && right => {
                        return Err(Action::Move(Motion::Down(commands::WHEEL)));
                    }
                    None if shift => return Err(Action::Move(Motion::Up(commands::WHEEL))),
                    None => false,
                }
            }
            action => return Err(action),
        };
        doc!(self).bands_moved |= moved;
        Ok(Vec::new())
    }

    /// Moves to the start of the next file, or of the previous one.
    pub(crate) fn step_file(&mut self, next: bool, layout: &mut Layout) {
        let doc = doc!(self);
        let files = layout.status.files;
        let top = layout.view.top();
        let Some(file) = doc.file(&files, top) else {
            return;
        };
        match next {
            true => self.go_to(files.next(file), "no next file", layout),
            false => self.go_to(files.previous(file, top), "no previous file", layout),
        }
    }

    /// The column and the row of the pointer in the area under it, when
    /// there is one, and otherwise as the window has them.
    fn in_area(under: Option<areas::Under>, column: u16, row: u16) -> (u16, u16) {
        under
            .and_then(|under| {
                Some((
                    u16::try_from(under.column).ok()?,
                    u16::try_from(under.row).ok()?,
                ))
            })
            .unwrap_or((column, row))
    }

    /// The line of the document on row `row` of the window, counted from 1;
    /// none on a row the sticky row covers.
    pub(crate) fn row_line(row: u16, layout: &Layout) -> Option<usize> {
        layout.view.line_at(usize::from(row).checked_sub(1)?)
    }

    /// A notch of the wheel, down or up, with Ctrl held or not,
    /// with `under` the area under the pointer and `through` whether no
    /// card holds it: over the contents bar it scrolls the bar's list,
    /// with Ctrl or without; anywhere else it is the document's move, as
    /// it always was, which is the `Err`. With Ctrl in reading mode or on a
    /// PDF the `Err` is the zoom of `z` (up) or `Z` (down), so there is one zoom.
    fn wheeled(
        &mut self,
        (down, ctrl): (bool, bool),
        (under, through): (Option<areas::Under>, bool),
        layout: &Layout,
    ) -> Result<Vec<Effect>, Action> {
        let in_bar = through && under.is_some_and(|under| under.role == Role::Contents);
        if !in_bar {
            if ctrl && layout.shows_zoom() {
                return Err(Action::Zoom(match down {
                    true => ZoomTo::Smaller,
                    false => ZoomTo::Larger,
                }));
            }
            return Err(Action::Move(match down {
                true => Motion::Down(commands::WHEEL),
                false => Motion::Up(commands::WHEEL),
            }));
        }
        self.scroll_bar(down, layout);
        Ok(Vec::new())
    }

    /// Moves the view to the start of `file`, when there is one to go to,
    /// and otherwise tells `none` on the status line.
    pub(crate) fn go_to(&mut self, file: Option<usize>, none: &'static str, layout: &mut Layout) {
        let Some(file) = file else {
            self.told = Some(Told::new(none));
            return;
        };
        go_to_file(file, layout);
        // The reader has moved, also when the file is on the screen already
        // and the view stays.
        doc!(self).place = None;
        // A jump ends the reader's own scroll of the bar, also one that the
        // view waits for, and would else end where it was.
        if layout.view.waits_for_place() {
            doc!(self).bar.clear_free_scroll();
        }
        doc!(self).went_to(file, layout.view);
    }

    /// Searches for `term` from the top of the view at `now`, and shows
    /// the first match, once the pages before it are read.
    pub(crate) fn find(&mut self, term: &str, now: Instant, layout: &mut Layout) -> Vec<Effect> {
        let top = layout.view.top();
        let text = doc!(self).text(&layout.shown);
        let shown = (layout.map, layout.lines);
        let search = Search::new(shown, &text, term, (self.case, top), layout.shown.pages);
        drop(text);
        doc!(self).jumped = None;
        self.search_pdfs(search, layout);
        let view = from_top(layout);
        self.make_move(|search| search.start(&view), now, layout)
    }

    /// Moves in the last search by `step` at `now`, shows the match it goes to,
    /// and has the search shown.
    fn make_move(
        &mut self,
        step: impl FnOnce(&mut Search) -> Moved,
        now: Instant,
        layout: &mut Layout,
    ) -> Vec<Effect> {
        let Some(search) = &mut doc!(self).search else {
            return Vec::new();
        };
        let effects = match step(search) {
            Moved::To { around } => self.jump(now, around, layout),
            Moved::Waits => Vec::new(),
            Moved::Nowhere => {
                self.nowhere = true;
                Vec::new()
            }
        };
        doc!(self).shown = true;
        self.end_reading(now, layout);
        effects
    }

    /// Shows the current match, jumped to at `now`, `around` an end of the
    /// document or not: a match in a band scrolls the band to it and selects
    /// it, and one on a page of a PDF brings its row into view.
    pub(crate) fn jump(&mut self, now: Instant, around: bool, layout: &mut Layout) -> Vec<Effect> {
        let doc = doc!(self);
        doc.jumped = Some(Jump { at: now, around });
        let Some(found) = doc.search.as_ref().and_then(Search::current) else {
            return Vec::new();
        };
        if let Some(row) = found.row {
            return doc.show_page_row((&found.range.start, row), found.line, layout);
        }
        let Some(edition) = &doc.edition else {
            return Vec::new();
        };
        let seen = Seen {
            map: layout.map,
            lines: layout.lines,
        };
        let bands = (&mut doc.bands, edition);
        let shown = reveal(&found.range, Show::Line, seen, layout.view, bands);
        doc.bands_moved |= shown == Ok(true);
        Vec::new()
    }

    /// Finds the last search again in `lines`, laid out anew, from the
    /// line `top` of the view, closes the prompt when the window has no
    /// status line, `bar`, to show it on, and moves the last move to a
    /// file along with the view: it is only the new layout that put the
    /// view's top on another line, not a key.
    pub(crate) fn lay_out(&mut self, layout: &Layout) {
        self.anew = true;
        if !layout.status.bar {
            self.deck.lose_status_line();
        }
        if let (Some(help), Some(panel)) = (self.deck.panel_mut(), layout.panel) {
            help.resolve(panel, layout.view.rows());
        }
        let doc = doc!(self);
        let top = layout.view.top();
        let stands = layout.view.top_once_landed();
        if let Some(went) = &mut doc.went {
            went.top = stands;
        }
        // A new layout is not a scroll of the document: the reader's own
        // scroll of the bar goes on.
        doc.bar.note_view_top(top);
        // This layout may have the place the view waited for, or have put
        // what a move went to off the screen.
        doc.leave_unseen(layout);
        doc.bar.note_place_top(stands);
        doc.land(layout.view);
        // The change is a range of the document: its lines are those this
        // layout shows it on, if it shows it at all.
        doc.keep_change(layout.seen());
        if let Some(search) = doc.search.take() {
            let kept = doc.next.current.take();
            let current = (doc.edition.as_ref())
                .zip(kept)
                .and_then(|(edition, held)| held.get(edition).cloned());
            let text = doc.text(&layout.shown);
            let case = (self.case, top);
            let shown = (layout.map, layout.lines);
            let room = layout.shown.pages;
            let again = search.again(shown, &text, case, current.as_ref(), room);
            drop(text);
            doc.search = Some(again);
        }
        // Also for the PDFs that `show` found to be others.
        self.keep_nowhere();
    }

    /// The layout that went on ended the wait of `view` for `need`, `came`
    /// to it or not. A jump that waited has its top there, and a scroll of
    /// the bar made meanwhile stays, but not one that a wait for a line
    /// ends, which is a scroll of the document. The place that waited for
    /// `need` stands there.
    pub(crate) fn landed(&mut self, view: &View, need: &Need, came: bool) {
        let doc = doc!(self);
        if need.outlasts_layout() {
            doc.bar.note_view_top(view.top());
            doc.land(view);
        }
        doc.land_place(view, need, came);
    }

    /// Goes on after the layout `shown` was laid out further than it was when
    /// the search and the change were last found in it: the matches that had
    /// no line get theirs, and a change that no line shows is gone. The text
    /// is not searched again.
    pub(crate) fn extended(&mut self, shown: (&Map, &[Line])) {
        let doc = doc!(self);
        doc.keep_change(Seen {
            map: shown.0,
            lines: shown.1,
        });
        if let Some(search) = &mut doc.search {
            search.extend(shown);
        }
        // A jump to a range that was not laid out, or on a page that was let
        // go, scrolls its band to it now that it is.
        if let Some(edition) = &doc.edition
            && doc.bands.show_waiting(edition, shown)
        {
            doc.bands_moved = true;
        }
    }

    /// Takes the edition of `content` at the versions `session` has now,
    /// when the one held is of others: the hashes of a reloaded document
    /// are those that came with it, and the places kept move to the new
    /// version.
    pub(crate) fn show(&mut self, content: Content, session: &Session) {
        let doc = doc!(self);
        let view = doc.view;
        let versions = edition::versions(content, session, view);
        if (doc.edition.as_ref()).is_some_and(|edition| edition.versions() == versions) {
            return;
        }
        let mut new = Edition::new(content, session, view, doc.next.hashes.take());
        if let Some(old) = &doc.edition {
            new.carry_outlines(old);
        }
        let replaced = std::mem::take(&mut doc.next.replaced);
        let moves = (doc.edition.as_ref()).map(|old| match replaced.is_empty() {
            true => Moves::new(old, &new, doc.next.changes.as_ref()),
            false => Moves::replacing(old, &new, &replaced),
        });
        if let Some(moves) = moves {
            self.realign(&moves, &new);
        }
        self.sidebar.folds.follow(&new.names, &new.contents);
        let doc = doc!(self);
        let old = (doc.edition.as_ref()).map_or(&[][..], Edition::versions);
        let is_new = |(file, version)| old.get(file) != Some(version);
        let changed: Vec<bool> = new.versions().iter().enumerate().map(is_new).collect();
        doc.edition = Some(new);
        doc.renew_pdfs(content, &changed);
    }

    /// The columns the contents bar takes in a window of `columns`: none
    /// when it is not shown, which depends on the window's width and on the
    /// headings of the document on top.
    pub(crate) fn bar_columns(&self, columns: u16) -> u16 {
        let entries = (self.document().edition.as_ref())
            .is_some_and(|edition| !edition.contents.entries().is_empty());
        self.sidebar.width(columns, entries)
    }

    /// Moves the places that are kept with their version, `State`'s
    /// aligned state, to `edition` by `moves`: those that cannot be are gone.
    fn realign(&mut self, moves: &Moves, edition: &Edition) {
        let doc = doc!(self);
        let Next {
            anchor,
            current,
            need,
            on_page: _,
            keep_top: _,
            changes: _,
            hashes: _,
            replaced: _,
        } = &mut doc.next;
        *anchor = anchor.take().and_then(|held| held.align(moves, edition));
        *need = need.take().and_then(|held| held.align(moves, edition));
        let place = doc.place.take().filter(|held| !held.value().is_gone(moves));
        doc.place = place.and_then(|held| held.align(moves, edition));
        let StopSelection { selected, .. } = &mut doc.stop_selection;
        *selected = selected.take().and_then(|held| held.align(moves, edition));
        self.history.align(edition.view(), moves, edition);
        *current = current.take().and_then(|held| held.align(moves, edition));
        doc.bands.align(moves, edition);
        doc.bar.realigned(moves, edition);
        if moves.replaces() {
            if let Some(went) = &mut doc.went {
                went.replaced = true;
            }
            let gone = |search: &Search| {
                let current = search.current();
                current.is_some_and(|found| moves.range(&found.range).is_none())
            };
            if let Some(search) = doc.search.as_mut().filter(|search| gone(search)) {
                search.drop_current();
            }
            let selected = &mut self.sidebar.selected;
            *selected = selected.and_then(|entry| moves.selection(entry));
        }
    }

    /// Moves the last search to another match by `step` at `now`, and
    /// shows it.
    pub(crate) fn step(
        &mut self,
        step: fn(&mut Search, &InView) -> Moved,
        now: Instant,
        layout: &mut Layout,
    ) -> Vec<Effect> {
        let view = in_view(layout);
        let step = |search: &mut Search| {
            // Escape stopped the reading, which goes on now.
            search.set_reading(true);
            step(search, &view)
        };
        self.make_move(step, now, layout)
    }

    /// Ends a fade that is over at `now`, and a message that has faded
    /// out.
    pub(crate) fn tick(&mut self, now: Instant) {
        let doc = doc!(self);
        doc.jumped = doc
            .jumped
            .filter(|jump| now.saturating_duration_since(jump.at) < FADE);
        doc.changed = doc.changed.take().filter(|changed| {
            now.saturating_duration_since(changed.at) < HIGHLIGHT_STAY + HIGHLIGHT_FADE
        });
        doc.noticed = doc
            .noticed
            .filter(|at| now.saturating_duration_since(*at) < WARNING_STAY + FADE);
        doc.counted = doc
            .counted
            .filter(|at| now.saturating_duration_since(*at) < FADE);
        self.told = self.told.take().filter(|told| {
            told.fades
                .is_none_or(|at| now.saturating_duration_since(at) < STAY + FADE_OUT)
        });
        self.settle_click();
    }

    /// Lets go of a click's selection once the message of its copy is not
    /// the one shown: the rule in `copy_code.rs`.
    pub(crate) fn settle_click(&mut self) {
        if !self.told.as_ref().is_some_and(|told| told.of_click) {
            doc!(self).stop_selection.let_go_click();
        }
    }

    /// The fade out of the message under way at `now`, mixing colours
    /// with `rgb`.
    pub(crate) fn fade_out<'a>(&self, now: Instant, rgb: Option<&'a Rgb>) -> Option<Fade<'a>> {
        let at = self.told.as_ref()?.fades?;
        let elapsed = now.saturating_duration_since(at).checked_sub(STAY)?;
        Some(Fade { elapsed, rgb })
    }

    /// What the status line tells about the last key, with its fade out
    /// `fading` when it is given, or else about the last search, with the
    /// fade `flash` of the match number when it is given.
    pub(crate) fn found<'a>(
        &'a self,
        flash: Option<Fade<'a>>,
        fading: Option<Fade<'a>>,
    ) -> Option<status::Found<'a>> {
        if let Some(told) = &self.told {
            return Some(status::Found::Told {
                message: &told.message,
                fading,
            });
        }
        // A reread that waits says so until its answer is taken in, whatever
        // the reader has done since.
        if self.rereading != Waiting::No {
            return Some(status::Found::Told {
                message: RELOADING,
                fading: None,
            });
        }
        let search = self.document().search.as_ref()?;
        if self.nowhere && self.is_unread() {
            // The term is not known to be nowhere.
            return Some(status::Found::Told {
                message: UNREAD,
                fading: None,
            });
        }
        if self.nowhere {
            return Some(match self.is_wordless() {
                true => status::Found::Told {
                    message: NO_TEXT,
                    fading: None,
                },
                false => status::Found::Nowhere(search.term()),
            });
        }
        if !self.document().shown {
            return None;
        }
        let total = search.total();
        if search.waits().is_some() || (total == 0 && search.is_reading()) {
            let (read, pages) = search.progress();
            return Some(status::Found::Searching { read, pages });
        }
        let current = search.count().map(|(current, _)| current);
        // In a document the reader is at none only until the next move.
        if current.is_none() && (total == 0 || !search.has_pdfs()) {
            return None;
        }
        Some(status::Found::At {
            term: search.term(),
            current,
            total,
            more: search.has_more(),
            flash,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_shows_no_direction_control_or_tag_character() {
        let told = Told::new("no #a\u{202e}b in c\u{e0041}");
        assert_eq!(told.message, "no #a\u{fffd}b in c\u{fffd}");
    }

    #[test]
    fn a_reread_whose_answer_came_and_is_not_taken_in_says_reloading() {
        let mut state = State::new(SearchCase::Smart);
        state.rereading = Waiting::Came;
        let found = state.found(None, None);
        assert!(
            matches!(
                found,
                Some(status::Found::Told { message, fading: None }) if message == RELOADING
            ),
            "{found:?}"
        );
    }

    #[test]
    fn b_gives_the_terminal_s_background_one_shade_off_when_asked() {
        let black = Some(Color::Rgb(0, 0, 0));
        assert_eq!(
            Backgrounds::new(None, black, true).flip(),
            Some(Color::Rgb(1, 1, 1))
        );
        assert_eq!(Backgrounds::new(None, black, false).flip(), black);
        // Towards the middle, so that white stays in range.
        let light = Some(Color::Rgb(255, 128, 127));
        let shifted = Some(Color::Rgb(254, 127, 128));
        assert_eq!(Backgrounds::new(None, light, true).flip(), shifted);
    }

    #[test]
    fn b_turns_back_and_forth_and_leaves_a_theme_s_background_as_it_is() {
        let mut theme =
            Backgrounds::new(Some(Color::Rgb(0, 0, 0)), Some(Color::Rgb(9, 9, 9)), true);
        assert_eq!(theme.flip(), None);
        assert_eq!(theme.flip(), Some(Color::Rgb(0, 0, 0)));
        let mut none = Backgrounds::new(None, Some(Color::Rgb(0, 0, 0)), true);
        assert_eq!(none.flip(), Some(Color::Rgb(1, 1, 1)));
        assert_eq!(none.flip(), None);
        assert_eq!(none.flip(), Some(Color::Rgb(1, 1, 1)));
    }

    fn state_over_a_base() -> (State, Vec<ViewId>) {
        let mut session = Session::new(["a.md"]);
        let views = (1..=2)
            .map(|at| {
                let file = crate::session::sources::SourceFile {
                    path: format!("{at}.md").into(),
                    input: crate::typeset::input::Input::Markdown,
                    look: None,
                };
                session.open(format!("{at}.md"), file)
            })
            .collect();
        (State::new(SearchCase::Smart), views)
    }

    fn warning(text: &str) -> Diagnostic {
        Diagnostic::new(crate::typeset::diagnostic::Code::Image, text)
    }

    #[test]
    fn a_pushed_view_has_its_own_search_and_the_base_keeps_its_own() {
        let (mut state, views) = state_over_a_base();
        let now = Instant::now();
        state.base.shown = true;
        state.push_view(views[0], Vec::new(), now);
        assert_eq!(state.document().view, views[0]);
        assert!(!state.document().shown, "the view starts with none");
        // Escape on the view takes away what it shows, and not the base's.
        state.document_mut().shown = true;
        state.dismiss();
        assert!(!state.document().shown);
        assert!(state.base.shown, "the base keeps its search shown");
        state.back_to(ViewId::BASE);
        assert_eq!(state.document().view, ViewId::BASE);
        assert!(state.document().shown);
    }

    #[test]
    fn pushing_stops_the_animations_below_and_drops_their_deferred_builds() {
        use crate::session::animation::Clip;
        use crate::typeset::images::ImageKey;
        use crate::typeset::images::animation::Plays;
        use crate::typeset::images::marks::State as Mark;
        let (mut state, views) = state_over_a_base();
        let (key, now) = (ImageKey::from("a.gif"), Instant::now());
        let clip = Clip {
            gaps: vec![Duration::from_millis(100); 3],
            plays: Plays::Forever,
            name: "a".to_owned(),
        };
        let below = &mut state.base;
        below.animation.know(vec![(key.clone(), clip)]);
        below.animation.start(&key, now);
        below.deferred.push(key.clone());
        let commands = state.push_view(views[0], Vec::new(), now);
        assert!(!commands.is_empty(), "the stop is for the loop to send");
        assert!(state.base.deferred.is_empty());
        let marks = state.base.animation.marks(now);
        assert_eq!(marks[&key], Mark::Stopped);
        assert!(state.document().animation.keys().is_empty());
    }

    #[test]
    fn the_shared_state_stays_across_a_push_and_back() {
        let (mut state, views) = state_over_a_base();
        let now = Instant::now();
        state.told = Some(Told::new("told"));
        state.nowhere = true;
        state.case = SearchCase::Literal;
        state.focus = Focus::Out;
        state.follow.mode = settings::Follow::Auto;
        state.background = Backgrounds::new(None, Some(Color::Rgb(1, 2, 3)), true);
        // One place to go back to, which the views share.
        let document = crate::typeset::parse::parse("a\n\nb\n");
        let session = Session::new(["a.md"]);
        let content = Content::Document(&document);
        let edition = Edition::new(content, &session, ViewId::BASE, None);
        let anchor = crate::session::view::Anchor::At {
            pos: Pos::block(0, &[1]),
            lines: 0,
        };
        let back = Back {
            view: ViewId::BASE,
            file: 0,
            place: Spot::Anchor(Held::new(&edition, anchor)),
        };
        state.history.push(back.clone());
        let before = format!(
            "{:?} {:?} {:?} {:?} {:?} {:?} {:?}",
            state.told,
            state.nowhere,
            state.case,
            state.focus,
            state.follow,
            state.background,
            state.history
        );
        state.push_view(views[0], Vec::new(), now);
        state.back_to(ViewId::BASE);
        let after = format!(
            "{:?} {:?} {:?} {:?} {:?} {:?} {:?}",
            state.told,
            state.nowhere,
            state.case,
            state.focus,
            state.follow,
            state.background,
            state.history
        );
        assert_eq!(after, before);
        assert_eq!(state.history.pop(), Some(back), "the history is whole");
    }

    #[test]
    fn the_warnings_of_an_opened_view_are_its_own() {
        let (mut state, views) = state_over_a_base();
        let now = Instant::now();
        state.document_mut().warn(vec![warning("base")], now);
        state.push_view(views[0], vec![warning("view"), warning("two")], now);
        let top = state.document();
        assert_eq!(top.all_warnings().len(), 2);
        assert_eq!(top.warnings[0].message, "view");
        assert_eq!(top.noticed, Some(now));
        assert_eq!(top.counted, Some(now));
        assert_eq!(state.base.warnings.len(), 1);
        assert_eq!(state.base.warnings[0].message, "base");
        let gone = state.back_to(ViewId::BASE);
        assert_eq!(gone, [views[0]]);
        assert_eq!(state.document().warnings[0].message, "base");
    }

    #[test]
    fn a_view_opened_after_a_change_of_the_settings_tells_it_too() {
        use crate::session::settings::{Checked, SettingChange, SettingEffect};
        let changes = vec![SettingChange {
            key: "toc",
            effect: SettingEffect::Restart,
        }];
        let told = crate::session::settings_change::told(&Checked::Changes(changes)).unwrap();
        let (mut state, views) = state_over_a_base();
        let now = Instant::now();
        state.document_mut().warn(vec![warning("base")], now);
        state.warn_everywhere(&told, now);

        state.push_view(views[0], vec![warning("view")], now);
        let top = state.document();
        assert_eq!(top.all_warnings(), [told.clone(), warning("view")]);
        // A view with nothing of its own to warn of shows it just the same.
        state.push_view(views[1], Vec::new(), now);
        let top = state.document();
        assert_eq!(top.all_warnings(), [told]);
        assert_eq!(top.noticed, Some(now));

        // A file put back as it was takes it from the opened views as well.
        state.take_back_everywhere(Code::Config, crate::session::settings_change::SUBJECT, now);
        assert!(state.document().all_warnings().is_empty());
        state.back_to(views[0]);
        assert_eq!(state.document().all_warnings(), [warning("view")]);
    }

    #[test]
    fn apply_sets_the_bar_and_the_sticky_header_and_leaves_the_rest() {
        use crate::session::sidebar::Visibility;
        let settings = PagerSettings {
            sidebar: Visibility::Open,
            toc_preview: true,
            sticky_header: true,
            jump: FollowJump::Last,
            ..PagerSettings::new(SearchCase::Literal)
        };
        let mut state = State::with(&settings);
        assert_eq!(state.case, SearchCase::Literal);
        assert_eq!(state.sidebar.visibility, Visibility::Open);
        assert!(state.sidebar.preview && state.sticky_header);
        assert_eq!(state.jump, FollowJump::Last);
        // A later apply keeps the bar's selection and the case.
        state.sidebar.selected = Some(2);
        let other = PagerSettings::new(SearchCase::Smart);
        state.apply(&other);
        assert_eq!(state.sidebar.selected, Some(2));
        assert_eq!(state.sidebar.visibility, Visibility::Auto);
        assert_eq!(state.case, SearchCase::Literal);
    }
}

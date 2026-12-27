//! The contents bar's side of the state: its keys, what its entries do, the
//! place that its selection previews and goes back to, and its scrolling and
//! dragging.

use crate::session::state::{State, Told};

use crate::present::keys::Key;
use crate::session::areas::{self, Role};
use crate::session::commands::{self, Action};
use crate::session::edition::{Edition, Held};
use crate::session::frame::Layout;
use crate::session::history::Spot;
use crate::session::outline::READING;
use crate::session::pages::{PageAt, is_pdf};
use crate::session::panels::scrollbar::{self, Grabbed};
use crate::session::sidebar::{self, BarKey, Chosen, Clicked, Visibility};
use crate::session::step::{Effect, Lines};
use crate::typeset::contents::{Contents, Target};

/// Told when the contents bar is asked for and the document has no headings.
pub(super) const NO_HEADINGS: &str = "no headings to list";

/// Told on Enter on an entry that names no page of the document.
const NO_PAGE: &str = "no page for this entry";

/// Told when the contents bar was asked for by hand and the window leaves the
/// document under 40 columns.
const TOO_NARROW: &str = "window too narrow for the contents";

impl State {
    /// Answers Enter in the contents bar: goes where entry `at` goes, a
    /// heading as a link to it does, a page of a PDF at its top, so that the
    /// place goes into the history, and gives the focus back to the
    /// document. The entry is the current one until the view moves. The
    /// effects are those of a jump to a page.
    pub(super) fn reach_entry(&mut self, at: usize, layout: &mut Layout) -> Vec<Effect> {
        let restore = self.leave_contents(layout);
        let doc = self.deck.document().unwrap_or(&self.base);
        let Some(entry) = doc
            .edition
            .as_ref()
            .and_then(|e| e.contents.entries().get(at))
        else {
            return restore;
        };
        let (file, target) = (entry.file, entry.target.clone());
        let from = doc
            .file(&layout.status.files, layout.view.top())
            .unwrap_or(0);
        let mut effects = Vec::new();
        match target {
            Target::Top => self.go_to_target((file, None), from, layout),
            Target::Heading(id) => self.go_to_target((file, Some(&id)), from, layout),
            Target::Page(page) => effects = self.jump_to_page(PageAt { file, page }, layout),
            Target::Nowhere => self.told = Some(Told::new(NO_PAGE)),
        }
        if self.told.is_none() {
            let top = layout.view.top_once_landed();
            doc!(self).bar.reach(at, top);
        }
        self.jumped(effects, restore)
    }

    /// Gives the focus back to the document for a jump from the contents
    /// bar. A preview moved the view: the jump starts from the place the
    /// focus came with, so that Backspace goes back to before the visit.
    pub(super) fn leave_contents(&mut self, layout: &mut Layout) -> Vec<Effect> {
        self.key_area = Role::Document;
        self.restore_place(layout)
    }

    /// Moves the view to where entry `at` goes, as the bar's selection moves
    /// to it, when `toc_preview` is on. The history is not added to, and the
    /// entry is the current one until the view moves on.
    pub(super) fn preview_entry(&mut self, at: usize, layout: &mut Layout) -> Vec<Effect> {
        let doc = self.deck.document().unwrap_or(&self.base);
        let Some(entry) = doc
            .edition
            .as_ref()
            .and_then(|e| e.contents.entries().get(at))
        else {
            return Vec::new();
        };
        let (file, target) = (entry.file, entry.target.clone());
        let mut effects = Vec::new();
        let moved = match target {
            Target::Top => self.move_to((file, None), layout).is_ok(),
            Target::Heading(id) => self.move_to((file, Some(&id)), layout).is_ok(),
            Target::Page(page) => {
                effects = self.preview_page(PageAt { file, page }, layout);
                true
            }
            Target::Nowhere => false,
        };
        if moved {
            let bar = &mut doc!(self).bar;
            bar.note_move();
            bar.reach(at, layout.view.top_once_landed());
        }
        effects
    }

    /// Keeps the place of the view as the focus comes to the contents bar,
    /// for Esc to go back to, when `toc_preview` is on.
    pub(super) fn keep_place(&mut self, layout: &Layout) {
        if !self.sidebar.preview {
            return;
        }
        let spot = self.here(0, layout);
        let doc = doc!(self);
        let Some(edition) = &doc.edition else {
            return;
        };
        let anchor = || Spot::Anchor(Held::new(edition, layout.view.aim(layout.map)));
        let place = spot.map(|back| back.place).unwrap_or_else(anchor);
        let anchored = is_pdf(layout.shown.content).then(anchor);
        let (went, link) = (doc.went, doc.links.selected.clone());
        doc.bar
            .save_view((place, anchored, layout.view.top()), went, link);
    }

    /// Puts the view back where the focus came to the contents bar, when the
    /// bar's selection has moved it since. Esc and the keys that leave the
    /// bar without a jump do this; Enter starts from it. The effects ask for
    /// the layout that a place on a page needs.
    pub(super) fn restore_place(&mut self, layout: &mut Layout) -> Vec<Effect> {
        self.restore_kept(layout, false)
    }

    /// [`State::restore_place`], or with `hidden` what a bar that a resize
    /// hid puts back: in a PDF alone the anchor, so that no layout takes the
    /// key.
    fn restore_kept(&mut self, layout: &mut Layout, hidden: bool) -> Vec<Effect> {
        let doc = doc!(self);
        let Some(edition) = &doc.edition else {
            return Vec::new();
        };
        let Some(restored) = doc.bar.restore_view(edition) else {
            return Vec::new();
        };
        let anchored = restored.anchored.filter(|_| hidden);
        let place = anchored.unwrap_or(restored.place);
        let effects = self.put_place(place, layout).unwrap_or_default();
        let doc = doc!(self);
        if layout.shown.pages.is_some() {
            // The lines may be others than those the jump was noted in.
            doc.bar.note_place_top(layout.view.top_once_landed());
        }
        doc.went = restored.went;
        // A jump kept while the view waited has its place by now.
        doc.land(layout.view);
        // A place on a page is put back by the next layout, which looks at
        // what is on the screen itself.
        if effects.is_empty() {
            doc.leave_unseen(layout);
        }
        doc.links.selected = restored.link;
        effects
    }

    /// The effects of a jump from the contents bar, which left the view with
    /// `jump`: a jump that did not come to a place leaves the place that
    /// `restore` puts back still to be laid out.
    pub(super) fn jumped(&self, jump: Vec<Effect>, restore: Vec<Effect>) -> Vec<Effect> {
        match jump.is_empty() && self.document().next.page.is_some() {
            true => restore,
            false => jump,
        }
    }

    /// The entry of the contents the reader is in, with `layout` that of the
    /// document on top: the one that was jumped to from the bar while the
    /// view has not moved. Else in the pages of a PDF, the entry of the page
    /// that the status line numbers. Else the last heading on the screen when
    /// the view is scrolled to the end of the document, or the last one at or
    /// above the top of the view.
    pub(crate) fn current_entry(&self, contents: &Contents, layout: &Layout) -> Option<usize> {
        let (map, view) = (layout.map, &*layout.view);
        let top = view.top();
        let reached = self.document().bar.reached_at(top);
        if let Some(reached) = reached.filter(|reached| reached.entry < contents.entries().len()) {
            return Some(reached.entry);
        }
        // In the pages of a PDF, alone or among files.
        let named = self.document().file(&layout.status.files, top);
        if let Some((at, _)) = layout.numbered_page(named.unwrap_or(0)) {
            return contents.at_page(at.file, at.page);
        }
        // The heading of the first line that is not under a sticky row.
        let first = view.uncovered().start;
        match view.at_end() {
            true => contents.current(map, view.visible().end.saturating_sub(1).max(first)),
            false => contents.current(map, first),
        }
    }

    /// The entry the reader selected in the contents bar, while the bar
    /// has the focus.
    pub(crate) fn selected_entry(&self) -> Option<usize> {
        (self.key_area == Role::Contents)
            .then_some(self.sidebar.selected)
            .flatten()
    }

    /// Gives `key` to the area that has the focus, which is the contents
    /// bar, when no card of the deck took it: the effects it asks for, or
    /// `None` when the key is not one of the area's, or the bar is not
    /// shown, so that the focus is the document's.
    pub(super) fn area_key(
        &mut self,
        role: Role,
        key: Key,
        layout: &mut Layout,
    ) -> Option<Vec<Effect>> {
        if role != Role::Contents || layout.status.contents == 0 {
            // A resize hid the bar under the focus: the kept place comes
            // back. A PDF alone puts it back also when the view has not
            // moved; elsewhere there is then nothing to come back to. A
            // place on a page of a stream takes the key, as it is laid out
            // first.
            let restore = match role {
                Role::Contents => {
                    if !is_pdf(layout.shown.content) {
                        doc!(self).bar.forget_unmoved();
                    }
                    self.restore_kept(layout, true)
                }
                _ => Vec::new(),
            };
            self.key_area = Role::Document;
            return (!restore.is_empty()).then_some(restore);
        }
        let key = BarKey::of(key)?;
        // The selection comes into view, wherever the wheel took the list.
        doc!(self).bar.clear_free_scroll();
        let doc = self.deck.document().unwrap_or(&self.base);
        let edition = doc.edition.as_ref()?;
        let selected = self.sidebar.selected.unwrap_or_default();
        let folds = (&mut self.sidebar.folds, &edition.names[..]);
        match sidebar::press(key, selected, &edition.contents, folds, layout.view.rows()) {
            Chosen::Selected(at) => {
                let moved = self.sidebar.selected != Some(at);
                self.sidebar.selected = Some(at);
                if moved && self.sidebar.preview {
                    return Some(self.preview_entry(at, layout));
                }
                Some(Vec::new())
            }
            Chosen::Jump(at) => Some(self.reach_entry(at, layout)),
        }
    }

    /// Answers `T`, `t` and `0`, the keys of the contents bar that the
    /// document's keys also have.
    pub(super) fn contents_action(&mut self, action: Action, layout: &mut Layout) -> Vec<Effect> {
        match action {
            Action::ToggleContents => self.toggle_contents(layout),
            Action::FocusContents => self.focus_contents(layout),
            _ => {
                let restore = match self.key_area {
                    Role::Contents => self.restore_place(layout),
                    _ => Vec::new(),
                };
                self.key_area = Role::Document;
                restore
            }
        }
    }

    /// Answers `T`: hides the contents bar when it shows, or no longer waits
    /// for the outline to open it, and otherwise opens it, as long as the
    /// window leaves the document 40 columns.
    pub(super) fn toggle_contents(&mut self, layout: &mut Layout) -> Vec<Effect> {
        if layout.status.contents > 0 {
            if self.key_area == Role::Contents {
                // The layout that the closed bar asks for also puts a place
                // on a page.
                self.restore_place(layout);
            }
            self.sidebar.visibility = Visibility::Closed;
            self.key_area = Role::Document;
            return vec![Effect::Relayout { lines: Lines::Anew }];
        }
        if self.waits_for_outline(layout.status.width) {
            self.sidebar.visibility = Visibility::Closed;
            return Vec::new();
        }
        self.open_contents(layout)
    }

    /// Answers `t`: gives the focus to the contents bar, opening it first
    /// when it is hidden.
    pub(super) fn focus_contents(&mut self, layout: &Layout) -> Vec<Effect> {
        let shown = layout.status.contents > 0;
        let effects = match shown {
            true => Vec::new(),
            false => self.open_contents(layout),
        };
        if shown || self.bar_columns(layout.status.width) > 0 {
            if self.key_area != Role::Contents {
                self.keep_place(layout);
            }
            self.key_area = Role::Contents;
            doc!(self).bar.clear_free_scroll();
            // The selection starts at the entry the bar marks.
            let current = (self.document().edition.as_ref())
                .and_then(|edition| self.current_entry(&edition.contents, layout));
            self.sidebar.selected = Some(current.unwrap_or_default());
        }
        effects
    }

    /// Opens the hidden bar by hand: the reader's choice stays, also when
    /// the window leaves no room for it now, and then the status line says
    /// why. The bar of a PDF whose outline is not read yet opens when some of
    /// it comes, without the focus.
    pub(super) fn open_contents(&mut self, layout: &Layout) -> Vec<Effect> {
        let edition = self.document().edition.as_ref();
        let listed = edition.is_some_and(|edition| !edition.contents.entries().is_empty());
        let unread = edition.is_some_and(Edition::is_unread);
        if !listed && !unread {
            self.told = Some(Told::new(NO_HEADINGS));
            return Vec::new();
        }
        self.sidebar.visibility = Visibility::Open;
        if self.sidebar.width(layout.status.width, true) == 0 {
            self.told = Some(Told::new(TOO_NARROW));
            return Vec::new();
        }
        if unread {
            self.told = Some(Told::new(READING));
            return Vec::new();
        }
        vec![Effect::Relayout { lines: Lines::Anew }]
    }

    /// A press or a release ends a drag of the border or of the thumb. It
    /// comes before the help can take the key: the help may hold the
    /// release the drag was waiting for.
    pub(super) fn end_drag(&mut self, key: Key) {
        if matches!(key, Key::Click { .. } | Key::Release { .. }) {
            self.sidebar.dragging = false;
            self.sidebar.grip = None;
        }
    }

    /// The listed row at the top of the contents bar, as the last frame had
    /// it, and the number of rows listed; `None` without a bar's contents.
    pub(super) fn bar_top(&self) -> Option<(usize, usize)> {
        let doc = self.document();
        let edition = doc.edition.as_ref()?;
        let listed = sidebar::listed(&edition.contents, (&self.sidebar.folds, &edition.names));
        Some((doc.bar.first, listed.len()))
    }

    /// Settles where the contents bar's list starts for the layout `layout`,
    /// after a key, a layout or anything else that may have moved the view
    /// or the entry the reader is in: the list stays unless the entry has
    /// to be brought into view, and then moves the least that does it.
    pub(crate) fn settle_bar(&mut self, layout: &Layout) {
        let doc = self.document();
        let Some(edition) = doc.edition.as_ref() else {
            return;
        };
        let top = layout.view.top();
        let free = doc.bar.scrolled_at(top).map(|scrolled| scrolled.first);
        let current = self.current_entry(&edition.contents, layout);
        let listed = sidebar::listed(&edition.contents, (&self.sidebar.folds, &edition.names));
        let first = sidebar::settle(
            &listed,
            (current, self.selected_entry()),
            layout.view.rows(),
            (free, doc.bar.first),
        );
        doc!(self).bar.settle(first);
    }

    /// The pointer moved with the button held, or the button let go, for
    /// the drag of the contents bar's border that a press started: motion
    /// sets the width to where the pointer is, and the document is laid out
    /// again when that changes the bar's width.
    pub(super) fn dragged(&mut self, key: Key, layout: &Layout) -> Vec<Effect> {
        match key {
            Key::Drag { column, .. } if self.sidebar.dragging => {
                self.sidebar.drag(column, layout.status.width);
                if self.bar_columns(layout.status.width) != layout.status.contents {
                    return vec![Effect::Relayout { lines: Lines::Anew }];
                }
            }
            // The scroll bar's thumb follows the pointer's row, wherever
            // its column is.
            Key::Drag { row, .. } => {
                let row = usize::from(row);
                if let (Some(grip), Some((_, listed))) = (self.sidebar.grip, self.bar_top()) {
                    // Motion along the same row leaves the list alone: many
                    // first rows share a place of the thumb.
                    if std::mem::replace(&mut self.sidebar.grip_row, row) == row {
                        return Vec::new();
                    }
                    let rows = layout.view.rows();
                    let sizes = (listed, rows, sidebar::inset(rows));
                    let first = scrollbar::dragged_top(sizes, (row, 1), grip);
                    self.free_scroll(first, layout);
                }
            }
            _ => {}
        }
        Vec::new()
    }

    /// Scrolls the contents bar's list a notch of the wheel, down or up,
    /// from where it is: the selection, the entry the reader is in and the
    /// document stay as they are. The bar goes back to showing the entry
    /// the reader is in when the document moves.
    pub(super) fn scroll_bar(&mut self, down: bool, layout: &Layout) {
        let Some((first, listed)) = self.bar_top() else {
            return;
        };
        let last = listed.saturating_sub(layout.view.rows());
        let first = match down {
            true => (first + commands::WHEEL).min(last),
            false => first.min(last).saturating_sub(commands::WHEEL),
        };
        self.free_scroll(first, layout);
    }

    /// Puts the contents bar's list at the row `first`, within the list, as
    /// the reader's own scroll: it lasts until the document moves, or a jump,
    /// a click or Enter brings the heading the reader is in back into view.
    pub(super) fn free_scroll(&mut self, first: usize, layout: &Layout) {
        let Some((_, listed)) = self.bar_top() else {
            return;
        };
        let first = first.min(listed.saturating_sub(layout.view.rows()));
        let top = layout.view.top();
        doc!(self).bar.scroll_free(first, top);
    }

    /// A click on the contents bar at the cell `under` in its own count:
    /// on an entry it goes where Enter does; on an entry's fold
    /// glyph it folds the entry or opens it and the focus stays; on an empty
    /// row or the border it does nothing.
    pub(super) fn click_bar(&mut self, under: areas::Under, layout: &mut Layout) -> Vec<Effect> {
        // A press on the border starts a drag of it.
        if under.column == usize::from(layout.status.contents) {
            self.sidebar.dragging = true;
            return Vec::new();
        }
        let Some((first, listed)) = self.bar_top() else {
            return Vec::new();
        };
        let columns = usize::from(layout.status.contents);
        // The scroll bar's column is the one before the border's.
        let rows = layout.view.rows();
        if let Some(thumb) = sidebar::thumb(listed, rows, first)
            && columns > 2
            && under.column == columns - 1
        {
            let pressed = scrollbar::press_at(thumb, under.row, (1, rows));
            match pressed {
                Some(Grabbed::Page { down }) => {
                    let to = match down {
                        true => first + rows,
                        false => first.saturating_sub(rows),
                    };
                    self.free_scroll(to, layout);
                }
                Some(Grabbed::Grip(grip)) => {
                    self.sidebar.grip = Some(grip);
                    self.sidebar.grip_row = under.row;
                }
                None => {}
            }
            return Vec::new();
        }
        let at = (under.column, under.row);
        let clicked = (self.document().edition.as_ref()).and_then(|edition| {
            let folds = (&self.sidebar.folds, &edition.names[..]);
            sidebar::hit(&edition.contents, folds, first, (columns, at.0, at.1))
        });
        match clicked {
            Some(Clicked::Entry(at)) => {
                doc!(self).bar.clear_free_scroll();
                return self.reach_entry(at, layout);
            }
            Some(Clicked::Fold(at)) => {
                let edition = self.document().edition.as_ref();
                let entry = edition.map(|edition| {
                    let entry = edition.contents.entries()[at].clone();
                    (
                        edition.names.get(entry.file).cloned().unwrap_or_default(),
                        entry,
                    )
                });
                if let Some((name, entry)) = entry {
                    let folded = self.sidebar.folds.is_folded(&name, &entry);
                    self.sidebar.folds.fold(&name, &entry, !folded);
                }
            }
            None => {}
        }
        Vec::new()
    }
}

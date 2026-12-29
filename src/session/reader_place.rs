//! The reader's place in a document: where the reader is, kept from one
//! layout to the next for as long as they do not move.
//!
//! A zoom, a window of another size or a picture that comes makes a new
//! layout, and the view is put back at the place, not at the top line of the
//! layout before it. The place is read off the view once the reader has moved.
//! It is a place in the text of a document, or in a page of a PDF how far into
//! the page. While the view waits for the layout, the place is where the
//! reader is going, such as the end after `G`, and no layout is put at it:
//! each takes the row on the screen and waits on.

use crate::session::document::{DocumentState, Went};
use crate::session::edition::{Aligned, Held, Moves};
use crate::session::far_pages::{self, page_on};
use crate::session::frame::Layout;
use crate::session::pages::{PageAt, page_of, page_start};
use crate::session::view::{Anchor, Need, View};
use crate::typeset::driver::Content;
use crate::typeset::images::size::page_rows;
use crate::typeset::inputs::Inputs;
use crate::typeset::layout::page_failed;
use crate::typeset::position::Pos;

/// Where in its page a place inside one is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Within {
    /// This many rows below the top of a drawn page, of the rows it had then.
    Page(usize, usize),
    /// In the lines of the reason of a page that failed.
    Reason,
}

/// How the view was left when it was last put at the place.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Stands {
    /// On this top line, waiting for nothing.
    On(usize),
    /// Waiting for this, which the layout has not reached yet.
    Waits(Need),
}

impl Stands {
    /// Of `view`, which was put on the line `top`, and waits for what it
    /// waits for now.
    fn put(view: &View, top: usize) -> Self {
        match view.need() {
            Some(need) => Self::Waits(need.clone()),
            None => Self::On(top),
        }
    }

    /// Of `view` as it is.
    fn of(view: &View) -> Self {
        Self::put(view, view.top())
    }
}

/// Where the reader is, as they came there, for as long as they do not move.
/// A zoom, a window of another size, a rest or a picture that comes makes a
/// new layout, and the view of each is put here: at the end of the document,
/// at a place in its text, as far into a page of a PDF in proportion as the
/// reader was, or on the reason of a page that turned out to have failed. Read
/// off the view of each layout instead, the end would be a row like any other
/// after one, a view that the end of a shorter document holds back would take
/// that for the reader's place, a line that starts earlier in a paragraph in a
/// narrower window would move the next layout up, and a place rounded anew at
/// each width of a dragged window would wander.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReaderPlace {
    anchor: Anchor,
    /// When `anchor` is inside a page: where in it.
    within: Option<Within>,
    /// How the view was left when it was last put here.
    stands: Stands,
    /// Whether the place is on a page of a PDF: a move to a place on a page
    /// takes a new layout.
    on_page: bool,
}

impl ReaderPlace {
    /// Whether this place is on a page of a PDF.
    pub(crate) fn is_on_page(&self) -> bool {
        self.on_page
    }

    /// Where the view of `layout` is: on a page of a PDF, or else in text.
    /// `None` where there is no place to keep, on a page that only stands in,
    /// where a jump such as `G` came before the pages there were laid out, and
    /// in text while the view waits for a line.
    fn of(layout: &Layout, went: Option<Went>) -> Option<Self> {
        let row = Self::on_row(layout).or_else(|| Self::in_text(layout))?;
        // At a page's top the place is that page, also where the view is at
        // the end: only `G` and `End` mean the end there, and a move to a file
        // that stopped there, whose file the page's top would leave below.
        let top = layout.view.top();
        let stopped = went.is_some_and(|went| went.top == Some(top));
        let at_a_top = row.on_page && !stopped && matches!(row.anchor, Anchor::At { lines: 0, .. });
        Some(match layout.view.at_end() && !at_a_top {
            true => Self {
                anchor: Anchor::End,
                within: None,
                ..row
            },
            false => row,
        })
    }

    /// The row at the top of the view, when it is no page's. A page that only
    /// stands in is coarser than a row, so the view there is no place, also at
    /// the end: the layout that has the page's rows reads it off the view.
    fn in_text(layout: &Layout) -> Option<Self> {
        if layout.view.need().is_some() {
            return None;
        }
        let top = layout.lines.get(layout.view.top());
        if top.is_some_and(|line| line.stand_in > 0) {
            return None;
        }
        Some(Self {
            // Exact: a blank line at the top stays there.
            anchor: far_pages::anchor_of(layout, true),
            within: None,
            stands: Stands::of(layout.view),
            on_page: false,
        })
    }

    /// [`ReaderPlace::of`] as the row of the page at the top of the view, also
    /// where that is the end of the document; `None` when the top is on no
    /// page.
    pub(super) fn on_row(layout: &Layout) -> Option<Self> {
        let room = layout.shown.pages?;
        if layout.shown.lone_pdf().is_none() {
            let top = layout.view.top();
            if layout.lines.get(top).is_some_and(|line| line.stand_in > 0) {
                return None;
            }
            page_on(layout.shown.content, layout.map, top)?;
        }
        // Exact: the blank line that sets a failed page apart stays.
        let anchor = far_pages::anchor_of(layout, true);
        let within = match &anchor {
            Anchor::At { pos, lines } => (usize::try_from(*lines).ok())
                .zip(page_of(layout.shown.content, pos))
                .and_then(|(into, page)| {
                    if !drawn_at(layout, pos) {
                        return Some(Within::Reason);
                    }
                    let rows = page_rows(page.points(), room);
                    (into < rows).then_some(Within::Page(into, rows))
                }),
            Anchor::Start | Anchor::End => None,
        };
        Some(Self {
            anchor,
            within,
            stands: Stands::of(layout.view),
            on_page: true,
        })
    }

    /// The top of the page `at`, from `view`.
    pub(super) fn top_of(at: PageAt, view: &View) -> Self {
        Self {
            anchor: Anchor::At {
                pos: page_start(at),
                lines: 0,
            },
            within: None,
            stands: Stands::of(view),
            on_page: true,
        }
    }

    /// Row `row` of the page that `at` is in, or with -1 the line above the
    /// page, from the view of `layout`; `None` when `at` is in no page.
    pub(super) fn on_page_row(at: &Pos, row: isize, layout: &Layout) -> Option<Self> {
        let room = layout.shown.pages?;
        let page = page_of(layout.shown.content, at)?;
        let rows = page_rows(page.points(), room);
        let at = PageAt::of(at)?;
        let into = usize::try_from(row).ok();
        Some(Self {
            anchor: Anchor::At {
                pos: page_start(at),
                lines: row,
            },
            within: into.map(|into| Within::Page(into, rows)),
            stands: Stands::of(layout.view),
            on_page: true,
        })
    }

    /// The end of the document, from `view`; `on_page` when it is in the
    /// pages of a PDF.
    pub(super) fn end(view: &View, on_page: bool) -> Self {
        Self {
            anchor: Anchor::End,
            within: None,
            stands: Stands::of(view),
            on_page,
        }
    }

    /// The place at `anchor`, one in text that no view has been put at yet:
    /// the next layout does that.
    pub(super) fn unput(anchor: Anchor) -> Self {
        Self {
            anchor,
            within: None,
            stands: Stands::On(0),
            on_page: false,
        }
    }

    /// What this place waits for, a place or the end, when the view was left
    /// waiting for that.
    fn waiting(&self) -> Option<&Need> {
        match &self.stands {
            Stands::Waits(need) if need.outlasts_layout() => Some(need),
            _ => None,
        }
    }

    /// The anchor of this place, its rows as they were: for
    /// [`ReaderPlace::scale`] to make fit the layout it is put in.
    pub(crate) fn anchor(&self) -> Anchor {
        self.anchor.clone()
    }

    /// Whether `view` is still where this place put it: the reader has not
    /// moved since. The end stays put also where the view has followed it on
    /// to lines that came later, as after a `G` that waited for them.
    pub(crate) fn stays_in(&self, view: &View) -> bool {
        let as_left = match &self.stands {
            Stands::On(top) => view.need().is_none() && *top == view.top(),
            Stands::Waits(need) => view.need() == Some(need),
        };
        as_left || matches!(self.anchor, Anchor::End) && view.at_end()
    }

    /// Notes that `view` was put here, on the line `top`: a wait that has
    /// ended since may have taken it elsewhere.
    pub(crate) fn put(&mut self, view: &View, top: usize) {
        self.stands = Stands::put(view, top);
    }

    /// Makes `anchor`, that of this place, fit the page as `inputs` show it,
    /// the first document shown numbered `first`. A page that failed since the place
    /// was taken on it, or that is to be drawn after all, takes the place to
    /// its first line, where it stays; or to the blank line after its reason,
    /// when a page failed of which the window showed the last row alone and
    /// the page after it is drawn.
    pub(crate) fn scale(
        &mut self,
        anchor: &mut Anchor,
        content: Content,
        inputs: &Inputs,
        first: usize,
    ) {
        let (Some(within), Anchor::At { pos, lines }) = (self.within, anchor) else {
            return;
        };
        let Some(page) = page_of(content, pos) else {
            return;
        };
        let room = inputs.page_room();
        let rows = page_rows(page.points(), room);
        // Where row `into` of a page of `of` rows is now.
        let now = |into: usize, of: usize| (into * rows + of / 2) / of;
        match (
            within,
            page_failed(&inputs.images, page, room, first + pos.file),
        ) {
            (Within::Page(into, of), false) => {
                *lines = now(into, of).min(rows.saturating_sub(1)) as isize;
            }
            // As the reader left it in the reason.
            (Within::Reason, true) => {}
            // Of the page only its last row was in the window, and the reason
            // is a row longer, as a blank line sets it apart from a drawn page
            // after it: the place is that line, or the last row of the window
            // would go out of it.
            (Within::Page(into, of), true)
                if now(into, of) + 1 >= rows
                    && let Some(next) = drawn_after(content, pos, inputs, first) =>
            {
                self.anchor = Anchor::At {
                    pos: next.clone(),
                    lines: -1,
                };
                self.within = None;
                (*pos, *lines) = (next, -1);
            }
            (_, failed) => {
                *lines = 0;
                if let Anchor::At { lines, .. } = &mut self.anchor {
                    *lines = 0;
                }
                self.within = Some(match failed {
                    true => Within::Reason,
                    false => Within::Page(0, rows),
                });
            }
        }
    }
}

/// The start of the page right after the one that `pos` is in, in the same
/// file, when there is one that has not failed; the first document shown is
/// numbered `first`.
fn drawn_after(content: Content, pos: &Pos, inputs: &Inputs, first: usize) -> Option<Pos> {
    let at = PageAt::of(pos)?;
    let next = page_start(PageAt {
        page: at.page + 1,
        ..at
    });
    let page = page_of(content, &next)?;
    let failed = page_failed(&inputs.images, page, inputs.page_room(), first + at.file);
    (!failed).then_some(next)
}

/// Whether the page that `pos` is in is laid out as a page to be drawn, its
/// picture or the lines that stand in for a far one, and not as the reason it
/// failed.
fn drawn_at(layout: &Layout, pos: &Pos) -> bool {
    let start = PageAt::of(pos).map(page_start);
    let line = start.and_then(|start| layout.map.line_of(&start));
    line.and_then(|line| layout.lines.get(line))
        .is_none_or(|line| line.image.is_some() || line.stand_in > 0)
}

impl Aligned for ReaderPlace {
    /// The same place in another version of the file, which a reload is not a
    /// move from.
    fn aligned(&self, moves: &Moves) -> Option<Self> {
        // A place whose wait names what is gone is none.
        let stands = match &self.stands {
            Stands::Waits(need) if need.outlasts_layout() => Stands::Waits(need.aligned(moves)?),
            stands => stands.clone(),
        };
        Some(Self {
            anchor: self.anchor.aligned(moves)?,
            stands,
            ..self.clone()
        })
    }
}

impl ReaderPlace {
    /// Whether the page is one that a replaced file showed, so that the place
    /// becomes the first line of the file's first block and is none in the
    /// pages any more.
    pub(crate) fn is_gone(&self, moves: &Moves) -> bool {
        matches!(&self.anchor, Anchor::At { pos, .. } if moves.is_gone(pos))
    }
}

impl DocumentState {
    /// Whether the reader's place is on a page of a PDF; `false` when there
    /// is none.
    pub(crate) fn on_page(&self) -> bool {
        (self.place.as_ref()).is_some_and(|held| held.value().is_on_page())
    }

    /// Notes that `view`, that of the new layout, was put at the place, on
    /// the line `put`, and then taken to `need`, what it waited for, where
    /// that is still there. A place that waited for something else, or for
    /// what is gone, is none.
    pub(crate) fn put_at(&mut self, view: &View, put: usize, need: Option<&Need>) {
        let waited = (self.place.as_ref()).and_then(|held| held.value().waiting());
        let top = match waited {
            Some(waited) if Some(waited) != need => {
                self.place = None;
                return;
            }
            // The wait ended here, or goes on.
            Some(_) => view.top(),
            None => put,
        };
        if let Some(place) = &mut self.place {
            place.value_mut().put(view, top);
        }
    }

    /// The wait for `need` ended in `view`: the place that waited for it
    /// stands where the view is now, unless `came` is false, as when no line
    /// shows what was waited for. A place that did not wait for it is none.
    pub(crate) fn land_place(&mut self, view: &View, need: &Need, came: bool) {
        self.place =
            (self.place.take()).filter(|held| came && held.value().waiting() == Some(need));
        if let Some(place) = &mut self.place {
            place.value_mut().put(view, view.top());
        }
    }

    /// Takes the reader to the end of the document that `layout` shows, as
    /// `G` does, also when the view is there and does not move. In a PDF
    /// alone it lets go of the entry of the contents bar.
    pub(super) fn go_to_end(&mut self, layout: &Layout) {
        let Some(edition) = &self.edition else {
            return;
        };
        let lone = layout.shown.lone_pdf().is_some();
        self.place = Some(Held::new(edition, ReaderPlace::end(layout.view, lone)));
        if lone {
            self.bar.leave_reached();
        }
    }

    /// Keeps `held`, a place gone back to that the view of `layout` was just
    /// put at, or waits for. On a page of a PDF that the view has come to,
    /// none is kept: it is read off the view, which says how far into the
    /// page.
    pub(super) fn go_back_to(&mut self, held: &Held<Anchor>, layout: &Layout) {
        let on_page = layout.view.need().is_none() && ReaderPlace::on_row(layout).is_some();
        self.place = (!on_page).then(|| {
            held.map(|anchor| {
                let mut place = ReaderPlace::unput(anchor.clone());
                place.put(layout.view, layout.view.top());
                place
            })
        });
    }

    /// Makes the place fit a layout of `content` with `inputs`, the document
    /// numbered `first`: inside a page of a PDF it is as far into the page, in
    /// proportion, as it was, and on the reason of one that failed. Called
    /// before anything reads the place of the next layout (`Next::place`).
    pub(crate) fn scale_place(&mut self, content: Content, inputs: &Inputs, first: usize) {
        // While the view waits, the anchor of the next layout is the row on
        // the screen, and not the place.
        if let Some(page) = &mut self.place
            && page.value().waiting().is_none()
            && let Some(anchor) = &mut self.next.anchor
        {
            page.value_mut()
                .scale(anchor.value_mut(), content, inputs, first);
        }
    }

    /// The reader's place in what `layout` shows: the one they came to, or
    /// where the view is when they have moved since. `None` where there is no
    /// place to keep, as [`ReaderPlace::of`] says, and while the view waits
    /// for a place or the end that no kept place is for.
    pub(super) fn place_held(&self, layout: &Layout) -> Option<Held<ReaderPlace>> {
        let edition = self.edition.as_ref()?;
        let kept = (self.place.as_ref()).filter(|held| {
            held.get(edition)
                .is_some_and(|place| place.stays_in(layout.view))
        });
        (kept.cloned()).or_else(|| {
            // While the view waits for a place or the end, nothing is read off
            // it and kept.
            if layout.view.need().is_some_and(Need::outlasts_layout) {
                return None;
            }
            Some(Held::new(edition, ReaderPlace::of(layout, self.went)?))
        })
    }

    /// Drops an end in text that new lines of the same content, as pictures
    /// that came, pushed off `view`, whose lines are `lines` many: the row on
    /// the screen is the reader's place then, or the next layout would take
    /// them there, perhaps screens away.
    pub(crate) fn drop_pushed_end(&mut self, view: &View, lines: usize) {
        let shows_end = view.is_whole() && view.visible().end >= lines;
        if view.need().is_none() && !shows_end {
            self.place = (self.place.take())
                .filter(|held| held.value().is_on_page() || held.value().anchor() != Anchor::End);
        }
    }

    /// Keeps the reader's place in what `layout` shows for the layout that
    /// follows it, and gives its anchor; `None` where there is none to keep.
    pub(crate) fn hold_place(&mut self, layout: &Layout) -> Option<Anchor> {
        let mut held = self.place_held(layout);
        // The end of a stream may be on a page, which following leaves as it
        // is.
        if layout.view.need().is_none()
            && let Some(held) = &mut held
            && held.value().anchor == Anchor::End
            && ReaderPlace::on_row(layout).is_some()
        {
            held.value_mut().on_page = true;
        }
        if held.as_ref().is_some_and(|held| held.value().is_on_page()) {
            // A jump from the bar whose view has moved since is over. In text
            // a view may have moved on without a key, as when following, which
            // ends no jump.
            self.bar.keep_reached(layout.view.top());
        }
        let anchor = held.as_ref().map(|held| held.value().anchor());
        self.place = held;
        anchor
    }
}

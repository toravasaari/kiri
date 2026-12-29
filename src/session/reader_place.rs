//! The reader's place in the pages of a PDF: where the reader is, kept from
//! one layout to the next for as long as they do not move.
//!
//! A zoom, a window of another size or a picture that comes makes a new
//! layout, and the view is put back at the place, not at the top line of the
//! layout before it. The place is read off the view once the reader has moved.

use crate::session::document::{DocumentState, Went};
use crate::session::edition::{Aligned, Held, Moves};
use crate::session::far_pages::{self, page_on};
use crate::session::frame::Layout;
use crate::session::pages::{PageAt, page_of, page_start};
use crate::session::view::{Anchor, View};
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

/// Where the reader is on a page of a PDF, as they came there, for as long as they do
/// not move. A zoom, a window of another size, a rest or a picture
/// that comes makes a new layout, and the view of each is put here: at the
/// end of the document, or as far into a page in proportion as the reader
/// was, or on the reason of a page that turned out to have failed. Read off
/// the view of each layout instead, the end would be a row like any other
/// after one, a view that the end of a shorter document holds back would take
/// that for the reader's place, and a place rounded anew at each width of a
/// dragged window would wander.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReaderPlace {
    anchor: Anchor,
    /// When `anchor` is inside a page: where in it.
    within: Option<Within>,
    /// The top line of the view that was last put here.
    top: usize,
    /// Whether the place is on a page of a PDF. Every place is, for now; a
    /// move to a place on a page takes a new layout.
    on_page: bool,
}

impl ReaderPlace {
    /// Whether this place is on a page of a PDF.
    pub(crate) fn is_on_page(&self) -> bool {
        self.on_page
    }

    /// Where the view of `layout` is, when it shows the pages of a PDF. In a
    /// stream only a top that is on a page is a place in the pages: on text the
    /// view's ordinary anchor keeps it, as on a page that only stands in, where
    /// a jump such as `G` came before the pages there were laid out.
    fn of(layout: &Layout, went: Option<Went>) -> Option<Self> {
        let row = Self::on_row(layout)?;
        // At a page's top the place is that page, also where the view is at
        // the end: only `G` and `End` mean the end there, and a move to a file
        // that stopped there, whose file the page's top would leave below.
        let stopped = went.is_some_and(|went| went.top == Some(row.top));
        let at_a_top = !stopped && matches!(row.anchor, Anchor::At { lines: 0, .. });
        Some(match layout.view.at_end() && !at_a_top {
            true => Self::end(row.top),
            false => row,
        })
    }

    /// [`ReaderPlace::of`] as the row of the page at the top of the view, also
    /// where that is the end of the document.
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
            top: layout.view.top(),
            on_page: true,
        })
    }

    /// The top of the page `at`, from a view with the top line `top`.
    pub(super) fn top_of(at: PageAt, top: usize) -> Self {
        Self {
            anchor: Anchor::At {
                pos: page_start(at),
                lines: 0,
            },
            within: None,
            top,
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
            top: layout.view.top(),
            on_page: true,
        })
    }

    /// The end of the document, from a view with the top line `top`.
    pub(super) fn end(top: usize) -> Self {
        Self {
            anchor: Anchor::End,
            within: None,
            top,
            on_page: true,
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
        self.top == view.top() || matches!(self.anchor, Anchor::End) && view.at_end()
    }

    /// Notes that a view with the top line `top` was put here.
    pub(crate) fn put(&mut self, top: usize) {
        self.top = top;
    }

    /// Makes `anchor`, that of this place, fit the page as `inputs` show it,
    /// the first document shown numbered `first`. A page that failed since the place
    /// was taken on it, or that is to be drawn after all, takes the place to
    /// its first line, where it stays.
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
        match (
            within,
            page_failed(&inputs.images, page, room, first + pos.file),
        ) {
            (Within::Page(into, of), false) => {
                let into = (into * rows + of / 2) / of;
                *lines = into.min(rows.saturating_sub(1)) as isize;
            }
            // As the reader left it in the reason.
            (Within::Reason, true) => {}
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
        Some(Self {
            anchor: self.anchor.aligned(moves)?,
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

    /// Notes that the view of the new layout, put at the place, has the top
    /// line `top`.
    pub(crate) fn put_at(&mut self, top: usize) {
        if let Some(place) = &mut self.place {
            place.value_mut().put(top);
        }
    }

    /// Makes the place fit a layout of `content` with `inputs`, the document
    /// numbered `first`: inside a page of a PDF it is as far into the page, in
    /// proportion, as it was, and on the reason of one that failed. Called
    /// before anything reads the place of the next layout (`Next::place`).
    pub(crate) fn scale_place(&mut self, content: Content, inputs: &Inputs, first: usize) {
        if let Some(page) = &mut self.place
            && let Some(anchor) = &mut self.next.anchor
        {
            page.value_mut()
                .scale(anchor.value_mut(), content, inputs, first);
        }
    }

    /// The reader's place in the pages of a PDF that `layout` shows: the one
    /// they came to, or where the view is when they have moved since. `None`
    /// without pages of a PDF, and in a stream where the top is on none.
    pub(super) fn page_held(&self, layout: &Layout) -> Option<Held<ReaderPlace>> {
        let edition = self.edition.as_ref()?;
        let kept = (self.place.as_ref()).filter(|held| {
            held.get(edition)
                .is_some_and(|page| page.stays_in(layout.view))
        });
        (kept.cloned()).or_else(|| Some(Held::new(edition, ReaderPlace::of(layout, self.went)?)))
    }
}

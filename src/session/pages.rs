//! The pages of a PDF in the pager: the page turns, `v`'s zoom to a page and
//! the reader's place. Space, `b`, PgDn and PgUp stop at the tops of the
//! pages, `v` zooms once so that a page fills the window, and the reader's
//! place, or the end of the document, stays until the reader moves.
//!
//! A page turn by the window's rows would skip into the page after wherever a
//! page is not as tall as the window, so Space and PgDn go to the next page's
//! top when the rest of this one fits, and a window otherwise; `b` and PgUp
//! do the same upward. A lone PDF's blocks are its pages, so the map says
//! where each starts.

use std::time::Instant;

use crate::session::document::DocumentState;
use crate::session::edition::{Aligned, Held, Moves};
use crate::session::far_pages::{self, page_on};
use crate::session::frame::Layout;
use crate::session::reveal::Show;
use crate::session::state::{State, zoom_words};
use crate::session::step::Effect;
use crate::session::view::{Anchor, Motion, View};
use crate::typeset::driver::Content;
use crate::typeset::images::size::{PageRoom, page_filling_zoom, page_rows, page_zoom};
use crate::typeset::inputs::Inputs;
use crate::typeset::locate::Map;
use crate::typeset::model::{Block, Document, PdfPage};
use crate::typeset::position::Pos;

/// What the status line says of the page of `points` shown at the zoom in
/// `room`: the percent in effect, with a star where the window holds it
/// below the zoom.
pub(crate) fn zoom_said(points: (f64, f64), room: PageRoom) -> String {
    let shown = page_zoom(points, room);
    let star = if shown.held { "*" } else { "" };
    zoom_words(shown.percent) + star
}

impl State {
    /// Moves the view by `motion`. `G`, `End`, `g` and Home are going to the
    /// end or the start of the pages of a PDF also from a view that is there
    /// and does not move.
    pub(crate) fn travel(&mut self, motion: Motion, layout: &mut Layout) {
        layout.scroll(motion);
        match motion {
            Motion::End => self.document_mut().go_to_end(layout),
            // The next layout reads the start off the view.
            Motion::Start => self.document_mut().next.page = None,
            _ => {}
        }
    }

    /// Answers `v`: the zoom at which a page of a PDF fills the window, once,
    /// with its top at the window's: the page at the top of the view when it
    /// is there from its top and whole, and otherwise the one with the most
    /// rows. Nothing is remembered. Nothing happens without pages of a PDF, or
    /// in a window whose height is not known.
    pub(crate) fn zoom_to_page(&mut self, layout: &mut Layout, now: Instant) -> Vec<Effect> {
        let Some(room) = layout.shown.pages.filter(|_| layout.shown.fits) else {
            return Vec::new();
        };
        let Some(number) = page_to_fill(layout) else {
            return Vec::new();
        };
        let Some(page) = page_of(layout.shown.content, &page_start(number)) else {
            return Vec::new();
        };
        let Some(zoom) = page_filling_zoom(page.points(), room, layout.view.rows()) else {
            return Vec::new();
        };
        // A move: a `G` that still waits for pages is done waiting.
        layout.view.settled();
        self.document_mut().go_to_page(number, layout);
        self.set_zoom(zoom, Some((page, room)), layout, now)
    }
}

/// Where the reader of a PDF is, as they came there, for as long as they do
/// not move. A zoom, a window of another size, a rest or a picture
/// that comes makes a new layout, and the view of each is put here: at the
/// end of the document, or as far into a page in proportion as the reader
/// was. Read off the view of each layout instead, the end would be a row like
/// any other after one, a view that the end of a shorter document holds back
/// would take that for the reader's place, and a place rounded anew at each
/// width of a dragged window would wander.
#[derive(Debug, Clone)]
pub(crate) struct PagePlace {
    anchor: Anchor,
    /// When `anchor` is inside a page: its rows below the page's top, of the
    /// rows the page had then.
    share: Option<(usize, usize)>,
    /// The top line of the view that was last put here.
    top: usize,
}

impl PagePlace {
    /// Where the view of `layout` is, when it shows the pages of a PDF.
    fn of(layout: &Layout) -> Option<Self> {
        let room = layout.shown.pages?;
        // Exact: the blank line that sets a failed page apart stays.
        let exact = far_pages::anchor_of(layout, true);
        // At a page's top the place is that page, also where the view is at
        // the end: only `G` and `End` mean the end there.
        let at_a_top = matches!(exact, Anchor::At { lines: 0, .. });
        let anchor = match layout.view.at_end() && !at_a_top {
            true => Anchor::End,
            false => exact,
        };
        let share = match &anchor {
            Anchor::At { pos, lines } => (usize::try_from(*lines).ok())
                .zip(page_of(layout.shown.content, pos))
                .map(|(into, page)| (into, page_rows(page.points(), room)))
                .filter(|(into, rows)| into < rows),
            Anchor::Start | Anchor::End => None,
        };
        Some(Self {
            anchor,
            share,
            top: layout.view.top(),
        })
    }

    /// The top of page `number`, counted from 0, from a view with the top line
    /// `top`.
    fn top_of(number: usize, top: usize) -> Self {
        Self {
            anchor: Anchor::At {
                pos: page_start(number),
                lines: 0,
            },
            share: None,
            top,
        }
    }

    /// The end of the document, from a view with the top line `top`.
    fn end(top: usize) -> Self {
        Self {
            anchor: Anchor::End,
            share: None,
            top,
        }
    }

    /// The anchor of this place, its rows as they were: for
    /// [`PagePlace::scale`] to make fit the layout it is put in.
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

    /// Makes `anchor`, that of this place, fit the page as `inputs` show it.
    pub(crate) fn scale(&self, anchor: &mut Anchor, content: Content, room: PageRoom) {
        let (Some((into, of)), Anchor::At { pos, lines }) = (self.share, anchor) else {
            return;
        };
        let Some(page) = page_of(content, pos) else {
            return;
        };
        let rows = page_rows(page.points(), room);
        let into = (into * rows + of / 2) / of;
        *lines = into.min(rows.saturating_sub(1)) as isize;
    }
}

impl Aligned for PagePlace {
    /// The same place in another version of the file, which a reload is not a
    /// move from.
    fn aligned(&self, moves: &Moves) -> Option<Self> {
        Some(Self {
            anchor: self.anchor.aligned(moves)?,
            ..self.clone()
        })
    }
}

impl DocumentState {
    /// Keeps the reader's place in the pages of a PDF that `layout` shows, for
    /// the layout that follows it: the one they came to, or where the view is
    /// when they have moved since. Gives its anchor; `None` when `layout`
    /// shows no pages.
    pub(crate) fn keep_page(&mut self, layout: &Layout) -> Option<Anchor> {
        let held = self.page_place(layout);
        let anchor = held.as_ref().map(|held| held.value().anchor());
        self.next.page = held;
        anchor
    }

    /// Takes the place that [`DocumentState::keep_page`] keeps.
    fn page_place(&mut self, layout: &Layout) -> Option<Held<PagePlace>> {
        let edition = self.edition.as_ref()?;
        let kept = (self.next.page.take()).filter(|held| {
            held.get(edition)
                .is_some_and(|page| page.stays_in(layout.view))
        });
        kept.or_else(|| Some(Held::new(edition, PagePlace::of(layout)?)))
    }

    /// Takes the reader to the top of page `number` of the pages that `layout`
    /// shows, as `v` does: the view of the next layout is put there.
    fn go_to_page(&mut self, number: usize, layout: &Layout) {
        if let Some(edition) = &self.edition {
            let place = PagePlace::top_of(number, layout.view.top());
            self.next.page = Some(Held::new(edition, place));
        }
    }

    /// Takes the reader to the end of the pages that `layout` shows, as `G`
    /// does, also when the view is there and does not move.
    fn go_to_end(&mut self, layout: &Layout) {
        if let Some(edition) = &self.edition
            && layout.shown.pages.is_some()
        {
            let end = PagePlace::end(layout.view.top());
            self.next.page = Some(Held::new(edition, end));
        }
    }
}

/// The line the last page of a PDF starts on, when all of the page fits in a
/// window of `rows` rows: its top is then the last stop of the view. `None`
/// elsewhere, and until the layout has come to that page.
pub(crate) fn last_stop(
    content: Content,
    inputs: &Inputs,
    map: &Map,
    rows: usize,
) -> Option<usize> {
    let blocks = &drawn_pdf(content, inputs)?.blocks;
    let Some(Block::PdfPage(page)) = blocks.last() else {
        return None;
    };
    if page_rows(page.points(), inputs.page_room()) > rows {
        return None;
    }
    map.line_of(&page_start(blocks.len() - 1))
}

/// The document of `content` when it is a PDF whose pages are drawn as
/// pictures on a terminal of `inputs`.
pub(crate) fn drawn_pdf<'a>(content: Content<'a>, inputs: &Inputs) -> Option<&'a Document> {
    let Content::Document(document) = content else {
        return None;
    };
    let pdf = matches!(document.blocks.first(), Some(Block::PdfPage(_)));
    (pdf && inputs.caps.draws_images()).then_some(document)
}

/// The page, counted from 0, that `v` zooms to in the view of `layout`.
fn page_to_fill(layout: &Layout) -> Option<usize> {
    let top = layout.view.top();
    // From its top: whole, or else it fills the window and has the most rows.
    let at_top =
        page_on(layout.map, top).filter(|&page| layout.map.line_of(&page_start(page)) == Some(top));
    at_top.or_else(|| most_seen(layout))
}

/// The page, counted from 0, with the most rows in the view of `layout`,
/// the upper one on a tie.
fn most_seen(layout: &Layout) -> Option<usize> {
    let mut seen: Vec<(usize, usize)> = Vec::new();
    for line in layout.view.visible() {
        let Some(page) = page_on(layout.map, line) else {
            continue;
        };
        let rows = layout.view.rows_in(line..line + 1);
        match seen.last_mut() {
            Some((last, sum)) if *last == page => *sum += rows,
            _ => seen.push((page, rows)),
        }
    }
    // The greatest is the last of equals: from the end, the upper one.
    let most = seen.into_iter().rev().max_by_key(|&(_, rows)| rows);
    most.map(|(page, _)| page)
}

/// The page of a lone PDF that `pos` is in.
pub(crate) fn page_of<'a>(content: Content<'a>, pos: &Pos) -> Option<&'a PdfPage> {
    let Content::Document(document) = content else {
        return None;
    };
    match document.blocks.get(pos.top_block()?)? {
        Block::PdfPage(page) => Some(page),
        _ => None,
    }
}

impl Layout<'_> {
    /// Moves the view by `motion`. A page turn, by Space, `b`, PgDn or PgUp, in
    /// the drawn pages of a PDF stops at their tops.
    pub(crate) fn scroll(&mut self, motion: Motion) {
        let Content::Document(document) = self.shown.content else {
            return self.view.scroll(motion);
        };
        match motion {
            Motion::TurnDown | Motion::PageDown if self.shown.pages.is_some() => {
                let size = (self.lines.len(), document.blocks.len());
                next_page(self.view, self.map, size);
            }
            Motion::TurnUp | Motion::PageUp if self.shown.pages.is_some() => {
                page_above(self.view, self.map);
            }
            motion => self.view.scroll(motion),
        }
    }
}

/// A page turn down in `view`, of a layout with the `map` and `laid` lines of
/// a PDF of `pages` pages: when the rest of the page fits in the window, the
/// top of the next page becomes the top line, and otherwise the view moves a
/// window, so that nothing of a tall page is skipped. On the last page, when
/// the rest of it fits, the view stays. A page the layout has not come to yet
/// is waited for when the window reaches past the laid lines.
pub(crate) fn next_page(view: &mut View, map: &Map, (laid, pages): (usize, usize)) {
    // The page of the top line, or of the one above a blank line.
    let Some((_, current)) = page_at_or_above(map, view.top() + 1) else {
        return;
    };
    let next = current + 1;
    let line = (next < pages)
        .then(|| map.line_of(&page_start(next)))
        .flatten();
    // Past the last row of the page: a blank line may lie between it and the
    // next one.
    let end = (view.top()..line.unwrap_or(laid))
        .rev()
        .find(|&line| page_on(map, line) == Some(current))
        .map_or(view.top(), |last| last + 1);
    if view.rows_in(view.top()..end) > view.rows() {
        return view.scroll(Motion::PageDown);
    }
    if next >= pages {
        return;
    }
    if let Some(line) = line {
        view.go_to(line);
    }
    // A whole layout waits for nothing.
    if line.is_none_or(|line| line + view.rows() > laid) {
        view.wait_for(page_start(next)..page_start(next + 1), Show::Top);
    }
}

/// A page turn up in `view`: the page of the last row above the top one is
/// this page from inside it, and the one above from its top. When all of it
/// down to that row fits in the window, its top becomes the top line;
/// otherwise the view shows the window that ends with that row.
fn page_above(view: &mut View, map: &Map) {
    let Some((last, page)) = page_at_or_above(map, view.top()) else {
        return;
    };
    let Some(start) = map.line_of(&page_start(page)) else {
        return;
    };
    if view.rows_in(start..last + 1) <= view.rows() {
        view.go_to(start);
    } else {
        view.go_to(last + 1);
        view.scroll(Motion::PageUp);
    }
}

/// The last of the lines before line `end` that shows a page, and that page,
/// counted from 0.
fn page_at_or_above(map: &Map, end: usize) -> Option<(usize, usize)> {
    (0..end)
        .rev()
        .find_map(|line| Some((line, page_on(map, line)?)))
}

/// The place where page `page`, counted from 0, starts: the block of a lone
/// PDF that it is.
pub(crate) fn page_start(page: usize) -> Pos {
    Pos::block(0, &[page])
}

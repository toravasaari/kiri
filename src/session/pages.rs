//! The pages of a PDF in the pager: the fit, the page turns in it, and the
//! reader's place. `v` turns the fit on and off, going into it at the top of
//! the page seen most, a page turn lands on the top of a page while it is on,
//! and the reader's place, or the end of the document, stays until the reader
//! moves.
//!
//! In the fit each page is at most as tall as the window, but the window's
//! width can keep it shorter, so a page down by the window's rows would skip
//! into the page after. A lone PDF's blocks are its pages, so the map says
//! where each starts.

use std::time::Instant;

use crate::session::document::DocumentState;
use crate::session::edition::{Aligned, Held, Moves};
use crate::session::far_pages::{self, page_on};
use crate::session::frame::Layout;
use crate::session::reveal::Show;
use crate::session::state::{State, Told};
use crate::session::step::Effect;
use crate::session::view::{Anchor, Motion, View};
use crate::typeset::driver::Content;
use crate::typeset::images::size::{PageRoom, page_rows, page_zoom};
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
    format!("zoom: {} %{star}", shown.percent)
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

    /// Answers `v`: the pages of a PDF fitted to the window's height, or at
    /// the zoom as it was, and a word on the status line for a while about
    /// which. Nothing without a page at the top of the view, or in a window
    /// whose height is not known.
    pub(crate) fn flip_fit(&mut self, layout: &Layout, now: Instant) -> Vec<Effect> {
        let Some((page, room)) = layout.top_page().filter(|_| layout.shown.fits) else {
            return Vec::new();
        };
        self.zoom.fit_page = !self.zoom.fit_page;
        let into = self.zoom.fit_page;
        self.document_mut().keep_through_fit(layout, into);
        let said = match self.zoom.fit_page {
            true => "zoom: fit page".to_owned(),
            false => zoom_said(page.points(), room.at_zoom(self.zoom.percent)),
        };
        self.told = Some(Told::fading(said, now));
        vec![
            Effect::SetZoom(self.zoom),
            Effect::Relayout { reuse: false },
        ]
    }
}

/// Where the reader of a PDF is, as they came there, for as long as they do
/// not move. A zoom, the fit, a window of another size, a rest or a picture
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
    /// Where the page that `v` took starts: the next `v` takes it again, as
    /// long as the reader does not move.
    taken: Option<Pos>,
}

impl PagePlace {
    /// Where the view of `layout` is, when it shows the pages of a PDF.
    fn of(layout: &Layout) -> Option<Self> {
        let room = layout.shown.pages?;
        let anchor = match layout.view.at_end() {
            true => Anchor::End,
            // Exact: a blank top line between two pages stays.
            false => far_pages::anchor_of(layout, true),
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
            taken: None,
        })
    }

    /// The end of the document, from a view with the top line `top`.
    fn end(top: usize) -> Self {
        Self {
            anchor: Anchor::End,
            share: None,
            top,
            taken: None,
        }
    }

    /// The page, counted from 0, that `v` takes at this place in the view of
    /// `layout`, whose pages have `room`: the one with the most rows in the
    /// window. Where the end of the document holds the view above this place,
    /// and at a page's top in the fit, it is the page of the place, as the
    /// reader has not moved from it.
    fn choose(&self, layout: &Layout, room: PageRoom) -> Option<usize> {
        let fit = room.fit_rows.is_some();
        let mut anchor = self.anchor();
        self.scale(&mut anchor, layout.shown.content, room);
        let own = match anchor {
            Anchor::Start => fit.then_some(0),
            Anchor::At { pos, lines } => {
                // A place that no line shows yet is below the view.
                let held = (layout.map.line_of(&pos))
                    .is_none_or(|line| line.saturating_add_signed(lines) > layout.view.top());
                (held || fit && lines == 0)
                    .then(|| pos.top_block())
                    .flatten()
            }
            // The end stays the end, whatever page is taken.
            Anchor::End => None,
        };
        own.or_else(|| most_seen(layout))
    }

    /// This place at the top of page `number`, where `v` goes into the fit.
    /// The end of the document stays the end, and the start the start when
    /// the page is the first.
    fn at_top_of(self, number: usize, content: Content, room: PageRoom) -> Self {
        let start = page_start(number);
        let page = match (&self.anchor, page_of(content, &start)) {
            (Anchor::End, _) | (_, None) => return self,
            (Anchor::Start, _) if number == 0 => return self,
            (_, Some(page)) => page,
        };
        Self {
            share: Some((0, page_rows(page.points(), room))),
            anchor: Anchor::At {
                pos: start,
                lines: 0,
            },
            ..self
        }
    }

    /// The anchor of this place, its rows as they were: for
    /// [`PagePlace::scale`] to make fit the layout it is put in.
    pub(crate) fn anchor(&self) -> Anchor {
        self.anchor.clone()
    }

    /// Whether the view whose top line is `top` is still where this place put
    /// it: the reader has not moved since.
    pub(crate) fn put_at(&self, top: usize) -> bool {
        self.top == top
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
            taken: self.taken.as_ref().and_then(|pos| moves.pos(pos)),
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
        let top = layout.view.top();
        let kept = (self.next.page.take())
            .filter(|held| held.get(edition).is_some_and(|page| page.put_at(top)));
        kept.or_else(|| Some(Held::new(edition, PagePlace::of(layout)?)))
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

    /// Takes the reader's place through `v`: the page it takes is kept until
    /// the reader moves, and going `into` the fit the place is at its top.
    fn keep_through_fit(&mut self, layout: &Layout, into: bool) {
        let place = self.page_place(layout).zip(layout.shown.pages);
        let Some(edition) = &self.edition else {
            return;
        };
        self.next.page = place.and_then(|(held, room)| {
            let mut place = held.get(edition)?.clone();
            let kept = place.taken.as_ref().and_then(Pos::top_block);
            if let Some(number) = kept.or_else(|| place.choose(layout, room)) {
                place.taken = Some(page_start(number));
                if into {
                    place = place.at_top_of(number, layout.shown.content, room);
                }
            }
            Some(Held::new(edition, place))
        });
    }
}

/// The line the last page of a PDF starts on, in the fit, where its top is
/// the last stop of the view; `None` elsewhere, and until the layout has
/// come to that page.
pub(crate) fn last_stop(content: Content, inputs: &Inputs, map: &Map) -> Option<usize> {
    inputs.page_room().fit_rows?;
    let pages = drawn_pdf(content, inputs)?.blocks.len();
    map.line_of(&page_start(pages.checked_sub(1)?))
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
fn page_of<'a>(content: Content<'a>, pos: &Pos) -> Option<&'a PdfPage> {
    let Content::Document(document) = content else {
        return None;
    };
    match document.blocks.get(pos.top_block()?)? {
        Block::PdfPage(page) => Some(page),
        _ => None,
    }
}

impl Layout<'_> {
    /// Moves the view by `motion`. In the fit a page down goes to the top of
    /// the next page, and a page up to the top of this page, or of the one
    /// above from its top.
    pub(crate) fn scroll(&mut self, motion: Motion) {
        let fit = self.shown.pages.is_some_and(|room| room.fit_rows.is_some());
        let Content::Document(document) = self.shown.content else {
            return self.view.scroll(motion);
        };
        match motion {
            Motion::PageDown if fit => {
                let size = (self.lines.len(), document.blocks.len());
                next_page(self.view, self.map, size);
            }
            Motion::PageUp if fit => page_above(self.view, self.map),
            motion => self.view.scroll(motion),
        }
    }
}

/// The top of the next page becomes the top line of `view`, of a layout with
/// the `map` and `laid` lines of a PDF of `pages` pages. On the last page the
/// view stays, as all of it is in view from its top. A page the layout has
/// not come to yet, with a window of lines past it, is waited for.
pub(crate) fn next_page(view: &mut View, map: &Map, (laid, pages): (usize, usize)) {
    // The page of the top line, or of the one above a blank line.
    let Some(current) = page_at_or_above(map, view.top() + 1) else {
        return;
    };
    let next = current + 1;
    if next >= pages {
        return;
    }
    let line = map.line_of(&page_start(next));
    if let Some(line) = line {
        view.go_to(line);
    }
    // A whole layout waits for nothing.
    if line.is_none_or(|line| line + view.rows() > laid) {
        view.wait_for(page_start(next)..page_start(next + 1), Show::Top);
    }
}

/// The top of the page of the line above the top one becomes the top line
/// of `view`: of this page from inside it, of the one above from its top.
pub(crate) fn page_above(view: &mut View, map: &Map) {
    let above = page_at_or_above(map, view.top());
    if let Some(line) = above.and_then(|page| map.line_of(&page_start(page))) {
        view.go_to(line);
    }
}

/// The page, counted from 0, of the last of the lines before line `end`
/// that shows one.
fn page_at_or_above(map: &Map, end: usize) -> Option<usize> {
    (0..end).rev().find_map(|line| page_on(map, line))
}

/// The place where page `page`, counted from 0, starts: the block of a lone
/// PDF that it is.
fn page_start(page: usize) -> Pos {
    Pos::block(0, &[page])
}

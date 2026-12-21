//! The pages of a PDF in the pager: the fit that `v` turns on and off, and
//! the page turns that land on the top of a page while it is on.
//!
//! In the fit each page is at most as tall as the window, but the window's
//! width can keep it shorter, so a page down by the window's rows would skip
//! into the page after. A lone PDF's blocks are its pages, so the map says
//! where each starts.

use std::time::Instant;

use crate::session::frame::Layout;
use crate::session::reveal::Show;
use crate::session::state::{State, Told};
use crate::session::step::Effect;
use crate::session::view::{Motion, View};
use crate::typeset::driver::Content;
use crate::typeset::images::size::{PageRoom, page_zoom};
use crate::typeset::locate::Map;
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
    /// Answers `v`: the pages of a PDF fitted to the window's height, or at
    /// the zoom as it was, and a word on the status line for a while about
    /// which. Nothing without a page at the top of the view, or in a window
    /// whose height is not known.
    pub(crate) fn flip_fit(&mut self, layout: &Layout, now: Instant) -> Vec<Effect> {
        let Some((page, room)) = layout.top_page().filter(|_| layout.shown.fits) else {
            return Vec::new();
        };
        self.zoom.fit_page = !self.zoom.fit_page;
        let said = match self.zoom.fit_page {
            true => "zoom: fit page".to_owned(),
            false => {
                let zoom = self.zoom.percent;
                let fit_rows = None;
                zoom_said(
                    page.points(),
                    PageRoom {
                        zoom,
                        fit_rows,
                        ..room
                    },
                )
            }
        };
        self.told = Some(Told::fading(said, now));
        vec![
            Effect::SetZoom(self.zoom),
            Effect::Relayout { reuse: false },
        ]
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
    (0..end)
        .rev()
        .find_map(|line| map.first_on(line).and_then(Pos::top_block))
}

/// The place where page `page`, counted from 0, starts: the block of a lone
/// PDF that it is.
fn page_start(page: usize) -> Pos {
    Pos::block(0, &[page])
}

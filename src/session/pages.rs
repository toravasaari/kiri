//! The pages of a PDF in the pager: the page turns, the number of the page in
//! view, `v`'s zoom to a page and the reader's place. Space and `b` stop at
//! the tops of the pages, `v` zooms once so that a page fills the window, and
//! the reader's place, or the end of the document, stays until the reader
//! moves.
//!
//! A page turn by the window's rows would skip into the page after wherever a
//! page is not as tall as the window, so Space goes to the next page's top
//! when the rest of this one fits, and a window otherwise. A lone PDF's blocks
//! are its pages, so the map says where each starts.
//!
//! In a stream of several files the pages of its PDFs are zoomed, followed
//! and keep the reader's place as those of a lone one do, and a page is a file
//! and a number ([`PageAt`]). Space, `b`, `v` and `G` as the end of a PDF
//! are those of a PDF alone only.

use std::ops::Range;
use std::time::Instant;

use crate::session::document::{DocumentState, Went};
use crate::session::edition::{Aligned, Held, Moves, document_of};
use crate::session::far_pages::{self, page_on};
use crate::session::frame::Layout;
use crate::session::reveal::Show;
use crate::session::state::{State, zoom_words};
use crate::session::step::{Effect, Lines};
use crate::session::view::{Anchor, Motion, View};
use crate::typeset::driver::Content;
use crate::typeset::images::size::{PageRoom, page_filling_zoom, page_rows, page_zoom};
use crate::typeset::inputs::Inputs;
use crate::typeset::layout::page_failed;
use crate::typeset::locate::Map;
use crate::typeset::model::{Block, Document, PdfPage};
use crate::typeset::position::{self, Pos};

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
    /// with its top at the window's: the page [`page_in_view`] gives, the one
    /// the status line numbers. Nothing is remembered. Nothing happens without
    /// pages of a PDF, or in a window whose height is not known.
    pub(crate) fn zoom_to_page(&mut self, layout: &mut Layout, now: Instant) -> Vec<Effect> {
        let Some(room) = layout.shown.lone_pdf().filter(|_| layout.shown.fits) else {
            return Vec::new();
        };
        let Some((at, _)) = page_in_view(layout) else {
            return Vec::new();
        };
        let Some(page) = page_of(layout.shown.content, &page_start(at)) else {
            return Vec::new();
        };
        let Some(zoom) = page_filling_zoom(page.points(), room, layout.view.rows()) else {
            return Vec::new();
        };
        // A move: a `G` that still waits for pages is done waiting.
        layout.view.settled();
        self.document_mut().go_to_page(at, layout);
        self.set_zoom(zoom, Some((page, room)), layout, now)
    }

    /// Moves the view to the top of the page `at`, without a place in the
    /// history, as the preview of the contents bar does.
    pub(super) fn preview_page(&mut self, at: PageAt, layout: &mut Layout) -> Vec<Effect> {
        layout.view.settled();
        self.document_mut().go_to_page(at, layout);
        vec![Effect::Relayout {
            lines: Lines::Pictures,
        }]
    }

    /// Takes the reader to the top of the page `at`, as `v` does, with the
    /// view settled first: the jump of a typed number, which links and the
    /// contents bar use too. The place the reader left goes to the history,
    /// as a link's does ([`State::here`]).
    pub(crate) fn jump_to_page(&mut self, at: PageAt, layout: &mut Layout) -> Vec<Effect> {
        // Taken before the jump: the view it is read off is the one left, or
        // the place it waits for.
        let from = (self.document()).file_or_first(&layout.status.files, layout.view.top());
        let left = self.here(from, layout);
        // A move: a `G` that still waits for pages is done waiting.
        layout.view.settled();
        let doc = self.document_mut();
        doc.go_to_page(at, layout);
        // A jump ends the reader's own scroll of the bar.
        doc.bar.clear_free_scroll();
        if let Some(left) = left {
            self.history.push(left);
        }
        vec![Effect::Relayout {
            lines: Lines::Pictures,
        }]
    }
}

/// A page of a PDF shown: the file it is in and its number in the file, both
/// counted from 0. A document shown alone is file 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct PageAt {
    pub(crate) file: usize,
    pub(crate) page: usize,
}

impl PageAt {
    /// Page `page` of a PDF shown alone.
    pub(crate) fn lone(page: usize) -> Self {
        Self { file: 0, page }
    }

    /// The page that `pos` is in; `None` for a place with no path.
    pub(crate) fn of(pos: &Pos) -> Option<Self> {
        Some(Self {
            file: pos.file,
            page: pos.top_block()?,
        })
    }
}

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
pub(crate) struct PagePlace {
    anchor: Anchor,
    /// When `anchor` is inside a page: where in it.
    within: Option<Within>,
    /// The top line of the view that was last put here.
    top: usize,
}

impl PagePlace {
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

    /// [`PagePlace::of`] as the row of the page at the top of the view, also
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
        })
    }

    /// The top of the page `at`, from a view with the top line `top`.
    fn top_of(at: PageAt, top: usize) -> Self {
        Self {
            anchor: Anchor::At {
                pos: page_start(at),
                lines: 0,
            },
            within: None,
            top,
        }
    }

    /// Row `row` of the page that `at` is in, or with -1 the line above the
    /// page, from the view of `layout`; `None` when `at` is in no page.
    fn on_page_row(at: &Pos, row: isize, layout: &Layout) -> Option<Self> {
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
        })
    }

    /// The end of the document, from a view with the top line `top`.
    fn end(top: usize) -> Self {
        Self {
            anchor: Anchor::End,
            within: None,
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

/// The row of its page that the link at `range` is on, when the line that
/// shows it stands in for the rows of a far page; `None` when `range` is no
/// link of a page, or its line is a row of the page's picture.
fn far_link_row(range: &Range<Pos>, layout: &Layout) -> Option<u16> {
    let position::Within::Link { number, .. } = range.start.within else {
        return None;
    };
    let parts = layout.map.locate(layout.lines, range).ok()?;
    let part = parts.first()?;
    let at = layout.map.start(&part.piece)? + part.rows.start;
    let line = layout.lines.get(at).filter(|line| line.stand_in > 0)?;
    let link = line
        .page_links()
        .iter()
        .find(|link| link.number == number)?;
    Some(link.row)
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

impl PagePlace {
    /// Whether the page is one that a replaced file showed, so that the place
    /// becomes the first line of the file's first block and is none in the
    /// pages any more.
    pub(crate) fn is_gone(&self, moves: &Moves) -> bool {
        matches!(&self.anchor, Anchor::At { pos, .. } if moves.is_gone(pos))
    }
}

impl DocumentState {
    /// Keeps the reader's place in the pages of a PDF that `layout` shows, for
    /// the layout that follows it: the one they came to, or where the view is
    /// when they have moved since. Gives its anchor; `None` when `layout`
    /// shows no pages.
    pub(crate) fn keep_page(&mut self, layout: &Layout) -> Option<Anchor> {
        let held = self.page_held(layout);
        if held.is_some() {
            // A jump from the bar whose view has moved since is over.
            self.bar.keep_reached(layout.view.top());
        }
        let anchor = held.as_ref().map(|held| held.value().anchor());
        self.next.page = held;
        anchor
    }

    /// The reader's place in the pages of a PDF that `layout` shows: the one
    /// they came to, or where the view is when they have moved since. `None`
    /// without pages of a PDF, and in a stream where the top is on none.
    pub(super) fn page_held(&self, layout: &Layout) -> Option<Held<PagePlace>> {
        let edition = self.edition.as_ref()?;
        let kept = (self.next.page.as_ref()).filter(|held| {
            held.get(edition)
                .is_some_and(|page| page.stays_in(layout.view))
        });
        (kept.cloned()).or_else(|| Some(Held::new(edition, PagePlace::of(layout, self.went)?)))
    }

    /// Takes the reader to the top of the page `at` of those that `layout`
    /// shows, as `v` does: the view of the next layout is put there, and
    /// among several files the page's file is the one the reader went to.
    fn go_to_page(&mut self, at: PageAt, layout: &Layout) {
        if layout.status.files.several() {
            self.went_to(at.file, layout.view);
        }
        if let Some(edition) = &self.edition {
            let place = PagePlace::top_of(at, layout.view.top());
            self.next.page = Some(Held::new(edition, place));
            self.bar.leave_reached();
        }
    }

    /// Keeps the reader's place on the row of the link of a page at `range`,
    /// when the line that shows it only stands in for the rows of a far page:
    /// the view has come to that line's top, and the next layout, which has
    /// the page as its rows, puts it on the link's row.
    pub(crate) fn place_on_far_link(&mut self, range: &Range<Pos>, layout: &Layout) {
        if let Some(row) = far_link_row(range, layout) {
            self.place_on_page_row(&range.start, row as isize, layout);
        }
    }

    /// Brings row `row` of the page that `at` is in, which is on line `line` of
    /// `layout`, or on none that is laid out yet, into view: as
    /// [`View::reveal`] does a line, when the page is laid out as its rows.
    /// The line of a far page stands in for many rows, and the next layout,
    /// which has the page as its rows, puts the row at the top.
    pub(crate) fn show_page_row(
        &mut self,
        (at, row): (&Pos, u16),
        line: Option<usize>,
        layout: &mut Layout,
    ) -> Vec<Effect> {
        // Where a sticky row is over the top line, the row goes below it.
        let top_row = row as isize - isize::from(layout.view.may_cover());
        if let Some(line) = line {
            let stands_in = (layout.lines.get(line)).is_some_and(|line| line.stand_in > 0);
            if !stands_in && layout.view.uncovered().contains(&line) {
                return Vec::new();
            }
            // Else the lines below it may be too few to bring it to the top.
            if layout.view.is_whole() || line + layout.view.rows() <= layout.lines.len() {
                layout.view.reveal(line);
                if stands_in {
                    self.place_on_page_row(at, top_row, layout);
                }
                return Vec::new();
            }
        }
        if layout.shown.pages.is_none() {
            layout.view.wait_for_place(at.clone());
            return Vec::new();
        }
        // The next layout starts at the page, as at a jump to its number. This
        // one ends before the move is seen in its view.
        layout.view.settled();
        self.place_on_page_row(at, top_row, layout);
        self.went = None;
        self.bar.leave_reached();
        self.bar.clear_free_scroll();
        self.bar.note_move();
        vec![Effect::Relayout {
            lines: Lines::Pictures,
        }]
    }

    /// Keeps the reader's place on row `row` of the page that `at` is in, or
    /// with -1 on the line above the page, for the layout that follows
    /// `layout`.
    pub(crate) fn place_on_page_row(&mut self, at: &Pos, row: isize, layout: &Layout) {
        if let Some(edition) = &self.edition
            && let Some(place) = PagePlace::on_page_row(at, row, layout)
        {
            self.next.page = Some(Held::new(edition, place));
        }
    }

    /// Takes the reader to the end of the pages of the PDF that `layout`
    /// shows alone, as `G` does, also when the view is there and does not
    /// move.
    fn go_to_end(&mut self, layout: &Layout) {
        if let Some(edition) = &self.edition
            && layout.shown.lone_pdf().is_some()
        {
            let end = PagePlace::end(layout.view.top());
            self.next.page = Some(Held::new(edition, end));
            self.bar.leave_reached();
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
    map.line_of(&page_start(PageAt::lone(blocks.len() - 1)))
}

/// Whether `content` is the document of a PDF, drawn or not. This is of
/// what was read, its first block a page; `Source::is_pdf` is of the file a
/// source is read from.
pub(crate) fn is_pdf(content: Content) -> bool {
    matches!(content, Content::Document(document) if document.is_pages())
}

/// Whether there are pages of a PDF, alone or among the files of a stream.
pub(crate) fn has_pages(content: Content) -> bool {
    match content {
        Content::Document(document) => document.is_pages(),
        Content::Files(files) => files.iter().any(|file| file.document.is_pages()),
    }
}

/// Whether there are pages of a PDF that a terminal of `inputs` draws as
/// pictures.
pub(crate) fn has_drawn_pages(content: Content, inputs: &Inputs) -> bool {
    inputs.caps.draws_images() && has_pages(content)
}

/// The document of `content` when it is a PDF whose pages are drawn as
/// pictures on a terminal of `inputs`.
pub(crate) fn drawn_pdf<'a>(content: Content<'a>, inputs: &Inputs) -> Option<&'a Document> {
    let Content::Document(document) = content else {
        return None;
    };
    (is_pdf(content) && inputs.caps.draws_images()).then_some(document)
}

/// The page of the view of `layout` that the status line numbers and that
/// `v` zooms to: the page with the largest share of its rows in view, as
/// [`largest_share`] picks it. Gives it and the number of pages of its PDF;
/// `None` without pages of a PDF, or with no line of a page in view.
pub(crate) fn page_in_view(layout: &Layout) -> Option<(PageAt, usize)> {
    // Nothing without the drawn pages of a PDF.
    layout.shown.pages?;
    let content = layout.shown.content;
    // The rows each page has in view, in the order of the lines: a page's
    // lines are one run, and so the upper of two pages comes first.
    let mut seen: Vec<(PageAt, usize, usize)> = Vec::new();
    for line in layout.view.visible() {
        let Some(page) = page_on(content, layout.map, line) else {
            continue;
        };
        let rows = layout.view.rows_in(line..line + 1);
        match seen.last_mut() {
            Some((last, shown, _)) if *last == page => *shown += rows,
            _ => seen.push((page, rows, 0)),
        }
    }
    for (page, _, rows) in &mut seen {
        *rows = rows_of_page(layout, *page);
    }
    // The pages in their order, by their place in `seen`.
    let shares = (seen.iter().enumerate()).map(|(at, &(_, shown, rows))| (at, shown, rows));
    let at = seen.get(largest_share(shares)?)?.0;
    Some((at, document_of(content, at.file)?.blocks.len()))
}

/// The rows of page `at` in the lines of `layout`: those laid for it, from
/// its first line down to the first line that is not of it. A blank line
/// before a failed page is not its.
fn rows_of_page(layout: &Layout, at: PageAt) -> usize {
    let Some(first) = layout.map.line_of(&page_start(at)) else {
        return 0;
    };
    let lines = layout.lines.len();
    let end = (first..lines)
        .find(|&line| page_on(layout.shown.content, layout.map, line) != Some(at))
        .unwrap_or(lines);
    layout.view.rows_in(first..end)
}

/// The page with the largest share of its rows seen, of the pages given as
/// `(page, rows seen, rows of the page)` in the order of the document: the
/// share is compared by cross-multiplying, and on a tie the earlier page, the
/// upper one, is kept. A page with no rows is left out.
fn largest_share(pages: impl IntoIterator<Item = (usize, usize, usize)>) -> Option<usize> {
    let mut best: Option<(usize, usize, usize)> = None;
    for (page, seen, rows) in pages {
        if rows == 0 {
            continue;
        }
        let beats =
            best.is_none_or(|(_, best_seen, best_rows)| seen * best_rows > best_seen * rows);
        if beats {
            best = Some((page, seen, rows));
        }
    }
    best.map(|(page, _, _)| page)
}

/// The page of a PDF that `pos` is in.
pub(crate) fn page_of<'a>(content: Content<'a>, pos: &Pos) -> Option<&'a PdfPage> {
    match document_of(content, pos.file)?
        .blocks
        .get(pos.top_block()?)?
    {
        Block::PdfPage(page) => Some(page),
        _ => None,
    }
}

impl Layout<'_> {
    /// Moves the view by `motion`. A page turn in the drawn pages of a PDF
    /// stops at their tops.
    pub(crate) fn scroll(&mut self, motion: Motion) {
        let lone = self.shown.lone_pdf().is_some();
        match (motion, self.shown.content) {
            (Motion::TurnDown, Content::Document(document)) if lone => {
                let size = (self.lines.len(), document.blocks.len());
                next_page(self.view, self.map, size);
            }
            (Motion::TurnUp, _) if lone => page_above(self.view, self.map),
            (motion, _) => self.view.scroll(motion),
        }
    }
}

/// The block, a page, that line `line` of a lone PDF's `map` shows.
fn block_on(map: &Map, line: usize) -> Option<usize> {
    map.first_on(line).and_then(Pos::top_block)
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
        .then(|| map.line_of(&page_start(PageAt::lone(next))))
        .flatten();
    // Past the last row of the page: a blank line may lie between it and the
    // next one.
    let end = (view.top()..line.unwrap_or(laid))
        .rev()
        .find(|&line| block_on(map, line) == Some(current))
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
        let range = page_start(PageAt::lone(next))..page_start(PageAt::lone(next + 1));
        view.wait_for(range, Show::Top);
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
    let Some(start) = map.line_of(&page_start(PageAt::lone(page))) else {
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
        .find_map(|line| Some((line, block_on(map, line)?)))
}

/// The place where the page `at` starts: the block of its file that it is.
pub(crate) fn page_start(at: PageAt) -> Pos {
    Pos::block(at.file, &[at.page])
}

#[cfg(test)]
mod tests;

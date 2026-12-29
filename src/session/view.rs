//! Which lines of a document fill the window, how scrolling moves them, and
//! the rows at its top that a sticky file header covers. A line with a larger
//! scale is shown whole, or at a smaller scale where the rows left at the
//! bottom are too few, as the text sizing protocol draws it only from its top
//! row.
//!
//! Where the view is in the document is not a line number, which each
//! layout has its own of: it is an [`Anchor`], a place and the lines from the
//! line that shows it, taken from the lines of one layout and found again in
//! those of the next, whatever made the next (a resize, `M`, an image that
//! came, a reload that moved the place with `Align`).

use std::ops::Range;

use crate::session::edition::{Aligned, Moves};
use crate::session::reveal::Show;
use crate::typeset::locate::Map;
use crate::typeset::position::Pos;

/// A move through the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    /// Down by this many lines.
    Down(usize),
    /// Up by this many lines.
    Up(usize),
    /// Down by a window of lines, as PgDn.
    PageDown,
    PageUp,
    /// A page turn, as Space and `b`: of a PDF's drawn pages it stops at
    /// their tops, and elsewhere it moves a window.
    TurnDown,
    TurnUp,
    HalfPageDown,
    HalfPageUp,
    Start,
    End,
}

/// How far down the document a view is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    /// The document's rows down to the bottom of the view, in percent.
    pub percent: u8,
    /// On the pages of a PDF, of the file that the status line names in a
    /// stream: the page the view shows most of, counted from 1, and the number
    /// of pages.
    pub page: Option<(usize, usize)>,
}

impl Position {
    /// What the status line says of the position: the page and the number of
    /// pages, `7/10`, on a page of the PDF it names, and the percent
    /// elsewhere.
    pub fn word(&self) -> String {
        match self.page {
            Some((number, count)) => format!("{number}/{count}"),
            None => format!("{}%", self.percent),
        }
    }
}

/// What a view that is not whole waits for: a motion or a jump past the
/// lines laid so far is kept here until the layout reaches it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Need {
    /// The end of the document.
    End,
    /// The end of the document as a place that was kept, which the view comes
    /// back to: as [`Need::End`], but where files are replaced it is the end
    /// they had (`src/session/replaced.rs`).
    KeptEnd,
    /// The line a motion or a jump past the laid lines wanted for its top:
    /// the next page of a page down, or the line a jump named.
    Line(usize),
    /// The top `lines` below the line of a place, or above it when negative,
    /// which the view goes to or comes back to: no laid line shows the place,
    /// or too few are laid below the top.
    Place { pos: Pos, lines: isize },
    /// A range that no laid line shows, which a jump brings into view as
    /// `Show` says once the layout has laid its lines out.
    Reveal(Range<Pos>, Show),
}

impl Need {
    /// The place whose line decides where the view goes, with the lines from
    /// that line to the top it wants; `None` for a need that names no place.
    pub(crate) fn place(&self) -> Option<(&Pos, isize)> {
        match self {
            Self::Place { pos, lines } => Some((pos, *lines)),
            Self::Reveal(range, _) => Some((&range.start, 0)),
            Self::End | Self::KeptEnd | Self::Line(_) => None,
        }
    }

    /// Whether a new layout waits for this too: a place or the end. A line
    /// is of its layout, so a wait for one ends with it, on the row on the
    /// screen.
    pub(crate) fn outlasts_layout(&self) -> bool {
        !matches!(self, Self::Line(_))
    }
}

impl Aligned for Need {
    /// A need that names a place goes with the place; a line is of one
    /// layout, so the need of a line is gone in the next.
    fn aligned(&self, moves: &Moves) -> Option<Self> {
        match self {
            Self::End => Some(Self::End),
            Self::KeptEnd => Some(Self::KeptEnd),
            Self::Line(_) => None,
            Self::Place { pos, lines } => Some(Self::Place {
                pos: moves.pos(pos)?,
                lines: moves.lines(pos, *lines),
            }),
            Self::Reveal(range, show) => Some(Self::Reveal(moves.range(range)?, *show)),
        }
    }
}

/// What a motion that wants the top at `line` waits for: the end of the
/// document when it asked for as far as it goes, the line otherwise.
fn wanted(line: usize) -> Need {
    match line {
        usize::MAX => Need::End,
        line => Need::Line(line),
    }
}

/// Where a view is in the document, as a place and not a line, so that it
/// is the same place in another layout or version of the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Anchor {
    /// At the start of the document, which the view stays at.
    Start,
    /// On the last page, which the view stays on.
    End,
    /// The place that is first shown at or below the top line, and the
    /// lines from the line that shows it down to the top line: positive
    /// when the top is inside what shows the place, such as the rows of a
    /// picture, and negative when it is a line with no place above the one
    /// that has it, such as the blank line between two blocks.
    At { pos: Pos, lines: isize },
}

impl Aligned for Anchor {
    fn aligned(&self, moves: &Moves) -> Option<Self> {
        match self {
            Self::At { pos, lines } => Some(Self::At {
                pos: moves.pos(pos)?,
                lines: moves.lines(pos, *lines),
            }),
            other => Some(other.clone()),
        }
    }
}

/// The part of the document in a window of `rows` rows. Each line takes
/// as many rows as its height; the top of the window is always the top
/// of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    heights: Vec<usize>,
    /// The rows of all of `heights`, kept as lines are added.
    total: usize,
    rows: usize,
    top: usize,
    /// Whether `heights` is every line of the document; `false` while the
    /// layout is still growing.
    whole: bool,
    /// What the view waits for while it is not whole, the last one asked.
    need: Option<Need>,
    /// The lines that have a sticky row over them while one of them is the
    /// top line: what of the stream is past a file's first name row. Empty
    /// for a lone document and where print mode has no view.
    covers: Vec<Range<usize>>,
    /// The line that is the last one the top can be, when not the last page's
    /// top: the last page of a PDF that fits in the window.
    stop: Option<usize>,
}

impl View {
    /// The rows the lines in `lines` take together; 0 for a range that is
    /// not all of lines the view has, which no caller asks for.
    pub(crate) fn rows_in(&self, lines: Range<usize>) -> usize {
        debug_assert!(
            lines.start <= lines.end && lines.end <= self.heights.len(),
            "rows of lines {lines:?} of {}",
            self.heights.len()
        );
        self.heights
            .get(lines)
            .map_or(0, |taken| taken.iter().sum())
    }

    /// The start of a document whose lines are `heights` rows high, in a
    /// window of `rows` rows.
    pub fn new(heights: Vec<usize>, rows: usize) -> Self {
        Self::at(heights, rows, 0)
    }

    /// A view of lines `heights` rows high in a window of `rows` rows, with
    /// `top` as the top line, or the last page when `top` is further down.
    pub fn at(heights: Vec<usize>, rows: usize, top: usize) -> Self {
        let mut view = Self {
            heights: Vec::new(),
            total: 0,
            rows,
            top,
            whole: true,
            need: None,
            covers: Vec::new(),
            stop: None,
        };
        view.extend(heights);
        view.top = top.min(view.last_top());
        view
    }

    /// Makes line `line`, when there is one, the last one the top can be, in
    /// place of the top of the last page: further down than it or not.
    pub(crate) fn stop_at(&mut self, line: Option<usize>) {
        self.stop = line;
        self.top = self.top.min(self.last_top());
    }

    /// Adds lines of `heights` rows each after the lines the view has.
    pub fn extend(&mut self, heights: impl IntoIterator<Item = usize>) {
        for height in heights {
            self.heights.push(height);
            self.total += height;
        }
    }

    /// Whether the view has every line of the document.
    pub(crate) fn is_whole(&self) -> bool {
        self.whole
    }

    /// Tells whether the lines are every line of the document. A view that
    /// is not whole keeps what it is asked past its lines as its need.
    pub fn set_whole(&mut self, whole: bool) {
        self.whole = whole;
        if whole {
            self.need = None;
        }
    }

    /// Adds lines of `heights` rows each, for a layout that went on, which
    /// is `whole` now or not. A motion that waited for lines goes where it
    /// wanted when they are laid: the next page of a page down once a window
    /// of lines is there, the last page for `G` once the layout is whole.
    pub fn grown(&mut self, heights: impl IntoIterator<Item = usize>, whole: bool) {
        self.extend(heights);
        self.whole = whole;
        let laid = self.heights.len();
        self.need = match self.need.take() {
            Some(Need::End | Need::KeptEnd) if whole => {
                self.top = self.last_top();
                None
            }
            Some(Need::Line(line)) if whole || line.saturating_add(self.rows) <= laid => {
                self.top = line.min(self.last_top());
                None
            }
            _ if whole => None,
            need => need,
        };
    }

    /// Waits for the layout to lay out the range `range`, which no line shows
    /// yet, when the view is not whole: a jump to it that the lines cannot
    /// make yet, which brings it into view as `show` says when it can.
    pub fn wait_for(&mut self, range: Range<Pos>, show: Show) {
        self.wish(Need::Reveal(range, show));
    }

    /// What the view waits for, while it is not whole.
    pub fn need(&self) -> Option<&Need> {
        self.need.as_ref()
    }

    /// Waits for the place `pos` to be laid out, and then goes to it as a
    /// jump does, when the view is not whole. A place that is laid already
    /// is gone to when the layout next runs, so the view waits until then.
    pub fn wait_for_place(&mut self, pos: Pos) {
        self.wish(Need::Place { pos, lines: 0 });
    }

    /// Whether the view waits for a place or a range to be laid out, as a
    /// jump that the lines cannot make yet does.
    pub fn waits_for_place(&self) -> bool {
        self.need
            .as_ref()
            .is_some_and(|need| need.place().is_some())
    }

    /// The top of the view, or `None` while it waits for a place to be laid
    /// out: the top a jump keeps as the one it left.
    pub fn top_once_landed(&self) -> Option<usize> {
        (!self.waits_for_place()).then_some(self.top)
    }

    /// Where the view is, as [`View::anchor`] gives it, or where it goes
    /// while it waits for a place: what a jump made meanwhile comes back to,
    /// as it would from a whole layout.
    pub(crate) fn aim(&self, map: &Map) -> Anchor {
        if let Some(Need::End | Need::KeptEnd) = self.need {
            return Anchor::End;
        }
        match self.need.as_ref().and_then(Need::place) {
            Some((pos, lines)) => Anchor::At {
                pos: pos.clone(),
                lines,
            },
            None => self.anchor(map, false),
        }
    }

    /// Waits for `need`, which a layout before this one waited for, when the
    /// view is not whole: the places it names are the same in this layout. On
    /// a whole layout the wait ends instead, as [`reveal::land`] ends it.
    ///
    /// [`reveal::land`]: crate::session::reveal::land
    pub(crate) fn carry(&mut self, need: Need) {
        self.wish(need);
    }

    /// Forgets what the view waits for: it came where it wanted.
    pub fn settled(&mut self) {
        self.need = None;
    }

    /// Keeps `need` as what the view waits for, when it is not whole.
    fn wish(&mut self, need: Need) {
        if !self.whole {
            self.need = Some(need);
        }
    }

    /// Keeps `line` as the need when it is past the laid lines, and forgets
    /// the need otherwise: it is the last one asked.
    fn wish_line(&mut self, line: usize) {
        match line >= self.heights.len() {
            true => self.wish(wanted(line)),
            false => self.need = None,
        }
    }

    /// Keeps `top` as the need when a motion wants a top below the last page
    /// of the laid lines, and forgets the need otherwise.
    fn wish_top(&mut self, top: usize) {
        match top > self.last_top() {
            true => self.wish(wanted(top)),
            false => self.need = None,
        }
    }

    /// The first line shown.
    pub fn top(&self) -> usize {
        self.top
    }

    /// The view with a sticky row over its top row wherever the top line is
    /// in one of `covers`: ranges of lines, as `Files::covers` gives them.
    /// A target that a jump shows near the top is shown below that row.
    pub fn covering(mut self, covers: Vec<Range<usize>>) -> Self {
        self.covers = covers;
        self
    }

    /// How many rows at the top the sticky row covers: the rows of the top
    /// line when it is in a cover, and otherwise none. They are no rows of
    /// the document: the frame draws the top line smaller below the sticky
    /// row, or leaves the rows blank.
    pub fn covered(&self) -> usize {
        match self.covers.iter().any(|cover| cover.contains(&self.top)) {
            true => self.heights.get(self.top).copied().unwrap_or(1),
            false => 0,
        }
    }

    /// Whether a sticky row may be over the top line, there or elsewhere in the
    /// document.
    pub(crate) fn may_cover(&self) -> bool {
        !self.covers.is_empty()
    }

    /// The lines of [`View::visible`] that can be seen: without the top
    /// line when the sticky row covers it.
    pub fn uncovered(&self) -> Range<usize> {
        let visible = self.visible();
        match self.covered() {
            0 => visible,
            _ => (visible.start + 1).min(visible.end)..visible.end,
        }
    }

    /// The top that puts `line` just below where a sticky row may be: the
    /// line before it, or `line` itself when the view has none to cover.
    fn below_cover(&self, line: usize) -> usize {
        match self.covers.is_empty() {
            true => line,
            false => self.top_above(line, 1),
        }
    }

    /// The first line below the view, or the last line when the view is at
    /// the end of the lines: where [`View::position`] counts the rows down
    /// to.
    pub fn bottom(&self) -> usize {
        self.visible().end.min(self.heights.len().saturating_sub(1))
    }

    /// [`View::position`], where `share` says how far down the document
    /// the view's bottom is, in percent, when the lines do not: while the
    /// layout is not whole the rows laid are not the document's, and their
    /// percent falls as the layout goes on, while the place in the
    /// document stays. A whole layout is as `position` says.
    pub fn position_by(&self, share: Option<u8>) -> Position {
        match (self.whole, share) {
            (false, Some(percent)) => Position {
                percent: percent.min(99),
                page: None,
            },
            _ => self.position(),
        }
    }

    /// How far down the document the view is.
    pub fn position(&self) -> Position {
        let down = self.rows_in(0..self.visible().end);
        let percent = (down * 100).checked_div(self.total).unwrap_or(100);
        // The lines laid are not all of them: the rest is still to come.
        let percent = u8::try_from(percent).unwrap_or(100);
        Position {
            percent: match self.whole {
                true => percent,
                false => percent.min(99),
            },
            page: None,
        }
    }

    /// Whether the view is scrolled to the end of a document that is longer
    /// than the window: the last page, which is no more than where it is
    /// when the document fits.
    pub fn at_end(&self) -> bool {
        self.whole && self.top > 0 && self.top >= self.last_top()
    }

    /// The window's rows.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// The lines shown whole, from the top: a line that does not fit below
    /// the others is left out, and [`View::left_over`] tells of it.
    pub fn visible(&self) -> Range<usize> {
        let mut used = 0;
        let end = self.heights[self.top..]
            .iter()
            .take_while(|&&height| {
                used += height;
                used <= self.rows
            })
            .count();
        self.top..self.top + end
    }

    /// The first line that does not fit below the lines shown, and the
    /// rows that are left for it; `None` when the lines shown are the last
    /// ones or fill the window.
    ///
    /// The frame draws that line smaller to fit, but it is not one of the
    /// lines [`View::visible`] gives, so it is not clickable and Tab does
    /// not stop at a link in it: the rows were blank before, and a link in
    /// a heading at the edge is one scroll away. Kept as it is.
    pub fn left_over(&self) -> Option<(usize, usize)> {
        let end = self.visible().end;
        let used = self.rows_in(self.top..end);
        let left = self.rows.saturating_sub(used);
        (left > 0 && end < self.heights.len()).then_some((end, left))
    }

    /// The line shown on row `row` of the window, counted from 0; none on
    /// a row the sticky row covers.
    pub fn line_at(&self, row: usize) -> Option<usize> {
        // The sticky row is no line of the document.
        if row < self.covered() {
            return None;
        }
        let mut used = 0;
        for line in self.visible() {
            used += self.heights[line];
            if row < used {
                return Some(line);
            }
        }
        None
    }

    /// Where the view is, as `map` of its lines says. For lines that are
    /// made again for the same content, `exact`, a view on the last page
    /// stays on the line it has at the top, which the end of the document
    /// may move down, as when a picture comes in the place of its
    /// placeholder.
    pub(crate) fn anchor(&self, map: &Map, exact: bool) -> Anchor {
        if self.top == 0 {
            return Anchor::Start;
        }
        if self.top == self.last_top() && !exact && self.whole {
            return Anchor::End;
        }
        // The first place at or below the top, or else the last above it.
        let above = || (0..self.top).rev().find_map(|line| map.first_on(line));
        let place = map.first_from(self.top).or_else(above).cloned();
        let Some(pos) = place else {
            return Anchor::Start;
        };
        let at = map.line_of(&pos).unwrap_or(self.top);
        Anchor::At {
            pos,
            lines: self.top as isize - at as isize,
        }
    }

    /// Puts the view where `anchor` says in the lines `map` is of. The rule:
    /// *a restored place lands on the line it would land on in the whole
    /// layout*. While the lines that decide which one that is are not laid out,
    /// the view goes as far as the lines go and waits for the place, with its
    /// lines, also in the layouts after this one.
    ///
    /// A blank line above the place stays at the top when `exact`; otherwise
    /// the top moves down to the place. A place that no line of a whole layout
    /// shows, as at the end of the document, puts the view on the last page.
    pub(crate) fn restore(&mut self, anchor: &Anchor, map: &Map, exact: bool) {
        let top = match anchor {
            Anchor::Start => {
                self.need = None;
                0
            }
            Anchor::End => {
                self.wish(Need::KeptEnd);
                usize::MAX
            }
            Anchor::At { pos, lines } => {
                let lines = match exact {
                    true => *lines,
                    false => (*lines).max(0),
                };
                let line = map.line_of(pos);
                let top = line.map_or(usize::MAX, |line| line.saturating_add_signed(lines));
                self.need = None;
                if top > self.last_top() {
                    let pos = pos.clone();
                    self.wish(Need::Place { pos, lines });
                }
                top
            }
        };
        self.top = top.min(self.last_top());
    }

    /// The top of the last page: the first line from which the rest of
    /// the document fits in the window above [`BOTTOM_MARGIN`] empty rows.
    /// A document that fits in the window has no other page. With a stop,
    /// that line.
    fn last_top(&self) -> usize {
        if let Some(stop) = self.stop {
            return stop.min(self.heights.len().saturating_sub(1));
        }
        if self.total <= self.rows {
            return 0;
        }
        let room = self.rows.saturating_sub(BOTTOM_MARGIN);
        let mut used = 0;
        let fitting = self
            .heights
            .iter()
            .rev()
            .take_while(|&&height| {
                used += height;
                used <= room
            })
            .count();
        // When not even the last line fits above the margin, the last page
        // starts at it, with less margin or none; the pager gives no line
        // taller than the window.
        (self.heights.len() - fitting).min(self.heights.len().saturating_sub(1))
    }

    /// The top line above `top` from which the lines up to `top` take at
    /// most `rows` rows; at least one line up when there is one.
    fn top_above(&self, top: usize, rows: usize) -> usize {
        let mut used = 0;
        let fitting = self.heights[..top]
            .iter()
            .rev()
            .take_while(|&&height| {
                used += height;
                used <= rows
            })
            .count();
        top - fitting.max(1).min(top)
    }

    /// The top line below `top` after lines of at most `rows` rows; at
    /// least one line down.
    fn top_below(&self, top: usize, rows: usize) -> usize {
        let mut used = 0;
        let fitting = self.heights[top..]
            .iter()
            .take_while(|&&height| {
                used += height;
                used <= rows
            })
            .count();
        top + fitting.max(1)
    }

    /// Moves by `motion`, no further than the start and the last page.
    pub fn scroll(&mut self, motion: Motion) {
        let half = self.rows / 2;
        let top = match motion {
            Motion::Down(lines) => self.top.saturating_add(lines),
            Motion::Up(lines) => self.top.saturating_sub(lines),
            Motion::PageDown | Motion::TurnDown => self.top_below(self.top, self.rows),
            Motion::PageUp | Motion::TurnUp => self.top_above(self.top, self.rows),
            Motion::HalfPageDown => self.top_below(self.top, half),
            Motion::HalfPageUp => self.top_above(self.top, half),
            Motion::Start => 0,
            Motion::End => usize::MAX,
        };
        self.wish_top(top);
        self.top = top.min(self.last_top());
    }

    /// Puts `line` at the top of the view, or as near it as the last page
    /// lets it come.
    pub fn go_to(&mut self, line: usize) {
        self.wish_line(line);
        self.top = line.min(self.last_top());
    }

    /// Brings `line` into the view: when it is not shown, it becomes the
    /// top line, or the last page shows it.
    pub fn reveal(&mut self, line: usize) {
        if !self.uncovered().contains(&line) {
            self.wish_line(line);
            self.top = self.below_cover(line).min(self.last_top());
        }
    }

    /// Puts `line` at the top of the view, as `go_to` does, but below the
    /// sticky row where one may cover the top: for a heading or an anchor
    /// that is jumped to. A file jump goes to the file's first line, as
    /// `go_to`.
    pub fn show_at_top(&mut self, line: usize) {
        self.wish_line(line);
        self.top = self.below_cover(line).min(self.last_top());
    }

    /// Brings `lines`, a picture's or a link's, into the view so that all
    /// of them are shown, when they fit in it:
    /// - shown whole already: the view stays;
    /// - partly below the view: it scrolls down as little as it takes, so
    ///   that the last line is on the last row;
    /// - partly above it: it scrolls up so that the first line is the top;
    /// - none of them shown: they go in the middle of the view, or as near
    ///   it as the ends of the document allow;
    /// - taller than the view, or than its rows below a sticky row: the
    ///   first line goes to the top, below the sticky row, unless the top
    ///   is inside them already, as when the reader scrolled into them.
    pub fn show_whole(&mut self, lines: Range<usize>) {
        if lines.is_empty() {
            return;
        }
        if lines.end > self.heights.len() {
            self.wish_line(lines.end - 1);
            return;
        }
        let height = self.rows_in(lines.clone());
        let visible = self.uncovered();
        let in_view = |line: usize| visible.contains(&line);
        // The rows below a sticky row, which is no room for a line.
        let room = self.rows - usize::from(!self.covers.is_empty()).min(self.rows);
        let top = if height > room {
            // The top stays when the reader is inside the target, and its
            // first line is not the one under the sticky row.
            let into = lines.contains(&self.top) && (self.top > lines.start || self.covered() == 0);
            match into {
                true => self.top,
                false => self.below_cover(lines.start),
            }
        } else if lines.clone().all(in_view) {
            self.top
        } else if lines.start < visible.start && lines.end > self.top {
            self.below_cover(lines.start)
        } else if lines.clone().any(in_view) {
            // The first line of the lowest top from which they end in view.
            let mut used = 0;
            let kept = (self.heights[..lines.end].iter().rev())
                .take_while(|&&line| {
                    used += line;
                    used <= self.rows
                })
                .count();
            lines.end - kept
        } else {
            // The rows to leave above them, half of those they leave free.
            // A sticky row may be over the first of them, if there is room
            // below it.
            let spare = self.rows - height;
            let above = (spare / 2).max(usize::from(!self.covers.is_empty()).min(spare));
            let mut used = 0;
            let kept = (self.heights[..lines.start].iter().rev())
                .take_while(|&&line| {
                    used += line;
                    used <= above
                })
                .count();
            // A tall line above may leave no room for the sticky row.
            match kept == 0 && !self.covers.is_empty() {
                true => self.below_cover(lines.start),
                false => lines.start - kept,
            }
        };
        self.top = top.min(self.last_top());
    }

    /// Shows the change on `lines`, which is at a place between two lines
    /// when it has none. The view stays when it shows the first line of the
    /// change, or that place, or when its top is inside the change, as in a
    /// change taller than the window that the reader scrolled into.
    /// Otherwise the first line goes near the top, below [`ABOVE_CHANGE`]
    /// rows of the lines before it, at most a quarter of the window's rows;
    /// or as near the top as the last page lets it come.
    pub fn show_change(&mut self, lines: Range<usize>) {
        // A change past the laid lines cannot be shown yet: the view waits.
        if lines.start > self.heights.len() {
            self.wish_line(lines.start);
            return;
        }
        let visible = self.uncovered();
        let shown = match lines.is_empty() {
            true => visible.start <= lines.start && lines.start <= visible.end,
            false => visible.contains(&lines.start) || lines.contains(&self.top),
        };
        if shown {
            return;
        }
        // A sticky row may be over the top one.
        let above = ABOVE_CHANGE
            .min(self.rows / 4)
            .max(usize::from(!self.covers.is_empty()));
        let mut used = 0;
        let fitting = self.heights[..lines.start]
            .iter()
            .rev()
            .take_while(|&&height| {
                used += height;
                used <= above
            })
            .count();
        self.wish_line(lines.start);
        self.top = (lines.start - fitting).min(self.last_top());
    }
}

/// The empty rows at the end of the last page, so that the end of the
/// document does not touch the status line below the window.
const BOTTOM_MARGIN: usize = 2;

/// The rows of the lines before a change that [`View::show_change`] shows
/// above it, in a window of at least four times as many rows.
const ABOVE_CHANGE: usize = 3;

#[cfg(test)]
mod tests;

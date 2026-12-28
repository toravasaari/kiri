//! The matches of a search on the pages of PDFs, kept by page. A page is
//! searched once, when its text comes: a match keeps its bytes and its boxes
//! in points, so it needs the text no more, and a layout, a zoom or a picture
//! that comes only gives it another line.
//!
//! The matches of a page are in the order of its text, which is that of the
//! file's drawing and not that of the rows: with two columns a match further
//! down may come before one further up. What is asked of the rows, such as the
//! first match in view, therefore looks through the matches of a page and does
//! not search among sorted lines.
//!
//! The pager says which files are PDFs and how many pages each has
//! ([`Search::expect`]), and hands each page in when it is read
//! ([`Search::page_read`]). What it has not handed in is unread, and that is
//! what the count's `+` and the moves that wait (`moves.rs`) go by.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use super::{At, Search, small};
use crate::session::pages::PageAt;
use crate::typeset::images::page_links::Piece;
use crate::typeset::images::page_text::{Folded, PageText};
use crate::typeset::images::size::PageRoom;
use crate::typeset::layout::rows_on_page;
use crate::typeset::locate::{Map, PageLines};
use crate::typeset::position::{Pos, Within};
use crate::typeset::style::Line;

#[cfg(test)]
use crate::testing::Counter;

/// The most matches on pages that a search keeps, of all its PDFs together:
/// they stay when the text they were found in is let go of. The page that
/// goes over it keeps those that fit, and no page after it is searched.
pub(crate) const MOST_MATCHES: usize = 100_000;

#[cfg(test)]
thread_local! {
    static PAGE_FINDS: Counter = const { Counter::new() };
}

/// How many times the text of a page was searched on this thread, which
/// [`finds`](super::finds) does not count.
#[cfg(test)]
pub(crate) fn page_finds() -> usize {
    PAGE_FINDS.with(Counter::get)
}

/// The text of a page, for a search to look in.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PageRead<'a> {
    pub(crate) text: &'a PageText,
    /// `text` as [`PageText::folded`] gives it.
    pub(crate) folded: &'a Folded,
    /// The size of the page in points.
    pub(crate) points: (f64, f64),
}

/// A place in the shown files that is a page, a top-level block or, with no
/// block, the header of a file: what tells whether a page is between two
/// matches.
pub(super) type Place = (usize, Option<usize>);

/// A match on a page.
#[derive(Debug, Clone, PartialEq)]
struct OnPage {
    /// The bytes of the page's text.
    start: u32,
    end: u32,
    /// Its first box in [`Page::boxes`]; the last is before the first of the
    /// match after it. A match of nothing but spaces may have none.
    first_box: u32,
    /// How far down the page it starts, in points.
    top: f32,
    /// The row of the page it starts on, as the layout shows the page.
    row: u16,
}

/// The matches on a page that was read.
#[derive(Debug, Clone, Default, PartialEq)]
struct Page {
    /// In the order of the page's text.
    matches: Vec<OnPage>,
    /// The boxes of all the matches, in points: one for each line of each.
    boxes: Vec<Piece>,
    points: (f64, f64),
    /// The lines the page is on; `None` while it is not laid out.
    lines: Option<PageLines>,
}

impl Page {
    /// The line match `nth` starts on.
    fn line(&self, nth: usize) -> Option<usize> {
        Some(self.lines?.line(self.matches.get(nth)?.row))
    }

    /// The boxes of match `nth`.
    #[cfg_attr(not(test), expect(dead_code, reason = "no mark is drawn yet"))]
    fn boxes(&self, nth: usize) -> &[Piece] {
        let first = |nth: usize| self.matches.get(nth).map(|found| found.first_box as usize);
        let end = first(nth + 1).unwrap_or(self.boxes.len());
        &self.boxes[first(nth).unwrap_or(end)..end]
    }

    /// Puts the matches on the rows they have in `room`.
    fn fit(&mut self, room: Option<PageRoom>) {
        let Some(room) = room else {
            return;
        };
        let row_of = rows_on_page(self.points, room);
        for found in &mut self.matches {
            found.row = row_of(found.top);
        }
    }
}

/// A file that is a PDF.
#[derive(Debug, Clone, PartialEq)]
enum Pdf {
    /// How many pages it has is not known yet: none of them is read.
    Opening,
    /// Its pages, `None` for one that is not read.
    Open(Vec<Option<Page>>),
}

impl Pdf {
    fn pages(&self) -> &[Option<Page>] {
        match self {
            Self::Opening => &[],
            Self::Open(pages) => pages,
        }
    }

    fn pages_mut(&mut self) -> &mut [Option<Page>] {
        match self {
            Self::Opening => &mut [],
            Self::Open(pages) => pages,
        }
    }

    /// How many matches its pages have.
    fn count(&self) -> usize {
        let read = self.pages().iter().flatten();
        read.map(|page| page.matches.len()).sum()
    }
}

/// The pages of the PDFs a search looks in.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Pages {
    files: BTreeMap<usize, Pdf>,
    /// The room the pages are shown in; `None` where they are not drawn.
    room: Option<PageRoom>,
    /// The page that has more matches than were kept.
    cut: Option<PageAt>,
    /// How many matches are kept.
    kept: usize,
    /// Whether the unread pages are not going to be read, for now.
    stopped: bool,
    /// The files whose unread pages cannot be read.
    lost: BTreeSet<usize>,
}

impl Pages {
    /// No page, for a layout that shows pages in `room`.
    pub(super) fn new(room: Option<PageRoom>) -> Self {
        Self {
            room,
            ..Self::default()
        }
    }

    /// Whether no file is a PDF.
    pub(super) fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// How many matches there are.
    pub(super) fn total(&self) -> usize {
        self.kept
    }

    /// Whether what is read or kept is not all.
    fn more(&self) -> bool {
        self.cut.is_some() || !self.lost.is_empty() || self.is_unread(|_| true)
    }

    /// Whether there are unread pages that are going to be read.
    pub(super) fn is_reading(&self) -> bool {
        self.goes_on() && self.is_unread(|_| true)
    }

    /// Whether a page of an open PDF is among those, one to ask for or on its
    /// way.
    fn wants_pages(&self) -> bool {
        self.goes_on() && self.is_unread(|(_, page)| page.is_some())
    }

    /// Whether a page that may still come, or a PDF that still opens, is among
    /// the places from `from` to `to`, with both.
    pub(super) fn unread_between(&self, from: Place, to: Place) -> bool {
        self.goes_on()
            && self.is_unread(|(file, page)| match page {
                None => (from.0..=to.0).contains(&file),
                Some(_) => (from..=to).contains(&(file, page)),
            })
    }

    /// Whether pages are still taken in.
    fn goes_on(&self) -> bool {
        !self.stopped && self.cut.is_none()
    }

    /// Whether `is` holds for an unread page that may be read, or for the file,
    /// with no page, of a PDF that still opens.
    fn is_unread(&self, is: impl Fn(Place) -> bool) -> bool {
        self.unlost().any(|(file, pdf)| match pdf {
            Pdf::Opening => is((file, None)),
            Pdf::Open(pages) => (pages.iter().enumerate())
                .any(|(number, page)| page.is_none() && is((file, Some(number)))),
        })
    }

    /// The files whose unread pages may be read.
    fn unlost(&self) -> impl Iterator<Item = (usize, &Pdf)> {
        (self.files.iter())
            .filter(|(file, _)| !self.lost.contains(file))
            .map(|(&file, pdf)| (file, pdf))
    }

    /// The unread pages that are going to be read, in order.
    pub(super) fn to_read(&self) -> Vec<PageAt> {
        if !self.goes_on() {
            return Vec::new();
        }
        let unread = self.unlost().flat_map(|(file, pdf)| {
            (pdf.pages().iter().enumerate())
                .filter(|(_, page)| page.is_none())
                .map(move |(page, _)| PageAt { file, page })
        });
        unread.collect()
    }

    /// Takes all pages for unread.
    pub(super) fn forget(&mut self) {
        for pdf in self.files.values_mut() {
            pdf.pages_mut().fill(None);
        }
        self.lost.clear();
        self.cut = None;
        self.kept = 0;
    }

    fn page(&self, at: PageAt) -> Option<&Page> {
        self.files.get(&at.file)?.pages().get(at.page)?.as_ref()
    }

    /// The pages that were read, in order.
    fn read(&self) -> impl DoubleEndedIterator<Item = (PageAt, &Page)> {
        self.files.iter().flat_map(|(&file, pdf)| {
            (pdf.pages().iter().enumerate())
                .filter_map(move |(page, read)| Some((PageAt { file, page }, read.as_ref()?)))
        })
    }

    /// The files that are PDFs, in order, each with how many matches it has.
    pub(super) fn counts(&self) -> impl Iterator<Item = (usize, usize)> {
        self.files.iter().map(|(&file, pdf)| (file, pdf.count()))
    }

    /// How many matches are on the pages of the files before `file`.
    pub(super) fn before_file(&self, file: usize) -> usize {
        self.files.range(..file).map(|(_, pdf)| pdf.count()).sum()
    }

    /// How many matches are on the pages before `at`.
    pub(super) fn before(&self, at: PageAt) -> usize {
        let pages = self.files.get(&at.file).map_or(&[][..], Pdf::pages);
        let own = pages.iter().take(at.page).flatten();
        self.before_file(at.file) + own.map(|page| page.matches.len()).sum::<usize>()
    }

    /// The match `nth` of file `file`: its page and its number there.
    pub(super) fn nth(&self, file: usize, mut nth: usize) -> Option<(PageAt, usize)> {
        let pages = self.files.get(&file)?.pages();
        for (page, read) in pages.iter().enumerate() {
            let count = read.as_ref().map_or(0, |read| read.matches.len());
            if nth < count {
                return Some((PageAt { file, page }, nth));
            }
            nth -= count;
        }
        None
    }

    /// The first match in the order of the pages and their texts that is on
    /// line `top` or below it, or on no line yet.
    pub(super) fn first_from(&self, top: usize) -> Option<(PageAt, usize)> {
        self.read().find_map(|(at, page)| {
            let below = |&nth: &usize| page.line(nth).is_none_or(|line| line >= top);
            Some((at, (0..page.matches.len()).find(below)?))
        })
    }

    /// The last match in that order that is above line `top`.
    pub(super) fn last_above(&self, top: usize) -> Option<(PageAt, usize)> {
        self.read().rev().find_map(|(at, page)| {
            let above = |&nth: &usize| page.line(nth).is_some_and(|line| line < top);
            Some((at, (0..page.matches.len()).rev().find(above)?))
        })
    }

    /// The line match `nth` of page `at` starts on.
    pub(super) fn line(&self, at: PageAt, nth: usize) -> Option<usize> {
        self.page(at)?.line(nth)
    }

    /// The row of page `at` that its match `nth` starts on.
    pub(super) fn row(&self, at: PageAt, nth: usize) -> Option<u16> {
        Some(self.page(at)?.matches.get(nth)?.row)
    }

    /// The match `nth` of page `at` as a range of the document: a page is a
    /// block, and its text is text 0 of it.
    pub(super) fn range(&self, at: PageAt, nth: usize) -> Option<Range<Pos>> {
        let found = self.page(at)?.matches.get(nth)?;
        let place = |byte: u32| Pos::text(at.file, &[at.page], 0, byte as usize);
        Some(place(found.start)..place(found.end))
    }

    /// The match that is the range `range`, as [`Pages::range`] gives it.
    pub(super) fn find(&self, range: &Range<Pos>) -> Option<(PageAt, usize)> {
        let at = PageAt::of(&range.start)?;
        let Within::Text { offset, .. } = range.start.within else {
            return None;
        };
        let matches = &self.page(at)?.matches;
        let nth = matches.partition_point(|found| (found.start as usize) < offset);
        (self.range(at, nth)? == *range).then_some((at, nth))
    }

    /// Puts all pages in `room` and on the lines of the layout `shown`.
    pub(super) fn lay(&mut self, shown: (&Map, &[Line]), room: Option<PageRoom>) {
        self.room = room;
        self.lay_each(shown, |page| {
            page.lines = None;
            page.fit(room);
        });
    }

    /// Puts the pages that have no lines yet on those of the layout `shown`.
    pub(super) fn extend(&mut self, shown: (&Map, &[Line])) {
        self.lay_each(shown, |_| {});
    }

    /// Does `first` to each page with matches, and gives it its lines when it
    /// has none then.
    fn lay_each(&mut self, (map, lines): (&Map, &[Line]), mut first: impl FnMut(&mut Page)) {
        for (&file, pdf) in &mut self.files {
            for (number, page) in pdf.pages_mut().iter_mut().enumerate() {
                let Some(page) = page.as_mut().filter(|page| !page.matches.is_empty()) else {
                    continue;
                };
                first(page);
                if page.lines.is_none() {
                    page.lines = map.page_lines(lines, file, number);
                }
            }
        }
    }

    /// Takes `file` for a PDF of `pages` pages, none of them read, or for one
    /// that still opens. What was found in the file before is gone.
    fn expect(&mut self, file: usize, pages: Option<usize>) {
        let pdf = pages.map_or(Pdf::Opening, |pages| Pdf::Open(vec![None; pages]));
        let before = self.files.insert(file, pdf);
        self.lost.remove(&file);
        // With matches of the file gone there is room again for those that did
        // not fit, and with none gone the page that was cut stays as it is.
        let room = before.is_some_and(|before| before.count() > 0);
        if let Some(cut) = self.cut
            && (room || cut.file == file)
        {
            self.cut = None;
            let pages = self.files.get_mut(&cut.file).map(Pdf::pages_mut);
            if let Some(page) = pages.and_then(|pages| pages.get_mut(cut.page)) {
                *page = None;
            }
        }
        self.kept = self.files.values().map(Pdf::count).sum();
    }

    /// Searches page `at` for `term`, its text being `read`, `None` for one
    /// that could not be read, and gives it its lines in the layout `shown`.
    fn search(
        &mut self,
        at: PageAt,
        read: Option<PageRead>,
        (term, ignore_case): (&str, bool),
        (map, lines): (&Map, &[Line]),
    ) {
        let left = MOST_MATCHES - self.kept;
        let (cut, room) = (self.cut.is_some(), self.room);
        let pages = self.files.get_mut(&at.file).map(Pdf::pages_mut);
        let page = pages.and_then(|pages| pages.get_mut(at.page));
        let Some(page) = page.filter(|page| page.is_none() && !cut) else {
            return;
        };
        let page = page.insert(Page::default());
        let Some(read) = read else {
            return;
        };
        #[cfg(test)]
        PAGE_FINDS.with(Counter::bump);
        let mut found = read.folded.find(term, ignore_case, left + 1);
        if found.is_empty() {
            return;
        }
        if found.len() > left {
            found.truncate(left);
            self.cut = Some(at);
        }
        let boxes = read.text.boxes();
        for bytes in found {
            let own = boxes.of(bytes.clone());
            page.matches.push(OnPage {
                start: small(bytes.start),
                end: small(bytes.end),
                first_box: small(page.boxes.len()),
                top: (own.first()).map_or_else(|| boxes.top_of(bytes.start), |first| first.top),
                row: 0,
            });
            page.boxes.extend(own);
        }
        page.matches.shrink_to_fit();
        page.boxes.shrink_to_fit();
        self.kept += page.matches.len();
        page.points = read.points;
        page.fit(room);
        page.lines = map.page_lines(lines, at.file, at.page);
    }
}

/// What the reading of the pages asks of a search, and tells it.
impl Search {
    /// Takes file `file` for a PDF of `pages` pages, or, with `None`, for one
    /// that still opens. None of its pages is read for this search, also when
    /// they were: a file that is read again has other text. A reader who was
    /// at a match there is at none.
    pub(crate) fn expect(&mut self, file: usize, pages: Option<usize>) {
        self.pages.expect(file, pages);
        if let Some(At::Page(at, nth)) = self.current
            && self.pages.row(at, nth).is_none()
        {
            self.current = None;
        }
    }

    /// Searches page `at`, whose text has come, `None` for a page that could
    /// not be read, and gives its matches their lines in the layout `shown`,
    /// the one of the last [`Search::again`] or [`Search::extend`]. A page is
    /// searched once: one that was handed in already is not again. The match
    /// the reader is at stays the one, and a move that waits stays waiting
    /// until [`Search::go_on`].
    pub(crate) fn page_read(&mut self, at: PageAt, read: Option<PageRead>, shown: (&Map, &[Line])) {
        let term = (self.term.as_str(), self.ignore_case);
        self.pages.search(at, read, term, shown);
    }

    /// Whether page `at` of a PDF is still to be read for this search.
    #[cfg(test)]
    pub(crate) fn wants(&self, at: PageAt) -> bool {
        let pages = self.pages.files.get(&at.file).map_or(&[][..], Pdf::pages);
        let unread = pages.get(at.page).is_some_and(Option::is_none);
        unread && self.pages.cut.is_none() && !self.pages.lost.contains(&at.file)
    }

    /// Gives up the pages of file `file` that are not read: none of them can be
    /// read. They are not waited for any more, and may have matches.
    pub(crate) fn give_up(&mut self, file: usize) {
        let pages = self.pages.files.get(&file).map_or(&[][..], Pdf::pages);
        if pages.iter().any(Option::is_none) {
            self.pages.lost.insert(file);
        }
    }

    /// Whether file `file` was given as a PDF.
    pub(crate) fn has_pdf(&self, file: usize) -> bool {
        self.pages.files.contains_key(&file)
    }

    /// Whether any of the files is a PDF.
    pub(crate) fn has_pdfs(&self) -> bool {
        !self.pages.is_empty()
    }

    /// How many pages were read, and how many there are, of the PDFs that are
    /// open.
    pub(crate) fn progress(&self) -> (usize, usize) {
        let pages = || self.pages.files.values().flat_map(Pdf::pages);
        (pages().flatten().count(), pages().count())
    }

    /// Goes on or stops reading: the pages that are not read are not waited
    /// for while it is stopped, and the moves go round the matches there are.
    pub(crate) fn set_reading(&mut self, reading: bool) {
        self.pages.stopped = !reading;
    }

    /// Whether pages are still to be read, a stop aside: not when as many
    /// matches are kept as may be.
    pub(crate) fn is_reading(&self) -> bool {
        self.pages.is_reading()
    }

    /// Whether the texts of pages are to be read now, and not only once a PDF
    /// has opened.
    pub(crate) fn wants_pages(&self) -> bool {
        self.pages.wants_pages()
    }

    /// Whether there may be more matches than are known: pages are unread, or
    /// had more matches than are kept.
    pub(crate) fn has_more(&self) -> bool {
        self.pages.more()
    }

    /// The matches on page `at`, in order: the boxes of each in points, one for
    /// each line it is on and none where it has no width, and whether it is the
    /// current match.
    #[cfg_attr(not(test), expect(dead_code, reason = "no mark is drawn yet"))]
    pub(crate) fn page_marks(&self, at: PageAt) -> impl Iterator<Item = (&[Piece], bool)> {
        (self.pages.page(at).into_iter()).flat_map(move |page| {
            (0..page.matches.len())
                .map(move |nth| (page.boxes(nth), self.current == Some(At::Page(at, nth))))
        })
    }
}

#[cfg(test)]
mod tests;

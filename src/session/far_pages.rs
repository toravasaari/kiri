//! Which pages of a PDF are laid out as their rows, and when the view comes
//! near a page that is not.
//!
//! A page far from the view is a few blank stand-in lines, so that a document
//! of thousands of pages has few lines (`NearPages`, in the layout's inputs).
//! The pages near the view are their rows. [`near_of`] chooses them, as
//! numbers of pages, from where the new layout puts the view, which is known
//! before its lines exist. [`reaches_stand_in`] is the check after each move
//! of the view: when the view comes within a page of a stand-in, the step
//! ends the round, as an arrival does, and the next layout chooses again.
//!
//! The pages near a view are, from its top and its end: the pages the window
//! covers, one more each way that the check wants and the pictures drawn
//! ahead need, one for the place the top is found at, and [`SPARE`] pages
//! more, so that the view moves a few pages before the check comes true
//! again.

use crate::session::frame::Layout;
use crate::session::pages::{PageAt, drawn_pdf, page_of};
use crate::session::view::{Anchor, Need, View};
use crate::typeset::driver::Content;
use crate::typeset::images::size::page_rows;
use crate::typeset::inputs::{Inputs, NearPages};
use crate::typeset::layout::page_failed;
use crate::typeset::locate::Map;
use crate::typeset::model::Block;
use crate::typeset::position::Pos;
use crate::typeset::style::Line;

/// How many lines the check looks at, each way: a page is no more than 297
/// rows, and a large block of text has no stand-in to find in it.
const LOOK: usize = 1024;

/// How many pages each way past the window the check of
/// [`reaches_stand_in`] looks at for a stand-in; the near range reaches this
/// far up from the window, and [`SPARE`] pages more.
const PAGES_AWAY: usize = 2;

/// The pages the near range reaches past those that the check wants, so that
/// a view that moves does not end the round for each page.
const SPARE: usize = 2;

/// The rows a page takes as `inputs` show it, one if it has no size. A page
/// that failed to draw is the lines of its reason, one or a few: it counts as
/// one, so that the range is never short of the window.
fn page_rows_of(block: &Block, inputs: &Inputs, first: usize) -> usize {
    let Block::PdfPage(page) = block else {
        return 1;
    };
    let room = inputs.page_room();
    match page_failed(&inputs.images, page, room, first) {
        true => 1,
        false => page_rows(page.points(), room),
    }
}

/// The pages of `content` laid out as their rows, and how tall a stand-in is,
/// for a view of `rows` rows that the layout puts at `anchor`, or at `need`
/// when it waits to go to a place: `None` when `content` is not a PDF, or
/// the terminal draws no pictures, so that every page is its rows. `first` is
/// the number the keys of the document's pictures carry.
pub(crate) fn near_of(
    content: Content,
    (anchor, need): (Option<&Anchor>, Option<&Need>),
    (inputs, first): (&Inputs, usize),
    rows: usize,
) -> Option<NearPages> {
    let blocks = &drawn_pdf(content, inputs)?.blocks;
    let last = blocks.len() - 1;
    // The page the window starts at, how many rows into it, and whether the
    // window is at the end of the document, where it starts as far up as
    // its rows go.
    let (top, offset, at_end) = match (need, anchor) {
        (Some(Need::End), _) | (None, Some(Anchor::End)) => (last, 0, true),
        (Some(Need::Place(pos)), _) => (block_of(pos, last), 0, false),
        (Some(Need::Reveal(range, _)), _) => (block_of(&range.start, last), 0, false),
        (_, Some(Anchor::At { pos, lines })) => (
            block_of(pos, last),
            usize::try_from(*lines).unwrap_or(0),
            false,
        ),
        _ => (0, 0, false),
    };
    let (mut from, mut to) = (top, top);
    if at_end {
        let mut seen = 0;
        while from > 0 && seen < rows {
            seen += page_rows_of(&blocks[from], inputs, first);
            from -= 1;
        }
        to = last;
    } else {
        let mut seen = page_rows_of(&blocks[to], inputs, first);
        while to < last && seen < offset + rows {
            to += 1;
            seen += page_rows_of(&blocks[to], inputs, first);
        }
        // The document ends before the window does, which holds the view
        // back into the pages above the place.
        while from > 0 && seen < offset + rows {
            from -= 1;
            seen += page_rows_of(&blocks[from], inputs, first);
        }
    }
    // One page up for a top found at the place below it, one that the check
    // wants on each side, and the spare.
    let from = from.saturating_sub(PAGES_AWAY + SPARE);
    let to = (to + 1 + SPARE).min(last);
    let number = |at: usize| match &blocks[at] {
        Block::PdfPage(page) => page.number,
        _ => at + 1,
    };
    Some(NearPages {
        pages: number(from)..=number(to),
        rows: u8::try_from(rows.clamp(1, usize::from(u8::MAX))).unwrap_or(u8::MAX),
    })
}

/// The index of the top-level block `pos` is in, at most `last`.
fn block_of(pos: &Pos, last: usize) -> usize {
    pos.top_block().unwrap_or(0).min(last)
}

/// Whether a stand-in is in the window of `layout`'s view, or within a page
/// of it either way: the pages of the lines the window shows and the one
/// before and the one after. It works on the view's top and its heights, not
/// on what is visible, as a stand-in is never a line that fits whole.
pub(crate) fn reaches_stand_in(layout: &Layout) -> bool {
    let (lines, view) = (layout.lines, &*layout.view);
    let top = view.top();
    if top >= lines.len() {
        return false;
    }
    // The end of the window, as a line: past the one that fills it, which
    // may stick out of it.
    let end = view
        .left_over()
        .map_or(view.visible().end, |(line, _)| line + 1);
    let seen = (layout.shown.content, layout.map);
    let start = go_back(lines.len(), seen, top, PAGES_AWAY);
    let end = go_on(lines.len(), seen, end.max(top + 1), PAGES_AWAY);
    lines[start..end].iter().any(|line| line.stand_in > 0)
}

/// The page of `content` that line `line` shows a place of, from the map;
/// `None` for a line that shows no page, as a blank line before a page that
/// failed, or the text of a file among the PDFs.
pub(crate) fn page_on(content: Content, map: &Map, line: usize) -> Option<PageAt> {
    let pos = map.first_on(line)?;
    page_of(content, pos)?;
    Some(PageAt {
        file: pos.file,
        page: pos.top_block()?,
    })
}

/// Which way [`walk`] goes through the lines.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Back,
    On,
}

/// The line where the `pages`-th page before the one `line` is in starts: a
/// line that shows no page belongs to the page before it.
fn go_back(count: usize, seen: (Content, &Map), line: usize, pages: usize) -> usize {
    walk(count, seen, line, pages, Way::Back)
}

/// The line after the `pages`-th page after the one that `line - 1` is in.
fn go_on(count: usize, seen: (Content, &Map), line: usize, pages: usize) -> usize {
    walk(count, seen, line, pages, Way::On)
}

/// Walks from the boundary before line `line`, up for [`Way::Back`] and
/// down for [`Way::On`], past `pages` changes of page, and gives the
/// boundary it stops at, at most [`LOOK`] lines away.
fn walk(
    count: usize,
    (content, map): (Content, &Map),
    line: usize,
    pages: usize,
    way: Way,
) -> usize {
    let back = way == Way::Back;
    let first = if back { line } else { line - 1 };
    let mut at = line;
    let mut block = page_on(content, map, first.min(count - 1));
    let mut passed = 0;
    while (if back { at > 0 } else { at < count }) && at.abs_diff(line) < LOOK {
        // The line next across the boundary at `at`.
        let next = if back { at - 1 } else { at };
        match (page_on(content, map, next), block) {
            (None, _) => {}
            (Some(other), Some(now)) if other != now => {
                passed += 1;
                if passed >= pages {
                    break;
                }
                block = Some(other);
            }
            (Some(other), None) => block = Some(other),
            _ => {}
        }
        if back {
            at -= 1;
        } else {
            at += 1;
        }
    }
    at
}

/// Where the view of `layout` is, for the layout that follows it: as the
/// view says, except that when a stand-in lies between the place and the top,
/// the lines from the place are the rows, as a line of the next layout,
/// where the page is its rows, is one row. Without a stand-in the view's own
/// anchor stands, as for a document that is no PDF.
pub(crate) fn anchor_of(layout: &Layout, exact: bool) -> Anchor {
    anchor_in(layout.lines, &*layout.view, layout.map, exact)
}

/// [`anchor_of`] for the lines, view and map of a layout.
fn anchor_in(lines: &[Line], view: &View, map: &Map, exact: bool) -> Anchor {
    match view.anchor(map, exact) {
        Anchor::At { pos, lines: count } => Anchor::At {
            lines: rows_between(lines, view, map, &pos).unwrap_or(count),
            pos,
        },
        anchor => anchor,
    }
}

/// The rows from the first line of `pos` to line `top`, as the heights say,
/// when a line between them is a stand-in; `None` when none is, or when no
/// line shows `pos`. The check keeps stand-ins two pages from the window, so
/// only a jump past the near pages (none in a PDF yet, but a link or the
/// contents bar later) puts one there.
fn rows_between(lines: &[Line], view: &View, map: &Map, pos: &Pos) -> Option<isize> {
    let top = view.top();
    let at = map.line_of(pos)?;
    let (low, high) = (at.min(top), at.max(top));
    if !lines.get(low..high)?.iter().any(|line| line.stand_in > 0) {
        return None;
    }
    let rows = view.rows_in(low..high) as isize;
    Some(if top >= at { rows } else { -rows })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typeset::caps::Capabilities;
    use crate::typeset::model::{Document, PdfPage};

    /// `count` pages of 600 by 849 points, 57 rows of cells of 10 by 20
    /// pixels in 80 columns.
    fn pages(count: usize) -> Document {
        let page = |number| Block::PdfPage(PdfPage::new(number, 600.0, 849.0));
        Document::new((1..=count).map(page).collect())
    }

    fn caps() -> Capabilities {
        Capabilities {
            cell_pixels: Some((10, 20)),
            ..Capabilities::kitty(80)
        }
    }

    fn near(count: usize, anchor: Option<&Anchor>, rows: usize) -> Option<NearPages> {
        near_needing(count, anchor, None, rows)
    }

    fn near_needing(
        count: usize,
        anchor: Option<&Anchor>,
        need: Option<&Need>,
        rows: usize,
    ) -> Option<NearPages> {
        let document = pages(count);
        near_of(
            Content::Document(&document),
            (anchor, need),
            (&Inputs::new(caps()), 0),
            rows,
        )
    }

    #[test]
    fn a_document_that_is_no_pdf_has_no_near_pages() {
        let document = crate::typeset::parse::parse("# Title\n\nText.\n");
        let content = Content::Document(&document);
        assert_eq!(
            near_of(content, (None, None), (&Inputs::new(caps()), 0), 23),
            None
        );
    }

    #[test]
    fn the_start_of_a_pdf_has_the_first_pages_near() {
        // 23 rows of 57 are in the first page; the page below, the one the
        // check wants on the other side, and the spare: pages 1 to 4.
        let choice = near(100, None, 23).unwrap();
        assert_eq!(choice.pages, 1..=4);
        assert_eq!(choice.rows, 23);
        assert_eq!(near(100, Some(&Anchor::Start), 23), Some(choice));
    }

    #[test]
    fn the_end_of_a_pdf_has_the_last_pages_near() {
        let choice = near(100, Some(&Anchor::End), 23).unwrap();
        assert_eq!(choice.pages.end(), &100);
        // The window is in the last page; one above it for the place its top
        // is found at, one for the check, and the spare.
        assert_eq!(choice.pages, 95..=100);
    }

    #[test]
    fn a_place_in_a_pdf_has_the_pages_around_it_near() {
        use crate::typeset::position::Pos;
        let at = Anchor::At {
            pos: Pos::block(0, &[49]),
            lines: 30,
        };
        // 30 rows into page 50 and a window of 23 rows end in page 50 (57
        // rows): 50 is the window's, 46 to 49 above it and 51 to 53 below.
        let choice = near(100, Some(&at), 23).unwrap();
        assert_eq!(choice.pages, 46..=53);
    }

    #[test]
    fn a_need_for_a_place_has_the_pages_around_it_near_whatever_the_anchor_says() {
        // The place is in page 50, as in the anchor of the test above, and
        // the anchor, which is the old top, names page 3: the need rules.
        let need = Need::Place(Pos::block(0, &[49]));
        let old = Anchor::At {
            pos: Pos::block(0, &[2]),
            lines: 0,
        };
        let choice = near_needing(100, Some(&old), Some(&need), 23).unwrap();
        assert_eq!(choice.pages, 46..=53);
    }

    #[test]
    fn a_need_for_the_end_has_the_last_pages_near_whatever_the_anchor_says() {
        let old = Anchor::At {
            pos: Pos::block(0, &[2]),
            lines: 0,
        };
        let choice = near_needing(100, Some(&old), Some(&Need::End), 23).unwrap();
        assert_eq!(choice.pages, 95..=100);
    }

    #[test]
    fn a_place_near_a_short_end_has_the_pages_the_view_is_held_back_into_near() {
        use crate::typeset::images::{ImageError, ImageKey};
        // Pages 31 to 40 failed. From page 35 the document goes on for less
        // than the window, so the view is held back into page 30.
        let document = pages(40);
        let mut inputs = Inputs::new(caps());
        let room = inputs.page_room();
        for block in &document.blocks[30..] {
            let Block::PdfPage(page) = block else {
                unreachable!("a page");
            };
            let failed = Err(ImageError::PageLimit("too slow".into()));
            inputs.images.insert(ImageKey::page(page, room), failed);
        }
        let at = Anchor::At {
            pos: Pos::block(0, &[34]),
            lines: 0,
        };
        let content = Content::Document(&document);
        let choice = near_of(content, (Some(&at), None), (&inputs, 0), 27).unwrap();
        assert!(choice.pages.contains(&30), "{:?}", choice.pages);
    }

    #[test]
    fn a_window_taller_than_a_page_has_the_pages_it_covers_near() {
        // 200 rows are four pages of 57, beginning in the first.
        let choice = near(100, None, 200).unwrap();
        assert_eq!(choice.pages, 1..=7);
        assert_eq!(choice.rows, 200);
    }

    #[test]
    fn a_layout_of_many_pages_with_a_map_sorts_the_points_whole_a_few_times() {
        use crate::typeset::laid::Laid;
        // A view at the end lays the far pages one at a time, and the map
        // goes on after each: sorting all the points for each page is
        // quadratic.
        let document = pages(2000);
        let content = Content::Document(&document);
        let mut inputs = crate::typeset::inputs::Inputs::new(caps());
        inputs.near_pages = near_of(
            content,
            (None, Some(&Need::End)),
            (&Inputs::new(caps()), 0),
            23,
        );
        assert!(inputs.near_pages.is_some());
        let mut laid = Laid::begin(content, 0, &inputs);
        laid.map();
        let before = crate::typeset::locate::whole_point_sorts();
        while !laid.is_whole() {
            laid.extend(content, &inputs, laid.len() + 1);
        }
        let sorts = crate::typeset::locate::whole_point_sorts() - before;
        assert!(sorts <= 5, "{sorts} whole sorts of the points");
    }

    /// The lines and map of a Markdown document of two paragraphs, a blank
    /// line between them.
    fn two_paragraphs() -> (Vec<Line>, Map) {
        use crate::typeset::driver::{Stream, content};
        use crate::typeset::inputs::Inputs;
        let document = crate::typeset::parse::parse("one\n\ntwo\n");
        let Stream { lines, blocks } = content(Content::Document(&document), &Inputs::new(caps()));
        let map = Map::new(&lines, &blocks);
        (lines, map)
    }

    #[test]
    fn the_anchor_of_lines_without_a_stand_in_is_the_views() {
        // The top is the blank line, which is three rows tall; the first
        // place at or below it is the second paragraph, one line down.
        let (lines, map) = two_paragraphs();
        assert_eq!(lines.len(), 3);
        let view = View::at(vec![1, 3, 1], 2, 1);
        let anchor = anchor_in(&lines, &view, &map, true);
        assert_eq!(anchor, view.anchor(&map, true));
        let Anchor::At { lines: count, .. } = anchor else {
            panic!("an anchor at a place, got {anchor:?}");
        };
        assert_eq!(count, -1);
    }

    #[test]
    fn the_anchor_across_a_stand_in_counts_rows() {
        let (mut lines, map) = two_paragraphs();
        lines[1].stand_in = 3;
        let view = View::at(vec![1, 3, 1], 2, 1);
        let Anchor::At { lines: count, .. } = anchor_in(&lines, &view, &map, true) else {
            panic!("an anchor at a place");
        };
        assert_eq!(count, -3);
    }
}

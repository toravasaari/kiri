//! What is kept of a page of reading mode that is let go far from the view:
//! a record of what its rows show, and the lines that stand in their place.
//!
//! A page's shaped text and pictures are its `Parts`, which its rows hold.
//! A page that is let go gives its rows up for lines that only stand in their
//! place, as many, each blank but for its block, and all sharing one
//! [`PageRecord`] (`Measured::Page`). The record is what the map answers from
//! for those lines, as it would for the page's own: which rows each text of
//! the page is on, line by line, the rows that show no text, which blocks
//! have a code box, and the page's bands, with what a band needs of its page
//! (how far it scrolls and how far a key steps it) and how far the reader
//! scrolled it. The layout lays the
//! page out again from the checkpoint before it, which it keeps itself.
//!
//! A record says rows, from the page's top, and blocks by their number in the
//! layout's table; the map turns them into lines and places, as it does a
//! page's own.

use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;

use crate::typeset::block::BlockId;
use crate::typeset::reading::engine;
use crate::typeset::style::{Line, Measured, Origin};

/// What the map and the layout keep of a page that is let go.
#[derive(Debug, PartialEq, Eq)]
pub struct PageRecord {
    /// How many rows the page has.
    rows: usize,
    /// What the page shows of the texts of the document, in the order the
    /// page gives them.
    pub(super) texts: Vec<Text>,
    /// The rows that show no text of their innermost block, each with that
    /// block, in order.
    pub(super) points: Vec<(BlockId, usize)>,
    /// [`Parts::line_breaks`] of the page.
    pub(super) line_breaks: Vec<(BlockId, Origin, usize)>,
    bands: Vec<BandRecord>,
    /// The blocks that have a code box on the page, each with the rows any
    /// of the box is on.
    codes: Vec<(BlockId, Range<usize>)>,
}

/// A line of a text of a page: the bytes it shows and its rows.
type TextLine = (Range<u32>, Range<u32>);

/// Some bytes of a text, or a picture, that a page shows.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Text {
    pub(super) block: BlockId,
    pub(super) origin: Origin,
    /// The rows it is on, from the top of the page, as the page found them;
    /// `None` when it is on none.
    pub(super) rows: Option<Range<usize>>,
    /// For a text, not a picture: its lines, each the bytes of the page's
    /// text it shows and its rows from the top of the page.
    pub(super) lines: Option<Rc<Vec<TextLine>>>,
}

/// A band of a page that is let go: a code block or a table that scrolls
/// sideways.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BandRecord {
    /// Its rows, from the top of the page.
    pub rows: Range<usize>,
    /// The innermost block it shows, or the block of its first row when the
    /// page does not say.
    pub block: Option<BlockId>,
    /// Its number among the page's bands.
    pub number: u32,
    /// How far it scrolls at most and the width it shows at a time, in
    /// pixels, and how far a key that steps by a little scrolls it.
    pub most: u32,
    pub visible: u32,
    pub step: u32,
    /// How far it was scrolled, and whether it was selected, when the page
    /// was let go.
    pub offset: u32,
    pub selected: bool,
    /// Whether it goes on from the band before it, as a stretch of a code
    /// block after its first does.
    pub continues: bool,
}

impl PageRecord {
    /// The record of the page whose rows are `lines`, all of them: `None`
    /// when they are not the rows of one page. It walks the page as
    /// `Map::add_pages` does for a page that is laid out, and the two are
    /// not one walk on purpose: the record must not hold the page's
    /// `Rc<Parts>`, or the page would not be let go, so it copies the rows
    /// and bytes it needs and keeps nothing that points back to the parts.
    pub fn of(lines: &[Line]) -> Option<Self> {
        let [page] = &engine::pages(lines)[..] else {
            return None;
        };
        if page.lines != (0..lines.len()) {
            return None;
        }
        let parts = &page.parts;
        let mut with_text = HashSet::new();
        // The lines of each text are the same for every part of it that is
        // seen: a long code block has thousands of parts and as many lines.
        let mut line_rows = std::collections::HashMap::new();
        let seen = parts.seen();
        let rows_of = parts.seen_rows(&seen);
        let texts = (seen.into_iter().zip(rows_of))
            .map(|(seen, found)| {
                if !seen.origin.picture {
                    with_text.insert(seen.block);
                }
                let (rows, lines) = match seen.item.filter(|_| !seen.origin.picture) {
                    Some(item) => {
                        let rows = found.as_ref().map(|found| found.rows.clone());
                        let lines = line_rows.entry(item).or_insert_with(|| {
                            let lines = (parts.text_lines(item).into_iter())
                                .map(|(bytes, rows)| (small(bytes), small(rows)))
                                .collect::<Vec<_>>();
                            Rc::new(lines)
                        });
                        (rows, Some(Rc::clone(lines)))
                    }
                    None => (seen.rows.clone(), None),
                };
                Text {
                    block: seen.block,
                    origin: seen.origin,
                    rows,
                    lines,
                }
            })
            .collect();
        let points = (lines.iter().enumerate())
            .filter_map(|(row, line)| Some((line.inner?, row)))
            .filter(|(inner, _)| !with_text.contains(inner))
            .collect();
        let bands = (engine::bands(lines).into_iter())
            .map(|band| BandRecord {
                block: (band.parts.band_block(band.band))
                    .or_else(|| lines.get(band.lines.start)?.block),
                number: band.band,
                most: band.parts.band_most(band.band),
                visible: band.parts.band_visible(band.band),
                step: band.parts.step(),
                offset: band.offset,
                selected: band.selected,
                continues: band.parts.band_continues(band.band),
                rows: band.lines,
            })
            .collect();
        Some(Self {
            rows: lines.len(),
            texts,
            points,
            line_breaks: parts.line_breaks(),
            bands,
            codes: parts.code_boxes(),
        })
    }

    /// How many rows the page has.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// The page's bands, in the order of their rows.
    pub fn bands(&self) -> &[BandRecord] {
        &self.bands
    }

    /// The lines that stand in the place of `page`, the rows of the page
    /// `record` is of: as many, each blank but for the blocks of its row,
    /// and all of them the record's.
    pub fn stand_ins(record: Rc<Self>, page: &[Line]) -> Vec<Line> {
        let measured = Rc::new(Measured::Page(record));
        (page.iter())
            .map(|line| Line {
                block: line.block,
                inner: line.inner,
                measured: Some(Rc::clone(&measured)),
                ..Line::blank()
            })
            .collect()
    }

    /// Whether `block` has a code box on the page.
    pub fn has_code(&self, block: BlockId) -> bool {
        self.codes.iter().any(|(code, _)| *code == block)
    }

    /// [`Parts::code_touched_rows`] of the page.
    pub fn code_touched_rows(&self, block: BlockId) -> Option<Range<usize>> {
        (self.codes.iter())
            .filter(|(code, _)| *code == block)
            .map(|(_, rows)| rows.clone())
            .reduce(|all, rows| all.start.min(rows.start)..all.end.max(rows.end))
    }

    /// Whether the text numbered `text` is a text of the page, which has
    /// lines, and not a picture.
    pub fn is_text(&self, text: usize) -> bool {
        self.texts
            .get(text)
            .is_some_and(|text| text.lines.is_some())
    }

    /// The rows, from the top of the page, that the bytes `bytes` of the
    /// page's text that the text numbered `text` is of are on: every row of
    /// the lines that show them, or of the line they are in when they are
    /// none. `None` when no line shows them, or the text is a picture.
    pub fn text_rows(&self, text: usize, bytes: Range<usize>) -> Option<Range<usize>> {
        let lines: &[_] = self.texts.get(text)?.lines.as_ref()?;
        let (start, end) = (bytes.start as u64, bytes.end as u64);
        let first = lines.partition_point(|(shown, _)| u64::from(shown.end) <= start);
        let found = (lines[first..].iter()).take_while(|(shown, _)| match start < end {
            true => u64::from(shown.start) < end,
            false => u64::from(shown.start) <= start,
        });
        let found = match start < end {
            true => found.collect::<Vec<_>>(),
            false => found.take(1).collect(),
        };
        let from = found.iter().map(|(_, rows)| rows.start).min()?;
        let to = found.iter().map(|(_, rows)| rows.end).max()?;
        Some(from as usize..to as usize)
    }
}

/// The rows of a page of reading mode among the lines `range` of `lines`,
/// laid out or let go: from the first that is a page's to the end of
/// `range`, which is where the page ends. `None` when none is a page's.
pub fn page_rows(lines: &[Line], range: Range<usize>) -> Option<Range<usize>> {
    let of_page = |line: &Line| {
        line.image
            .as_ref()
            .is_some_and(|image| image.page.is_some())
            || matches!(line.measured.as_deref(), Some(Measured::Page(_)))
    };
    let first = (range.clone()).find(|&at| lines.get(at).is_some_and(of_page))?;
    Some(first..range.end)
}

/// `range` in the 32 bits a record keeps it in.
fn small(range: Range<usize>) -> Range<u32> {
    let small = |at: usize| u32::try_from(at).unwrap_or(u32::MAX);
    small(range.start)..small(range.end)
}

/// Whether the text numbered `text` of the page `record` is shown on its
/// lines as the page's own would be, by what it is shown as, `origin`: a text
/// that is no picture, or with `drawn`, a picture.
pub(super) fn kept_shown(origin: &Origin, record: &PageRecord, text: usize, drawn: bool) -> bool {
    match record.is_text(text) {
        true => !origin.picture,
        false => drawn,
    }
}

/// The pages that are let go among the lines `rows` of `lines`, each its
/// first line and its record.
pub(super) fn kept_pages(lines: &[Line], rows: Range<usize>) -> Vec<(usize, Rc<PageRecord>)> {
    let mut found = Vec::new();
    let mut last: Option<&Rc<Measured>> = None;
    for (index, line) in lines.iter().enumerate().take(rows.end).skip(rows.start) {
        let Some(measured) = &line.measured else {
            last = None;
            continue;
        };
        if let Measured::Page(record) = &**measured
            && last.is_none_or(|last| !Rc::ptr_eq(last, measured))
        {
            found.push((index, Rc::clone(record)));
        }
        last = Some(measured);
    }
    found
}

#[cfg(test)]
mod tests;

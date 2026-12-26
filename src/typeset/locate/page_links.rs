//! The links of a PDF's page in the map: each is a stretch of its own of the
//! page's block, on the lines that carry it.

use std::ops::Range;

use super::{At, Map, Origin, Shown};
use crate::typeset::block::BlockInfo;
use crate::typeset::images::page_links::LinkTarget;
use crate::typeset::position::{Pos, Within};
use crate::typeset::style::Line;
use crate::typeset::wrap;

impl Map {
    /// Adds to `texts` the links that the line `line`, at `index`, of the
    /// block `info` carries, each once.
    pub(super) fn add_page_links(
        texts: &mut Vec<Shown>,
        info: &BlockInfo,
        line: &Line,
        index: usize,
    ) {
        let links = line.page_links();
        let mut numbers: Vec<usize> = links.iter().map(|link| link.number).collect();
        numbers.sort_unstable();
        numbers.dedup();
        texts.extend(numbers.into_iter().map(|number| {
            let range = Pos::link_range(info.file(), info.path(), number);
            Shown {
                lo: range.start,
                hi: range.end,
                origin: Origin::exact(0, 0..0),
                at: At::PageLink { line: index },
                rows: index..index + 1,
            }
        }));
    }

    /// The links of the PDF's pages that `lines`, the lines of the map,
    /// carry, in the order of the document: the range of each and where it
    /// goes.
    pub fn page_links<'a>(
        &'a self,
        lines: &'a [Line],
    ) -> impl Iterator<Item = (Range<Pos>, &'a LinkTarget)> {
        let mut last = None;
        self.texts.iter().filter_map(move |shown| {
            let At::PageLink { line } = shown.at else {
                return None;
            };
            let Within::Link { number, .. } = shown.lo.within else {
                return None;
            };
            // A link on several lines has a stretch for each, and `texts` is
            // sorted, so they are one after another: the first is taken.
            if last.replace(&shown.lo) == Some(&shown.lo) {
                return None;
            }
            let links = lines.get(line)?.page_links();
            let link = links.iter().find(|link| link.number == number)?;
            Some((shown.lo.clone()..shown.hi.clone(), &link.link.target))
        })
    }

    /// The place of the link of a PDF's page whose cell is `column` cells
    /// after the lead of `laid`, the padding before the picture counted.
    pub(super) fn page_link_hit(&self, laid: &Line, column: usize) -> Option<Pos> {
        if laid.page_links().is_empty() {
            return None;
        }
        let image = laid.image.as_ref()?;
        let column = column.checked_sub(wrap::width(&laid.spans))?;
        let column = image
            .columns
            .start
            .checked_add(u16::try_from(column).ok()?)?;
        // The runs are apart: a cell is of one link.
        let link = (image.links.iter()).find(|link| link.columns.contains(&column))?;
        let info = self.blocks.get(laid.inner?);
        Some(Pos::link_range(info.file(), info.path(), link.link.1).start)
    }
}

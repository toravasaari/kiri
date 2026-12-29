//! Reading mode's painter for the state engine's highlights: an overlay on the
//! page, with the boxes of matches and a frame round what is selected. That is
//! a link or a block of code.
//!
//! A range is turned into what shows it on a page by the map of the layout:
//! the bytes of the texts, which are boxes under the glyphs, and, for the
//! selected link, the link of the page that covers the first of them, which
//! gets a frame drawn over the boxes. The selected block of code is not
//! looked for by its range, which is all of its code, but by the block the
//! range starts in: the page keeps where the box of the block is. The page is
//! drawn from its parts as it was, and its overlay is what differs.

use crate::typeset::layers::{Highlight, Paint};
use crate::typeset::locate::{Map, Spot};
use crate::typeset::reading::engine;
use crate::typeset::reading::page::Selected;
use crate::typeset::style::Line;

/// Puts an overlay over each page among `lines` that a match or the
/// selection is on.
pub(crate) fn paint(lines: &mut [Line], map: &Map, highlights: &[&Highlight]) {
    for page in engine::pages(lines) {
        let mut marks = Vec::new();
        let mut selected = None;
        let mut copied = false;
        for highlight in highlights {
            // Its range is the whole code, which nothing here is to walk.
            if let Paint::SelectedCode { copied: just } = highlight.paint {
                copied = just;
                let block = map.block_of(&highlight.range.start);
                selected = block.and_then(|block| page.parts.code_selected(block));
                continue;
            }
            let spots = map.page_spots(&page.parts, &highlight.range);
            match highlight.paint {
                Paint::Match { current, .. } => {
                    for spot in spots {
                        if let Spot::Text { item, bytes } = spot {
                            marks.push((item, bytes, current));
                        }
                    }
                }
                Paint::Selected if selected.is_none() => {
                    let link = spots.iter().find_map(|spot| match spot {
                        Spot::Text { item, bytes } => page
                            .parts
                            .centre_of(*item, bytes.clone())
                            .and_then(|centre| page.parts.link_at(&centre)),
                        Spot::Picture(centre) => page.parts.link_at(centre),
                    });
                    selected = link.map(Selected::Link);
                }
                Paint::Selected | Paint::SelectedCode { .. } | Paint::Tint { .. } => {}
            }
        }
        if let Some(overlay) = page.parts.overlay(marks, selected, copied) {
            engine::set_overlay(&mut lines[page.lines], Some(&overlay));
        }
    }
}

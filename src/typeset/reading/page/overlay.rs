//! What is drawn over a reading-mode page without laying it out again: the
//! marks of a search and the box round the selected link.

use std::ops::Range;

use crate::typeset::reading::paint::{Canvas, LINK_RADIUS, TextMark};
use crate::typeset::reading::text::Brush;

use super::{ItemRef, Page};

/// The colours of a search's marks: foreground and background of a match,
/// and of the current one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MarkColors {
    pub found: (Option<Brush>, Option<Brush>),
    pub current: (Option<Brush>, Option<Brush>),
}

/// What is drawn over a page: the places of a search, one of them the
/// current, and the selected link, as its number among the page's links.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overlay {
    pub colors: MarkColors,
    pub marks: Vec<(ItemRef, Range<usize>, bool)>,
    pub link: Option<usize>,
    /// The pixel rows from the top of the page that each mark covers, and
    /// the selected link.
    pub rows: Vec<Range<u32>>,
    pub link_rows: Option<Range<u32>>,
}

impl Overlay {
    /// A hash of what the overlay draws over the pixel rows `rows` of the
    /// page, and 0 when it draws nothing there: a part with no mark in it
    /// is the part it was.
    pub fn hash_over(&self, rows: Range<u32>) -> u64 {
        use std::hash::{Hash, Hasher};
        let over = |covered: &Range<u32>| covered.start < rows.end && rows.start < covered.end;
        let marks: Vec<_> = (self.marks.iter().zip(&self.rows))
            .filter(|(_, covered)| over(covered))
            .map(|(mark, _)| mark)
            .collect();
        let link = self
            .link
            .filter(|_| self.link_rows.as_ref().is_some_and(over));
        if marks.is_empty() && link.is_none() {
            return 0;
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        format!("{:?} {marks:?} {link:?}", self.colors).hash(&mut hasher);
        hasher.finish().max(1)
    }

    /// The marks on the text `at`, in their colours.
    pub(super) fn marks_in(&self, at: ItemRef) -> Vec<TextMark> {
        (self.marks.iter())
            .filter(|(item, ..)| *item == at)
            .map(|(_, range, current)| {
                let (foreground, background) = match current {
                    true => self.colors.current,
                    false => self.colors.found,
                };
                TextMark {
                    range: range.clone(),
                    foreground,
                    background,
                }
            })
            .collect()
    }
}

impl Page {
    /// The box round the selected link of `overlay`, where it is in the
    /// page (`band` is `None`) or in a band, with the point `at` of their
    /// coordinates at the canvas's top left.
    pub(super) fn draw_link(
        &self,
        canvas: &mut Canvas,
        band: Option<usize>,
        at: (f32, f32),
        overlay: &Overlay,
    ) {
        let Some(link) = overlay.link.and_then(|number| self.links.get(number)) else {
            return;
        };
        if link.band != band {
            return;
        }
        let size = self.look.size;
        for piece in &link.pieces {
            let at = (piece.x - at.0, piece.y - at.1);
            let size_of = (piece.width, piece.height);
            canvas.link_box(at, size_of, LINK_RADIUS * size, self.look.link);
        }
    }
}

//! What is drawn over a reading-mode page without laying it out again: the
//! marks of a search and what shows the selected link or block of code.
//!
//! A selected link has a box, and a selected block of code a frame as thick
//! and in the same colour, without a fill. In a band the frame is round what
//! the band shows and does not scroll with the code. The check mark is drawn
//! where the copy icon would be, in its place and over the same ground.

use std::ops::Range;

use crate::typeset::reading::octicons::{self, Icon};
use crate::typeset::reading::paint::{Canvas, LINK_RADIUS, TextMark};
use crate::typeset::reading::pixels::Pixels;
use crate::typeset::reading::text::Brush;

use super::{ItemRef, Page, Piece};

/// The colours of a search's marks: foreground and background of a match,
/// and of the current one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MarkColors {
    pub found: (Option<Brush>, Option<Brush>),
    pub current: (Option<Brush>, Option<Brush>),
}

/// What the reader has selected on a page: the link of that number among the
/// page's links, or a block of code, by the numbers of its boxes among the
/// page's code boxes, one for each stretch of it on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selected {
    Link(usize),
    Code(Vec<usize>),
}

/// What is drawn over a page: the places of a search, one of them the
/// current, and what is selected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overlay {
    pub colors: MarkColors,
    pub marks: Vec<(ItemRef, Range<usize>, bool)>,
    pub selected: Option<Selected>,
    /// The pixel rows from the top of the page that each mark covers.
    pub rows: Vec<Range<u32>>,
    /// Where what is selected is drawn: the band it is in, or the page
    /// itself, and the pixel rows from the top of the page, one for each of
    /// its boxes.
    pub selected_rows: Vec<(Option<usize>, Range<u32>)>,
    /// The pixel rows of the copy icons that show a check mark, placed as
    /// `selected_rows` are: none unless the selected block was just copied.
    pub check_rows: Vec<(Option<usize>, Range<u32>)>,
}

impl Overlay {
    /// A hash of what the overlay draws over the pixel rows `rows` of the
    /// page, in a part of the band `band` or of the page itself (`None`),
    /// and 0 when it draws nothing there: a part with no mark in it is the
    /// part it was. What is selected is drawn on the parts of its own band
    /// alone.
    pub fn hash_over(&self, band: Option<usize>, rows: Range<u32>) -> u64 {
        use std::hash::{Hash, Hasher};
        let over = |covered: &Range<u32>| covered.start < rows.end && rows.start < covered.end;
        let marks: Vec<_> = (self.marks.iter().zip(&self.rows))
            .filter(|(_, covered)| over(covered))
            .map(|(mark, _)| mark)
            .collect();
        let here = |rows: &[(Option<usize>, Range<u32>)]| {
            (rows.iter()).any(|(of, covered)| *of == band && over(covered))
        };
        let selected = self.selected.as_ref().filter(|_| here(&self.selected_rows));
        if marks.is_empty() && selected.is_none() {
            return 0;
        }
        // Only the parts that a check mark is on differ by it.
        let checked = here(&self.check_rows);
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        format!("{:?} {marks:?} {selected:?} {checked}", self.colors).hash(&mut hasher);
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

/// The check mark of a block that was just copied, and where the copy icon is
/// whose place it takes, in the page's pixels.
pub(super) struct Check {
    pub(super) icon: Piece,
    pub(super) pixels: Pixels,
}

impl Page {
    /// Where `selected` is drawn, as [`Overlay::selected_rows`] has it.
    pub(in crate::typeset::reading) fn selected_rows(
        &self,
        selected: &Selected,
    ) -> Vec<(Option<usize>, Range<u32>)> {
        match selected {
            Selected::Link(number) => (self.links.get(*number))
                .map(|link| (link.band, self.link_rows(*number)))
                .into_iter()
                .collect(),
            Selected::Code(numbers) => (numbers.iter())
                .filter_map(|&number| self.codes.get(number))
                .map(|code| {
                    let rect = code.rect;
                    let rows = rect.y.floor() as u32..(rect.y + rect.height).ceil() as u32;
                    (code.band, rows)
                })
                .collect(),
        }
    }

    /// The rows of the copy icons of the boxes of the block `copied`, as
    /// [`Overlay::check_rows`] has them.
    pub(in crate::typeset::reading) fn icon_rows(
        &self,
        copied: Option<&Selected>,
    ) -> Vec<(Option<usize>, Range<u32>)> {
        let Some(Selected::Code(numbers)) = copied else {
            return Vec::new();
        };
        (numbers.iter())
            .filter_map(|&number| self.codes.get(number))
            .filter_map(|code| {
                let icon = code.icon?;
                let rows = icon.y.floor() as u32..(icon.y + icon.height).ceil() as u32;
                Some((code.band, rows))
            })
            .collect()
    }

    /// The check mark that `overlay` draws in the place of a copy icon in the
    /// page (`band` is `None`) or in a band; none unless the selected block
    /// was just copied.
    pub(super) fn check(&self, band: Option<usize>, overlay: &Overlay) -> Option<Check> {
        let (Some(Selected::Code(numbers)), Some(color), false) = (
            &overlay.selected,
            self.look.icon,
            overlay.check_rows.is_empty(),
        ) else {
            return None;
        };
        let codes = numbers.iter().filter_map(|&number| self.codes.get(number));
        // Only the first stretch of a block has the icon.
        let icon = codes
            .filter(|code| code.band == band)
            .find_map(|code| code.icon)?;
        let check = octicons::icon(Icon::Check, icon.width as u32, color);
        Some(Check {
            icon,
            pixels: Pixels::new(check),
        })
    }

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
        let Some(Selected::Link(number)) = overlay.selected else {
            return;
        };
        let Some(link) = self.links.get(number) else {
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

    /// The frame round the selected block of code of `overlay`, where it is
    /// in the page (`band` is `None`) or in a band, on a canvas whose top is
    /// the pixel row `top` of the page. Both are drawn in the page's pixels,
    /// so a band's frame stays where it is as its code scrolls.
    pub(super) fn draw_code_frame(
        &self,
        canvas: &mut Canvas,
        band: Option<usize>,
        top: f32,
        overlay: &Overlay,
    ) {
        let Some(Selected::Code(numbers)) = &overlay.selected else {
            return;
        };
        let radius = self.look.spacing.code_radius * self.look.size;
        let codes = numbers.iter().filter_map(|&number| self.codes.get(number));
        for code in codes.filter(|code| code.band == band) {
            let rect = code.rect;
            // On whole pixels, so that the sides are sharp. The stretches of
            // a block meet on a row, which is one.
            let (left, right) = (
                rect.x.round(),
                (rect.x + code.shown_width(&self.bands)).round(),
            );
            let (from, to) = (rect.y.round(), (rect.y + rect.height).round());
            canvas.selected_frame(
                (left, from - top, right - left, to - from),
                radius,
                self.look.link,
                code.open,
            );
        }
    }
}

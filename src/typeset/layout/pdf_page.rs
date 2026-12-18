//! A page of a PDF shown on its own, as wide as the window.
//!
//! The page's size is known from the worker's open, so its box is sized by
//! that, and the picture drawn by the worker stands in it when it comes,
//! scaled by the terminal to the box: at another width than the window's, the
//! picture of the width before is shown dimmed meanwhile. A page far from the
//! view, where the pager says so, stands in as a few blank lines of its
//! height.

use super::{Layout, image_rows};
use crate::typeset::images::ImageKey;
use crate::typeset::images::size::{PageRoom, Placement, Shows, page_fit, page_rows};
use crate::typeset::model::{Inline, PdfPage};
use crate::typeset::rendition::{self, PictureState};
use crate::typeset::style::{Line, Style};

impl Layout<'_> {
    /// The page `page` shown on its own at the window's width, at most as
    /// tall as an image may be; `width` cells is the room of its alt text,
    /// where the terminal cannot draw it. A page that failed to draw shows
    /// why, as an image file does.
    pub(super) fn pdf_page(&self, page: &PdfPage, width: usize) -> Vec<Line> {
        let key = ImageKey::page(page, PageRoom::of(self.caps)).in_document(self.keys);
        if let Some(Err(error)) = self.images.get(&key) {
            let reason = format!("page {}: {error}", page.number);
            return self.error_lines(&reason, width);
        }
        let room = PageRoom::of(self.caps);
        let fit = page_fit(page.points(), room);
        if self.caps.draws_images()
            && let Some(fit) = fit
        {
            // The picture, drawn wider than the box by up to 63 pixels, or
            // at the width before, is scaled to the box by the terminal; what
            // is not there yet is a box.
            let shows = match rendition::picture_state(self.images, &key) {
                PictureState::Loaded(_) => Shows::Image,
                PictureState::Dimmed(_)
                | PictureState::Evicted(_)
                | PictureState::Rows(_)
                | PictureState::Missing => Shows::Placeholder,
            };
            // A page far from the view is a few blank lines of the same
            // height, which no picture is drawn on.
            if let Some(near) = self
                .near_pages
                .filter(|near| !near.pages.contains(&page.number))
            {
                return stand_ins(page_rows(page.points(), room), near.rows);
            }
            let columns = usize::from(fit.size.columns);
            let mut lines = image_rows(Placement::block(key.clone(), fit.size, shows));
            self.loading_band(&key, columns, &mut lines);
            return lines;
        }
        let words = [Inline::Text(format!("PDF page {}", page.number))];
        let mut spans = Vec::new();
        self.inlines(&words, &Style::default(), &mut spans);
        super::wrap(&spans, width)
            .into_iter()
            .map(Line::new)
            .collect()
    }
}

/// Lines that stand in the place of `rows` rows, each of at most `most`.
fn stand_ins(rows: usize, most: u8) -> Vec<Line> {
    let most = usize::from(most.max(1));
    (0..rows.div_ceil(most))
        .map(|at| {
            let mut line = Line::blank();
            line.stand_in = u8::try_from((rows - at * most).min(most)).unwrap_or(u8::MAX);
            line
        })
        .collect()
}

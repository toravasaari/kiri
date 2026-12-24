//! A page of a PDF shown on its own, at its natural size at the run's zoom.
//!
//! The page's size is known from the worker's open, so its box is sized by
//! that, and the picture drawn by the worker stands in it when it comes, as
//! big as the picture, which is the box less the strip under it. At another
//! width than it is now shown at, the picture of the width before, scaled to
//! the picture, is shown meanwhile. A page narrower than the window stands in
//! its middle. A page far from the view, where the pager says so, stands in
//! as a few blank lines of its height.

use super::centred::pad_picture;
use super::{Layout, image_rows};
use crate::typeset::images::size::{PageRoom, Placement, Shows, page_fit, page_rows};
use crate::typeset::images::{ImageKey, Images};
use crate::typeset::model::{Inline, PdfPage};
use crate::typeset::rendition::{self, PictureState};
use crate::typeset::style::{Line, Style};

/// Whether `page` failed to draw at the width it has in `room`, so that the
/// lines of the reason stand in its place; `keys` is the number of its
/// document, as its picture's key carries.
pub(crate) fn page_failed(images: &Images, page: &PdfPage, room: PageRoom, keys: usize) -> bool {
    let key = ImageKey::page(page, room).in_document(keys);
    matches!(images.get(&key), Some(Err(_)))
}

impl Layout<'_> {
    /// Whether `page` is drawn: a picture, or the stand-in of one far from
    /// the view, and not an error or the words of a page that cannot be
    /// drawn. A drawn page joins the drawn page before it with no blank line.
    pub(super) fn pdf_page_drawn(&self, page: &PdfPage) -> bool {
        let room = self.looks.page;
        !page_failed(self.images, page, room, self.keys)
            && self.caps.draws_images()
            && page_fit(page.points(), room).is_some()
    }

    /// The page `page` shown on its own, as [`page_fit`] sizes it, in the
    /// middle of the window; `width` cells is the room of its alt text,
    /// where the terminal cannot draw it. A page that failed to draw shows
    /// why, as an image file does.
    pub(super) fn pdf_page(&self, page: &PdfPage, width: usize) -> Vec<Line> {
        let room = self.looks.page;
        let key = ImageKey::page(page, room).in_document(self.keys);
        if let Some(Err(error)) = self.images.get(&key) {
            let reason = format!("page {}: {error}", page.number);
            return self.error_lines(&reason, width);
        }
        let fit = page_fit(page.points(), room);
        if self.caps.draws_images()
            && let Some(fit) = fit
        {
            // The picture, drawn at its own size, fills the box but for its strip;
            // the one of the width before is scaled to the picture; what is not
            // there yet is a box.
            let shows = match rendition::picture_state(self.images, &key) {
                PictureState::Loaded(_) => Shows::Image,
                PictureState::Old(_)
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
            // In the middle of the window, which is wider than the text's
            // column can be, and than the cells an image may cover.
            pad_picture(&mut lines, columns, usize::from(self.caps.width));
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

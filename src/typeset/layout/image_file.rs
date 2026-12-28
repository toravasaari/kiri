//! An image file shown on its own, as one of several files is.
//!
//! The file is sized by its image or, while it is not read or was let go of,
//! by the size measured for it, as a box.

use super::{Layout, image_rows};
use crate::typeset::images::ImageKey;
use crate::typeset::images::size::{self, Placement, Shows};
use crate::typeset::model::{Image, Inline};
use crate::typeset::rendition::{self, PictureState};
use crate::typeset::style::{Line, Style};

impl Layout<'_> {
    /// The image file `name` shown on its own, as large as fits the window
    /// with the rows it leaves to others; its alt text, the name, where it
    /// cannot be drawn, at most `width` cells wide. An image that is not
    /// decoded, or was let go of, is a box of the size measured for it,
    /// which gives the rows its pixels would, as a picture of a document is.
    pub(super) fn image_file(&self, name: &str, width: usize) -> Vec<Line> {
        let key = ImageKey::from(name).in_document(self.keys);
        // A file that failed to load, late or not, shows why, as a file that
        // could not be read from the start does.
        if let Some(Err(error)) = self.images.get(&key) {
            let reason = error.to_string();
            let reason = reason.strip_prefix(&format!("{name}: ")).unwrap_or(&reason);
            return self.error_lines(reason, width);
        }
        let (size, shows) = match rendition::picture_state(self.images, &key) {
            PictureState::Loaded(source) => (
                size::on_its_own(source, self.caps, self.reserved),
                Shows::Image,
            ),
            PictureState::Evicted(_) => {
                let size = (self.images.extent(&key)).and_then(|(natural, unit)| {
                    size::on_its_own_at(natural, unit, self.caps, self.reserved)
                });
                (size, Shows::Placeholder)
            }
            PictureState::Old(_) | PictureState::Rows(_) | PictureState::Missing => {
                (None, Shows::Image)
            }
        };
        if self.caps.draws_images()
            && let Some(size) = size
        {
            let columns = usize::from(size.columns);
            let mut lines = image_rows(Placement::block(key.clone(), size, shows));
            self.loading_band(&key, columns, &mut lines);
            return lines;
        }
        let alt = Inline::Image(Image {
            copy: 0,
            url: name.to_owned(),
            alt: vec![Inline::Text(name.to_owned())],
            width: None,
            height: None,
        });
        let mut spans = Vec::new();
        self.whole_text(&[alt], &Style::default(), &mut spans);
        super::wrap(&self.marked_text(spans), width)
            .into_iter()
            .map(Line::new)
            .collect()
    }
}

//! Pictures in reading mode's flow: images, diagrams and formulas, placed at
//! the left or centred, and what a picture that is not ready shows instead.

use std::ops::Range;
use std::rc::Rc;

use crate::typeset::images::ImageKey;
use crate::typeset::model::{Image, Inline};
use crate::typeset::reading::page::{Flow, LinkPlace, Picture, Piece, Shape};
use crate::typeset::reading::text::Paragraph;
use crate::typeset::text::inline_len;

/// A picture drawn on the page: where it is and its key, and whether it is
/// still loading (the record keeps its name from when only those had one).
#[derive(Debug, Clone, PartialEq)]
pub struct Loading {
    /// The pixels it covers, from the top of the page.
    pub rows: Range<f32>,
    pub x: f32,
    pub width: f32,
    pub key: ImageKey,
    /// Whether it still loads: it is a stand-in or room for what will be.
    pub loading: bool,
}

/// A picture drawn on the page, with the rows it covers from the top of the
/// page, an id of its pixels, and its name, which tells the pixels without
/// them: for a picture of the document's images, a hash of its key, the
/// print of the image it is drawn from and the size it is drawn at; for
/// another, such as a picture in a line of text or an alert's icon, its id.
#[derive(Debug, Clone, PartialEq)]
pub struct PictureAt {
    pub rows: Range<f32>,
    pub id: u64,
    pub name: u64,
}

impl PictureAt {
    /// A picture over `rows` whose name is its id `id`.
    pub(super) fn of(rows: Range<f32>, id: u64) -> Self {
        PictureAt { rows, id, name: id }
    }
}

impl Flow<'_> {
    /// Notes the pictures that stand in the lines of `paragraph`, which
    /// covers `rows`.
    pub(super) fn text_pictures(&mut self, paragraph: &Paragraph, rows: &Range<f32>) {
        let pictures = paragraph.pictures.iter();
        (self.ids).extend(pictures.map(|picture| PictureAt::of(rows.clone(), picture.id)));
    }

    /// Lays the picture `picture` out at `x` in `width`, at the left or
    /// `centred`: whether it is one. `false` for what is no picture, or a
    /// diagram that failed.
    pub(super) fn place(
        &mut self,
        picture: Picture,
        link: Option<&str>,
        x: f32,
        width: f32,
        centred: bool,
    ) -> bool {
        let mut reserved = 0.0;
        let (pixels, key, loading, height) = match picture {
            Picture::Ready {
                pixels,
                id,
                name,
                key,
                loading,
                ..
            } => {
                let height = pixels.height() as f32;
                (Some((pixels, (id, name))), key, loading, height)
            }
            Picture::Loading { width, height, key } => {
                reserved = width as f32;
                (None, key, true, height as f32)
            }
            Picture::None | Picture::Failed(_) => return false,
        };
        let picture_width = match &pixels {
            Some((pixels, _)) => pixels.width() as f32,
            None => reserved,
        };
        let left = match centred {
            true => x + ((width - picture_width) / 2.0).max(0.0),
            false => x,
        };
        let top = self.y;
        if let Some(&(_, (id, name))) = pixels.as_ref() {
            let rows = top..top + height;
            self.ids.push(PictureAt { rows, id, name });
        }
        if let (Some((pixels, _)), Some(url)) = (&pixels, link) {
            self.linked.push(LinkPlace {
                url: Rc::from(url),
                pieces: vec![Piece {
                    x: left,
                    y: top,
                    width: pixels.width() as f32,
                    height,
                }],
                band: None,
            });
        }
        if let Some((pixels, _)) = pixels {
            self.push(
                top..top + height,
                Shape::Picture {
                    x: left,
                    y: top,
                    pixels,
                },
            );
        }
        self.loading.push(Loading {
            rows: top..top + height,
            x: left,
            width: picture_width,
            key,
            loading,
        });
        self.y += height;
        true
    }

    /// Lays an image block out: the picture, or its alt text in the quote
    /// colour where it is not drawn.
    pub(super) fn image(&mut self, image: &Image, link: Option<&str>, x: f32, width: f32) {
        let picture = self.pictures.image(image, (width, f32::MAX));
        let first = self.items.len();
        if self.place(picture, link, x, width, self.centre) {
            // The picture stands in the place of the alt text.
            self.picture_is(first, 0..image.alt.iter().map(inline_len).sum());
            return;
        }
        // Where the picture is missing, its alt text is the link.
        let paragraph = match link {
            Some(url) => {
                let linked = [Inline::Link {
                    url: url.to_owned(),
                    title: None,
                    content: image.alt.clone(),
                }];
                self.paragraph(&linked, self.look.quote, width)
            }
            None => self.paragraph(&image.alt, self.look.quote, width),
        };
        self.y += self.text(paragraph, x);
    }
}

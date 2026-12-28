//! `ImageKey`, `ReadingKey` and `PlacedKey`: the key into `Images`, the key
//! of a part of a reading mode page, and the key of what a placement shows.

use std::fmt;

use crate::typeset::diagrams::request::INLINE_FORMULA;
use crate::typeset::images::heading::{HeadingWord, plain_words};
use crate::typeset::images::size::{PageRoom, page_fit};
use crate::typeset::model::PdfPage;

/// What a placement shows: an image from `Images`, or a part of a page
/// of reading mode.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PlacedKey {
    /// An image in `Images`, which a job loads or draws.
    Image(ImageKey),
    /// A part or a band of a page of reading mode, painted when shown.
    Reading(ReadingKey),
}

impl PlacedKey {
    /// The image key, if the placement shows an image.
    pub fn image(&self) -> Option<&ImageKey> {
        match self {
            PlacedKey::Image(key) => Some(key),
            PlacedKey::Reading(_) => None,
        }
    }

    /// The reading key, if the placement shows a part or a band of a page.
    pub fn reading(&self) -> Option<&ReadingKey> {
        match self {
            PlacedKey::Image(_) => None,
            PlacedKey::Reading(key) => Some(key),
        }
    }

    /// Whether the placement shows a part of a page of text, not a band.
    pub fn is_page(&self) -> bool {
        matches!(self, PlacedKey::Reading(ReadingKey::Page { .. }))
    }

    /// The key with nothing drawn over a part of a page; see
    /// [`ReadingKey::without_overlay`]. An image is as it is.
    pub fn without_overlay(&self) -> PlacedKey {
        match self {
            PlacedKey::Image(key) => PlacedKey::Image(key.clone()),
            PlacedKey::Reading(key) => PlacedKey::Reading(key.without_overlay()),
        }
    }
}

impl From<ImageKey> for PlacedKey {
    fn from(key: ImageKey) -> Self {
        PlacedKey::Image(key)
    }
}

impl From<ReadingKey> for PlacedKey {
    fn from(key: ReadingKey) -> Self {
        PlacedKey::Reading(key)
    }
}

impl fmt::Display for PlacedKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PlacedKey::Image(key) => key.fmt(f),
            PlacedKey::Reading(key) => key.fmt(f),
        }
    }
}

/// A part or a band of a page of reading mode, drawn when it is shown. It
/// never enters `Images`. Each key names the document it belongs to, as an
/// `ImageKey` does.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ReadingKey {
    /// A part of a page of reading mode's text, drawn when it is shown:
    /// the page, by a hash of what it shows and how, the part's number
    /// from its top, and a hash of what the part shows and how, which the
    /// same part of the page laid out again keeps while its pixels stay.
    Page {
        document: usize,
        page: u64,
        slice: u32,
        part: u64,
        /// A hash of what is drawn over the part, such as a search's
        /// marks; 0 for nothing.
        overlay: u64,
    },
    /// A band of a page of reading mode, a code block or table that
    /// scrolls sideways, drawn when it is shown: the page, the band's
    /// number on it, the part of its rows, at most 30, which the key
    /// stands for, with a hash of what that part shows as a part of a page
    /// has, how many pixels it is scrolled, and whether it is the one
    /// selected.
    Band {
        document: usize,
        page: u64,
        band: u32,
        slice: u32,
        part: u64,
        offset: u32,
        selected: bool,
        /// As for a part of a page.
        overlay: u64,
    },
}

impl ReadingKey {
    /// The key of the same part of a page with nothing drawn over it, which
    /// is what the lines of a layout have: a search's marks and the like
    /// change the key of the painted lines, not the part. A band is as it
    /// is.
    pub fn without_overlay(&self) -> ReadingKey {
        match self {
            ReadingKey::Page {
                document,
                page,
                slice,
                part,
                ..
            } => ReadingKey::Page {
                document: *document,
                page: *page,
                slice: *slice,
                part: *part,
                overlay: 0,
            },
            band @ ReadingKey::Band { .. } => band.clone(),
        }
    }

    /// The same part or band on any page: what is kept for it in the
    /// terminal follows it to a page laid out again with a new id, as its
    /// `part` hash names its pixels.
    pub fn without_page(&self) -> ReadingKey {
        let mut key = self.clone();
        match &mut key {
            ReadingKey::Page { page, .. } | ReadingKey::Band { page, .. } => *page = 0,
        }
        key
    }

    /// The hash of the page the part or band is cut from.
    pub fn page(&self) -> u64 {
        match self {
            ReadingKey::Page { page, .. } | ReadingKey::Band { page, .. } => *page,
        }
    }

    /// The same part or band in the document numbered `document`.
    #[cfg(test)]
    pub fn in_document(self, document: usize) -> Self {
        match self {
            ReadingKey::Page {
                page,
                slice,
                part,
                overlay,
                ..
            } => ReadingKey::Page {
                document,
                page,
                slice,
                part,
                overlay,
            },
            ReadingKey::Band {
                page,
                band,
                slice,
                part,
                offset,
                selected,
                overlay,
                ..
            } => ReadingKey::Band {
                document,
                page,
                band,
                slice,
                part,
                offset,
                selected,
                overlay,
            },
        }
    }
}

impl fmt::Display for ReadingKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadingKey::Page { slice, .. } => write!(f, "part {slice} of a page of text"),
            ReadingKey::Band { band, .. } => write!(f, "band {band} of a page of text"),
        }
    }
}

/// What an image is made from, the key into `Images`. Each key also
/// names the document it belongs to, by its number in the session: the
/// first view's documents are 0, 1, and so on, and each view opened after
/// it numbers its documents after those before. The same URL in two
/// documents can name two files, each relative to its own document's
/// directory. Every key carries the session number of its document,
/// those of headings and formulas too, so views do not share images.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ImageKey {
    /// An image file or `data:` URL, as the document gives it.
    Url { document: usize, url: String },
    /// A code block drawn as an image, such as a diagram: its language, in
    /// lower case as code blocks match it in any case, its source, and a
    /// fingerprint of how it is drawn, as `diagram_look` has it; 0 for
    /// the default options.
    Rendered {
        document: usize,
        language: String,
        source: String,
        look: u64,
    },
    /// A heading drawn as an image: its level, its words with the inline
    /// code they are in, and the size in pixels of the cells it is drawn
    /// for, as its words start on whole cells, and a fingerprint of the
    /// look of its level, as `level_look` has it; 0 for none.
    Heading {
        document: usize,
        level: u8,
        words: Vec<HeadingWord>,
        cell: (u16, u16),
        look: u64,
    },
    /// Work whose result is no picture, such as a PDF's open: the number of
    /// the document it is for, and its name. No picture has this key; the
    /// loads use it to tell and to stop the work as they do an image's.
    Answer { document: usize, name: String },
    /// A page of a PDF, drawn by its document's worker: the page, the first
    /// being 1, and the width in pixels it is drawn at, the width of its box,
    /// which follows the window to the column ([`ImageKey::page`]).
    Page {
        document: usize,
        number: usize,
        width: u32,
    },
    /// A later place of an animation that the document shows more than once,
    /// so that each place plays on its own: the picture `of`, at its place
    /// `nth` after the first. It names the animation and what the terminal
    /// is told of it; the pixels are [`ImageKey::original`]'s, which
    /// [`Images`](crate::typeset::images::Images) holds.
    Copy { of: Box<ImageKey>, nth: u16 },
}

impl ImageKey {
    /// The picture at its place `nth` among those that show it, counting
    /// from 0: the picture itself at its first.
    pub fn copy(&self, nth: u16) -> Self {
        match nth {
            0 => self.original().clone(),
            nth => ImageKey::Copy {
                of: Box::new(self.original().clone()),
                nth,
            },
        }
    }

    /// The key that the picture's pixels are held under.
    pub fn original(&self) -> &Self {
        match self {
            ImageKey::Copy { of, .. } => of,
            key => key,
        }
    }

    /// The key of `page` of a PDF in the first document, drawn for `room`:
    /// at the width [`page_fit`] says, or 0 when the room fits no page.
    pub fn page(page: &PdfPage, room: PageRoom) -> Self {
        let width = page_fit(page.points(), room).map_or(0, |fit| fit.size.width);
        ImageKey::Page {
            document: 0,
            number: page.number,
            width,
        }
    }

    /// The key of the code block `source` in `language`, drawn as an
    /// image, in the first document: the same for a language in any case.
    pub fn rendered(language: &str, source: &str) -> Self {
        ImageKey::Rendered {
            document: 0,
            language: language.to_ascii_lowercase(),
            source: source.to_owned(),
            look: 0,
        }
    }

    /// The key of the diagram `source` in `language` in the document
    /// numbered `document`, drawn as the fingerprint `look` says.
    pub fn diagram(language: &str, source: &str, look: u64, document: usize) -> Self {
        ImageKey::rendered(language, source)
            .with_look(look)
            .in_document(document)
    }

    /// The same image drawn as the fingerprint `look` says: of how a
    /// diagram is drawn, for a block, or of the look of its level, for a
    /// heading. Other keys are as they were.
    pub fn with_look(self, look: u64) -> Self {
        match self {
            ImageKey::Rendered {
                document,
                language,
                source,
                ..
            } => ImageKey::Rendered {
                document,
                language,
                source,
                look,
            },
            ImageKey::Heading {
                document,
                level,
                words,
                cell,
                ..
            } => ImageKey::Heading {
                document,
                level,
                words,
                cell,
                look,
            },
            other => other,
        }
    }

    /// The key of the heading of `level` with the text `text`, without
    /// inline code, drawn as an image for cells of `cell` pixels, in the
    /// first document.
    #[cfg_attr(
        kiri_dead_code,
        expect(dead_code, reason = "tests/it/render_headings.rs")
    )]
    pub fn heading(level: u8, text: &str, cell: (u16, u16)) -> Self {
        ImageKey::heading_of(level, plain_words(text), cell)
    }

    /// The key of the heading of `level` with `words`, drawn as an image
    /// for cells of `cell` pixels, in the first document.
    pub fn heading_of(level: u8, words: Vec<HeadingWord>, cell: (u16, u16)) -> Self {
        ImageKey::Heading {
            document: 0,
            level,
            words,
            cell,
            look: 0,
        }
    }

    /// The same image in the document numbered `document`.
    pub fn in_document(self, document: usize) -> Self {
        match self {
            ImageKey::Copy { of, nth } => ImageKey::Copy {
                of: Box::new(of.in_document(document)),
                nth,
            },
            ImageKey::Url { url, .. } => ImageKey::Url { document, url },
            ImageKey::Answer { name, .. } => ImageKey::Answer { document, name },
            ImageKey::Page { number, width, .. } => ImageKey::Page {
                document,
                number,
                width,
            },
            ImageKey::Rendered {
                language,
                source,
                look,
                ..
            } => ImageKey::Rendered {
                document,
                language,
                source,
                look,
            },
            ImageKey::Heading {
                level,
                words,
                cell,
                look,
                ..
            } => ImageKey::Heading {
                document,
                level,
                words,
                cell,
                look,
            },
        }
    }

    /// The number of the document the image belongs to.
    pub fn document(&self) -> usize {
        match *self {
            ImageKey::Copy { ref of, .. } => of.document(),
            ImageKey::Url { document, .. }
            | ImageKey::Rendered { document, .. }
            | ImageKey::Heading { document, .. }
            | ImageKey::Answer { document, .. }
            | ImageKey::Page { document, .. } => document,
        }
    }
}

impl From<&str> for ImageKey {
    /// The key of the image at `url` in the first document.
    fn from(url: &str) -> Self {
        ImageKey::from(url.to_owned())
    }
}

impl From<String> for ImageKey {
    /// The key of the image at `url` in the first document.
    fn from(url: String) -> Self {
        ImageKey::Url { document: 0, url }
    }
}

impl fmt::Display for ImageKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImageKey::Url { url, .. } => f.write_str(url),
            ImageKey::Rendered { language, .. } if language == INLINE_FORMULA => {
                f.write_str("inline formula")
            }
            ImageKey::Rendered { language, .. } => write!(f, "{language} block"),
            ImageKey::Heading { words, .. } => {
                let text: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
                write!(f, "heading {:?}", text.join(" "))
            }
            ImageKey::Answer { name, .. } => f.write_str(name),
            ImageKey::Page { number, .. } => write!(f, "page {number}"),
            ImageKey::Copy { of, .. } => of.fmt(f),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_say_what_they_are() {
        assert_eq!(
            ImageKey::rendered("Mermaid", "a").to_string(),
            "mermaid block"
        );
        let formula = ImageKey::rendered(INLINE_FORMULA, "x\n");
        assert_eq!(formula.to_string(), "inline formula");
    }

    #[test]
    fn every_kind_says_what_it_is() {
        assert_eq!(ImageKey::from("fern.png").to_string(), "fern.png");
        assert_eq!(
            ImageKey::heading(2, "A b", (10, 20)).to_string(),
            "heading \"A b\""
        );
        let part = ReadingKey::Page {
            document: 0,
            page: 7,
            slice: 2,
            part: 0,
            overlay: 0,
        };
        assert_eq!(part.to_string(), "part 2 of a page of text");
        let band = ReadingKey::Band {
            document: 0,
            page: 7,
            band: 1,
            slice: 0,
            part: 0,
            offset: 0,
            selected: false,
            overlay: 0,
        };
        assert_eq!(band.to_string(), "band 1 of a page of text");
    }

    #[test]
    fn work_that_is_no_image_has_a_key_that_names_it_and_its_document() {
        let key = ImageKey::Answer {
            document: 2,
            name: "open".to_owned(),
        };
        assert_eq!(key.to_string(), "open");
        assert_eq!(key.document(), 2);
        assert_eq!(key.in_document(5).document(), 5);
    }

    #[test]
    fn in_document_moves_each_kind_to_the_given_document() {
        let url = ImageKey::from("fern.png").in_document(3);
        assert_eq!(
            url,
            ImageKey::Url {
                document: 3,
                url: "fern.png".to_owned(),
            }
        );
        assert_eq!(url.document(), 3);
        let diagram = ImageKey::diagram("mermaid", "a", 9, 0).in_document(3);
        assert_eq!(diagram.document(), 3);
        assert_eq!(diagram, ImageKey::diagram("mermaid", "a", 9, 3));
        let heading = ImageKey::heading(1, "x", (10, 20)).in_document(3);
        assert_eq!(
            heading,
            ImageKey::Heading {
                document: 3,
                level: 1,
                words: plain_words("x"),
                cell: (10, 20),
                look: 0,
            }
        );
        let part = ReadingKey::Page {
            document: 1,
            page: 7,
            slice: 2,
            part: 0,
            overlay: 5,
        };
        assert_eq!(
            part.in_document(9),
            ReadingKey::Page {
                document: 9,
                page: 7,
                slice: 2,
                part: 0,
                overlay: 5,
            }
        );
        let band = ReadingKey::Band {
            document: 1,
            page: 7,
            band: 3,
            slice: 4,
            part: 0,
            offset: 6,
            selected: true,
            overlay: 5,
        };
        assert_eq!(
            band.in_document(9),
            ReadingKey::Band {
                document: 9,
                page: 7,
                band: 3,
                slice: 4,
                part: 0,
                offset: 6,
                selected: true,
                overlay: 5,
            }
        );
    }

    #[test]
    fn a_placed_key_says_whether_it_is_an_image_or_a_reading_key() {
        let url = PlacedKey::from(ImageKey::from("fern.png"));
        let part_key = ReadingKey::Page {
            document: 0,
            page: 7,
            slice: 2,
            part: 0,
            overlay: 0,
        };
        let band_key = ReadingKey::Band {
            document: 0,
            page: 7,
            band: 1,
            slice: 0,
            part: 0,
            offset: 0,
            selected: false,
            overlay: 0,
        };
        let part = PlacedKey::from(part_key.clone());
        let band = PlacedKey::from(band_key.clone());
        assert_eq!(url.image(), Some(&ImageKey::from("fern.png")));
        assert_eq!(url.reading(), None);
        assert_eq!(part.image(), None);
        assert_eq!(part.reading(), Some(&part_key));
        assert_eq!(band.image(), None);
        assert_eq!(band.reading(), Some(&band_key));
    }

    #[test]
    fn only_a_part_of_a_page_is_a_page() {
        let part = PlacedKey::from(ReadingKey::Page {
            document: 0,
            page: 7,
            slice: 2,
            part: 0,
            overlay: 0,
        });
        let band = PlacedKey::from(ReadingKey::Band {
            document: 0,
            page: 7,
            band: 1,
            slice: 0,
            part: 0,
            offset: 0,
            selected: false,
            overlay: 0,
        });
        assert!(part.is_page());
        assert!(!band.is_page());
        assert!(!PlacedKey::from(ImageKey::from("fern.png")).is_page());
    }

    #[test]
    fn a_reading_key_gives_the_page_of_a_part_and_of_a_band() {
        let part = ReadingKey::Page {
            document: 0,
            page: 7,
            slice: 2,
            part: 0,
            overlay: 0,
        };
        let band = ReadingKey::Band {
            document: 0,
            page: 9,
            band: 1,
            slice: 0,
            part: 0,
            offset: 0,
            selected: false,
            overlay: 0,
        };
        assert_eq!(part.page(), 7);
        assert_eq!(band.page(), 9);
    }

    #[test]
    fn without_page_leaves_out_the_page_and_keeps_the_rest() {
        let part = ReadingKey::Page {
            document: 1,
            page: 7,
            slice: 2,
            part: 9,
            overlay: 3,
        };
        let on_any = ReadingKey::Page {
            document: 1,
            page: 0,
            slice: 2,
            part: 9,
            overlay: 3,
        };
        assert_eq!(part.without_page(), on_any);
        let band = |page| ReadingKey::Band {
            document: 1,
            page,
            band: 4,
            slice: 2,
            part: 9,
            offset: 5,
            selected: true,
            overlay: 3,
        };
        assert_eq!(band(7).without_page(), band(0));
    }

    #[test]
    fn without_overlay_clears_a_part_and_keeps_a_band_as_it_is() {
        let part = ReadingKey::Page {
            document: 1,
            page: 7,
            slice: 2,
            part: 0,
            overlay: 99,
        };
        assert_eq!(
            part.without_overlay(),
            ReadingKey::Page {
                document: 1,
                page: 7,
                slice: 2,
                part: 0,
                overlay: 0,
            }
        );
        let band = ReadingKey::Band {
            document: 1,
            page: 7,
            band: 1,
            slice: 0,
            part: 0,
            offset: 4,
            selected: true,
            overlay: 99,
        };
        assert_eq!(band.without_overlay(), band);
        let url = ImageKey::from("fern.png");
        let url = PlacedKey::from(url);
        assert_eq!(url.without_overlay(), url);
    }

    #[test]
    fn with_look_changes_a_diagram_and_leaves_a_url_as_it_was() {
        let url = ImageKey::from("fern.png");
        assert_eq!(url.clone().with_look(5), url);
        assert_ne!(
            ImageKey::heading(1, "x", (10, 20)).with_look(5),
            ImageKey::heading(1, "x", (10, 20))
        );
        assert_eq!(
            ImageKey::diagram("mermaid", "a", 0, 0).with_look(5),
            ImageKey::diagram("mermaid", "a", 5, 0)
        );
    }
}

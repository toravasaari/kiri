//! The pure parts of loading images, with the store of what was loaded. They
//! are decoding a format, drawing a heading or a diagram from data, the size of
//! an image, and the plan of which images a document wants.
//!
//! The functions that read files and run the renderers are in `src/load/`,
//! the platform's part; the loads that run on threads are in
//! `src/load/loads.rs`.
//!
//! The modules are `animation`, `bookmarks`, `build`, `decode`, `drawn`, `error`,
//! `heading`, `key`, `marks`, `options`, `page_links`, `page_text`, `pdf` (with the
//! feature `pdf`), `plan`, `size`, `store`, `svg`, `url` and `warnings`. It
//! exports the types of images: `ImageKey`, `ImageError`, `Images`, `Placeholder`,
//! `LoadOptions`, `Part` and `Svg`.

pub mod animation;
pub mod bookmarks;
pub mod build;
pub(crate) mod decode;
pub(crate) mod drawn;
pub(crate) mod error;
pub(crate) mod heading;
pub(crate) mod key;
pub mod marks;
pub(crate) mod options;
pub mod page_links;
pub mod page_text;
#[cfg(feature = "pdf")]
pub(crate) mod pdf;
pub(crate) mod plan;
pub mod size;
pub(crate) mod store;
pub(crate) mod svg;
pub(crate) mod url;
pub(crate) mod warnings;

pub use decode::{
    DEFAULT_MAX_FILE_SIZE, Format, MB, Measured, Source, decode, read_image_as, read_size_as,
};
pub use error::ImageError;
#[cfg(test)]
pub use heading::plain_words;
pub use heading::{CodeLook, HeadingLook, HeadingWord, LevelLook, draw_heading, heading_words};
pub(crate) use heading::{has_marks, push_word};
pub use key::{ImageKey, PlacedKey, ReadingKey};
pub use options::{LoadOptions, Looks, Part, diagram_look, diagram_look_for, formula_colors};
pub(crate) use plan::{Wanted, plan};
pub use store::{Images, Placeholder};

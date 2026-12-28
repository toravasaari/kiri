//! Reading mode: the document's text laid out in a proportional font and
//! drawn as pixels, as a browser shows it. Nothing here knows about
//! terminals; `typeset::reading::engine` shows the pixels.

pub mod animated;
mod colr;
mod copies;
pub mod engine;
pub mod fonts;
mod gallery;
pub mod glyph_cache;
mod hashes;
mod inlines;
pub mod layers;
mod look;
pub mod marking;
mod octicons;
pub mod page;
pub mod paint;
mod parts_draw;
pub(crate) mod pen;
pub mod pixels;
pub(crate) mod places;
#[cfg(test)]
pub(super) mod testing;
pub mod text;

pub use fonts::Fonts;
pub use look::{DEFAULT_ZOOM, ZOOM_RANGE, font_size, zoom_step};
pub(crate) use look::{mark_colors, page_look};

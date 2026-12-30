//! Image code for kiri that debug builds optimise.
//!
//! Generic code is compiled in the crate that uses it, so the generic parts
//! of the image decoders, of fast_image_resize and of `image::imageops`
//! would otherwise be compiled in kiri, without optimisation. This crate
//! uses them through functions that are not generic, and kiri calls those.

mod decode;
mod place;
mod premultiplied;
mod scale;

pub use decode::{DecodeError, decode_rgba8, decode_rgba8_as, dimensions, dimensions_as};
pub use place::{crop, overlay, replace};
pub use premultiplied::demultiply_in_place;
pub use scale::scale_rgba8;

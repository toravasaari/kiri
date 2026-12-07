//! Block characters as an image: a picture cut into cells, each drawn with a
//! character of a set and two colours, pure and with no terminal in it.
//!
//! The picture comes already resampled to 8 by 16 pixels a cell. The
//! encoders are `encode`'s three presets: true colour, 256 colours mapped
//! from it, and 16 colours of a palette the caller gives. The block adapter
//! that puts the cells on a terminal is a separate step.

pub mod colour;
pub mod symbols;

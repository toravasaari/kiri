//! The text notation of a style in tests: its colours and marks as text, so
//! that a snapshot shows what a line is drawn in.

use crate::typeset::color::Color;
use crate::typeset::style::Style;

/// A colour as `#rrggbb`, or the palette's number.
pub(crate) fn colour(color: Option<Color>) -> String {
    match color {
        None => "-".to_owned(),
        Some(Color::Rgb(r, g, b)) => format!("#{r:02x}{g:02x}{b:02x}"),
        Some(Color::Palette(n)) => format!("p{n}"),
    }
}

/// What a style does to its cells: the colours, `-` for the terminal's own,
/// and the letters of bold (b), dim (d), italic (i) and reverse (r).
pub(crate) fn describe(style: &Style) -> String {
    let marks: String = [
        (style.bold, 'b'),
        (style.dim, 'd'),
        (style.italic, 'i'),
        (style.reverse, 'r'),
    ]
    .iter()
    .filter(|(on, _)| *on)
    .map(|(_, mark)| *mark)
    .collect();
    format!("{} on {} {marks}", colour(style.fg), colour(style.bg))
}

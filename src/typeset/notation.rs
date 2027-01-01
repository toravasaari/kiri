//! The text notation of a style in tests: its colours and marks as text, so
//! that a snapshot shows what a line is drawn in. Also the dark page those
//! snapshots are drawn on.

use crate::typeset::caps::Capabilities;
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

/// The pieces of text with their styles as text: each run of one style as
/// `‹fg on bg marks›text`, with the marks of [`describe`].
pub(crate) fn runs<'a>(pieces: impl IntoIterator<Item = (&'a Style, &'a str)>) -> String {
    let mut out = String::new();
    let mut last: Option<String> = None;
    for (style, text) in pieces {
        let now = describe(style);
        if last.as_ref() != Some(&now) {
            out.push_str(&format!("‹{now}›"));
            last = Some(now);
        }
        out.push_str(text);
    }
    out
}

/// A kitty terminal `width` cells wide on a dark page, with the palette's
/// yellow and grey set: the page of the coloured snapshots of the contents
/// bar and of the status line.
pub(crate) fn dark_kitty(width: u16) -> Capabilities {
    let mut caps = Capabilities::kitty(width);
    caps.background = Some(Color::Rgb(0x1e, 0x1e, 0x2e));
    caps.foreground = Some(Color::Rgb(0xcd, 0xd6, 0xf4));
    caps.palette[3] = Some(Color::Rgb(0xf9, 0xe2, 0xaf));
    caps.palette[8] = Some(Color::Rgb(0x58, 0x5b, 0x70));
    caps
}

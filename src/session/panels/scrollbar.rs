//! One scroll bar's arithmetic and the sorting of its half rows, which the
//! help's bar and the contents bar both use, each with its own glyphs and
//! colours.
//!
//! A bar is counted in half rows: a cell has an upper and a lower half. The
//! thumb is `(start, size)` half rows; `inset` half rows are left free
//! at each end of the bar (none for the help's bar, one for the contents
//! bar from three rows on), so the thumb has `2 * shown - 2 * inset` half
//! rows to move in. [`thumb`] says where it is for a top line, [`top_at`] is
//! the other way round for a drag, [`press`] says what a press on a row of
//! the bar does ([`press_at`] counts the row from the bar's first), and
//! [`start_of`] puts a held thumb where the pointer is ([`dragged_top`] says
//! the line for it).
//! [`half`] sorts one half row into track, thumb or outside, which is the
//! sorting both bars draw from; [`bar_cell`] is the help's plain cell, and
//! [`style`] the colours of its track and its thumb.

use crate::typeset::caps::Capabilities;
use crate::typeset::color::{Color, Rgb};
use crate::typeset::style::Style;
use crate::typeset::theme::Theme;

/// How much of the way from the page's colour to the text's the bar's
/// track and the bar are.
pub(crate) const TRACK: f32 = 0.14;
pub(crate) const THUMB: f32 = 0.45;

/// The style of the bar's cells under `theme`: the track as the
/// background, a little lighter than the page where the page is dark, and
/// darker where it is light, and the bar as the foreground, further the
/// same way. Where neither the theme nor the terminal gave the page's colours,
/// the palette's greys.
pub(crate) fn style(theme: &Theme, caps: &Capabilities) -> Style {
    let page = Rgb::new(theme, caps).and_then(|rgb| rgb.page());
    let mixed =
        page.and_then(|(text, page)| Some((page.mix(text, TRACK)?, page.mix(text, THUMB)?)));
    let (track, thumb) = mixed.unwrap_or((Color::Palette(237), Color::Palette(250)));
    Style {
        fg: Some(thumb),
        bg: Some(track),
        ..Style::default()
    }
}

/// The thumb of `shown` lines out of `total`, with the top at line `at`, in
/// half rows: where it starts, counted from the bar's first half row, and
/// how long it is, at least two halves. `inset` half rows are free at each
/// end, and the thumb starts after the first.
pub(crate) fn thumb(total: usize, shown: usize, at: usize, inset: usize) -> (usize, usize) {
    let halves = (2 * shown).saturating_sub(2 * inset);
    let lines = total.saturating_sub(shown).max(1);
    let size = ((halves * shown * 2 + total) / (2 * total.max(1))).clamp(2, halves.max(2));
    let room = halves.saturating_sub(size);
    (
        (((room * at.min(lines)) * 2 + lines) / (2 * lines)) + inset,
        size,
    )
}

/// The line at the top of `shown` lines out of `total` when the thumb's
/// first half row is at `half`: the other way round from [`thumb`].
pub(crate) fn top_at(total: usize, shown: usize, half: usize, inset: usize) -> usize {
    let (_, size) = thumb(total, shown, 0, inset);
    let room = (2 * shown)
        .saturating_sub(2 * inset)
        .saturating_sub(size)
        .max(1);
    let lines = total.saturating_sub(shown);
    let at = (half.saturating_sub(inset).min(room) * lines + room / 2) / room;
    at.min(lines)
}

/// What a press on the bar's column asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Grabbed {
    /// A page up or down, towards the press, on the track.
    Page { down: bool },
    /// The thumb taken hold of, this many half rows from its top: negative
    /// where the thumb starts in the lower half of the pressed cell.
    Grip(isize),
}

/// What a press on `row` of the bar, counted from 0, does when the thumb is
/// `(start, size)` half rows: a page towards the press on the track, and a
/// grip on the thumb.
pub(crate) fn press((start, size): (usize, usize), row: usize) -> Grabbed {
    let (upper, lower) = (2 * row, 2 * row + 1);
    if lower < start {
        Grabbed::Page { down: false }
    } else if upper >= start + size {
        Grabbed::Page { down: true }
    } else {
        Grabbed::Grip(upper as isize - start as isize)
    }
}

/// What a press on `row` does when the bar's `shown` rows start at
/// `first_row` (both counted alike): `None` outside the bar, else as
/// [`press`].
pub(crate) fn press_at(
    thumb: (usize, usize),
    row: usize,
    (first_row, shown): (usize, usize),
) -> Option<Grabbed> {
    let row = row.checked_sub(first_row).filter(|&row| row < shown)?;
    Some(press(thumb, row))
}

/// The line at the top of `shown` lines out of `total` when the thumb,
/// held `grip` half rows from its top, is dragged to `row` of a bar that
/// starts at `first_row`.
pub(crate) fn dragged_top(
    (total, shown, inset): (usize, usize, usize),
    (row, first_row): (usize, usize),
    grip: isize,
) -> usize {
    top_at(total, shown, start_of(row, first_row, grip), inset)
}

/// The thumb's first half row when it is held `grip` half rows from its top
/// and the pointer is on `row`, where the bar's first row is `first_row`
/// (both counted alike). A pointer above the bar counts as above the
/// first row, so the thumb reaches its start.
pub(crate) fn start_of(row: usize, first_row: usize, grip: isize) -> usize {
    let half = 2 * (row as isize - first_row as isize);
    usize::try_from(half - grip).unwrap_or(0)
}

/// What one half row of the bar is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Half {
    /// Free at an end of the bar, outside the track.
    Outside,
    Track,
    Thumb,
}

/// What the half row `at` is for a thumb at `(start, size)`: `Outside` when
/// it is `free`, else the thumb where it covers it, else the track.
pub(crate) fn half(at: usize, (start, size): (usize, usize), free: bool) -> Half {
    match (free, (start..start + size).contains(&at)) {
        (true, _) => Half::Outside,
        (false, true) => Half::Thumb,
        (false, false) => Half::Track,
    }
}

/// The help's cell of the bar in the row `row` of the frame's lines,
/// counted from 0: a full block, the upper or the lower half of one, or
/// none, for a thumb of `thumb` half rows.
pub(crate) fn bar_cell(row: usize, thumb: (usize, usize)) -> &'static str {
    let inside = |at: usize| half(at, thumb, false) == Half::Thumb;
    match (inside(2 * row), inside(2 * row + 1)) {
        (true, true) => "█",
        (true, false) => "▀",
        (false, true) => "▄",
        (false, false) => " ",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_is_lighter_than_the_track_which_is_a_little_off_the_page() {
        let theme = Theme {
            foreground: Some(Color::Rgb(200, 200, 200)),
            background: Some(Color::Rgb(0, 0, 0)),
            ..Theme::default()
        };
        let bar = style(&theme, &Capabilities::ansi(80));
        assert_eq!(bar.bg, Some(Color::Rgb(28, 28, 28)));
        assert_eq!(bar.fg, Some(Color::Rgb(90, 90, 90)));
        // On a light page the same moves the other way.
        let light = Theme {
            foreground: Some(Color::Rgb(0, 0, 0)),
            background: Some(Color::Rgb(255, 255, 255)),
            ..Theme::default()
        };
        let bar = style(&light, &Capabilities::ansi(80));
        assert_eq!(bar.bg, Some(Color::Rgb(219, 219, 219)));
        assert_eq!(bar.fg, Some(Color::Rgb(140, 140, 140)));
        // With no colours of its own, a theme has the palette's.
        let none = Theme {
            foreground: None,
            background: None,
            ..Theme::default()
        };
        assert_eq!(
            style(&none, &Capabilities::ansi(80)).bg,
            Some(Color::Palette(237))
        );
    }

    fn probed(fg: u8, bg: u8) -> Capabilities {
        Capabilities {
            foreground: Some(Color::Rgb(fg, fg, fg)),
            background: Some(Color::Rgb(bg, bg, bg)),
            ..Capabilities::ansi(80)
        }
    }

    #[test]
    fn the_built_in_theme_gets_a_bar_for_the_page_the_terminal_told() {
        let theme = Theme::default();
        let dark = style(&theme, &probed(200, 0));
        assert_eq!(dark.bg, Some(Color::Rgb(28, 28, 28)));
        assert_eq!(dark.fg, Some(Color::Rgb(90, 90, 90)));
        let light = style(&theme, &probed(0, 255));
        assert_eq!(light.bg, Some(Color::Rgb(219, 219, 219)));
        assert_eq!(light.fg, Some(Color::Rgb(140, 140, 140)));
        // The theme's own colours come before the terminal's.
        let own = Theme {
            foreground: Some(Color::Rgb(0, 0, 0)),
            background: Some(Color::Rgb(255, 255, 255)),
            ..Theme::default()
        };
        assert_eq!(style(&own, &probed(200, 0)).bg, light.bg);
    }
}

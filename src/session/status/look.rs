//! How the status line looks: the styles it is drawn with under a theme on a
//! terminal.

use crate::session::fade::{FADE_OUT, FLASH, Fade};
use crate::typeset::caps::Capabilities;
use crate::typeset::color::Color;
#[cfg(test)]
use crate::typeset::color::Rgb;
use crate::typeset::style::Style;
use crate::typeset::theme::{BarColor, Theme};

/// The styles of the status line, and the one the match number fades
/// into after a search went around an end of the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Styles {
    pub bar: Style,
    pub badge: Style,
    pub inverse: Style,
    /// What tells the link that is selected, in the colour of the frame
    /// round it: the theme's link colour.
    pub link: Style,
}

impl Styles {
    /// The status line for `theme` on a terminal with `caps`. Without
    /// colours from the theme, the bar is a little apart from the page with
    /// the badge in reverse video; when the page's colour is not known
    /// either, the bar is in reverse video and the badge in bold.
    pub fn new(theme: &Theme, caps: &Capabilities) -> Self {
        let (bar, badge) = bar_and_badge(theme, caps);
        // Bold, and in reverse video against the bar.
        let inverse = Style {
            bold: true,
            reverse: !bar.reverse,
            ..bar.clone()
        };
        // In reverse video, a colour of the text would colour the bar.
        let coloured = caps.color && !bar.reverse;
        let link = match (coloured, theme.link.or(Some(Color::Palette(4)))) {
            (true, Some(color)) => Style {
                fg: Some(color),
                ..bar.clone()
            },
            _ => bar.clone(),
        };
        Self {
            bar,
            badge,
            inverse,
            link,
        }
    }

    /// The match number's style `fade` into a search going around an
    /// end: the reverse of the bar's colours fading back into them. Where
    /// they cannot fade, the reverse for [`FLASH`] and then the bar's.
    pub fn number(&self, fade: Fade) -> Style {
        match fade.mix(&self.inverse, &self.bar) {
            Some(style) => style,
            None if fade.elapsed < FLASH => self.inverse.clone(),
            None => self.bar.clone(),
        }
    }

    /// The style of a message at `fade` through its fade out: the bar's
    /// colours, with the text going into the bar's background. `None`
    /// where they are not known as RGB, so the message stays as it is.
    pub fn fading(&self, fade: Fade) -> Option<Style> {
        let (_, background) = fade.rgb?.colors(&self.bar)?;
        let gone = Style {
            fg: Some(background),
            bg: Some(background),
            reverse: false,
            ..self.bar.clone()
        };
        fade.mix_over(FADE_OUT, &self.bar, &gone)
    }
}

/// The styles of the bar and the badge for `theme` on a terminal with
/// `caps`, as [`Styles::new`] tells.
fn bar_and_badge(theme: &Theme, caps: &Capabilities) -> (Style, Style) {
    let status = &theme.status_line;
    let Some(background) = theme.status_background(caps) else {
        return (
            Style {
                reverse: true,
                ..Style::default()
            },
            Style {
                bold: true,
                ..Style::default()
            },
        );
    };
    let color = |color, auto| match color {
        BarColor::Color(color) => color,
        BarColor::Auto => auto,
    };
    let badge = match (status.badge_foreground, status.badge_background) {
        (BarColor::Auto, BarColor::Auto) => Style {
            reverse: true,
            fg: theme.foreground,
            bg: theme.background,
            ..Style::default()
        },
        (foreground, background) => Style {
            fg: color(foreground, None),
            bg: color(background, None),
            ..Style::default()
        },
    };
    (
        Style {
            fg: color(status.foreground, theme.foreground),
            bg: background,
            ..Style::default()
        },
        Style {
            bold: true,
            ..badge
        },
    )
}

/// The greys of the new status line, from the page's colour towards the
/// text's, so that a light page gets the light version.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Shares {
    pub hints_row: Color,
    pub status_row: Color,
    pub number_box: Color,
    pub faint: Color,
    pub key: Color,
    pub name_box: Color,
    pub normal: Color,
    pub strong: Color,
}

#[cfg(test)]
impl Shares {
    /// The greys for `theme` on a terminal with `caps`; `None` where the
    /// page's or the text's colour is not known, or without colours. The
    /// new line is then to take the styles of [`bar_and_badge`].
    pub fn new(theme: &Theme, caps: &Capabilities) -> Option<Self> {
        let (text, page) = Rgb::new(theme, caps)?.page()?;
        let grey = |share| page.mix(text, share);
        Some(Self {
            hints_row: grey(0.00)?,
            status_row: grey(0.04)?,
            number_box: grey(0.15)?,
            faint: grey(0.22)?,
            key: grey(0.28)?,
            name_box: grey(0.36)?,
            normal: grey(0.46)?,
            strong: grey(0.97)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_greys_go_from_the_page_towards_the_text_where_both_are_known() {
        let grey = |level| Color::Rgb(level, level, level);
        let page = |text, page| Theme {
            foreground: Some(grey(text)),
            background: Some(grey(page)),
            ..Theme::default()
        };
        let caps = Capabilities::ansi(80);
        let dark = Shares::new(&page(200, 0), &caps);
        assert_eq!(
            dark,
            Some(Shares {
                hints_row: grey(0),
                status_row: grey(8),
                number_box: grey(30),
                faint: grey(44),
                key: grey(56),
                name_box: grey(72),
                normal: grey(92),
                strong: grey(194),
            })
        );
        // On a light page the same moves the other way.
        let light = Shares::new(&page(0, 200), &caps);
        assert_eq!(
            light,
            Some(Shares {
                hints_row: grey(200),
                status_row: grey(192),
                number_box: grey(170),
                faint: grey(156),
                key: grey(144),
                name_box: grey(128),
                normal: grey(108),
                strong: grey(6),
            })
        );
        // With no colours of its own or from the terminal, and with no
        // colours at all, there are none.
        let none = Theme {
            foreground: None,
            background: None,
            ..Theme::default()
        };
        assert_eq!(Shares::new(&none, &caps), None);
        let plain = Capabilities {
            color: false,
            ..caps
        };
        assert_eq!(Shares::new(&page(200, 0), &plain), None);
    }
}

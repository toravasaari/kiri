//! The status line at the bottom of the pager. It shows a badge that tells the
//! pager is on, the document's name, how far down it the view is, and the keys
//! for help and quitting.

use crate::typeset::controls::{Special, shown};
use crate::typeset::hidden::disarmed;
use std::time::Duration;

use unicode_width::UnicodeWidthStr;

use crate::session::fade::{FADE_OUT, FLASH, Fade};
use crate::session::settings::Follow;
use crate::session::view::Position;
use crate::typeset::caps::Capabilities;
use crate::typeset::color::Color;
use crate::typeset::images::marks::State;
use crate::typeset::style::{self, Span, Style};
use crate::typeset::theme::{BarColor, Theme};
use crate::typeset::wrap;

use line::laid_named;
#[cfg(test)]
use line::{laid, times};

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

/// What the status line tells besides the document's name and position.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tags {
    /// How the pager follows the document.
    pub follow: Follow,
    /// Whether the document is shown in reading mode.
    pub reading: bool,
    /// The warnings about the document shown, when there are any.
    pub warnings: Option<Warned>,
    /// The animation that plays or played last, once one has started.
    pub pill: Option<Pill>,
    /// The animation, link or block of code that is selected, also while the
    /// animation is the one in the pill.
    pub selected: Option<Selected>,
    /// The names of the views below the one the line is of, from the first,
    /// when the deck holds more than one: the line tells them as a path
    /// that ends in the name of the view.
    pub trail: Vec<String>,
}

/// The animation that is selected: its name, and the style that tells it,
/// in the colour of the frame round the picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selected {
    pub name: String,
    pub style: Style,
    /// Whether it is a link, whose address is cut in the middle when it
    /// does not fit, and not an animation or a block of code, whose name or
    /// line is cut at the end.
    pub url: bool,
}

impl From<Follow> for Tags {
    fn from(follow: Follow) -> Self {
        Self {
            follow,
            ..Self::default()
        }
    }
}

/// The animation that plays or played last, as the status line tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pill {
    /// Its alt text, or its file's name without the extension.
    pub name: String,
    pub state: State,
    /// How far into one round of it, and how long a round takes.
    pub elapsed: Duration,
    pub total: Duration,
}

/// The mark that tells the document has warnings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warned {
    /// How many there are.
    pub count: usize,
    /// A style that shows the number apart for a moment, after it
    /// changed.
    pub flash: Option<Style>,
}

/// What the status line tells about the last search, or in its place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found<'a> {
    /// The reader is at match `current`, counted from 1, of the `total`
    /// matches of `term`; `flash` is a style that shows `current` apart
    /// for a moment, after the search went around an end of the document.
    /// `current` is `None` while the reader is at none of them. There may be
    /// `more` than were found: pages of a PDF are not read yet.
    At {
        term: &'a str,
        current: Option<usize>,
        total: usize,
        more: bool,
        flash: Option<Style>,
    },
    /// The match that the reader waits for may be on pages of a PDF that are
    /// not read yet: `read` of the `pages` are.
    Searching { read: usize, pages: usize },
    /// `term` is nowhere in the document.
    Nowhere(&'a str),
    /// Not about a search: a message about the last key, such as that
    /// there is no next file, told where the search would be; `fading`
    /// is its style while it fades out.
    Told {
        message: &'a str,
        fading: Option<Style>,
    },
}

/// Whether the pill is the last piece of the status line, at its right
/// edge, with the position and the other words to the left of it
/// (`kiri file selected | tags pill`), or comes before them
/// (`kiri file selected | pill tags`).
pub const PILL_AT_EDGE: bool = true;

/// The status line for the document `name` at `position`: [`line`], with the
/// animation or link that is selected after the name, and the pill of the
/// animation that plays or played last at the right, as `tags` hold them.
/// On a line with a pill or a selected piece, pieces drop out as the window
/// narrows in this order: the file's name, the pill's times, half its bar, the
/// words and the position, the selected picture or link, and last the pill.
/// The key hints are not on a line with a pill: they come back when it goes.
/// The search stays, with the position it goes with: nothing that is added to
/// the line takes its room, and a selected link or animation stays longer than
/// the pill's times. The selected piece is told whole, also when it is the
/// animation in the pill, and cut with `…` only when the line has no room for
/// it whole; the room for the badge, the position and the search is kept
/// first. The pill stays as long as it would with no selected piece.
///
/// With a path of views, the order is another: the path takes at most half
/// the line's width, whole or with its start cut as the width allows, and the
/// line is laid out without the selected piece, so that the path is the same
/// whichever piece is selected. The piece goes after the path, into the room
/// that is left, after the key hints give up theirs, and is cut with `…`
/// to it, or left out when the room has no [`SELECTED_LEAST`] cells.
#[cfg(test)]
pub fn spans(
    name: &str,
    place: Option<(usize, usize)>,
    position: Position,
    tags: impl Into<Tags>,
    found: Option<Found>,
    width: usize,
    styles: &Styles,
) -> Vec<Span> {
    laid(
        name,
        place,
        position,
        tags,
        found,
        width,
        styles,
        PILL_AT_EDGE,
    )
}

/// `spans`, and where the names of the path of views are on the line.
pub(crate) fn spans_named(
    name: &str,
    place: Option<(usize, usize)>,
    position: Position,
    tags: impl Into<Tags>,
    found: Option<Found>,
    width: usize,
    styles: &Styles,
) -> (Vec<Span>, Vec<path::Named>) {
    laid_named(
        (name, place),
        position,
        tags,
        found,
        width,
        styles,
        PILL_AT_EDGE,
    )
}

/// The start of `text` in at most `max` cells, before `…` when its end is
/// left out.
pub(crate) fn head(text: &str, max: usize) -> String {
    if text.width() <= max {
        return text.to_owned();
    }
    let kept = wrap::cut(
        vec![Span::new(text, Style::default())],
        max.saturating_sub(1),
    );
    format!("{}…", style::text(&kept))
}

/// The spans that tell what was `found`: the term and the place among
/// its matches, or that it is nowhere.
fn search(found: Found, styles: &Styles) -> Vec<Span> {
    let span = |text: &str| Span::new(text, styles.bar.clone());
    match found {
        Found::At {
            term,
            current,
            total,
            more,
            flash,
        } => {
            let current = current.map_or("–".to_owned(), |current| current.to_string());
            let more = if more { "+" } else { "" };
            vec![
                span(&format!("/{} ", printable(term))),
                match flash {
                    Some(style) => Span::new(&current, style),
                    None => span(&current),
                },
                span(&format!("/{total}{more}")),
            ]
        }
        // No PDF is open yet.
        Found::Searching { pages: 0, .. } => vec![span("searching…")],
        Found::Searching { read, pages } => vec![span(&format!("searching… {read}/{pages}"))],
        Found::Nowhere(term) => vec![span(&format!("not found: {}", printable(term)))],
        Found::Told { message, fading } => vec![match fading {
            Some(style) => Span::new(message, style),
            None => span(message),
        }],
    }
}

/// The status line while a prompt is open with `term` typed so far after
/// `mark`, a slash for a search or a colon for a command: the badge, then
/// the prompt with a cursor after the term. A term too long for the
/// window loses its start.
pub fn prompt(mark: char, term: &str, width: usize, styles: &Styles) -> Vec<Span> {
    // The badge, and a space, the mark and the cursor.
    let fixed = BADGE.width() + 3;
    if fixed > width {
        return badge_only(width, styles);
    }
    let shown = wrap::tail(&printable(term), width - fixed);
    let mut spans = vec![
        Span::new(BADGE, styles.badge.clone()),
        Span::new(&format!(" {mark}{shown}{CURSOR}"), styles.bar.clone()),
    ];
    let used = wrap::width(&spans);
    spans.push(Span::new(&" ".repeat(width - used), styles.bar.clone()));
    spans
}

/// The badge that tells the pager is on.
const BADGE: &str = " kiri ";

/// The badge that tells the contents bar has the focus.
const CONTENTS_BADGE: &str = " contents ";

/// The keys of the bar the status line tells while it has the focus, with
/// what they do, in the order they are shown: the keys for `help`
/// and `quit` are not among them, as the bar takes no `q`.
const CONTENTS_KEYS: [(&str, &str); 5] = [
    ("Up Down", " move"),
    ("PgUp PgDn", " page"),
    ("Left Right", " close, open"),
    ("Enter", " jump"),
    ("0 Esc", " back"),
];

/// The order in which the keys of [`CONTENTS_KEYS`] give way to a narrow
/// line, as indexes of it, the one that stays longest first: the way back,
/// the jump, the move, the folds and last the pages.
const CONTENTS_KEPT: [usize; 5] = [4, 3, 0, 2, 1];

/// The status line while the contents bar has the focus, `width` cells
/// wide: a badge that says so, the keys of the bar as far as they fit, and
/// the position at the right when there is room for it. What was `found`,
/// a message about the last key or the search's count, is kept before the
/// position and takes the keys' room, so that a document key pressed with
/// the focus in the bar is still answered: a message is cut at its end
/// rather than left out, as on the document's line.
pub fn contents(
    position: Position,
    found: Option<Found>,
    width: usize,
    styles: &Styles,
) -> Vec<Span> {
    let bar = &styles.bar;
    let bold = Style {
        bold: true,
        ..bar.clone()
    };
    let percent = position.word();
    let badge = CONTENTS_BADGE.width();
    if badge > width {
        return badge_only(width, styles);
    }
    // The position, a space after it and a space before it.
    let fixed = badge + percent.width() + 2;
    let told;
    let found = match found {
        Some(Found::Told { message, fading }) => {
            told = head(message, width.saturating_sub(fixed + 3));
            Some(Found::Told {
                message: &told,
                fading,
            })
        }
        found => found,
    };
    let search = found.map(|found| search(found, styles)).unwrap_or_default();
    let search_width = match wrap::width(&search) {
        0 => 0,
        wide if fixed + wide + 3 <= width => wide + 3,
        _ => 0,
    };
    let search = if search_width == 0 {
        Vec::new()
    } else {
        search
    };
    // What the keys may take: with a message, the room it and the position
    // leave; without one the keys come before the position.
    let room = match search_width {
        0 => width,
        _ => width - fixed - search_width + badge,
    };
    let cost = |at: usize, first: bool| {
        let (key, what) = CONTENTS_KEYS[at];
        let gap = if first { 1 } else { 3 };
        gap + key.width() + what.width()
    };
    let mut shown = [false; CONTENTS_KEYS.len()];
    let mut used = badge;
    for at in CONTENTS_KEPT {
        let first = !shown.contains(&true);
        if used + cost(at, first) <= room {
            used += cost(at, first);
            shown[at] = true;
        }
    }
    let mut spans = vec![Span::new(CONTENTS_BADGE, styles.badge.clone())];
    let mut first = true;
    for (at, (key, what)) in CONTENTS_KEYS.into_iter().enumerate() {
        if !shown[at] {
            continue;
        }
        let gap = if first { " " } else { "   " };
        spans.push(Span::new(gap, bar.clone()));
        spans.push(Span::new(key, bold.clone()));
        spans.push(Span::new(what, bar.clone()));
        first = false;
    }
    // The message, then the position and a space after it, with a gap
    // before each.
    let right = percent.width() + 1;
    let with_percent = used + search_width + 1 + right <= width;
    let right = if with_percent { right } else { 0 };
    let search_width = if with_percent { search_width } else { 0 };
    spans.push(Span::new(
        &" ".repeat(width - used - search_width - right),
        bar.clone(),
    ));
    if search_width > 0 {
        spans.extend(search);
        spans.push(Span::new("   ", bar.clone()));
    }
    if with_percent {
        spans.push(Span::new(&format!("{percent} "), bar.clone()));
    }
    spans
}

/// The cursor after the term in the prompt.
const CURSOR: char = '\u{258f}';

/// The badge alone, cut to `width` cells, for a window too narrow for
/// more.
fn badge_only(width: usize, styles: &Styles) -> Vec<Span> {
    // The badge is ASCII.
    let badge = &BADGE[..width.min(BADGE.len())];
    [Span::new(badge, styles.badge.clone())]
        .into_iter()
        .filter(|span| !span.text.is_empty())
        .collect()
}

/// `text` with each control character, direction control and tag character
/// replaced, so that it takes as many cells as it is measured to and cannot
/// turn the line. Only for showing: what is searched and opened stays as
/// written.
fn printable(text: &str) -> String {
    disarmed(&shown(text, Special::Replacement, Special::Replacement)).into_owned()
}

mod line;
pub(crate) mod path;

#[cfg(test)]
mod tests;

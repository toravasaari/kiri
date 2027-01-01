//! The status line at the bottom of the pager. It shows a badge that tells the
//! pager is on, the document's name, how far down it the view is, and the keys
//! for help and quitting.

use crate::typeset::controls::{Special, shown};
use crate::typeset::hidden::disarmed;
use unicode_width::UnicodeWidthStr;

#[cfg(test)]
use crate::session::fade::Fade;
#[cfg(test)]
use crate::session::settings::Follow;
use crate::session::view::Position;
#[cfg(test)]
use crate::typeset::caps::Capabilities;
#[cfg(test)]
use crate::typeset::color::Color;
use crate::typeset::style::{self, Span, Style};
#[cfg(test)]
use crate::typeset::theme::Theme;
use crate::typeset::wrap;

pub(crate) use content::Content;
pub use content::{Found, Pill, Selected, Tags, Warned};
use line::laid_named;
#[cfg(test)]
use line::{laid, times};
pub(crate) use look::Styles;

/// Whether the pill is the last piece of the status line, at its right
/// edge, with the position and the other words to the left of it
/// (`kiri file selected | tags pill`), or comes before them
/// (`kiri file selected | pill tags`).
pub const PILL_AT_EDGE: bool = true;

/// The status line for the document `name` at `position`, made by
/// `line::line`, with the animation or link that is selected after the name,
/// and the pill of the animation that plays or played last at the right, as
/// `tags` hold them.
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
/// to it, or left out when the room has no `line::SELECTED_LEAST` cells.
#[cfg(test)]
pub fn spans<'a>(
    name: &'a str,
    place: Option<(usize, usize)>,
    position: Position,
    tags: impl Into<Tags<'a>>,
    found: Option<Found<'a>>,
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

/// The document's line made from `content`, as `spans` tells it, and where
/// the names of the path of views are on the line.
pub(crate) fn spans_named(
    content: Content,
    width: usize,
    styles: &Styles,
) -> (Vec<Span>, Vec<path::Named>) {
    laid_named(content, width, styles, PILL_AT_EDGE)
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
                    Some(fade) => Span::new(&current, styles.number(fade)),
                    None => span(&current),
                },
                span(&format!("/{total}{more}")),
            ]
        }
        // No PDF is open yet.
        Found::Searching { pages: 0, .. } => vec![span("searching…")],
        Found::Searching { read, pages } => vec![span(&format!("searching… {read}/{pages}"))],
        Found::Nowhere(term) => vec![span(&format!("not found: {}", printable(term)))],
        Found::Told { message, fading } => {
            vec![match fading.and_then(|fade| styles.fading(fade)) {
                Some(style) => Span::new(message, style),
                None => span(message),
            }]
        }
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

mod content;
mod line;
mod look;
pub(crate) mod path;

#[cfg(test)]
mod tests;

//! The status line at the bottom of the pager. It shows a badge that tells the
//! pager is on, the document's name, how far down it the view is, and the keys
//! for help and quitting.

use crate::typeset::controls::{Special, shown};
use crate::typeset::hidden::disarmed;
use std::time::Duration;

use unicode_width::UnicodeWidthStr;

use crate::session::commands::{Action, hint};
use crate::session::fade::{FADE_OUT, FLASH, Fade};
use crate::session::settings::Follow;
use crate::session::view::Position;
use crate::typeset::caps::Capabilities;
use crate::typeset::color::Color;
use crate::typeset::images::marks::State;
use crate::typeset::style::{self, Span, Style};
use crate::typeset::theme::{BarColor, Theme};
use crate::typeset::wrap;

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

/// [`spans`], with the pill at the edge or not, as `edge` says.
#[cfg(test)]
#[expect(clippy::too_many_arguments)]
pub(crate) fn laid(
    name: &str,
    place: Option<(usize, usize)>,
    position: Position,
    tags: impl Into<Tags>,
    found: Option<Found>,
    width: usize,
    styles: &Styles,
    edge: bool,
) -> Vec<Span> {
    laid_named((name, place), position, tags, found, width, styles, edge).0
}

/// `laid`, and where the names of the path of views are on the line.
fn laid_named(
    (name, place): (&str, Option<(usize, usize)>),
    position: Position,
    tags: impl Into<Tags>,
    found: Option<Found>,
    width: usize,
    styles: &Styles,
    edge: bool,
) -> (Vec<Span>, Vec<path::Named>) {
    let tags = tags.into();
    let trail: Vec<String> = tags.trail.iter().map(|name| printable(name)).collect();
    let spans = laid_whole(
        (name, place),
        position,
        tags,
        found,
        width,
        styles,
        (edge, false),
    );
    if trail.is_empty() {
        return (spans, Vec::new());
    }
    let last = placed(name, place);
    let bold = Style {
        bold: true,
        ..styles.bar.clone()
    };
    path::split(spans, (&trail, &last), (&styles.bar, &bold))
}

/// The name as the line shows it: with the file's number among the files and
/// their number in brackets, `report.pdf [2/3]`, when there are several, which
/// tells it from a PDF's page number, `7/10`.
fn placed(name: &str, place: Option<(usize, usize)>) -> String {
    let name = printable(name);
    match place {
        Some((number, count)) => format!("{name} [{number}/{count}]"),
        None => name,
    }
}

/// `laid`, with the name in one span; with a path of views and a selected
/// piece, the line of [`path_and_selected`] when the line has its full shape
/// and, when it has not, the one of [`laid_pieces`]. `keys_off` leaves the key
/// hints out of the drawing while they still count in the room the name has.
fn laid_whole(
    (name, place): (&str, Option<(usize, usize)>),
    position: Position,
    tags: Tags,
    found: Option<Found>,
    width: usize,
    styles: &Styles,
    (edge, keys_off): (bool, bool),
) -> Vec<Span> {
    let mut tags = tags;
    if !tags.trail.is_empty() && tags.selected.is_some() {
        let selected = tags.selected.take();
        let whole = (name, place, position);
        let shape = (edge, keys_off);
        let spans = path_and_selected(
            whole,
            &selected,
            (tags.clone(), found.clone()),
            width,
            styles,
            shape,
        );
        // Only a line with its full shape has a gap after the name; one
        // that fell back to the badge and the pill has none, and the pill
        // stays the last piece to go, so it is laid out the old way.
        if has_gap(&spans, position) {
            return beside_the_path(spans, selected, styles);
        }
        tags.selected = selected;
    }
    laid_pieces(
        (name, place),
        position,
        tags,
        found,
        width,
        styles,
        (edge, keys_off),
    )
}

/// Whether `spans`, a line that [`laid_pieces`] made, has the shape of
/// [`line`]: the badge, the name, the gap, and the pieces on the right, the
/// position among them. A line of the badge and a pill has no gap.
fn has_gap(spans: &[Span], position: Position) -> bool {
    let percent = position.word();
    spans.len() > 3
        && spans[2].text.chars().all(|c| c == ' ')
        && spans[3..].iter().any(|span| span.text == percent)
}

/// [`laid_whole`] by the order of pieces for a pill and a selected piece, as
/// the doc of `spans` tells.
#[expect(clippy::too_many_lines)]
fn laid_pieces(
    (name, place): (&str, Option<(usize, usize)>),
    position: Position,
    tags: Tags,
    found: Option<Found>,
    width: usize,
    styles: &Styles,
    (edge, keys_off): (bool, bool),
) -> Vec<Span> {
    let mut tags = tags;
    let (pill, selected) = (tags.pill.take(), tags.selected.take());
    // What the pill on the line, if any, does to the rest: it takes the key
    // hints' place, and its smaller forms take the file's name too. With no
    // pill, a selected piece makes the name go before the key hints.
    let with_selected = selected.is_some();
    let half = (!tags.trail.is_empty()).then_some(width / 2);
    let plain = |width: usize, form: Option<Form>, with_selected: bool| {
        let on_line = form.is_some();
        let layout = Layout {
            width,
            hints_hidden: on_line,
            name_hidden: matches!(form, Some(Form::NoTime | Form::HalfBar)),
            names_first: !on_line && with_selected,
            name_most: half,
            keys_off,
        };
        line(
            name,
            place,
            position,
            tags.clone(),
            found.clone(),
            layout,
            styles,
        )
    };
    if pill.is_none() && selected.is_none() {
        return plain(width, None, false);
    }
    // The selected piece whole: it is cut only for a line with no room.
    let selected = selected.map(|selected| {
        let text = printable(&selected.name);
        (text, selected.style, selected.url)
    });
    // What the line shows with nothing added, and the pieces that stay while
    // the pill gives up its times and half its bar: all but the name, which
    // goes before them.
    let base = plain(width, None, with_selected);
    let must = stays(&tags, position, &base);
    let searched = searched_text(found.as_ref(), styles);
    // The least room `line` needs to keep the search, with the badge: the
    // position and the search with their gaps. A selected piece that is cut,
    // and a line with nothing else, leave this much and no less.
    let least = least_room(searched.as_deref(), width, |room| {
        style::text(&plain(room, Some(Form::HalfBar), with_selected))
    });
    let forms = [Form::Full, Form::NoTime, Form::HalfBar];
    // From the most the line can show to the least: the name goes first, as
    // it takes what room is left; then the pill loses its times and half its
    // bar while the rest stays; then the rest goes, the words and the
    // position first and the selected picture after them, as long as the
    // search is kept; the pill itself last.
    let has_pill = |form| pill.as_ref().map(|_| form);
    let has_selected = selected.is_some();
    let mut tries: Vec<Try> = forms
        .iter()
        .map(|form| Try::new(has_pill(*form), has_selected, true))
        .collect();
    tries.push(Try::new(has_pill(Form::HalfBar), has_selected, false));
    // The selected picture does not fit whole with the pill, and the position
    // and the words are gone: it is cut to the room there is, with the badge,
    // the pill and, when there is a search, the position and the search.
    // Only when there is not even room for a few cells of it
    // does it go before the pill does.
    if has_selected {
        tries.push(Try::new(has_pill(Form::HalfBar), true, false).cut());
    }
    tries.push(
        Try::new(has_pill(Form::HalfBar), false, false)
            .without_the_rest(has_selected && pill.is_some()),
    );
    tries.push(Try::new(None, has_selected, false));
    if has_selected {
        tries.push(Try::new(None, true, false).cut());
    }
    tries.push(Try::new(None, false, false));
    let (mut shown, mut chosen) = (None, None);
    for attempt in tries {
        let pill_width = attempt
            .form
            .map_or(0, |form| pill_width_of_opt(pill.as_ref(), form, edge));
        if BADGE.width() + pill_width > width {
            continue;
        }
        let told = match (&selected, attempt.selected) {
            (Some((name, style, url)), true) => {
                let room =
                    (width - BADGE.width() - pill_width).saturating_sub(least - BADGE.width());
                match told_in(name, *url, room, attempt.cut) {
                    Some(text) => Some((text, style.clone())),
                    None => continue,
                }
            }
            _ => None,
        };
        let selected_width = told.as_ref().map_or(0, |(text, _)| text.width());
        if BADGE.width() + pill_width + selected_width > width {
            continue;
        }
        let room = width - pill_width - selected_width;
        // With nothing else, `line` gets only the room the badge, the
        // position and the search need, and the gap after the name takes the
        // rest.
        let line_room = if attempt.nothing_else {
            room.min(least)
        } else {
            room
        };
        let mut spans = plain(line_room, attempt.form, with_selected);
        widen_gap(&mut spans, room - line_room, styles);
        let text = style::text(&spans);
        let intact = !attempt.whole || must.iter().all(|piece| text.contains(piece.as_str()));
        let kept = (searched.as_ref()).is_none_or(|search| text.contains(search.as_str()));
        if intact && kept {
            (shown, chosen) = (Some(spans), Some((attempt.form, told, pill_width)));
            break;
        }
    }
    let (spans, (form, told, pill_width)) = match (shown, chosen) {
        (Some(spans), Some(chosen)) => (spans, chosen),
        _ => return base,
    };
    let selected = told.map(|(text, style)| Span::new(&text, style));
    let pill = (pill.zip(form)).map(|(pill, form)| pill_spans(&pill, form, styles, edge));
    assemble(spans, (selected, pill), (edge, width, pill_width), styles)
}

/// The line for a path of views with a selected piece, laid out without the
/// piece: the path takes at most half the line whatever is selected, and
/// the piece goes into the room that is left, so that the form of the path
/// does not change as the selection moves between pieces of different
/// lengths. The key hints give their room to the selected piece, as they do
/// for the pill, but the path keeps the room they would have left it.
fn path_and_selected(
    (name, place, position): (&str, Option<(usize, usize)>, Position),
    selected: &Option<Selected>,
    (tags, found): (Tags, Option<Found>),
    width: usize,
    styles: &Styles,
    (edge, keys_off): (bool, bool),
) -> Vec<Span> {
    let lay = |keys_off| {
        let shape = (edge, keys_off);
        let (tags, found) = (tags.clone(), found.clone());
        laid_pieces((name, place), position, tags, found, width, styles, shape)
    };
    let spans = lay(keys_off);
    let fits = |gap: &Span| {
        let room = wrap::width(std::slice::from_ref(gap));
        (selected.as_ref()).is_none_or(|piece| told_whole(piece).width() <= room)
    };
    match spans.get(2) {
        Some(gap) if fits(gap) => spans,
        _ => lay(true),
    }
}

/// The selected piece as the line tells it when it fits whole.
fn told_whole(selected: &Selected) -> String {
    format!(" {} ", printable(&selected.name))
}

/// `spans`, a line laid out with no selected piece, with `selected` put
/// after the name, in the gap that follows it: whole, or cut to the room the
/// gap has, and not at all when the gap has no room for
/// [`SELECTED_LEAST`] cells of it.
fn beside_the_path(mut spans: Vec<Span>, selected: Option<Selected>, styles: &Styles) -> Vec<Span> {
    let Some(selected) = selected else {
        return spans;
    };
    if spans.len() < 3 {
        return spans;
    }
    let gap = wrap::width(&spans[2..3]);
    let text = printable(&selected.name);
    let Some(told) = told_in(&text, selected.url, gap, true) else {
        return spans;
    };
    let rest = gap.saturating_sub(told.width());
    spans[2] = Span::new(&" ".repeat(rest), styles.bar.clone());
    spans.insert(2, Span::new(&told, selected.style));
    spans
}

/// The text of the search `found` tells on the line, if it tells one.
fn searched_text(found: Option<&Found>, styles: &Styles) -> Option<String> {
    match found {
        Some(
            found @ (Found::At { .. }
            | Found::Searching { .. }
            | Found::Nowhere(_)
            | Found::Told { .. }),
        ) => Some(style::text(&search(found.clone(), styles))),
        _ => None,
    }
}

/// The least room, from the badge's, in which `line_text` keeps `search`: the
/// room for the badge, the position and the search with their gaps. Just the
/// badge's when there is no search, or when it fits in no room up to `width`.
fn least_room(search: Option<&str>, width: usize, line_text: impl Fn(usize) -> String) -> usize {
    let badge = BADGE.width();
    search
        .and_then(|search| (badge..=width).find(|room| line_text(*room).contains(search)))
        .unwrap_or(badge)
}

/// `extra` more cells in the gap after the name of the line `spans`, if it has
/// one: a line made for less room than it has.
fn widen_gap(spans: &mut [Span], extra: usize, styles: &Styles) {
    if extra > 0 && spans.len() > 2 {
        let gap = wrap::width(&spans[2..3]) + extra;
        spans[2] = Span::new(&" ".repeat(gap), styles.bar.clone());
    }
}

/// The spans of the line `spans` that [`line`] made, with `selected` after
/// the name and `pill` at the right edge or before the right pieces.
fn assemble(
    mut spans: Vec<Span>,
    (selected, pill): (Option<Span>, Option<Vec<Span>>),
    (edge, width, pill_width): (bool, usize, usize),
    styles: &Styles,
) -> Vec<Span> {
    match spans.len() {
        0..=1 => {
            spans.extend(selected);
            let used = wrap::width(&spans) + pill_width;
            spans.push(Span::new(
                &" ".repeat(width.saturating_sub(used)),
                styles.bar.clone(),
            ));
            spans.extend(pill.into_iter().flatten());
        }
        _ => {
            let right = spans.split_off(3);
            let filler = spans.pop().expect("a gap that fills the line");
            spans.extend(selected);
            spans.push(filler);
            match edge {
                true => {
                    spans.extend(right);
                    spans.extend(pill.into_iter().flatten());
                }
                false => {
                    spans.extend(pill.into_iter().flatten());
                    spans.extend(right);
                }
            }
        }
    }
    spans
}

/// The texts of the pieces of `base`, the line with nothing added, that are
/// not the file's name: the search, the warnings, the words, the position.
fn stays(tags: &Tags, position: Position, base: &[Span]) -> Vec<String> {
    let line = style::text(base);
    let mut pieces = vec![position.word()];
    let words = follow_word(tags.follow)
        .into_iter()
        .chain(tags.reading.then_some((hint(Action::Reading), " reading")));
    pieces.extend(words.map(|(key, what)| format!("{key}{what}")));
    if let Some(warned) = &tags.warnings {
        pieces.push(format!("\u{26a0} {}", warned.count));
    }
    // Only what the line has: a piece it already left out for want of room
    // is not asked for.
    pieces.retain(|piece| line.contains(piece.as_str()));
    pieces
}

/// One way to lay the line out that `laid` tries: how much of the pill,
/// whether the selected picture, whether the right pieces must all be there,
/// and whether nothing but the badge, and with a search the position and
/// the search, goes with them.
struct Try {
    form: Option<Form>,
    selected: bool,
    whole: bool,
    nothing_else: bool,
    /// Whether the selected picture is cut to the room there is.
    cut: bool,
}

impl Try {
    fn new(form: Option<Form>, selected: bool, whole: bool) -> Self {
        Self {
            form,
            selected,
            whole,
            nothing_else: false,
            cut: false,
        }
    }

    /// With the selected picture cut to the room there is.
    fn cut(self) -> Self {
        Self { cut: true, ..self }
    }

    /// With nothing but the badge, and with a search the position and the
    /// search, for the rest of the line, when `when`.
    fn without_the_rest(self, when: bool) -> Self {
        Self {
            nothing_else: when,
            ..self
        }
    }
}

/// How much of the pill shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    Full,
    /// Without the times.
    NoTime,
    /// Without the times, and with half the bar.
    HalfBar,
}

/// The cells of the pill's picture name, and of its bar.
const NAME: usize = 14;
const BAR: usize = 8;

/// The least cells a cut selected picture or link is worth showing in, with
/// the space before it and the one after.
const SELECTED_LEAST: usize = 5;

/// ` name ` for the line, whole, or with `…` for the middle of a link and the
/// end of a name when `cut` and `room` is short; `None` when it would take
/// less than [`SELECTED_LEAST`] cells.
fn told_in(name: &str, url: bool, room: usize, cut: bool) -> Option<String> {
    if !cut {
        return Some(format!(" {name} "));
    }
    if room < SELECTED_LEAST {
        return None;
    }
    let max = room - 2;
    let text = match url {
        true => middle(name, max),
        false => head(name, max),
    };
    Some(format!(" {text} "))
}

/// The cells the pill takes in `form`, with the gap after it unless it is
/// at the edge. A pill keeps one width whether the animation plays or not.
fn pill_width_of_opt(pill: Option<&Pill>, form: Form, edge: bool) -> usize {
    // A space, the mark, a space, the name, a space, the bar, the times
    // after a space, a space, and a gap.
    let times = match form {
        Form::Full => 1 + times(&Pill::of_total(pill)).width(),
        _ => 0,
    };
    1 + 1 + 1 + NAME + 1 + bar_cells(form) + times + 1 + usize::from(!edge)
}

fn bar_cells(form: Form) -> usize {
    match form {
        Form::HalfBar => BAR / 2,
        _ => BAR,
    }
}

impl Pill {
    /// A pill with the total of `pill`, for measuring the times.
    fn of_total(pill: Option<&Pill>) -> Pill {
        Pill {
            name: String::new(),
            state: State::Stopped,
            elapsed: Duration::ZERO,
            total: pill.map_or(Duration::ZERO, |pill| pill.total),
        }
    }
}

/// `elapsed / total`: under a minute in seconds and tenths, `3.2 / 8.0 s`;
/// from a minute on in minutes and seconds, `1:03 / 2:10`. The form follows
/// the total, and the numbers keep their width as the time goes.
fn times(pill: &Pill) -> String {
    let total = pill.total.as_millis() / 100;
    let elapsed = (pill.elapsed.as_millis() / 100).min(total);
    if total < 600 {
        let digits = (total / 10).to_string().len();
        let one = |tenths: u128| format!("{}.{}", tenths / 10, tenths % 10);
        let elapsed = format!("{:>digits$}.{}", elapsed / 10, elapsed % 10);
        return format!("{elapsed} / {} s", one(total));
    }
    let (total, elapsed) = (total / 10, elapsed / 10);
    let digits = (total / 60).to_string().len();
    let one = |secs: u128| format!("{:0digits$}:{:02}", secs / 60, secs % 60);
    format!("{} / {}", one(elapsed), one(total))
}

/// The pill in `form`, in the badge's style, and the gap after it unless it
/// is at the edge.
fn pill_spans(pill: &Pill, form: Form, styles: &Styles, edge: bool) -> Vec<Span> {
    let mark = match pill.state {
        State::Playing => '\u{25b6}',
        State::Stopped | State::Ended | State::Waiting(_) => '\u{25a0}',
    };
    let name = head(&printable(&pill.name), NAME);
    let name = format!("{name}{}", " ".repeat(NAME.saturating_sub(name.width())));
    let cells = bar_cells(form);
    let progress = match pill.total.is_zero() {
        true => 0.0,
        false => (pill.elapsed.as_secs_f64() / pill.total.as_secs_f64()).clamp(0.0, 1.0),
    };
    let filled = (progress * cells as f64).round() as usize;
    let bar = format!(
        "{}{}",
        "\u{2501}".repeat(filled),
        "\u{2500}".repeat(cells - filled)
    );
    let times = match form {
        Form::Full => format!(" {}", times(pill)),
        _ => String::new(),
    };
    let shown = format!(" {mark} {name} {bar}{times} ");
    let mut spans = vec![Span::new(&shown, styles.badge.clone())];
    if !edge {
        spans.push(Span::new(" ", styles.bar.clone()));
    }
    spans
}

/// How much room [`line`] has, and what a pill on the line takes from it.
struct Layout {
    width: usize,
    /// Whether the key hints are left out: they are while the pill is on the
    /// line.
    hints_hidden: bool,
    /// Whether the file's name is left out: it is once the pill has given up
    /// its times.
    name_hidden: bool,
    /// Whether the file's name goes before the key hints when the line runs
    /// out of room, and not after them: with a selected piece and no pill.
    names_first: bool,
    /// The most cells the name or the path takes, when there is a limit.
    name_most: Option<usize>,
    /// Whether the key hints, which still count in the name's room, are
    /// left out of the drawing.
    keys_off: bool,
}

/// The status line for the document `name` at `position`, with what was
/// `found` by a search, `width` cells wide, and a word after the position
/// when the pager follows the document, as `follow` says. `place` is the
/// file's number, from 1, and how many files there are, which the line
/// tells after the name. `tags` holds that word and the mark for the
/// document's warnings, which comes before the position. A narrow window
/// leaves out the keys first, then the start of the name and then of its
/// place, then the words for following and for reading mode, then the
/// warning mark, then the search; unless `layout.names_first` is set, as it
/// is for a line with a selected piece and no pill on it, when the name goes
/// before the keys, and is gone when there is no room for them. With
/// `layout.hints_hidden`, as with a pill, there are no keys, and the name
/// has their room.
#[expect(clippy::too_many_lines)]
fn line(
    name: &str,
    place: Option<(usize, usize)>,
    position: Position,
    tags: impl Into<Tags>,
    found: Option<Found>,
    layout: Layout,
    styles: &Styles,
) -> Vec<Span> {
    let Layout {
        width,
        hints_hidden,
        name_hidden,
        names_first,
        name_most,
        keys_off,
    } = layout;
    let Tags {
        follow,
        reading,
        warnings,
        trail,
        ..
    } = tags.into();
    let warnings = warnings.as_ref();
    // Measured as shown: a file name may hold any character but `/`.
    let mut name = placed(name, place);
    // With views below, the name is the end of the path.
    let trail: Vec<String> = trail.iter().map(|name| printable(name)).collect();
    let last = name.clone();
    if !trail.is_empty() {
        name = trail
            .iter()
            .map(|name| format!("{name}{}", path::SEPARATOR))
            .collect::<String>()
            + &last;
    }
    let name = name.as_str();
    let percent = position.word();
    let keys = [(hint(Action::Help), " help"), (hint(Action::Quit), " quit")];
    let keys_width: usize = keys
        .iter()
        .map(|(key, what)| 3 + key.width() + what.width())
        .sum();
    // The badge, the position and a space after it, and a space between
    // the badge and the name.
    let fixed = BADGE.width() + percent.width() + 2;
    if fixed > width {
        return badge_only(width, styles);
    }
    // What a message tells the reader must not be left out for want of
    // room, so it loses its end instead.
    let told;
    let found = match found {
        Some(Found::Told { message, fading }) => {
            told = head(message, (width - fixed).saturating_sub(3));
            Some(Found::Told {
                message: &told,
                fading,
            })
        }
        found => found,
    };
    // The word that tells the pager follows the document, and a gap of
    // three before it.
    // Reading mode's word comes after it, and goes with it.
    let words: Vec<(&str, &str)> = follow_word(follow)
        .into_iter()
        .chain(reading.then_some((hint(Action::Reading), " reading")))
        .collect();
    let mark: usize = (words.iter())
        .map(|(key, what)| key.width() + what.width() + 3)
        .sum();
    // The search and a gap of three before the position.
    let search = found.map(|found| search(found, styles)).unwrap_or_default();
    let search_width = if search.is_empty() {
        0
    } else {
        wrap::width(&search) + 3
    };
    let with_search = fixed + search_width <= width;
    let search_width = if with_search { search_width } else { 0 };
    // The warning mark and a gap of three after it: it is kept longer
    // than the word.
    let warned = warnings.map(|warned| format!("\u{26a0} {}", warned.count));
    let warned_width = warned.as_ref().map_or(0, |warned| warned.width() + 3);
    let with_warned = fixed + search_width + warned_width <= width;
    let warned_width = if with_warned { warned_width } else { 0 };
    let with_mark = fixed + search_width + warned_width + mark <= width;
    let fixed = if with_mark { fixed + mark } else { fixed };
    let fixed = fixed + warned_width;
    // The name needs a space between it and what comes after it.
    let kept = match names_first {
        true => 0,
        false => name_most.map_or(name.width(), |most| name.width().min(most)) + 1,
    };
    let with_keys = !hints_hidden && fixed + search_width + kept + keys_width <= width;
    let keys_width = if with_keys { keys_width } else { 0 };
    let room = (width - fixed - search_width - keys_width).saturating_sub(1);
    // The name goes before the hints do: with no room for them it is gone.
    let room = if name_hidden || (names_first && !with_keys) {
        0
    } else {
        name_most.map_or(room, |most| room.min(most))
    };

    let bold = Style {
        bold: true,
        ..styles.bar.clone()
    };
    let mut spans = vec![Span::new(BADGE, styles.badge.clone())];
    let shown = match trail.is_empty() {
        true => wrap::tail(name, room),
        false => path::fit(&trail, &last, room),
    };
    spans.push(Span::new(&format!(" {shown}"), styles.bar.clone()));
    let mut right = Vec::new();
    if with_search && !search.is_empty() {
        right.extend(search);
        right.push(Span::new("   ", styles.bar.clone()));
    }
    if let Some(warned) = warned.filter(|_| with_warned) {
        let flash = warnings.and_then(|warned| warned.flash.clone());
        right.push(Span::new("\u{26a0} ", styles.bar.clone()));
        let number = warned.trim_start_matches("\u{26a0} ");
        right.push(Span::new(
            number,
            flash.unwrap_or_else(|| styles.bar.clone()),
        ));
        right.push(Span::new("   ", styles.bar.clone()));
    }
    right.push(Span::new(&percent, styles.bar.clone()));
    for (key, what) in words.into_iter().filter(|_| with_mark) {
        right.push(Span::new("   ", styles.bar.clone()));
        right.push(Span::new(key, bold.clone()));
        right.push(Span::new(what, styles.bar.clone()));
    }
    if with_keys && !keys_off {
        for (key, what) in keys {
            right.push(Span::new("   ", styles.bar.clone()));
            right.push(Span::new(key, bold.clone()));
            right.push(Span::new(what, styles.bar.clone()));
        }
    }
    right.push(Span::new(" ", styles.bar.clone()));
    let used = wrap::width(&spans) + wrap::width(&right);
    spans.push(Span::new(
        &" ".repeat(width.saturating_sub(used)),
        styles.bar.clone(),
    ));
    spans.extend(right);
    spans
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

/// `text` in at most `max` cells, with the middle left out for `…` when it
/// does not fit: the start and the end are what tells a link apart.
fn middle(text: &str, max: usize) -> String {
    if text.width() <= max {
        return text.to_owned();
    }
    if max < 3 {
        return head(text, max);
    }
    // The `…` takes a cell; the start gets the odd one of the rest.
    let kept = max - 1;
    let start = wrap::cut(vec![Span::new(text, Style::default())], kept - kept / 2);
    let end = wrap::tail(text, kept / 2 + 1);
    let end = if end.is_empty() {
        "…".to_owned()
    } else {
        end
    };
    format!("{}{end}", style::text(&start))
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

/// What tells that the pager follows the document as `follow` says: the
/// key that changes it, and the word after it; nothing when it does not.
fn follow_word(follow: Follow) -> Option<(&'static str, &'static str)> {
    match follow {
        Follow::Off => None,
        Follow::On => Some((hint(Action::Follow), " follow")),
        Follow::Auto => Some((hint(Action::Follow), " auto")),
    }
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

pub(crate) mod path;

#[cfg(test)]
mod tests;

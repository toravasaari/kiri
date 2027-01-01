//! What the document's status line is made from: its name, place, position,
//! search and tags, without any styles. The layout takes the styles.

use std::time::Duration;

use crate::session::fade::Fade;
use crate::session::settings::Follow;
use crate::session::view::Position;
use crate::typeset::color::Color;
use crate::typeset::images::marks::State;

/// What the document's line is made from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Content<'a> {
    /// What the document is called.
    pub name: &'a str,
    /// The file's number, from 1, and how many files there are, when there
    /// are several.
    pub place: Option<(usize, usize)>,
    /// How far down the document the view is.
    pub position: Position,
    /// What is told about the last search, or in its place.
    pub found: Option<Found<'a>>,
    pub tags: Tags<'a>,
}

/// What the status line tells besides the document's name and position.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tags<'a> {
    /// How the pager follows the document.
    pub follow: Follow,
    /// Whether the document is shown in reading mode.
    pub reading: bool,
    /// The warnings about the document shown, when there are any.
    pub warnings: Option<Warned<'a>>,
    /// The animation that plays or played last, once one has started.
    pub pill: Option<Pill>,
    /// The animation or link that is selected, also while the animation is
    /// the one in the pill; a selected block of code is not among these.
    pub selected: Option<Selected>,
    /// The names of the views below the one the line is of, from the first,
    /// when the deck holds more than one: the line tells them as a path
    /// that ends in the name of the view.
    pub trail: Vec<String>,
}

/// The link or animation that is selected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selected {
    /// A link, which goes to `url`: it is told by its title when it has
    /// one, which the writer meant to say what it is; else by its address.
    Link { url: String, title: Option<String> },
    /// An animation called `name`, with the colour of the frame round it.
    Picture { name: String, frame: Color },
}

impl Selected {
    /// What the line tells it by.
    pub(super) fn name(&self) -> &str {
        match self {
            Self::Link { url, title } => title.as_ref().unwrap_or(url),
            Self::Picture { name, .. } => name,
        }
    }

    /// Whether it is told by an address, which is cut in the middle when it
    /// does not fit, and not by a title or a name, which is cut at the end.
    pub(super) fn is_address(&self) -> bool {
        matches!(self, Self::Link { title: None, .. })
    }
}

impl From<Follow> for Tags<'_> {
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
pub struct Warned<'a> {
    /// How many there are.
    pub count: usize,
    /// The fade that shows the number apart for a moment, after it
    /// changed. `Some` does not mean the number is drawn apart:
    /// [`Styles::number`](super::Styles::number) decides that.
    pub flash: Option<Fade<'a>>,
}

/// What the status line tells about the last search, or in its place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found<'a> {
    /// The reader is at match `current`, counted from 1, of the `total`
    /// matches of `term`; `flash` is the fade that shows `current` apart
    /// for a moment, after the search went around an end of the document.
    /// As for [`Warned::flash`], `Some` does not mean it is drawn apart.
    /// `current` is `None` while the reader is at none of them. There may be
    /// `more` than were found: pages of a PDF are not read yet.
    At {
        term: &'a str,
        current: Option<usize>,
        total: usize,
        more: bool,
        flash: Option<Fade<'a>>,
    },
    /// The match that the reader waits for may be on pages of a PDF that are
    /// not read yet: `read` of the `pages` are.
    Searching { read: usize, pages: usize },
    /// `term` is nowhere in the document.
    Nowhere(&'a str),
    /// Not about a search: a message about the last key, such as that
    /// there is no next file, told where the search would be; `fading`
    /// is its fade out, while it is under way. It is `Some` during the fade
    /// also where the page's colours are not known, and then the fade's
    /// `rgb` is `None`: a layout must not read `Some` as "the message is
    /// drawn faded". `Styles::fading` in `look.rs` gives `None` there, and
    /// the message is drawn plainly.
    Told {
        message: &'a str,
        fading: Option<Fade<'a>>,
    },
}

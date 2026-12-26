//! The outline of a PDF, its bookmarks, as it is read a slice at a time.
//!
//! The types are apart from `pdf.rs`, which reads them from a file and is
//! built only with the feature `pdf`: the worker's protocol and the pager
//! have them in both builds. The limits of an outline are here too, for both
//! sides of that protocol. The entries are those of the contents bar
//! ([`Given`]).

use crate::typeset::contents::Given;

/// The most entries of an outline.
pub const MOST_ENTRIES: usize = 10_000;

/// How deep an outline is followed: the level of its deepest entries.
pub const DEEPEST: u8 = 32;

/// The longest title of an entry in characters. A longer one is cut.
pub const LONGEST_TITLE: usize = 300;

/// Whether `title` is one the worker sends: not too long and with no control
/// character, as it goes to the terminal.
pub fn takes_title(title: &str) -> bool {
    title.chars().count() <= LONGEST_TITLE && !title.chars().any(char::is_control)
}

/// Entries of a PDF's outline, in its order: those that one slice of the
/// reading came to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Bookmarks {
    pub entries: Vec<Given>,
    /// Whether the outline goes on after them, so that another slice is to
    /// be read. An outline cut at one of the limits does not.
    pub more: bool,
}

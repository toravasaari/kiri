//! The links of a PDF's page: where each is on the page, where it goes, and
//! the frame the PDF asks for around it.
//!
//! The types are apart from `pdf.rs`, which reads them from a file and is
//! built only with the feature `pdf`: the worker's protocol carries them in
//! both builds. The limits of a page's links are here too, for both sides of
//! that protocol.

use crate::typeset::images::url::scheme;

/// The most links of a page.
pub const MOST_LINKS: usize = 2_000;

/// The most pieces of a link.
pub const MOST_PIECES: usize = 100;

/// The longest address of a link in bytes. A link to a longer one is left
/// out: cut, it would go elsewhere.
pub const LONGEST_ADDRESS: usize = 2048;

/// The widest line of a frame in points: the worker cuts a wider one to it, and
/// the pager refuses one.
pub const WIDEST_FRAME: f32 = 36.0;

/// Whether a link to `address` is taken: one of the web or of mail, of at
/// most [`LONGEST_ADDRESS`] bytes. It goes to the terminal, so one with a
/// control character is not. Both sides of the protocol ask this.
pub fn takes_address(address: &str) -> bool {
    let known = ["https", "http", "mailto"];
    let known = |scheme: &str| known.iter().any(|known| known.eq_ignore_ascii_case(scheme));
    (1..=LONGEST_ADDRESS).contains(&address.len())
        && scheme(address).is_some_and(known)
        && !address.chars().any(char::is_control)
}

/// A link on a page of a PDF.
#[derive(Clone, Debug, PartialEq)]
pub struct PageLink {
    /// The parts of the page it covers, at least one: a link broken over
    /// two lines has two.
    pub pieces: Vec<Piece>,
    pub target: LinkTarget,
    /// The frame that is to be drawn around each piece. `None` when the PDF
    /// asks for none, or draws the link's look itself.
    pub frame: Option<LinkFrame>,
}

/// A rectangle on a page as it is drawn, cropped and turned: in points from
/// its top left corner, inside the page and not empty.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// Where a link goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    /// A page of the same document, the first being 1.
    Page(usize),
    /// An address that [`takes_address`] takes.
    Address(String),
}

impl LinkTarget {
    /// The address a terminal is given for it, as a hyperlink's: a page of
    /// the document is `#page=7`, as a link in Markdown to a place in its own
    /// file is written.
    pub fn url(&self) -> String {
        match self {
            LinkTarget::Page(page) => format!("#page={page}"),
            LinkTarget::Address(address) => address.clone(),
        }
    }
}

/// The frame a PDF asks for around a link.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkFrame {
    /// The width of its line in points, above 0 and at most [`WIDEST_FRAME`].
    pub width: f32,
    /// Its colour: red, green and blue.
    pub colour: [u8; 3],
}

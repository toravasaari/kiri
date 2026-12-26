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

/// The blue of a link of the web or of mail, and of the box of the selected
/// link: a page of a PDF is most often white, whatever the theme.
pub const LINK_BLUE: [u8; 3] = [9, 105, 218];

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

/// For each of `links`, a page's in the order of the file, the number of the
/// first of the links that are one stop with it: a PDF writes an address
/// broken over two lines as two links. A link is one with the link before it
/// when both go to the same place and it starts on the line that one ends on,
/// or on the next: the pieces are less far apart, down the page, than the
/// shorter of them is tall.
pub fn joined(links: &[PageLink]) -> Vec<usize> {
    let mut firsts = Vec::with_capacity(links.len());
    for (number, link) in links.iter().enumerate() {
        let before = number.checked_sub(1).map(|at| (at, &links[at]));
        let first = before
            .filter(|(_, before)| before.target == link.target && near(before, link))
            .map_or(number, |(at, _)| firsts[at]);
        firsts.push(first);
    }
    firsts
}

/// Whether `next` starts on the line `link` ends on, or on the next one.
fn near(link: &PageLink, next: &PageLink) -> bool {
    let (Some(end), Some(start)) = (link.pieces.last(), next.pieces.first()) else {
        return false;
    };
    let apart = end.top.max(start.top) - end.bottom.min(start.bottom);
    apart < (end.bottom - end.top).min(start.bottom - start.top)
}

/// Which frames are drawn on the links of a PDF's page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LinkMarks {
    /// No frame of kiri's on a link. A link that the PDF draws from its own
    /// appearance stream keeps that look.
    Off,
    /// Those that the PDF asks for, as it asks for them.
    #[default]
    Document,
    /// A thin frame on every link: blue on one of the web or of mail, magenta
    /// on one to a page of the document.
    All,
}

impl LinkMarks {
    /// The name of each, as the settings take it and the status line shows
    /// it, in the order above.
    pub const NAMES: [&str; 3] = ["off", "document", "all"];

    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A link to page `to`, 12 points tall with its top `top` points down.
    fn link(to: usize, top: f32) -> PageLink {
        PageLink {
            pieces: vec![Piece {
                left: 10.0,
                top,
                right: 60.0,
                bottom: top + 12.0,
            }],
            target: LinkTarget::Page(to),
            frame: None,
        }
    }

    #[test]
    fn links_to_one_place_on_one_line_or_the_next_are_one() {
        assert_eq!(joined(&[link(2, 100.0), link(2, 100.0)]), [0, 0]);
        assert_eq!(joined(&[link(2, 100.0), link(2, 114.0)]), [0, 0]);
        // A third line goes on from the second.
        let three = [link(2, 100.0), link(2, 114.0), link(2, 128.0)];
        assert_eq!(joined(&three), [0, 0, 0]);
    }

    #[test]
    fn links_two_lines_apart_are_two() {
        assert_eq!(joined(&[link(2, 100.0), link(2, 128.0)]), [0, 1]);
    }

    #[test]
    fn links_a_line_height_apart_are_two() {
        // The first is 12 points tall and ends at 112.
        assert_eq!(joined(&[link(2, 100.0), link(2, 124.0)]), [0, 1]);
        assert_eq!(joined(&[link(2, 100.0), link(2, 123.0)]), [0, 0]);
    }

    #[test]
    fn another_target_between_two_links_keeps_them_apart() {
        let links = [link(2, 100.0), link(3, 100.0), link(2, 100.0)];
        assert_eq!(joined(&links), [0, 1, 2]);
    }
}

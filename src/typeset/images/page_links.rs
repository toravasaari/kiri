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
/// broken over several lines as that many links. A link is one with the link
/// before it when both go to the same destination and it goes on from that
/// one ([`goes_on`]).
pub fn joined(links: &[PageLink]) -> Vec<usize> {
    let mut firsts = Vec::with_capacity(links.len());
    // The left edge that the stop under way has wrapped to.
    let mut margin = None;
    for (number, link) in links.iter().enumerate() {
        let step = number.checked_sub(1).and_then(|at| {
            let before = &links[at];
            let same = before.target == link.target && before.spot == link.spot;
            let (end, start) = (before.pieces.last()?, link.pieces.first()?);
            let step = same.then(|| goes_on(end, start, margin)).flatten()?;
            Some((firsts[at], step))
        });
        let first = match step {
            Some((first, Step::Along)) => first,
            Some((first, Step::Wrap(left))) => {
                margin = Some(left);
                first
            }
            None => {
                margin = None;
                number
            }
        };
        firsts.push(first);
    }
    firsts
}

/// How far in points two edges may be apart and be at one place: programs
/// round them apart.
const SAME_EDGE: f32 = 1.0;

/// How a piece of a link goes on from the one before it.
enum Step {
    /// Next to it on the same line.
    Along,
    /// On the next line, from the margin, whose left edge this is.
    Wrap(f32),
}

/// How `start` goes on from `end`, the last piece of a stop that has wrapped
/// to the left edge `margin`, if it has; `None` when it does not.
///
/// It goes on when it is next to `end` on the same line, no further from it
/// than half their height, or on the next line, less than the shorter one's
/// height further down, back at the margin: at `margin`, however far it
/// reaches; further left than `end`; or at its left edge and ending sooner, as
/// the rest of a line that was filled does. The same link under itself is
/// another one, and where the text's margin is, the links do not record.
fn goes_on(end: &Piece, start: &Piece, margin: Option<f32>) -> Option<Step> {
    let height = (end.bottom - end.top).min(start.bottom - start.top);
    let both = end.bottom.min(start.bottom) - end.top.max(start.top);
    if both > height / 2.0 {
        let gap = end.left.max(start.left) - end.right.min(start.right);
        return (gap < height / 2.0).then_some(Step::Along);
    }
    let below = start.top > end.top && start.top - end.bottom < height;
    let at_margin = margin.is_some_and(|margin| (start.left - margin).abs() < SAME_EDGE);
    let further_left = start.left < end.left - SAME_EDGE;
    let shorter = start.left < end.left + SAME_EDGE && start.right < end.right - SAME_EDGE;
    (below && (at_margin || further_left || shorter)).then_some(Step::Wrap(start.left))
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
    /// Which place of its page a link to one goes to: a number made of the
    /// destination as the file writes it, its name, or its page and where on
    /// it. Links are one stop only with the same. 0 for an address.
    pub spot: u64,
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
mod props;

#[cfg(test)]
mod tests {
    use super::*;

    /// A link to page `to`, 12 points tall, from `left` to `right` points
    /// with its top `top` points down.
    fn link(to: usize, left: f32, top: f32, right: f32) -> PageLink {
        PageLink {
            pieces: vec![Piece {
                left,
                top,
                right,
                bottom: top + 12.0,
            }],
            target: LinkTarget::Page(to),
            spot: 0,
            frame: None,
        }
    }

    /// Whether the two, to one place, are one stop.
    fn one(first: [f32; 3], next: [f32; 3]) -> bool {
        let at = |[left, top, right]: [f32; 3]| link(2, left, top, right);
        joined(&[at(first), at(next)]) == [0, 0]
    }

    #[test]
    fn pieces_next_to_each_other_on_one_line_are_one() {
        assert!(one([10.0, 100.0, 60.0], [60.0, 100.0, 90.0]));
        // On a baseline a point lower, and a narrow gap between.
        assert!(one([10.0, 100.0, 60.0], [65.0, 101.0, 90.0]));
        // One over the other, as two annotations of one word.
        assert!(one([10.0, 100.0, 60.0], [10.0, 100.0, 60.0]));
    }

    #[test]
    fn pieces_apart_on_one_line_are_two() {
        // Half their height apart, or more.
        assert!(!one([10.0, 100.0, 60.0], [66.0, 100.0, 90.0]));
        assert!(!one([10.0, 100.0, 60.0], [400.0, 100.0, 450.0]));
        assert!(!one([400.0, 100.0, 450.0], [10.0, 100.0, 60.0]));
    }

    #[test]
    fn a_piece_wrapped_to_the_margin_of_the_next_line_is_one() {
        // From the end of a line to the margin.
        assert!(one([300.0, 100.0, 500.0], [40.0, 114.0, 100.0]));
        // Longer than what was left of the first line.
        assert!(one([300.0, 100.0, 500.0], [40.0, 114.0, 450.0]));
        // A line filled from the margin, and the rest at the same margin.
        assert!(one([40.0, 100.0, 500.0], [40.5, 114.0, 100.0]));
        // A third line goes on from the second.
        let three = [
            link(2, 300.0, 100.0, 500.0),
            link(2, 40.0, 114.0, 500.0),
            link(2, 40.0, 128.0, 100.0),
        ];
        assert_eq!(joined(&three), [0, 0, 0]);
    }

    #[test]
    fn a_piece_of_the_next_line_that_is_not_back_at_the_margin_is_two() {
        // The same link under itself, as in a column of a table.
        assert!(!one([40.0, 100.0, 90.0], [40.0, 114.0, 90.0]));
        // Under the first and further on.
        assert!(!one([40.0, 100.0, 90.0], [200.0, 114.0, 250.0]));
        // On the line above.
        assert!(!one([300.0, 114.0, 500.0], [40.0, 100.0, 100.0]));
    }

    #[test]
    fn links_a_line_height_apart_are_two() {
        // The first is 12 points tall and ends at 112.
        assert!(!one([300.0, 100.0, 500.0], [40.0, 124.0, 100.0]));
        assert!(one([300.0, 100.0, 500.0], [40.0, 123.0, 100.0]));
    }

    #[test]
    fn a_link_wrapped_over_more_lines_goes_on_at_the_margin_it_wrapped_to() {
        let line = |top, left, right| link(2, left, top, right);
        let ragged = [
            line(100.0, 300.0, 500.0),
            line(114.0, 40.0, 450.0),
            line(128.0, 40.0, 480.0),
        ];
        assert_eq!(joined(&ragged), [0, 0, 0]);
        let justified = [
            line(100.0, 300.0, 500.0),
            line(114.0, 40.0, 500.0),
            line(128.0, 40.0, 500.0),
            line(142.0, 40.0, 90.0),
        ];
        assert_eq!(joined(&justified), [0, 0, 0, 0]);
    }

    #[test]
    fn two_places_of_one_page_are_two() {
        // The page number at the end of an entry of a contents list, and the
        // title of the next entry.
        let at = |spot, left, top, right| PageLink {
            spot,
            ..link(2, left, top, right)
        };
        let entries = [at(1, 485.0, 100.0, 500.0), at(2, 40.0, 114.0, 200.0)];
        assert_eq!(joined(&entries), [0, 1]);
    }

    #[test]
    fn another_target_between_two_links_keeps_them_apart() {
        let at = |to| link(to, 10.0, 100.0, 60.0);
        assert_eq!(joined(&[at(2), at(3), at(2)]), [0, 1, 2]);
    }
}

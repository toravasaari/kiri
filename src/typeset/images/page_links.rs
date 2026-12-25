//! The links of a PDF's page: where each is on the page, where it goes, and
//! the frame the PDF asks for around it.
//!
//! The types are apart from `pdf.rs`, which reads them from a file and is
//! built only with the feature `pdf`: the worker's protocol carries them in
//! both builds.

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
    /// An address of the web or of mail, with no control characters.
    Address(String),
}

/// The frame a PDF asks for around a link.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkFrame {
    /// The width of its line in points, above 0.
    pub width: f32,
    /// Its colour: red, green and blue.
    pub colour: [u8; 3],
}

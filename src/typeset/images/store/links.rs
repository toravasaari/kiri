//! The links of the drawn pages of PDFs that the store keeps, by document and
//! page number, within a limit.
//!
//! A page's links come with its picture only, so those of a page that has a
//! picture, or a stand-in made of one, are never dropped: it is not drawn
//! again, and would be shown without them. Past the limit, those of the other
//! pages go, the least recently drawn first, and come again when the page is
//! drawn. The limit is therefore no cap on what is kept: the budget of decoded
//! pictures bounds how many pages have one, not how many bytes their links
//! take.

use std::collections::{HashMap, HashSet};

use crate::base::budget::{self, Candidate};
use crate::typeset::images::page_links::{LinkTarget, PageLink, Piece};

/// The bytes of links past which those of pages with no picture are dropped:
/// generous, a quarter of the default budget of decoded pictures. That is
/// thousands of pages of a paper, at some 100 links and 15 kB each, and 8
/// pages of the most a page may have (7.4 MB).
pub(super) const LINKS_LIMIT: u64 = 64_000_000;

/// A page: the number of its document and its own.
pub(super) type Page = (usize, usize);

#[derive(Debug)]
pub(super) struct KeptLinks {
    pages: HashMap<Page, Kept>,
    /// How many pages have been kept, which dates each.
    drawn: u64,
    /// The limit past which links are dropped: [`LINKS_LIMIT`], but in tests.
    pub(super) limit: u64,
}

#[derive(Debug)]
struct Kept {
    links: Vec<PageLink>,
    /// What `links` count as against the limit ([`bytes`]).
    bytes: u64,
    /// The number of the draw that these came with.
    drawn: u64,
}

impl Default for KeptLinks {
    fn default() -> Self {
        Self {
            pages: HashMap::new(),
            drawn: 0,
            limit: LINKS_LIMIT,
        }
    }
}

impl KeptLinks {
    /// Keeps `links` as those of `page`, drawn now; with none, the page has
    /// none.
    pub(super) fn keep(&mut self, page: Page, links: Vec<PageLink>) {
        if links.is_empty() {
            self.pages.remove(&page);
            return;
        }
        self.drawn += 1;
        let kept = Kept {
            bytes: bytes(&links),
            drawn: self.drawn,
            links,
        };
        self.pages.insert(page, kept);
    }

    /// Whether more bytes of links are kept than the limit.
    pub(super) fn over_limit(&self) -> bool {
        self.total() > self.limit
    }

    fn total(&self) -> u64 {
        self.pages.values().map(|kept| kept.bytes).sum()
    }

    /// Drops the links of pages that are not `shown`, the least recently
    /// drawn first, until what is kept is within the limit or all that is
    /// left is of `shown` pages.
    pub(super) fn trim(&mut self, shown: &HashSet<Page>) {
        let candidates = (self.pages.iter())
            .filter(|(page, _)| !shown.contains(page))
            .map(|(&page, kept)| Candidate {
                key: page,
                bytes: kept.bytes,
                used: kept.drawn,
                near: false,
                tie: 0,
            })
            .collect();
        for page in budget::over(self.total(), self.limit, candidates) {
            self.pages.remove(&page);
        }
    }

    /// The links of `page`; none when it has none or they are not kept.
    pub(super) fn of(&self, page: Page) -> &[PageLink] {
        (self.pages.get(&page)).map_or(&[], |kept| kept.links.as_slice())
    }

    /// Drops the links of the pages of the document numbered `document`.
    pub(super) fn forget(&mut self, document: usize) {
        self.pages.retain(|&(of, _), _| of != document);
    }

    /// Takes out the links of the documents whose numbers are not `numbers`.
    pub(super) fn take_besides(&mut self, numbers: &[usize]) -> KeptLinks {
        let (theirs, mine) = (std::mem::take(&mut self.pages).into_iter())
            .partition(|((document, _), _)| !numbers.contains(document));
        self.pages = mine;
        KeptLinks {
            pages: theirs,
            drawn: self.drawn,
            limit: self.limit,
        }
    }

    /// Takes in the links of `other`, as drawn after those held, in the order
    /// they were drawn in.
    pub(super) fn append(&mut self, other: KeptLinks) {
        let mut pages: Vec<(Page, Kept)> = other.pages.into_iter().collect();
        pages.sort_by_key(|(_, kept)| kept.drawn);
        for (page, kept) in pages {
            self.keep(page, kept.links);
        }
    }
}

/// The bytes that `links` count as: what their vectors and addresses have
/// taken, the room not used too.
pub(super) fn bytes(links: &Vec<PageLink>) -> u64 {
    let held = |link: &PageLink| {
        let address = match &link.target {
            LinkTarget::Address(address) => address.capacity(),
            LinkTarget::Page(_) => 0,
        };
        link.pieces.capacity() * size_of::<Piece>() + address
    };
    let links_and_room = links.capacity() * size_of::<PageLink>();
    (links_and_room + links.iter().map(held).sum::<usize>()) as u64
}

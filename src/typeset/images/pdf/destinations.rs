//! Where a link or a bookmark of a PDF goes: a page of the document, found
//! from a destination or its name, or an address.
//!
//! `Destinations` holds what a document's destinations are found with: the
//! numbers of its pages by their references, and the names of destinations
//! with the page of each. Each table is made when it is first needed and
//! kept, since hayro parses a dictionary anew each time it is fetched. The
//! names are the file's, and may loop or have no end, so their reading has
//! limits; past one, the names not yet read are left out.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

use hayro::hayro_syntax::Pdf as Document;
use hayro::hayro_syntax::object::{Array, Dict, MaybeRef, Name, ObjRef, Object, String as Bytes};

/// How deep the tree of names is followed.
const DEEPEST: usize = 32;

/// The most nodes of the tree that are looked at.
const MOST_NODES: usize = 100_000;

/// The most names that are looked at, of both kinds together.
const MOST_NAMES: usize = 500_000;

/// The most bytes of the names kept, together. One long string may be the
/// name of every entry.
const MOST_BYTES: usize = 64_000_000;

/// How long the names are read at most. A small file can have each name
/// take milliseconds, and a request has 10 s of CPU time in all. Of a
/// document with 100 000 names the reading takes well under a second.
pub(super) const NAMES_TIME: Duration = Duration::from_secs(2);

/// The most items after its page that tell where on it a destination is: the
/// kind of view and up to four numbers.
const MOST_VIEW: usize = 5;

/// A number made of the destination `destination` of `pdf`, which goes to the
/// page `page`: of its name, or of the page and where on it. Two links of a
/// document have the same number when they are written to go to the same
/// place.
pub(super) fn spot(pdf: &Document, destination: &Object<'_>, page: usize) -> u64 {
    let mut hash = DefaultHasher::new();
    match destination {
        Object::Name(name) => (1u8, name.as_ref()).hash(&mut hash),
        Object::String(name) => (2u8, name.as_bytes()).hash(&mut hash),
        other => {
            (3u8, page).hash(&mut hash);
            let view = match other {
                Object::Array(array) => Some(array.raw_iter().skip(1).take(MOST_VIEW)),
                _ => None,
            };
            for item in view.into_iter().flatten() {
                match resolved(pdf, item) {
                    Some(Object::Name(kind)) => (1u8, kind.as_ref()).hash(&mut hash),
                    Some(Object::Number(at)) => (2u8, at.as_f64().to_bits()).hash(&mut hash),
                    _ => 3u8.hash(&mut hash),
                }
            }
        }
    }
    hash.finish()
}

/// What a link or a bookmark does, of what kiri follows.
pub(super) enum Action<'a> {
    /// Goes to this destination in the document.
    GoTo(Object<'a>),
    /// Opens the address in this string, which is as the file has it.
    Address(Bytes<'a>),
}

/// What `item`, a link's annotation or an entry of the outline, does: its
/// action, or its destination when it has none. `None` for any other action,
/// such as one that starts a program.
pub(super) fn action<'a>(item: &Dict<'a>) -> Option<Action<'a>> {
    let Some(action) = item.get::<Dict<'a>>("A") else {
        return item.get("Dest").map(Action::GoTo);
    };
    match action.get::<Name<'a>>("S")?.as_ref() {
        b"GoTo" => action.get("D").map(Action::GoTo),
        b"URI" => action.get("URI").map(Action::Address),
        _ => None,
    }
}

/// `object`, an item of an array of `pdf`, or what it refers to.
pub(super) fn resolved<'a>(pdf: &'a Document, object: MaybeRef<Object<'a>>) -> Option<Object<'a>> {
    match object {
        MaybeRef::Ref(reference) => pdf.xref().get(reference.into()),
        MaybeRef::NotRef(object) => Some(object),
    }
}

/// What the destinations of one document are found with.
#[derive(Default)]
pub(super) struct Destinations {
    /// The number of each page, the first being 1, by its reference.
    pages: OnceCell<HashMap<ObjRef, usize>>,
    /// The pages of the names.
    names: OnceCell<Named>,
}

/// The page of each name of a table.
type Table = HashMap<Box<[u8]>, usize>;

/// The names of a document's destinations. A file may have both tables, with
/// another page for the same name in each.
#[derive(Default)]
struct Named {
    /// Those of the catalog's `Dests`, as old files have them: a
    /// destination that is a name object is one of these.
    dictionary: Table,
    /// Those of the tree of names: a destination that is a string is one of
    /// these.
    tree: Table,
}

impl Destinations {
    /// The page of `pdf`, the first being 1, that `destination` goes to:
    /// an array that starts with a page, or the name of one. `None` when the
    /// document has no such page or name. `pdf` must be the same each time.
    /// hayro may panic.
    pub(super) fn page(&self, pdf: &Document, destination: &Object<'_>) -> Option<usize> {
        let read = || Names::new(self, pdf, Instant::now() + NAMES_TIME).read();
        let named = || self.names.get_or_init(read);
        // A file may mix the two kinds up, so the other table comes second.
        let (name, [first, second]) = match destination {
            Object::Array(array) => return self.first(pdf, array),
            Object::Name(name) => (name.as_ref(), [&named().dictionary, &named().tree]),
            Object::String(name) => (name.as_bytes(), [&named().tree, &named().dictionary]),
            _ => return None,
        };
        first.get(name).or_else(|| second.get(name)).copied()
    }

    /// The page that `array`, a destination, starts with: a reference, or in
    /// some files the page's place counted from 0.
    fn first(&self, pdf: &Document, array: &Array<'_>) -> Option<usize> {
        match array.raw_iter().next()? {
            MaybeRef::Ref(page) => self.pages(pdf).get(&page).copied(),
            MaybeRef::NotRef(Object::Number(number)) => {
                let index = usize::try_from(number.as_i64()).ok()?;
                (index < pdf.pages().len()).then_some(index + 1)
            }
            MaybeRef::NotRef(_) => None,
        }
    }

    /// The numbers of the pages by their references.
    fn pages(&self, pdf: &Document) -> &HashMap<ObjRef, usize> {
        self.pages.get_or_init(|| {
            let mut pages = HashMap::with_capacity(pdf.pages().len());
            for (index, page) in pdf.pages().iter().enumerate() {
                if let Some(id) = page.raw().obj_id() {
                    // A page listed twice is the first of the two.
                    pages.entry(ObjRef::from(id)).or_insert(index + 1);
                }
            }
            pages
        })
    }
}

/// The catalog of `pdf`, the dictionary that its parts are found from.
pub(super) fn catalog(pdf: &Document) -> Option<Dict<'_>> {
    let xref = pdf.xref();
    xref.get::<Dict<'_>>(xref.root_id())
}

/// The names of a document's destinations, being read.
struct Names<'d, 'a> {
    destinations: &'d Destinations,
    pdf: &'a Document,
    /// When the reading ends at the latest.
    until: Instant,
    /// The names of the table being read, so far. The first of two alike
    /// is kept.
    found: Table,
    /// How many names were looked at, those of no page too.
    looked: usize,
    /// The bytes of the names kept, of both tables.
    bytes: usize,
}

impl<'d, 'a> Names<'d, 'a> {
    fn new(destinations: &'d Destinations, pdf: &'a Document, until: Instant) -> Self {
        Names {
            destinations,
            pdf,
            until,
            found: HashMap::new(),
            looked: 0,
            bytes: 0,
        }
    }

    /// Reads the names of the catalog's `Dests` and then those of its tree
    /// of names, until a limit is met: the limits are of both together.
    fn read(mut self) -> Named {
        let Some(catalog) = catalog(self.pdf) else {
            return Named::default();
        };
        let old = catalog.get::<Dict<'a>>("Dests").unwrap_or_default();
        let whole = (old.entries()).all(|(name, value)| self.name(name.as_ref(), value));
        let dictionary = std::mem::take(&mut self.found);
        let names = catalog.get::<Dict<'a>>("Names");
        if whole && let Some(root) = names.and_then(|names| names.get::<Dict<'a>>("Dests")) {
            self.tree(root);
        }
        Named {
            dictionary,
            tree: self.found,
        }
    }

    /// Reads the tree of names under `root`, until a limit is met. The nodes
    /// still to visit are kept as places in their parents' lists: a list may
    /// be a million long.
    fn tree(&mut self, root: Dict<'a>) {
        let mut seen: HashSet<ObjRef> = HashSet::new();
        let mut parents = Vec::new();
        let mut node = Some(root);
        let mut nodes = 0;
        loop {
            if let Some(node) = node.take() {
                if !self.leaf(&node) {
                    return;
                }
                if parents.len() < DEEPEST
                    && let Some(kids) = node.get::<Array<'a>>("Kids")
                {
                    parents.push(kids.raw_iter());
                }
            }
            let Some(kids) = parents.last_mut() else {
                return;
            };
            let Some(kid) = kids.next() else {
                parents.pop();
                continue;
            };
            nodes += 1;
            if nodes >= MOST_NODES || self.late() {
                return;
            }
            node = match kid {
                // One met before is a loop, or a branch shared by two.
                MaybeRef::Ref(kid) if !seen.insert(kid) => None,
                kid => resolved(self.pdf, kid).and_then(Object::into_dict),
            };
        }
    }

    /// Reads the names that `node` itself has: `false` when a limit is met.
    fn leaf(&mut self, node: &Dict<'a>) -> bool {
        let Some(names) = node.get::<Array<'a>>("Names") else {
            return true;
        };
        let mut items = names.raw_iter();
        while let (Some(name), Some(value)) = (items.next(), items.next()) {
            let name = resolved(self.pdf, name).and_then(Object::into_string);
            let name = name.as_ref().map_or(&[][..], |name| name.as_bytes());
            if !self.name(name, value) {
                return false;
            }
        }
        true
    }

    /// Notes the page that `value`, the destination called `name`, goes to:
    /// `false`, and nothing noted, when a limit is met.
    fn name(&mut self, name: &[u8], value: MaybeRef<Object<'a>>) -> bool {
        self.looked += 1;
        if self.looked > MOST_NAMES || self.late() {
            return false;
        }
        let array = match resolved(self.pdf, value) {
            Some(Object::Array(array)) => Some(array),
            Some(Object::Dict(value)) => value.get::<Array<'a>>("D"),
            _ => None,
        };
        let page = array.and_then(|array| self.destinations.first(self.pdf, &array));
        if let Some(page) = page
            && !self.found.contains_key(name)
        {
            self.bytes += name.len();
            if self.bytes > MOST_BYTES {
                return false;
            }
            self.found.insert(name.into(), page);
        }
        true
    }

    fn late(&self) -> bool {
        Instant::now() >= self.until
    }
}

#[cfg(test)]
mod tests;

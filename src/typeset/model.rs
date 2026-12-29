//! Document model shared by all input formats and backends.
//!
//! The model says what the document means, not how a terminal draws it.
//!
//! Three things are told of a block, and they are different things. Its
//! path in the document is worked out by walking the blocks and is not
//! stored. Its hash comes from the derived `Hash` and is not stored either;
//! it is stable within one build of kiri. (A table of a CSV's source hashes
//! the source, not its cells, which it does not hold.) A hash that has to outlast a
//! build needs a hand-written `Hash`, as the derived one follows the order
//! of fields and variants. Where it was written in
//! the source is recorded by the parser in the document's [`SourceMap`],
//! outside the blocks, and counts for neither equality nor the hash.
//! Spans inside a block have none of the three.
//!
//! The hash is not stored, but [`Hashes`] works it out in one go for every
//! path of a document, so that whoever holds a version of the document
//! can keep the table beside it.

use std::borrow::Cow;
use std::ops::{Bound, Range};
use std::sync::Arc;

use crate::typeset::images::bookmarks::Bookmarks;
use crate::typeset::source_rows::SourceRows;

#[cfg(test)]
use crate::testing::Counter;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Document {
    pub blocks: Vec<Block>,
    /// Where each block was written, by [block path](SourceMap).
    pub places: SourceMap,
    /// The bookmarks of a PDF that is shown in the pager, as far as they were
    /// read with its pages. `None` for any other document, whose contents
    /// are its headings.
    pub outline: Option<Bookmarks>,
    /// Whether this stands for a PDF that has not opened yet.
    pub opening: bool,
}

impl Document {
    /// A document of `blocks` that does not know where they came from.
    pub fn new(blocks: Vec<Block>) -> Self {
        Self {
            blocks,
            places: SourceMap::default(),
            outline: None,
            opening: false,
        }
    }

    /// What stands for a PDF that has not opened yet: `note`.
    pub fn opening(note: &str) -> Self {
        Self {
            opening: true,
            ..Self::new(vec![Block::Note(note.to_owned())])
        }
    }

    /// Whether it is that of a PDF: its blocks are its pages.
    pub fn is_pages(&self) -> bool {
        matches!(self.blocks.first(), Some(Block::PdfPage(_)))
    }

    /// Whether it is that of an image file, shown on its own.
    pub fn is_image_file(&self) -> bool {
        matches!(self.blocks.as_slice(), [Block::ImageFile(_)])
    }

    /// Numbers the images of the document by the places that show each, in
    /// the order of the document.
    pub(crate) fn number_images(&mut self) {
        number_blocks(&mut self.blocks, &mut Default::default());
    }

    /// Every block with its path, each before the blocks inside it.
    pub fn blocks(&self) -> Vec<(Vec<usize>, &Block)> {
        fn walk<'a>(block: &'a Block, path: Vec<usize>, out: &mut Vec<(Vec<usize>, &'a Block)>) {
            for (steps, child) in block.children() {
                let path = steps.after(&path);
                out.push((path.clone(), child));
                walk(child, path, out);
            }
        }
        let mut out = Vec::new();
        for (index, block) in self.blocks.iter().enumerate() {
            out.push((vec![index], block));
            walk(block, vec![index], &mut out);
        }
        out
    }
}

/// Where in the source each block of a document was written, by the
/// path of the block.
///
/// A path says where a block is in its document: the number of a top-level
/// block, then the numbers that lead from it to the block, one step into a
/// `<details>`, quote or alert block (the number of the block inside it), or
/// two steps into a list (the number of the item, then the number of the
/// block inside the item). So `[2, 0, 1]` is the second block of the first
/// item of the list that is the third block of the document. A block that
/// is not in the source, such as a note, has no place.
///
/// A document read from another format has a place for each block that
/// starts in its file: a CSV table and a file shown as code take the whole
/// file. The map takes no part in comparing or hashing documents: two
/// documents with the same blocks are equal wherever the blocks were
/// written. The map also has the number of lines of the source.
///
/// A place is all the map holds for a block today. A map from the text of
/// a block to the bytes it came from, for an editor that has to put the
/// cursor on a word, would be another field of [`Place`]; nothing needs it
/// yet.
#[derive(Debug, Clone, Default)]
pub struct SourceMap {
    places: std::collections::BTreeMap<Vec<usize>, Place>,
    /// The number of lines of the source.
    lines: usize,
    /// The number of the first top-level block of the footnotes, when
    /// there are any: the blocks from there on come after the text, but
    /// may be written anywhere in it.
    footnotes: Option<usize>,
}

/// Where one block was written in the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The line the block itself starts on, counting from 1. For an
    /// [`Extent::Inside`] block the bytes start at the larger piece, which
    /// can start on an earlier line.
    pub line: usize,
    /// The bytes of the source it was read from, without the line break
    /// that ends them, unless the block is a whole file.
    pub bytes: std::ops::Range<usize>,
    /// How well the bytes say what the block is.
    pub extent: Extent,
}

impl Place {
    /// The place of a block that is a whole file of `len` bytes, line break
    /// at its end and all.
    pub fn file(len: usize) -> Self {
        Self {
            line: 1,
            bytes: 0..len,
            extent: Extent::File,
        }
    }
}

/// How a [`Place`]'s bytes relate to its block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    /// The bytes are the source of this block and nothing else, except
    /// that the bytes of a `<details>` hold the blocks inside it.
    Exact,
    /// The block was read from part of a larger piece of source, such as
    /// one HTML block that holds several blocks, or a paragraph that
    /// display math splits: the bytes are the whole piece.
    Inside,
    /// The block is the whole file: the bytes are all of it, the line break
    /// at its end and all.
    File,
}

impl SourceMap {
    /// The map of a source of `lines` lines, with no places yet.
    pub(crate) fn of(lines: usize) -> Self {
        Self {
            lines,
            ..Self::default()
        }
    }

    /// The number of lines of the source; a line break at its end starts no
    /// line.
    pub fn lines(&self) -> usize {
        self.lines
    }

    /// Records the place of the block at `path`.
    pub fn insert(&mut self, path: Vec<usize>, place: Place) {
        self.places.insert(path, place);
    }

    /// Records that the top-level blocks from number `first` on are the
    /// footnotes.
    pub(crate) fn footnotes_from(&mut self, first: usize) {
        self.footnotes = Some(first);
    }

    /// Every block that has a place, with its path, in the order of the
    /// paths.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&Vec<usize>, &Place)> {
        self.places.iter()
    }

    /// Where the block at `path` was written, if it is known.
    pub fn get(&self, path: &[usize]) -> Option<&Place> {
        self.places.get(path)
    }

    /// The line the block at `path` starts on, if it is known.
    pub fn line(&self, path: &[usize]) -> Option<usize> {
        self.get(path).map(|place| place.line)
    }

    /// How many bytes of the source the blocks reach: the largest end of
    /// any block's place, as the last block in path order, the footnotes
    /// list, may end early. `None` when no block has a place.
    pub fn source_size(&self) -> Option<usize> {
        self.places.values().map(|place| place.bytes.end).max()
    }

    /// Where the block at `path` was written, or the nearest block above it
    /// when it has no place of its own.
    pub(crate) fn nearest(&self, path: &[usize]) -> Option<&Place> {
        (1..=path.len())
            .rev()
            .find_map(|steps| self.places.get(&path[..steps]))
    }

    /// The byte of the source that the block at `path` starts at, or that
    /// the nearest block above it does when it has no place of its own;
    /// `offset` bytes further in, but not past where the place ends. The
    /// start of the source for a path with none, such as a file's header.
    ///
    /// The rule it holds: going down a document, the start of a block is
    /// never further up than the start of an earlier one; and the
    /// footnotes, which come last in the document but may be written at its
    /// top, are never further up than the end of a block before them.
    ///
    /// For that it is never before where an earlier block starts, and in
    /// the footnotes never before where a block of the text ends.
    pub fn byte_at(&self, path: &[usize], offset: usize) -> Option<usize> {
        match self.nearest(path) {
            Some(place) => {
                let up_to = (Bound::Unbounded, Bound::Included(path));
                let earlier = self.places.range::<[usize], _>(up_to);
                let started = earlier.map(|(_, place)| place.bytes.start).max();
                let text_end = match self.footnotes {
                    Some(first) if path[0] >= first => (self.places)
                        .range::<[usize], _>((
                            Bound::Unbounded,
                            Bound::Excluded([first].as_slice()),
                        ))
                        .map(|(_, place)| place.bytes.end)
                        .max(),
                    _ => None,
                };
                let byte = place.bytes.start.saturating_add(offset);
                Some((byte.min(place.bytes.end)).max(started.max(text_end).unwrap_or(0)))
            }
            None => (!self.places.is_empty()).then_some(0),
        }
    }

    /// The paths that have a place, in order.
    #[cfg(test)]
    pub(crate) fn paths(&self) -> impl Iterator<Item = &Vec<usize>> {
        self.places.keys()
    }
}

impl PartialEq for SourceMap {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for SourceMap {}

/// Hashes nothing, as it takes no part in comparing documents: what is
/// equal hashes alike.
impl std::hash::Hash for SourceMap {
    fn hash<H: std::hash::Hasher>(&self, _: &mut H) {}
}

/// The hash of every block of a document, and of every item of its lists,
/// by path. The hash of a block covers everything inside it, so when a block
/// has the hash it had in another version, nothing inside it has changed.
///
/// It is made by [`Document::hashes`] for one version of a document and not
/// kept in the document, which anyone can change through its public
/// `blocks`: whoever owns a version keeps the table beside it. The values
/// are those of the derived `Hash` with the standard hasher: they are the
/// same for equal blocks wherever they are, and stable within one build of
/// kiri only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hashes {
    blocks: std::collections::BTreeMap<Vec<usize>, u64>,
    /// By the path of the list and the number of the item.
    items: std::collections::BTreeMap<(Vec<usize>, usize), u64>,
}

impl Hashes {
    /// The hash of the block at `path`.
    pub fn block(&self, path: &[usize]) -> Option<u64> {
        self.blocks.get(path).copied()
    }

    /// The hash of item number `item` of the list at `list`.
    pub fn item(&self, list: &[usize], item: usize) -> Option<u64> {
        self.items.get(&(list.to_vec(), item)).copied()
    }
}

#[cfg(test)]
thread_local! {
    /// How many times [`Document::hashes`] ran on this thread, which the
    /// tests of who calls it count.
    static HASHES_MADE: Counter = const { Counter::new() };
}

/// How many times [`Document::hashes`] ran on this thread.
#[cfg(test)]
pub(crate) fn hashes_made() -> usize {
    HASHES_MADE.with(Counter::get)
}

impl Document {
    /// The hash of every block and list item of the document, by path.
    pub fn hashes(&self) -> Hashes {
        #[cfg(test)]
        HASHES_MADE.with(Counter::bump);
        fn hash_of(value: &impl std::hash::Hash) -> u64 {
            use std::hash::Hasher;
            let mut hasher = std::hash::DefaultHasher::new();
            value.hash(&mut hasher);
            hasher.finish()
        }
        let mut hashes = Hashes::default();
        for (path, block) in self.blocks() {
            if let Contents::Items(items) = block.contents() {
                for (index, item) in items.iter().enumerate() {
                    hashes.items.insert((path.clone(), index), hash_of(item));
                }
            }
            hashes.blocks.insert(path, hash_of(block));
        }
        hashes
    }
}

/// One of several files shown one after another, each under a header that
/// names it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct File {
    /// The name the header gives the file, such as its path.
    pub name: String,
    /// Shared, so that another list of the files can hold it without a
    /// copy of the document.
    pub document: Arc<Document>,
}

impl File {
    /// The file `name` that holds `document`.
    pub fn new(name: String, document: Document) -> Self {
        Self {
            name,
            document: document.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Block {
    /// Metadata at the very start of a file, as static site generators
    /// and agent skills write it.
    FrontMatter(FrontMatter),
    Heading {
        level: u8,
        content: Vec<Inline>,
        /// The id the document gives it, as HTML's `id` does; `None` for a
        /// Markdown heading, whose id is made from its text.
        id: Option<String>,
    },
    Paragraph(Vec<Inline>),
    CodeBlock {
        language: Option<String>,
        /// Shared with the text of the document ([`text::Piece`]), which
        /// shows the code as it is: a large file is held once.
        code: Arc<str>,
        /// Whether it is a whole file shown as text, not a block inside a
        /// document: it is then drawn bare, without the box that sets a
        /// block off from the text around it.
        whole_file: bool,
    },
    BlockQuote(Vec<Block>),
    /// A GitHub alert: a quote that starts with `[!NOTE]` or one of the
    /// other kinds.
    Alert {
        kind: AlertKind,
        /// A title written after the kind, in place of the kind's name.
        title: Option<String>,
        blocks: Vec<Block>,
    },
    List(List),
    /// A term and its definitions, as Markdown Extra and Pandoc write them.
    DefinitionList(DefinitionList),
    /// The term of an item of a [`DefinitionList`]: always the first block
    /// of its item, so that the order of paths is the order of reading.
    /// It has no text when the item has no term.
    Term(Vec<Inline>),
    /// HTML's `<details>`: blocks a reader can show or hide, under a
    /// summary that is always shown.
    Details {
        summary: Vec<Inline>,
        blocks: Vec<Block>,
    },
    /// HTML that centres what it holds, such as `<p align="center">`: its
    /// paragraphs, headings and images are centred in the room the block
    /// has, and tables, code blocks, lists and quotes stay where they
    /// would be.
    Centered(Vec<Block>),
    Table(Table),
    ThematicBreak,
    /// Raw HTML, shown as source until there is an HTML backend.
    Html(String),
    /// A note of kiri's own about the document rather than part of it,
    /// such as how many rows of a table were left out, or that it is still
    /// being opened.
    Note(String),
    /// A message of kiri's own that something went wrong, such as why a
    /// file among several cannot be shown. It stands out where a note is
    /// played down.
    Error(String),
    /// A file shown as an image on its own, as large as fits the window
    /// and no larger than its natural size: an image file, or a diagram
    /// file drawn as one. Its pixels come with the file, keyed by its
    /// name, rather than from a URL in a document.
    ImageFile(String),
    /// A page of a PDF, shown as an image on its own as wide as the window
    /// gives it: the page and its size, which the worker's open told. Its
    /// pixels are drawn by the worker, keyed by the document, the page and
    /// the width.
    PdfPage(PdfPage),
}

/// A page of a PDF: its number and its size in points, from the worker's
/// open. The size is whole hundredths of a point, so that a block compares
/// and hashes, as a document's blocks do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PdfPage {
    /// The page's number, the first being 1.
    pub number: usize,
    /// Width and height in hundredths of a point.
    size: (u32, u32),
}

/// A side of `points` in whole hundredths of a point; `as` saturates a size
/// that is absurd or not a number.
fn hundredths(points: f32) -> u32 {
    (f64::from(points) * 100.0).round() as u32
}

/// The size, `width` by `height` points as hayro gives it, that a
/// [`PdfPage`] of it reads back as: rounded to hundredths. The one rounding
/// of a page's size: the box that shows a page and the worker that draws it
/// both take the page's height from it, so that they agree to the pixel.
#[cfg(any(feature = "pdf", test))]
pub(crate) fn rounded_points(width: f32, height: f32) -> (f64, f64) {
    PdfPage::new(0, width, height).points()
}

impl PdfPage {
    /// Page `number` of `width` by `height` points.
    pub fn new(number: usize, width: f32, height: f32) -> Self {
        PdfPage {
            number,
            size: (hundredths(width), hundredths(height)),
        }
    }

    /// Its width and height in points.
    pub fn points(&self) -> (f64, f64) {
        (
            f64::from(self.size.0) / 100.0,
            f64::from(self.size.1) / 100.0,
        )
    }
}

/// What a block holds of other blocks.
#[derive(Debug, Clone, Copy)]
pub enum Contents<'a> {
    None,
    /// A quote, an alert, a `<details>` or a centred wrapper: one path step to each block.
    Blocks(&'a [Block]),
    /// A list: two path steps, the item and the block inside it.
    Items(&'a [ListItem]),
}

/// The path steps from a block to a block inside it, as the
/// [path rule](SourceMap) counts them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Steps {
    One(usize),
    Two(usize, usize),
}

impl Steps {
    /// The path `path` followed by these steps.
    pub fn after(self, path: &[usize]) -> Vec<usize> {
        let mut joined = path.to_vec();
        match self {
            Self::One(a) => joined.push(a),
            Self::Two(a, b) => joined.extend([a, b]),
        }
        joined
    }
}

/// The text a block has of its own, from [`Block::own`].
#[derive(Debug, Clone, Copy)]
pub enum Own<'a> {
    /// The inlines of a heading, a paragraph or a term.
    Content(&'a [Inline]),
    /// The summary of a `<details>`.
    Summary(&'a [Inline]),
    /// The code of a code block, shared with the document.
    Code(&'a Arc<str>),
    /// The source of an HTML block, or of front matter shown as source.
    Source(&'a str),
    /// The title the author wrote on an alert.
    Title(&'a str),
}

impl Block {
    /// What this block holds of other blocks. This is the only place that
    /// says which kinds of block hold others, so a new kind does not
    /// compile until it is decided here.
    pub fn contents(&self) -> Contents<'_> {
        match self {
            Self::BlockQuote(blocks)
            | Self::Alert { blocks, .. }
            | Self::Details { blocks, .. }
            | Self::Centered(blocks) => Contents::Blocks(blocks),
            Self::List(list) => Contents::Items(&list.items),
            Self::DefinitionList(list) => Contents::Items(&list.items),
            Self::FrontMatter(_)
            | Self::Heading { .. }
            | Self::Paragraph(_)
            | Self::Term(_)
            | Self::CodeBlock { .. }
            | Self::Table(_)
            | Self::ThematicBreak
            | Self::Html(_)
            | Self::Note(_)
            | Self::Error(_)
            | Self::ImageFile(_)
            | Self::PdfPage(_) => Contents::None,
        }
    }

    /// Each block directly inside this one, with the path steps from this
    /// block to it.
    pub fn children(&self) -> impl Iterator<Item = (Steps, &Block)> {
        let (blocks, items): (&[Block], &[ListItem]) = match self.contents() {
            Contents::None => (&[], &[]),
            Contents::Blocks(blocks) => (blocks, &[]),
            Contents::Items(items) => (&[], items),
        };
        let direct = blocks
            .iter()
            .enumerate()
            .map(|(index, block)| (Steps::One(index), block));
        let in_items = items.iter().enumerate().flat_map(|(item, list_item)| {
            (list_item.blocks.iter().enumerate())
                .map(move |(index, block)| (Steps::Two(item, index), block))
        });
        direct.chain(in_items)
    }

    /// Whether a block is of the document. A message that a file could not
    /// be shown, a file shown alone and a page of a PDF are not: they are
    /// kiri's own. A
    /// `Note` is of the document, though kiri writes it too: it is a remark
    /// on the document, such as the rows a capped table leaves out
    /// (`parse/csv.rs:197`), and reading mode lays it out.
    pub fn is_of_document(&self) -> bool {
        !matches!(self, Self::Error(_) | Self::ImageFile(_) | Self::PdfPage(_))
    }

    /// Whether its code can be copied, which the layouts show as a box: a
    /// code block with a line that is not blank. A whole file shown as code
    /// is no block, and whether a diagram's picture stands in the place of
    /// its code is the layout's to know.
    pub(crate) fn copyable(&self) -> bool {
        self.code_to_copy().is_some_and(|whole_file| !whole_file)
    }

    /// Whether there is code here to copy, a code block or a whole file with
    /// a line that is not blank: `Some` of whether it is a whole file.
    pub(crate) fn code_to_copy(&self) -> Option<bool> {
        let Self::CodeBlock {
            code, whole_file, ..
        } = self
        else {
            return None;
        };
        (code.lines().any(|line| !line.trim().is_empty())).then_some(*whole_file)
    }

    /// The text a block has of its own, and which kind of text it is: the
    /// one place that says it, so a new kind does not compile until it is
    /// decided here. The cells of a table and the leaves of front matter
    /// that is shown as a map are not here: their grid numbers them.
    pub fn own(&self) -> Option<Own<'_>> {
        match self {
            Self::Heading { content, .. } | Self::Paragraph(content) | Self::Term(content) => {
                Some(Own::Content(content))
            }
            Self::Details { summary, .. } => Some(Own::Summary(summary)),
            Self::CodeBlock { code, .. } => Some(Own::Code(code)),
            Self::Html(source) => Some(Own::Source(source)),
            Self::Alert { title, .. } => title.as_deref().map(Own::Title),
            Self::FrontMatter(front_matter) => match front_matter_texts(front_matter) {
                FrontMatterTexts::Source => Some(Own::Source(&front_matter.source)),
                FrontMatterTexts::None | FrontMatterTexts::Leaves(_) => None,
            },
            Self::Table(_)
            | Self::BlockQuote(_)
            | Self::Centered(_)
            | Self::List(_)
            | Self::DefinitionList(_)
            | Self::ThematicBreak
            | Self::Note(_)
            | Self::Error(_)
            | Self::ImageFile(_)
            | Self::PdfPage(_) => None,
        }
    }

    /// The runs of inlines directly in this block and in the blocks inside
    /// it, in the order they are shown: a paragraph's, a heading's, a
    /// summary's and a table's cells'.
    pub fn inline_runs(&self) -> Vec<&[Inline]> {
        let own: Vec<&[Inline]> = match (self, self.own()) {
            (_, Some(Own::Content(inlines) | Own::Summary(inlines))) => vec![inlines],
            (Self::Table(table), _) => table.parsed_inlines().into_iter().flatten().collect(),
            _ => Vec::new(),
        };
        (own.into_iter())
            .chain(self.children().flat_map(|(_, child)| child.inline_runs()))
            .collect()
    }

    /// Whether a centred wrapper centres this block: a paragraph (its lines
    /// and its picture), a heading, or a code block, which is centred when
    /// it is drawn as a diagram. A table, a list, a quote and the rest are
    /// drawn where they would be, and the blocks in them as they would be.
    pub fn is_centred_in_wrapper(&self) -> bool {
        matches!(
            self,
            Self::Paragraph(_) | Self::Heading { .. } | Self::CodeBlock { .. }
        )
    }
}

/// What the texts of front matter are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrontMatterTexts<'a> {
    /// None: the source is empty or only white space.
    None,
    /// Its keys and values, as the leaves of its grid.
    Leaves(&'a [(String, Value)]),
    /// Its source: another language, content that does not parse, or
    /// content that is not a map.
    Source,
}

/// What the texts of `front_matter` are, however it is shown: shown as code
/// it shows the source in place of its leaves, but those are still what its
/// texts are.
pub fn front_matter_texts(front_matter: &FrontMatter) -> FrontMatterTexts<'_> {
    if front_matter.source.trim().is_empty() {
        return FrontMatterTexts::None;
    }
    match &front_matter.value {
        Some(Ok(Value::Map(entries))) => FrontMatterTexts::Leaves(entries),
        _ => FrontMatterTexts::Source,
    }
}

#[cfg(test)]
impl Block {
    /// What kind of block this is, in words, for the names of tests' failures.
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Block::FrontMatter(_) => "front matter",
            Block::Heading { .. } => "heading",
            Block::Paragraph(_) => "paragraph",
            Block::CodeBlock { .. } => "code block",
            Block::BlockQuote(_) => "quote",
            Block::Alert { .. } => "alert",
            Block::List(_) => "list",
            Block::DefinitionList(_) => "definition list",
            Block::Term(_) => "term",
            Block::Details { .. } => "details",
            Block::Centered(_) => "centred",
            Block::Table(_) => "table",
            Block::ThematicBreak => "rule",
            Block::Html(_) => "html",
            Block::Note(_) => "note",
            Block::Error(_) => "error",
            Block::ImageFile(_) => "image file",
            Block::PdfPage(_) => "PDF page",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FrontMatter {
    /// `yaml`, `toml` or `json` from the delimiter, or the language
    /// written after it, as in `---php`.
    pub language: String,
    /// The text between the delimiter lines, each line ending in `\n`.
    pub source: String,
    /// What YAML, TOML or JSON source holds, or why it could not be read;
    /// `None` for other languages.
    pub value: Option<Result<Value, FrontMatterError>>,
}

/// Why front matter could not be read.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FrontMatterError {
    /// The line of the file the parser stopped at, counting from 1, when
    /// the parser tells.
    pub line: Option<usize>,
    /// The parser's message, without a position.
    pub message: String,
}

impl std::fmt::Display for FrontMatterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.line {
            Some(line) => write!(f, "front matter, line {line}: {}", self.message),
            None => write!(f, "front matter: {}", self.message),
        }
    }
}

/// A value in front matter, whatever format it was written in.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Value {
    String(String),
    /// A number as its format gives it, such as `1.10` in YAML.
    Number(String),
    Bool(bool),
    Null,
    List(Vec<Value>),
    /// Keys and their values in the order the source gives them.
    Map(Vec<(String, Value)>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AlertKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl AlertKind {
    /// The title GitHub gives an alert of this kind.
    pub fn name(self) -> &'static str {
        match self {
            Self::Note => "Note",
            Self::Tip => "Tip",
            Self::Important => "Important",
            Self::Warning => "Warning",
            Self::Caution => "Caution",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct List {
    /// First number of an ordered list; `None` for a bullet list.
    pub start: Option<u64>,
    /// Tight lists have no blank lines between items.
    pub tight: bool,
    /// Whether this is the list of a document's footnotes, which numbers
    /// its notes in brackets, as `[1]`, and not as `1.`, and which reading
    /// mode sets smaller.
    pub footnotes: bool,
    pub items: Vec<ListItem>,
}

impl List {
    /// The number shown before the item `index` of an ordered list: `3.`,
    /// or `[3]` for the list of footnotes; `None` for a bullet list.
    pub fn number(&self, index: usize) -> Option<String> {
        let number = self.start? + index as u64;
        Some(match self.footnotes {
            true => format!("[{number}]"),
            false => format!("{number}."),
        })
    }
}

/// A list of terms, each with its definitions.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DefinitionList {
    /// Whether the entries follow one another with no blank row: every
    /// item is tight, as comrak's flag has it. An item is loose when a blank
    /// line stands between its term and its definition, or when one of
    /// its definitions has two blocks. A blank line before each term is needed
    /// in Markdown either way, and does not matter here.
    pub tight: bool,
    /// One item for each term. The first block of an item is always a
    /// `Block::Term` (empty when there is no term), then the blocks of all
    /// the definitions of the term, one after the other: a browser draws
    /// two `dd` under a `dt` as it draws one with both bodies. `checked`
    /// is `None`.
    pub items: Vec<ListItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ListItem {
    /// `Some` for task list items: whether the box is ticked.
    pub checked: Option<bool>,
    pub blocks: Vec<Block>,
}

/// A table: its header row, if it has one, and the rows below it. Its cells
/// are reached through [`Table::header`] and [`Table::rows`], by a range of
/// rows, so that a table need not hold them all.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Table {
    pub alignments: Vec<Alignment>,
    cells: Cells,
}

/// Where the cells of a table are.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Cells {
    /// Parsed up front, as those of a Markdown or an HTML table: each holds
    /// blocks. A table with no header row has `None` for it.
    Parsed {
        header: Option<Vec<TableCell>>,
        rows: Vec<Vec<TableCell>>,
    },
    /// Made from the source of a CSV or TSV file when they are asked for,
    /// the header from its first row: each is plain text. Equality and the
    /// hash are of the source, not of the cells.
    Source(SourceRows),
}

/// A cell of a parsed table: the blocks it holds, in the order the document
/// has them. A Markdown cell is one paragraph. How the blocks show in a cell
/// is for the grid to say (`grid.rs`), not for the model.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct TableCell {
    blocks: Vec<Block>,
}

impl TableCell {
    /// The cell that holds `blocks`.
    pub fn new(blocks: Vec<Block>) -> Self {
        Self { blocks }
    }

    /// A Markdown cell: one paragraph of `inlines`, also when there are none.
    pub fn paragraph(inlines: Vec<Inline>) -> Self {
        Self::new(vec![Block::Paragraph(inlines)])
    }

    /// The blocks the cell holds.
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// The runs of inlines in the cell, in the order they are shown: what
    /// the images of a cell and the facts about its text are found in.
    pub fn inlines(&self) -> Vec<&[Inline]> {
        self.blocks.iter().flat_map(Block::inline_runs).collect()
    }

    /// How many texts the cell has among those of its table: one for each
    /// paragraph and heading and each item of a list (and one for an item's
    /// marker when its first block is not a paragraph or a heading), and one
    /// for a cell with none, which shows an empty text as the cell of a
    /// Markdown table with nothing in it does. The grid makes a leaf of each,
    /// in the same order.
    pub fn texts(&self) -> usize {
        match self.blocks.as_slice() {
            // The common cell: one text.
            [] | [Block::Paragraph(_)] => 1,
            blocks => blocks.iter().map(block_texts).sum::<usize>().max(1),
        }
    }

    /// The one run of inlines of a cell that is one paragraph, as a Markdown
    /// cell is, found without making a list of runs.
    fn lone_paragraph(&self) -> Option<&[Inline]> {
        match self.blocks.as_slice() {
            [Block::Paragraph(inlines)] => Some(inlines),
            _ => None,
        }
    }

    /// The inlines of the cell as one run, its paragraphs one after another.
    fn joined(&self) -> Vec<Inline> {
        self.inlines().concat()
    }
}

impl Table {
    /// The table of `header` and `rows`, each cell its inlines, as a
    /// Markdown cell is: one paragraph.
    pub fn new(
        alignments: Vec<Alignment>,
        header: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    ) -> Self {
        Self::of_cells(
            alignments,
            Some(paragraphs(header)),
            rows.into_iter().map(paragraphs).collect(),
        )
    }

    /// The table of `rows`, none of them a header row: as an HTML table
    /// with no `<th>` and no `<thead>` is. All its rows are body rows, so
    /// [`Table::header`] has no cells, and the first text is that of the
    /// first cell of the first row. Each cell is its inlines.
    #[cfg(test)]
    pub fn headerless(alignments: Vec<Alignment>, rows: Vec<Vec<Vec<Inline>>>) -> Self {
        Self::of_cells(alignments, None, rows.into_iter().map(paragraphs).collect())
    }

    /// The table of `header`, if it has one, and `rows`, each cell the
    /// blocks it holds.
    pub fn of_cells(
        alignments: Vec<Alignment>,
        header: Option<Vec<TableCell>>,
        rows: Vec<Vec<TableCell>>,
    ) -> Self {
        Self {
            alignments,
            cells: Cells::Parsed { header, rows },
        }
    }

    /// Whether the table has a header row. A table of a source always has.
    pub fn has_header(&self) -> bool {
        !matches!(&self.cells, Cells::Parsed { header: None, .. })
    }

    /// The table of the rows of a CSV or TSV file, the first its header,
    /// which makes its cells only when they are asked for.
    pub fn from_source(alignments: Vec<Alignment>, rows: SourceRows) -> Self {
        Self {
            alignments,
            cells: Cells::Source(rows),
        }
    }

    /// The cells of the header row as inlines: made, for a table of a source;
    /// none for a table with no header row. A parsed cell gives the inlines
    /// of all its blocks in one run, with no space between the blocks, a copy
    /// that the tests use; the grid reads a parsed table's cells as blocks.
    pub fn header(&self) -> Cow<'_, [Vec<Inline>]> {
        match &self.cells {
            Cells::Parsed { header, .. } => {
                let header = header.iter().flatten();
                Cow::Owned(header.map(TableCell::joined).collect())
            }
            Cells::Source(rows) => Cow::Owned(rows.cells(0..1).pop().unwrap_or_default()),
        }
    }

    /// How many rows there are below the header.
    pub fn row_count(&self) -> usize {
        match &self.cells {
            Cells::Parsed { rows, .. } => rows.len(),
            Cells::Source(rows) => rows.len() - 1,
        }
    }

    /// How many cells the table has, the header's with them: those of a table
    /// of a source are as many as its columns in each row.
    pub fn cell_count(&self) -> usize {
        match &self.cells {
            Cells::Parsed { header, rows } => {
                header.as_ref().map_or(0, Vec::len) + rows.iter().map(Vec::len).sum::<usize>()
            }
            Cells::Source(rows) => rows.len() * rows.columns(),
        }
    }

    /// The cells of the rows `range` below the header as inlines, counted
    /// from 0; a range past the last row is cut at it. A table of a source
    /// makes them, reading the source of those rows only. A parsed cell
    /// gives its inlines as [`Table::header`] does.
    pub fn rows(&self, range: Range<usize>) -> Cow<'_, [Vec<Vec<Inline>>]> {
        let end = range.end.min(self.row_count());
        let range = range.start.min(end)..end;
        match &self.cells {
            Cells::Parsed { rows, .. } => Cow::Owned(
                (rows[range].iter())
                    .map(|row| row.iter().map(TableCell::joined).collect())
                    .collect(),
            ),
            Cells::Source(rows) => Cow::Owned(rows.cells(range.start + 1..range.end + 1)),
        }
    }

    /// The cells of the header row, when the table is parsed and has one.
    pub fn header_cells(&self) -> Option<&[TableCell]> {
        match &self.cells {
            Cells::Parsed { header, .. } => header.as_deref(),
            Cells::Source(_) => None,
        }
    }

    /// The cells of the body rows `range` of a parsed table, a range past
    /// the last row cut at it; `None` for a table of a source.
    pub fn body_cells(&self, range: Range<usize>) -> Option<&[Vec<TableCell>]> {
        let Cells::Parsed { rows, .. } = &self.cells else {
            return None;
        };
        let end = range.end.min(rows.len());
        Some(&rows[range.start.min(end)..end])
    }

    /// The runs of inlines in every cell, the header's first and then a row
    /// at a time, when the table holds them parsed, so that they may hold
    /// more than text, such as a link or an image. `None` for a table of a
    /// source, whose cells are only text.
    pub fn parsed_inlines(&self) -> Option<impl Iterator<Item = &[Inline]>> {
        match &self.cells {
            Cells::Parsed { header, rows } => {
                let header = header.iter().flatten();
                let cells = header.chain(rows.iter().flatten());
                // A cell of one paragraph, nearly every cell, makes no list.
                Some(cells.flat_map(|cell| {
                    let lone = cell.lone_paragraph();
                    let others = match lone {
                        Some(_) => Vec::new(),
                        None => cell.inlines(),
                    };
                    lone.into_iter().chain(others)
                }))
            }
            Cells::Source(_) => None,
        }
    }

    /// The table as a capped view shows it, when that leaves rows out: its
    /// first rows, as many as print mode and reading mode show, with
    /// their cells numbered as in the whole table.
    pub fn capped(&self) -> Option<Self> {
        let rows = self.source()?.capped()?;
        let alignments = self.alignments[..rows.columns()].to_vec();
        Some(Self::from_source(alignments, rows))
    }

    /// The number among the texts of the table of the first cell of the
    /// body row `row`, counted from 0 below the header.
    pub fn first_text(&self, row: usize) -> usize {
        match &self.cells {
            Cells::Parsed { header, rows } => {
                let texts = |cells: &[TableCell]| cells.iter().map(TableCell::texts).sum::<usize>();
                texts(header.as_deref().unwrap_or_default())
                    + rows[..row.min(rows.len())]
                        .iter()
                        .map(|cells| texts(cells))
                        .sum::<usize>()
            }
            Cells::Source(rows) => rows.first_text(row + 1),
        }
    }

    /// The rows of the source the table is of, when it is of one.
    pub fn source(&self) -> Option<&SourceRows> {
        match &self.cells {
            Cells::Parsed { .. } => None,
            Cells::Source(rows) => Some(rows),
        }
    }
}

/// How many texts the block `block` has in a cell, as [`TableCell::texts`]
/// counts: the blocks that a cell does not show have none, and a centred
/// block has those of the blocks it holds.
fn block_texts(block: &Block) -> usize {
    match block {
        Block::Paragraph(_) | Block::Heading { .. } => 1,
        Block::Centered(blocks) => blocks.iter().map(block_texts).sum(),
        Block::List(list) => (list.items.iter())
            .map(|item| {
                let marked = matches!(
                    item.blocks.first(),
                    Some(Block::Paragraph(_) | Block::Heading { .. })
                );
                let blocks: usize = item.blocks.iter().map(block_texts).sum();
                // An item with no first line of its own has its marker as one.
                blocks + usize::from(!marked)
            })
            .sum(),
        _ => 0,
    }
}

/// `cells`, each its inlines, as the cells of a table: one paragraph each.
fn paragraphs(cells: Vec<Vec<Inline>>) -> Vec<TableCell> {
    cells.into_iter().map(TableCell::paragraph).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Alignment {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Inline {
    Text(String),
    Code(String),
    Emphasis(Vec<Inline>),
    Strong(Vec<Inline>),
    Strikethrough(Vec<Inline>),
    /// Keyboard input, such as a key to press: HTML's `<kbd>`.
    Kbd(Vec<Inline>),
    /// Text marked as relevant, as a highlighter would: HTML's `<mark>`.
    Mark(Vec<Inline>),
    /// Text set low and small, as in H₂O: HTML's `<sub>`.
    Subscript(Vec<Inline>),
    /// Text set high and small, as in x²: HTML's `<sup>`.
    Superscript(Vec<Inline>),
    /// Underlined text: HTML's `<u>`.
    Underline(Vec<Inline>),
    Link {
        url: String,
        /// The title written after the address: `[a](u "title")`.
        title: Option<String>,
        content: Vec<Inline>,
    },
    Image(Image),
    /// A formula in the middle of text, as `$x^2$` writes one.
    Formula {
        /// The formula, as LaTeX.
        source: String,
        /// What the source reads as without math, as Markdown: what a
        /// backend that cannot draw formulas shows.
        written: Vec<Inline>,
    },
    /// A line break in the source that renders as a space.
    SoftBreak,
    LineBreak,
    Html(String),
    /// A place in the text that a link can go to by its id, drawn as
    /// nothing and with no text: where a footnote or its reference is.
    Anchor(String),
}

#[derive(Debug, Clone)]
pub struct Image {
    pub url: String,
    pub alt: Vec<Inline>,
    /// The size the document asks for, as HTML's `width` and `height`
    /// give it. `None` leaves it to the image.
    pub width: Option<Length>,
    pub height: Option<Length>,
    /// Which of the places that show `url` this is, counting from 0, as
    /// [`Document::number_images`] gives it. It takes no part in comparing
    /// or hashing: an image is the same image wherever it is.
    pub copy: u16,
}

impl Image {
    /// What the image is, without which of its places this one is.
    fn what(&self) -> (&str, &[Inline], Option<Length>, Option<Length>) {
        (&self.url, &self.alt, self.width, self.height)
    }
}

impl PartialEq for Image {
    fn eq(&self, other: &Self) -> bool {
        self.what() == other.what()
    }
}

impl Eq for Image {}

impl std::hash::Hash for Image {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.what().hash(state);
    }
}

/// The images of `blocks`, each numbered by how many places before it, as
/// `seen` counts them by address, show the same one.
fn number_blocks(blocks: &mut [Block], seen: &mut std::collections::HashMap<String, u16>) {
    for block in blocks {
        match block {
            Block::Heading { content, .. } | Block::Paragraph(content) | Block::Term(content) => {
                number_inlines(content, seen)
            }
            Block::BlockQuote(blocks) | Block::Alert { blocks, .. } | Block::Centered(blocks) => {
                number_blocks(blocks, seen)
            }
            Block::Details { summary, blocks } => {
                number_inlines(summary, seen);
                number_blocks(blocks, seen);
            }
            Block::List(List { items, .. })
            | Block::DefinitionList(DefinitionList { items, .. }) => {
                for item in items {
                    number_blocks(&mut item.blocks, seen);
                }
            }
            Block::Table(table) => {
                // The rows of a CSV have no images.
                if let Cells::Parsed { header, rows } = &mut table.cells {
                    for cell in header.iter_mut().chain(rows).flatten() {
                        number_blocks(&mut cell.blocks, seen);
                    }
                }
            }
            Block::FrontMatter(_)
            | Block::CodeBlock { .. }
            | Block::ThematicBreak
            | Block::Html(_)
            | Block::Note(_)
            | Block::Error(_)
            | Block::ImageFile(_)
            | Block::PdfPage(_) => {}
        }
    }
}

/// [`number_blocks`] for the images of `inlines`.
fn number_inlines(inlines: &mut [Inline], seen: &mut std::collections::HashMap<String, u16>) {
    for inline in inlines {
        match inline {
            Inline::Image(image) => {
                let places = seen.entry(image.url.clone()).or_default();
                image.copy = *places;
                *places = places.saturating_add(1);
            }
            Inline::Emphasis(content)
            | Inline::Strong(content)
            | Inline::Strikethrough(content)
            | Inline::Kbd(content)
            | Inline::Mark(content)
            | Inline::Subscript(content)
            | Inline::Superscript(content)
            | Inline::Underline(content)
            | Inline::Link { content, .. } => number_inlines(content, seen),
            Inline::Text(_)
            | Inline::Code(_)
            | Inline::Formula { .. }
            | Inline::SoftBreak
            | Inline::LineBreak
            | Inline::Html(_)
            | Inline::Anchor(_) => {}
        }
    }
}

/// A length as HTML gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Length {
    /// CSS pixels.
    Pixels(u32),
    /// A percentage of the width there is, as a browser takes it of the
    /// block around the image.
    Percent(u32),
}

impl Inline {
    /// The image that `content`, a paragraph, consists of: an image alone,
    /// or alone inside a link, with the anchors before or after it, which
    /// draw nothing. A backend that can draw images shows such a
    /// paragraph as the image itself; images anywhere else are part of the
    /// text.
    pub fn lone_image(content: &[Inline]) -> Option<&Image> {
        match Self::after_anchors(content) {
            [Inline::Image(image)] => Some(image),
            [Inline::Link { content, .. }] => match content.as_slice() {
                [Inline::Image(image)] => Some(image),
                _ => None,
            },
            _ => None,
        }
    }

    /// The image that `content` consists of, as [`Inline::lone_image`]
    /// finds it, and where the link around it goes, if there is one.
    pub fn lone_linked_image(content: &[Inline]) -> Option<(&Image, Option<&str>)> {
        match Self::after_anchors(content) {
            [Inline::Link { url, content, .. }] => {
                Self::lone_image(content).map(|image| (image, Some(url.as_str())))
            }
            _ => Self::lone_image(content).map(|image| (image, None)),
        }
    }

    /// `content` from its first inline that is no anchor to its last: the
    /// anchors at either end draw nothing, and a paragraph of only an image
    /// may have been given the places of an anchor line before or after it.
    fn after_anchors(content: &[Inline]) -> &[Inline] {
        let is_anchor = |inline: &Inline| matches!(inline, Inline::Anchor(_));
        let start = content.iter().position(|inline| !is_anchor(inline));
        let end = content.iter().rposition(|inline| !is_anchor(inline));
        match (start, end) {
            (Some(start), Some(end)) => &content[start..=end],
            _ => &[],
        }
    }
}

impl Value {
    /// The deepest table front matter shows: the top table is level 1, a
    /// table in one of its cells level 2. Values nested deeper show as
    /// YAML-like text.
    pub const TABLE_LEVELS: usize = 3;

    /// A value that is not a list or a map as text: strings as written,
    /// null as nothing.
    pub fn scalar(&self) -> Option<&str> {
        match self {
            Value::String(text) | Value::Number(text) => Some(text),
            Value::Bool(true) => Some("true"),
            Value::Bool(false) => Some("false"),
            Value::Null => Some(""),
            Value::List(_) | Value::Map(_) => None,
        }
    }

    pub fn is_scalar(&self) -> bool {
        self.scalar().is_some()
    }

    /// A list or a map as YAML in block style: kiri's own rendering of its
    /// tree, whatever format the front matter was written in.
    pub fn yaml(&self) -> String {
        let mut out = String::new();
        write_yaml(self, 0, &mut out);
        out
    }
}

fn is_empty_collection(value: &Value) -> bool {
    match value {
        Value::Map(entries) => entries.is_empty(),
        Value::List(items) => items.is_empty(),
        _ => false,
    }
}

/// Writes a list or a map as YAML in block style, indented by `indent`
/// spaces: kiri's own rendering of its tree, whatever format the front
/// matter was written in.
fn write_yaml(value: &Value, indent: usize, out: &mut String) {
    let pad = " ".repeat(indent);
    match value {
        Value::Map(entries) => {
            for (key, value) in entries {
                out.push_str(&format!("{pad}{key}:"));
                write_nested(value, indent, out);
            }
        }
        Value::List(items) => {
            for item in items {
                match item {
                    // A list or a map starts after the item's dash.
                    Value::Map(_) | Value::List(_) if !is_empty_collection(item) => {
                        write_item(item, indent, out);
                    }
                    item => {
                        out.push_str(&format!("{pad}-"));
                        write_nested(item, indent, out);
                    }
                }
            }
        }
        scalar => write_scalar(scalar, indent, out),
    }
}

/// Writes a list or a map that is an item of a list at `indent`, its
/// first line after the item's dash.
fn write_item(item: &Value, indent: usize, out: &mut String) {
    let mut nested = String::new();
    write_yaml(item, indent + 2, &mut nested);
    out.push_str(&format!(
        "{}- {}",
        " ".repeat(indent),
        &nested[indent + 2..]
    ));
}

/// Writes `value` after a key or a dash at `indent`: a scalar on the same
/// line, a list or a map indented under it. An empty list or map shows as
/// `[]` or `{}`.
fn write_nested(value: &Value, indent: usize, out: &mut String) {
    match value {
        Value::Map(entries) if entries.is_empty() => out.push_str(" {}\n"),
        Value::List(items) if items.is_empty() => out.push_str(" []\n"),
        Value::Map(_) | Value::List(_) => {
            out.push('\n');
            write_yaml(value, indent + 2, out);
        }
        scalar => write_scalar(scalar, indent + 2, out),
    }
}

/// Writes a scalar after `: ` or `- `, ending its line; null leaves the
/// line empty. A string of several lines is a literal block indented by
/// `indent`.
fn write_scalar(value: &Value, indent: usize, out: &mut String) {
    let text = value.scalar().unwrap_or_default();
    if text.trim_end_matches('\n').contains('\n') {
        out.push_str(" |\n");
        for line in text.lines() {
            out.push_str(&format!("{}{line}\n", " ".repeat(indent)));
        }
    } else if text.is_empty() {
        out.push('\n');
    } else {
        out.push_str(&format!(" {}\n", text.trim_end_matches('\n')));
    }
}

#[cfg(test)]
mod props;

#[cfg(test)]
mod tests {
    use std::hash::{DefaultHasher, Hash, Hasher};

    use super::*;
    use crate::typeset::text;

    fn hash_of(document: &Document) -> u64 {
        let mut hasher = DefaultHasher::new();
        document.hash(&mut hasher);
        hasher.finish()
    }

    fn texts(cells: &[&str]) -> Vec<Vec<Inline>> {
        (cells.iter())
            .map(|cell| vec![Inline::Text((*cell).to_owned())])
            .collect()
    }

    #[test]
    fn a_headerless_table_has_no_header_and_all_its_rows_are_body_rows() {
        let rows = vec![texts(&["a", "b"]), texts(&["c"]), texts(&["d", "e"])];
        let table = Table::headerless(vec![Alignment::Left; 2], rows.clone());
        assert!(!table.has_header());
        assert!(table.header().is_empty());
        assert_eq!(table.row_count(), 3);
        assert_eq!(table.rows(0..3).into_owned(), rows);
        assert_eq!(table.rows(1..2).into_owned(), rows[1..2]);
        // The first cell of each row among the texts, from 0: no header
        // takes the first numbers.
        let firsts: Vec<usize> = (0..=3).map(|row| table.first_text(row)).collect();
        assert_eq!(firsts, [0, 2, 3, 5]);
        assert_eq!(table.parsed_inlines().map(Iterator::count), Some(5));
    }

    #[test]
    fn a_table_with_a_header_row_has_it_apart_from_its_rows() {
        let table = Table::new(
            vec![Alignment::Left; 2],
            texts(&["a", "b"]),
            vec![texts(&["c", "d"])],
        );
        assert!(table.has_header());
        assert_eq!(table.header().len(), 2);
        assert_eq!(table.row_count(), 1);
        assert_eq!((table.first_text(0), table.first_text(1)), (2, 4));
    }

    #[test]
    fn a_document_hashes_by_its_blocks_and_not_by_its_line_table() {
        let blocks = || vec![Block::Paragraph(vec![Inline::Text("one".into())])];
        let plain = Document::new(blocks());
        let mut placed = Document::new(blocks());
        placed.places.insert(vec![0], Place::file(7));
        assert_eq!(hash_of(&plain), hash_of(&placed));
        let other = Document::new(vec![Block::Paragraph(vec![Inline::Text("two".into())])]);
        assert_ne!(hash_of(&plain), hash_of(&other));
    }

    fn paragraph(text: &str) -> Block {
        Block::Paragraph(vec![Inline::Text(text.into())])
    }

    fn hash_value<T: Hash>(value: &T) -> u64 {
        let mut hasher = DefaultHasher::new();
        value.hash(&mut hasher);
        hasher.finish()
    }

    fn fixture_documents() -> Vec<(std::path::PathBuf, Document)> {
        crate::testing::documents()
            .into_iter()
            .map(|path| {
                let source = std::fs::read_to_string(&path).unwrap();
                (path, crate::typeset::parse::parse(&source))
            })
            .collect()
    }

    #[test]
    fn every_block_and_every_list_item_of_the_fixtures_has_the_hash_of_its_own() {
        let mut items = 0;
        for (path, document) in fixture_documents() {
            let hashes = document.hashes();
            for (at, block) in document.blocks() {
                let name = format!("{} at {at:?}", path.display());
                assert_eq!(hashes.block(&at), Some(hash_value(block)), "{name}");
                if let Contents::Items(in_block) = block.contents() {
                    for (index, item) in in_block.iter().enumerate() {
                        assert_eq!(hashes.item(&at, index), Some(hash_value(item)), "{name}");
                        items += 1;
                    }
                }
            }
        }
        assert!(items > 20, "{items}");
    }

    #[test]
    fn the_same_block_has_the_same_hash_anywhere_and_wherever_it_was_written() {
        let mut placed = Document::new(vec![paragraph("x"), paragraph("a")]);
        placed.places.insert(vec![1], Place::file(99));
        let elsewhere = Document::new(vec![paragraph("a")]);
        assert_eq!(placed.hashes().block(&[1]), elsewhere.hashes().block(&[0]),);
        assert_ne!(placed.hashes().block(&[0]), placed.hashes().block(&[1]));
    }

    #[test]
    fn a_change_inside_a_block_changes_it_and_what_holds_it_and_nothing_else() {
        let build = |inner: &str| {
            Document::new(vec![
                paragraph("before"),
                Block::BlockQuote(vec![
                    paragraph("sibling"),
                    list(vec![
                        item(vec![paragraph(inner)]),
                        item(vec![paragraph("o")]),
                    ]),
                ]),
                paragraph("after"),
            ])
        };
        let (old, new) = (build("one").hashes(), build("two").hashes());
        let changed = |path: &[usize]| old.block(path) != new.block(path);
        // The paragraph, its list, the quote around them.
        assert!(changed(&[1, 1, 0, 0]) && changed(&[1, 1]) && changed(&[1]));
        // Not the sibling, the other item, or the blocks around the quote.
        assert!(!changed(&[1, 0]) && !changed(&[0]) && !changed(&[2]));
        assert!(!changed(&[1, 1, 1, 0]));
        assert_ne!(old.item(&[1, 1], 0), new.item(&[1, 1], 0));
        assert_eq!(old.item(&[1, 1], 1), new.item(&[1, 1], 1));
    }

    #[test]
    fn block_answers_for_blocks_only_and_item_for_items_only() {
        let document = Document::new(vec![list(vec![item(vec![paragraph("a")])])]);
        let hashes = document.hashes();
        // `[0, 0]` is the first item of the list, not a block.
        assert_eq!(hashes.block(&[0, 0]), None);
        assert!(hashes.block(&[0, 0, 0]).is_some());
        assert!(hashes.item(&[0], 0).is_some());
        // `[0]` is a block, and not an item of anything.
        assert_eq!(hashes.item(&[], 0), None);
        assert_eq!(hashes.item(&[0, 0, 0], 0), None);
        assert_eq!(hashes.item(&[0], 1), None);
    }

    fn item(blocks: Vec<Block>) -> ListItem {
        ListItem {
            checked: None,
            blocks,
        }
    }

    fn list(items: Vec<ListItem>) -> Block {
        Block::List(List {
            start: None,
            tight: true,
            footnotes: false,
            items,
        })
    }

    #[test]
    fn a_centred_wrapper_centres_a_paragraph_a_heading_and_a_code_block_only() {
        let centred = [
            paragraph("t"),
            Block::Heading {
                level: 2,
                content: vec![Inline::Text("t".into())],
                id: None,
            },
            Block::CodeBlock {
                language: None,
                code: "c".into(),
                whole_file: false,
            },
        ];
        for block in &centred {
            assert!(block.is_centred_in_wrapper(), "{}", block.kind());
        }
        let list = List {
            start: None,
            tight: true,
            footnotes: false,
            items: Vec::new(),
        };
        let others = [
            Block::List(list),
            Block::BlockQuote(vec![paragraph("t")]),
            Block::Centered(vec![paragraph("t")]),
            Block::Details {
                summary: vec![Inline::Text("s".into())],
                blocks: vec![paragraph("t")],
            },
            Block::ThematicBreak,
            Block::Html("<p>".into()),
            Block::Note("n".into()),
        ];
        for block in &others {
            assert!(!block.is_centred_in_wrapper(), "{}", block.kind());
        }
    }

    #[test]
    fn a_leaf_block_has_no_contents_and_no_children() {
        let block = paragraph("a");
        assert!(matches!(block.contents(), Contents::None));
        assert_eq!(block.children().count(), 0);
    }

    #[test]
    fn a_quote_gives_one_step_to_each_block() {
        let quote = Block::BlockQuote(vec![paragraph("a"), paragraph("b")]);
        assert!(matches!(quote.contents(), Contents::Blocks(blocks) if blocks.len() == 2));
        let steps: Vec<Steps> = quote.children().map(|(steps, _)| steps).collect();
        assert_eq!(steps, [Steps::One(0), Steps::One(1)]);
    }

    #[test]
    fn a_centred_wrapper_holds_blocks_with_one_step_to_each_as_a_quote_does() {
        let wrapper = Block::Centered(vec![paragraph("a"), paragraph("b")]);
        assert!(matches!(wrapper.contents(), Contents::Blocks(blocks) if blocks.len() == 2));
        assert_eq!(wrapper.kind(), "centred");
        let steps: Vec<Steps> = wrapper.children().map(|(steps, _)| steps).collect();
        assert_eq!(steps, [Steps::One(0), Steps::One(1)]);
        // The blocks of a document come with the paths into the wrapper.
        let document = Document::new(vec![paragraph("x"), wrapper]);
        let paths: Vec<Vec<usize>> = document.blocks().into_iter().map(|(at, _)| at).collect();
        assert_eq!(paths, [vec![0], vec![1], vec![1, 0], vec![1, 1]]);
    }

    #[test]
    fn a_list_gives_two_steps_to_each_block_of_each_item() {
        let list = list(vec![
            item(vec![paragraph("a"), paragraph("b")]),
            item(vec![]),
            item(vec![paragraph("c")]),
        ]);
        assert!(matches!(list.contents(), Contents::Items(items) if items.len() == 3));
        let steps: Vec<Steps> = list.children().map(|(steps, _)| steps).collect();
        assert_eq!(
            steps,
            [Steps::Two(0, 0), Steps::Two(0, 1), Steps::Two(2, 0)]
        );
    }

    fn term(text: &str) -> Block {
        Block::Term(vec![Inline::Text(text.into())])
    }

    fn definitions(entries: &[(&str, &str)]) -> Block {
        Block::DefinitionList(DefinitionList {
            tight: true,
            items: (entries.iter())
                .map(|(t, d)| item(vec![term(t), paragraph(d)]))
                .collect(),
        })
    }

    #[test]
    fn a_definition_list_gives_two_steps_and_its_term_is_block_zero_of_its_item() {
        let list = definitions(&[("a", "x"), ("b", "y")]);
        assert!(matches!(list.contents(), Contents::Items(items) if items.len() == 2));
        assert_eq!(list.kind(), "definition list");
        assert_eq!(list.children().next().unwrap().1.kind(), "term");
        let steps: Vec<Steps> = list.children().map(|(steps, _)| steps).collect();
        assert_eq!(
            steps,
            [
                Steps::Two(0, 0),
                Steps::Two(0, 1),
                Steps::Two(1, 0),
                Steps::Two(1, 1)
            ]
        );
        // A term holds no blocks; the list in a document has the paths of
        // its items' blocks.
        assert!(matches!(term("a").contents(), Contents::None));
        let document = Document::new(vec![paragraph("p"), list]);
        let paths: Vec<Vec<usize>> = document.blocks().into_iter().map(|(at, _)| at).collect();
        assert_eq!(
            paths,
            [
                vec![0],
                vec![1],
                vec![1, 0, 0],
                vec![1, 0, 1],
                vec![1, 1, 0],
                vec![1, 1, 1]
            ]
        );
    }

    #[test]
    fn the_inline_runs_of_a_definition_list_have_each_term_before_its_definition() {
        let list = definitions(&[("a", "x"), ("b", "y")]);
        let runs: Vec<String> = (list.inline_runs().into_iter())
            .map(|run| format!("{run:?}"))
            .collect();
        let expected: Vec<String> = ["a", "x", "b", "y"]
            .iter()
            .map(|t| format!("{:?}", [Inline::Text((*t).into())]))
            .collect();
        assert_eq!(runs, expected);
    }

    #[test]
    fn a_changed_term_changes_the_hash_of_its_item_and_its_list_and_not_the_other_item() {
        let old = Document::new(vec![definitions(&[("a", "x"), ("b", "y")])]).hashes();
        let new = Document::new(vec![definitions(&[("A", "x"), ("b", "y")])]).hashes();
        assert_ne!(old.item(&[0], 0), new.item(&[0], 0));
        assert!(old.item(&[0], 0).is_some());
        assert_eq!(old.item(&[0], 1), new.item(&[0], 1));
        assert_ne!(old.block(&[0]), new.block(&[0]));
        assert_ne!(old.block(&[0, 0, 0]), new.block(&[0, 0, 0]));
        assert_eq!(old.block(&[0, 0, 1]), new.block(&[0, 0, 1]));
    }

    #[test]
    fn steps_follow_a_path() {
        assert_eq!(Steps::One(3).after(&[1, 2]), [1, 2, 3]);
        assert_eq!(Steps::Two(3, 4).after(&[1]), [1, 3, 4]);
    }

    #[test]
    fn the_blocks_of_a_document_come_with_their_paths_each_before_those_inside_it() {
        let document = Document::new(vec![
            paragraph("a"),
            Block::Details {
                summary: vec![],
                blocks: vec![list(vec![item(vec![Block::BlockQuote(vec![paragraph(
                    "b",
                )])])])],
            },
            paragraph("c"),
        ]);
        let paths: Vec<Vec<usize>> = document
            .blocks()
            .into_iter()
            .map(|(path, _)| path)
            .collect();
        assert_eq!(
            paths,
            [
                vec![0],
                vec![1],
                vec![1, 0],
                vec![1, 0, 0, 0],
                vec![1, 0, 0, 0, 0],
                vec![2]
            ]
        );
    }

    fn string(text: &str) -> Value {
        Value::String(text.into())
    }

    fn map(entries: &[(&str, Value)]) -> Value {
        Value::Map(
            (entries.iter())
                .map(|(key, value)| ((*key).to_owned(), value.clone()))
                .collect(),
        )
    }

    #[test]
    fn writes_maps_and_lists_in_block_style() {
        let value = map(&[
            ("opt", Value::Number("3".into())),
            ("lto", Value::Bool(true)),
            ("env", Value::List(vec![string("CI=1"), string("LANG=C")])),
            ("owner", Value::Null),
            (
                "stops",
                Value::List(vec![
                    map(&[
                        ("name", string("Harbour")),
                        ("km", Value::Number("0".into())),
                    ]),
                    Value::List(vec![string("a")]),
                ]),
            ),
            ("none", Value::List(Vec::new())),
            ("empty", map(&[])),
        ]);
        assert_eq!(
            value.yaml(),
            "opt: 3\n\
             lto: true\n\
             env:\n  - CI=1\n  - LANG=C\n\
             owner:\n\
             stops:\n  - name: Harbour\n    km: 0\n  - - a\n\
             none: []\n\
             empty: {}\n"
        );
    }

    #[test]
    fn a_string_of_several_lines_is_a_literal_block() {
        let value = map(&[(
            "notes",
            map(&[
                ("text", string("one\ntwo\n")),
                ("folded", string("one two\n")),
            ]),
        )]);
        assert_eq!(
            value.yaml(),
            "notes:\n  text: |\n    one\n    two\n  folded: one two\n"
        );
    }

    #[test]
    fn only_a_message_a_lone_image_file_and_a_pdf_page_are_not_of_the_document() {
        for block in one_of_each_kind() {
            let of_document = !matches!(
                block,
                Block::Error(_) | Block::ImageFile(_) | Block::PdfPage(_)
            );
            assert_eq!(block.is_of_document(), of_document, "{}", block.kind());
        }
    }

    /// One block of each of the 18 kinds: the ten that the test of
    /// `is_centred_in_wrapper` builds, then the rest. An alert is in it
    /// twice, with a title and without one.
    fn one_of_each_kind() -> Vec<Block> {
        let list = List {
            start: None,
            tight: true,
            footnotes: false,
            items: Vec::new(),
        };
        vec![
            paragraph("t"),
            Block::Heading {
                level: 2,
                content: vec![Inline::Text("t".into())],
                id: None,
            },
            Block::CodeBlock {
                language: None,
                code: "c".into(),
                whole_file: false,
            },
            Block::List(list),
            Block::BlockQuote(vec![paragraph("t")]),
            Block::Centered(vec![paragraph("t")]),
            Block::Details {
                summary: vec![Inline::Text("s".into())],
                blocks: vec![paragraph("t")],
            },
            Block::ThematicBreak,
            Block::Html("<p>".into()),
            Block::Note("n".into()),
            Block::FrontMatter(FrontMatter {
                language: "php".into(),
                source: "<?php\n".into(),
                value: None,
            }),
            Block::Alert {
                kind: AlertKind::Note,
                title: Some("t".into()),
                blocks: vec![paragraph("t")],
            },
            Block::Alert {
                kind: AlertKind::Tip,
                title: None,
                blocks: vec![paragraph("t")],
            },
            Block::Table(Table::new(
                vec![Alignment::Left],
                vec![vec![Inline::Text("h".into())]],
                vec![vec![vec![Inline::Text("c".into())]]],
            )),
            term("t"),
            definitions(&[("a", "x")]),
            Block::Error("e".into()),
            Block::ImageFile("i.png".into()),
            Block::PdfPage(PdfPage::new(1, 595.0, 842.0)),
        ]
    }

    #[test]
    fn each_kind_of_block_has_the_part_its_text_is_numbered_by_today() {
        let blocks = one_of_each_kind();
        let kinds: std::collections::BTreeSet<&str> = blocks.iter().map(|b| b.kind()).collect();
        assert_eq!(kinds.len(), 18, "one block of each kind: {kinds:?}");
        for block in &blocks {
            let part = match block {
                Block::Heading { .. } | Block::Paragraph(_) | Block::Term(_) => {
                    Some(text::Part::Content)
                }
                Block::Details { .. } => Some(text::Part::Summary),
                // The front matter is one shown as its source: its fixture
                // is not a map.
                Block::CodeBlock { .. } | Block::Html(_) | Block::FrontMatter(_) => {
                    Some(text::Part::Source)
                }
                Block::Alert { title, .. } => title.as_ref().map(|_| text::Part::Title),
                Block::BlockQuote(_)
                | Block::Centered(_)
                | Block::List(_)
                | Block::DefinitionList(_)
                | Block::Table(_)
                | Block::ThematicBreak
                | Block::Note(_)
                | Block::Error(_)
                | Block::ImageFile(_)
                | Block::PdfPage(_) => None,
            };
            for candidate in [
                text::Part::Content,
                text::Part::Summary,
                text::Part::Source,
                text::Part::Title,
            ] {
                let expected = (part == Some(candidate)).then_some(0);
                assert_eq!(
                    text::number(block, candidate),
                    expected,
                    "{} and {candidate:?}",
                    block.kind()
                );
            }
        }
    }

    #[test]
    fn inline_runs_of_each_kind_start_with_its_own_content_summary_or_cells() {
        for block in &one_of_each_kind() {
            let own: Vec<&[Inline]> = match block {
                Block::Heading { content, .. }
                | Block::Paragraph(content)
                | Block::Term(content) => {
                    vec![content]
                }
                Block::Details { summary, .. } => vec![summary],
                Block::Table(table) => {
                    let cells: Vec<&[Inline]> =
                        table.parsed_inlines().into_iter().flatten().collect();
                    assert_eq!(
                        cells,
                        [
                            &[Inline::Text("h".into())][..],
                            &[Inline::Text("c".into())][..]
                        ],
                        "the cells of a table"
                    );
                    cells
                }
                _ => Vec::new(),
            };
            let runs = block.inline_runs();
            assert!(runs.starts_with(&own), "{}: {runs:?}", block.kind());
            if block.children().next().is_none() {
                assert_eq!(runs, own, "{}", block.kind());
            }
        }
    }
}

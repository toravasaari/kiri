//! The table of the blocks of the shown documents, which gives each laid-out
//! line the block it comes from.
//!
//! The table has every block of the shown documents, a block before the
//! blocks inside it, in the order of the document. The driver
//! (`typeset::driver`) fills it before anything is laid out, so that a
//! block's number does not depend on how far the layout has gone; the
//! engines look a block up when they lay it out. A line knows two of them: `Line::block`, the top-level block or `<details>` it
//! is in, and `Line::inner`, the innermost block it shows.
//!
//! The blocks are numbered within their file, so that the numbers that the
//! lines, the pages of reading mode and the open blocks of a layout hold stay
//! right when another file gets other blocks ([`Blocks::clear_file`]).

use std::collections::BTreeMap;
use std::num::NonZeroU32;

use crate::typeset::style::Line;

/// The block a laid-out line comes from: the file it is in and its number
/// among the blocks of that file in the [`Blocks`] table of the layout it
/// belongs to. It means nothing in another layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlockId {
    /// The number of the file and one more, so that a line, which has two
    /// blocks or none, takes no more room for telling that it has none.
    after_file: NonZeroU32,
    number: u32,
}

impl BlockId {
    fn new(file: usize, number: usize) -> Self {
        let small = |number| u32::try_from(number).unwrap_or(u32::MAX);
        Self {
            after_file: NonZeroU32::MIN.saturating_add(small(file)),
            number: small(number),
        }
    }

    fn file(self) -> usize {
        self.after_file.get() as usize - 1
    }
}

/// What is known of one block. Blocks are ordered as they come in the
/// shown documents: by file, then by path, so a block comes before the
/// blocks inside it and after those above it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct BlockInfo {
    file: usize,
    /// The place of the block in its document: its number among the
    /// top-level blocks, then, for a block inside a `<details>`, its number
    /// among that block's own, and so on. The header of a file has none.
    /// Paths are the ones [`SourceMap`](crate::typeset::model::SourceMap)
    /// describes.
    path: Vec<usize>,
}

impl BlockInfo {
    /// The block of file `file` at `path`.
    pub fn new(file: usize, path: Vec<usize>) -> Self {
        Self { file, path }
    }

    /// The number of the file the block is in, counted from 0. A lone
    /// document counts as file 0.
    pub fn file(&self) -> usize {
        self.file
    }

    /// The place of the block in its document, as described for the
    /// field `path`.
    pub fn path(&self) -> &[usize] {
        &self.path
    }
}

/// The blocks of a layout, which [`BlockId`]s number.
#[derive(Debug, Clone, Default)]
pub struct Blocks {
    /// By the number of the file: those before the first shown have none.
    files: Vec<FileBlocks>,
    /// The header of each file that has one, by file: laid out with the
    /// file, so a table made before the layout has none.
    headers: BTreeMap<usize, Header>,
}

/// The blocks of one file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct FileBlocks {
    infos: Vec<BlockInfo>,
    /// The blocks the layout does not show, such as hidden front matter, in
    /// order.
    hidden: Vec<BlockId>,
}

/// Tables are the same when they have the same blocks: the headers are
/// what the layout made of them, which a table made before the layout does
/// not have yet, and the layouts of one document compare their tables.
impl PartialEq for Blocks {
    fn eq(&self, other: &Self) -> bool {
        self.files == other.files
    }
}

impl Eq for Blocks {}

/// How the layout laid out the header of a file: what is needed to tell
/// its lines, and the one row that stands for it when it is scrolled
/// past.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    /// How many lines the header has, from its first line, which the map
    /// knows.
    pub rows: usize,
    /// The line of the header, counted from its first, where the name
    /// starts: below an empty band row, or the first line when the
    /// header is plain text.
    pub name: usize,
    /// The name on one row, as the name row looks: what shows on the top
    /// row while the name is scrolled out of view.
    pub sticky: Line,
}

impl Blocks {
    /// Adds a block of file `file` at `path` and returns its number.
    pub(crate) fn add(&mut self, file: usize, path: Vec<usize>) -> BlockId {
        let blocks = self.file_mut(file);
        blocks.infos.push(BlockInfo { file, path });
        BlockId::new(file, blocks.infos.len() - 1)
    }

    /// Forgets the blocks of file `file` and its header, for others to be
    /// added in their place. The numbers of the blocks of the other files
    /// stay as they are.
    pub(crate) fn clear_file(&mut self, file: usize) {
        *self.file_mut(file) = FileBlocks::default();
        self.headers.remove(&file);
    }

    /// The blocks of file `file`, none yet when the table has nothing of it.
    fn file_mut(&mut self, file: usize) -> &mut FileBlocks {
        if self.files.len() <= file {
            self.files.resize_with(file + 1, FileBlocks::default);
        }
        &mut self.files[file]
    }

    /// The number of the block of file `file` at `path`, when the table has
    /// it. The blocks of a file are in the order of its document, which is
    /// that of `BlockInfo`, so it is found by halving.
    pub(crate) fn find(&self, file: usize, path: &[usize]) -> Option<BlockId> {
        let number = (self.files.get(file)?.infos)
            .binary_search_by(|info| info.path.as_slice().cmp(path))
            .ok()?;
        Some(BlockId::new(file, number))
    }

    /// Notes that the texts of the block `id` are not shown.
    pub(crate) fn hide(&mut self, id: BlockId) {
        self.file_mut(id.file()).hidden.push(id);
    }

    /// Whether the layout did not show the texts of the block `id`, which
    /// must be one of this table's: front matter that is hidden, or shown
    /// as its source in place of its keys and values. Its texts are the
    /// document's but are on no line.
    #[cfg(test)]
    pub fn is_hidden(&self, id: BlockId) -> bool {
        self.files[id.file()].hidden.contains(&id)
    }

    /// The blocks whose texts the layout did not show, in order.
    pub fn hidden(&self) -> impl Iterator<Item = &BlockInfo> {
        let hidden = self.files.iter().flat_map(|file| &file.hidden);
        hidden.map(|id| self.get(*id))
    }

    /// Notes how the header of file `file` was laid out.
    pub(crate) fn set_header(&mut self, file: usize, header: Header) {
        self.headers.insert(file, header);
    }

    /// The headers laid out so far, by the number of their file.
    pub(crate) fn headers(&self) -> &BTreeMap<usize, Header> {
        &self.headers
    }

    /// What is known of the block `id`, which must be one of this table's.
    pub fn get(&self, id: BlockId) -> &BlockInfo {
        &self.files[id.file()].infos[id.number as usize]
    }

    /// The block each of `lines` comes from, or `None` for a line that is
    /// between blocks. `lines` must be laid out with this table.
    #[cfg(test)]
    pub fn places(&self, lines: &[Line]) -> Vec<Option<BlockInfo>> {
        (lines.iter())
            .map(|line| line.block.map(|id| self.get(id).clone()))
            .collect()
    }

    /// The numbers of the blocks of the table, in its order.
    #[cfg(test)]
    pub(crate) fn ids(&self) -> impl Iterator<Item = BlockId> + use<> {
        let counts: Vec<usize> = self.files.iter().map(|file| file.infos.len()).collect();
        (counts.into_iter().enumerate())
            .flat_map(|(file, count)| (0..count).map(move |number| BlockId::new(file, number)))
    }

    /// The path of the block `id`, as the tests of the layout read it.
    #[cfg(test)]
    pub(crate) fn path(&self, id: BlockId) -> &[usize] {
        &self.get(id).path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_line_is_given_the_block_it_comes_from() {
        let mut blocks = Blocks::default();
        let first = blocks.add(0, vec![0]);
        let second = blocks.add(1, vec![2, 1]);
        let lines = [
            Line {
                block: Some(first),
                ..Line::blank()
            },
            Line::blank(),
            Line {
                block: Some(second),
                ..Line::blank()
            },
        ];
        let places = blocks.places(&lines);
        assert_eq!(places.len(), 3);
        assert_eq!(places[0].as_ref().map(BlockInfo::path), Some(&[0][..]));
        assert_eq!(places[1], None);
        let last = places[2].as_ref().expect("a block");
        assert_eq!((last.file(), last.path()), (1, &[2, 1][..]));
    }
}

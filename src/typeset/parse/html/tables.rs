//! The `<table>` of a container read as a table of the model, each cell the blocks that its `<td>` or `<th>` holds.
//!
//! The reader keeps what the HTML says in a plain form first, `Parts`: the rows
//! in the order written, each cell with the blocks it holds, as `inside` gives
//! them for an `<li>`, and its `colspan` and `rowspan` as numbers. Only
//! `model_table` turns that into the model's table, and the one test of whether
//! the table is read at all, `stays_source`, is in it alone.
//!
//! - The end tags of `<tr>`, `<td>`, `<th>`, `<thead>`, `<tbody>` and `<tfoot>`
//!   may be left out, and a `<tr>` may stand straight in the `<table>`, as in an
//!   implied `<tbody>`: the tree says where they end (`ended_by`).
//! - A table has a header row when its first row is in a `<thead>` or holds
//!   only `<th>`. A table without one is headerless, as GitHub draws it: a
//!   layout grid of pictures is no table of data. Another `<th>` is a cell.
//! - A `<thead>` of several rows has its first row as the header and the others
//!   as rows. A `<tfoot>` comes after the other rows, wherever it is written, as
//!   a browser draws it. An empty `<tr></tr>` is no row.
//! - `align`, `valign`, `width` and the other attributes of a cell are ignored,
//!   and the alignment of every column is the left.
//! - A `<caption>` is a paragraph above the table, wherever in the table it
//!   is written. A second one, or one that holds more than text, keeps the
//!   table source.
//! - A cell shows paragraphs, headings and lists (`grid.rs` says how), and a
//!   centred block (`<p align>`, `<div align>`) as the blocks it holds. A table
//!   is left as source when something in it is not read yet: a `colspan` or
//!   `rowspan` above 1, a table inside a cell, a code block, a quote or a tag
//!   shown as written in a cell, anything between the rows that is not a row,
//!   or no row at all. What a table with no Markdown block in it is, as
//!   source, and what it is with one, is in `as_written` of `blocks.rs`.
//! - The places of the blocks in a cell are not kept: the model's table has no
//!   blocks inside it for a place to name.

use super::blocks::{Reader, Round};
use super::tree::{Closing, NodeKind, Opened};
use crate::typeset::model::{Alignment, Block, Inline, Table, TableCell};
use crate::typeset::parse::Position;

/// Where a row is written in the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Head,
    Body,
    Foot,
}

/// A cell as the HTML says it.
struct Cell {
    /// A `<th>`.
    header: bool,
    colspan: u32,
    rowspan: u32,
    /// The blocks it holds: none until they are read.
    blocks: Option<Vec<Block>>,
    /// Its node in the tree.
    node: usize,
}

/// A row as the HTML says it, with at least one cell.
struct Row {
    section: Section,
    cells: Vec<Cell>,
}

/// What the HTML of a table says, in the order written.
struct Parts {
    rows: Vec<Row>,
    /// The node of its `<caption>`.
    caption: Option<usize>,
    /// Whether something is in the table that is not read yet and is not a
    /// row, or a table is inside one of its cells.
    unread: bool,
}

impl Parts {
    fn cells(&self) -> impl Iterator<Item = &Cell> {
        self.rows.iter().flat_map(|row| &row.cells)
    }
}

/// Whether the blocks of a cell are all what the grid shows: paragraphs,
/// headings and lists of them, and the same in a centred block, which the
/// grid reads as the blocks it holds, as the `align` of cells is ignored.
fn shown(blocks: &[Block]) -> bool {
    blocks.iter().all(|block| match block {
        Block::Paragraph(_) | Block::Heading { .. } => true,
        Block::Centered(blocks) => shown(blocks),
        Block::List(list) => list.items.iter().all(|item| shown(&item.blocks)),
        _ => false,
    })
}

/// Whether the table stays as source: something in it is not read yet. Once
/// the cells' blocks are read, the blocks count too. This is the one place
/// that says so; a part that reads more removes a condition here.
fn stays_source(parts: &Parts) -> bool {
    parts.unread
        || parts.rows.is_empty()
        || parts.cells().any(|cell| {
            cell.colspan > 1 || cell.rowspan > 1 || !cell.blocks.as_deref().is_none_or(shown)
        })
}

/// The table of the model that `parts` make.
fn model_table(parts: Parts) -> Table {
    let columns = parts
        .rows
        .iter()
        .map(|row| row.cells.len())
        .max()
        .unwrap_or(0);
    let mut rows: Vec<Row> = Vec::with_capacity(parts.rows.len());
    let (mut foot, mut head) = (Vec::new(), false);
    for row in parts.rows {
        match row.section {
            Section::Foot => foot.push(row),
            section => {
                head |= rows.is_empty() && section == Section::Head;
                rows.push(row);
            }
        }
    }
    rows.extend(foot);
    // The first row is the header row when it is in a `<thead>` or holds only
    // `<th>`.
    let header = rows
        .first()
        .is_some_and(|row| head || row.cells.iter().all(|cell| cell.header));
    let mut cells = rows.into_iter().map(|row| {
        let cells: Vec<TableCell> = (row.cells.into_iter())
            .map(|cell| TableCell::new(cell.blocks.unwrap_or_default()))
            .collect();
        cells
    });
    let header = if header { cells.next() } else { None };
    Table::of_cells(vec![Alignment::Left; columns], header, cells.collect())
}

impl Reader<'_> {
    /// The table that the `<table>` at `node` is, with its place `position`,
    /// onto `out`; `false` when it is not read and is left as source.
    pub(super) fn table(
        &mut self,
        node: usize,
        position: Position,
        round: Round,
        out: &mut Vec<(Block, Position)>,
    ) -> bool {
        let Some(mut parts) = self.table_parts(node) else {
            return false;
        };
        if stays_source(&parts) {
            return false;
        }
        // The cells are read now. The Markdown blocks in them are taken by
        // that, and put back when the table turns out to stay source.
        let pieces: Vec<usize> = (node + 1..=self.last[node])
            .filter(|&inner| matches!(self.tree.nodes[inner].kind, NodeKind::Markdown))
            .map(|inner| self.tree.nodes[inner].at.piece)
            .collect();
        let saved: Vec<_> = pieces
            .iter()
            .map(|&piece| self.markdown[piece].clone())
            .collect();
        for row in &mut parts.rows {
            for cell in &mut row.cells {
                let blocks = self.inside(cell.node, None, None);
                cell.blocks = Some(blocks.into_iter().map(|(block, _)| block).collect());
            }
        }
        if stays_source(&parts) {
            for (piece, blocks) in pieces.into_iter().zip(saved) {
                self.markdown[piece] = blocks;
            }
            return false;
        }
        if let Some(caption) = parts.caption {
            self.caption(caption, round, out);
        }
        out.push((Block::Table(model_table(parts)), position));
        true
    }

    /// The rows and cells of the `<table>` at `node` as the HTML says them,
    /// before the cells are read; `None` when something between them is not
    /// a row or a cell, so the table is not one to read.
    fn table_parts(&self, node: usize) -> Option<Parts> {
        let mut parts = Parts {
            rows: Vec::new(),
            caption: None,
            unread: (node + 1..=self.last[node]).any(|inner| {
                matches!(&self.tree.nodes[inner].kind,
                    NodeKind::Element(open) if open.row.name == "table")
            }),
        };
        for child in self.parts_of(node)? {
            let open = self.element_of(child)?;
            match open.row.name {
                "caption" => {
                    // One, that holds only text.
                    parts.unread |= parts.caption.replace(child).is_some();
                    parts.unread |= !self.holds_allowed(child, open);
                }
                "tr" => parts.rows.extend(self.row(child, Section::Body)?),
                "thead" | "tbody" | "tfoot" => {
                    let section = match open.row.name {
                        "thead" => Section::Head,
                        "tfoot" => Section::Foot,
                        _ => Section::Body,
                    };
                    for row in self.parts_of(child)? {
                        match self.element_of(row)?.row.name {
                            "tr" => parts.rows.extend(self.row(row, section)?),
                            _ => return None,
                        }
                    }
                }
                _ => return None,
            }
        }
        Some(parts)
    }

    /// The paragraph that the `<caption>` at `node` is, onto `out`, placed as
    /// a heading is: nothing when it holds nothing.
    fn caption(&self, node: usize, round: Round, out: &mut Vec<(Block, Position)>) {
        let content = self.inlines(node);
        let blank =
            |inline: &Inline| matches!(inline, Inline::Text(text) if text.trim().is_empty());
        let Some(open) = self.element_of(node) else {
            return;
        };
        if content.iter().all(blank) {
            return;
        }
        let ((first, from), (last, to)) = self.ends(node, open);
        let to = if first == last { to } else { from };
        out.push((
            Block::Paragraph(content),
            self.place(first, &(from..to), round),
        ));
    }

    /// The row that the `<tr>` at `node` is, in `section`: `None` when it
    /// holds something but cells, `Some(None)` when it holds none.
    fn row(&self, node: usize, section: Section) -> Option<Option<Row>> {
        let mut cells = Vec::new();
        for child in self.parts_of(node)? {
            let open = self.element_of(child)?;
            if !matches!(open.row.name, "td" | "th") {
                return None;
            }
            cells.push(Cell {
                header: open.row.name == "th",
                colspan: span(open, "colspan", 1),
                rowspan: span(open, "rowspan", u32::MAX),
                blocks: None,
                node: child,
            });
        }
        Some((!cells.is_empty()).then_some(Row { section, cells }))
    }

    /// The elements in `node`, left out the white space and the comments
    /// between them: `None` when it holds anything else.
    fn parts_of(&self, node: usize) -> Option<Vec<usize>> {
        let mut parts = Vec::new();
        for &child in &self.children[node] {
            match &self.tree.nodes[child].kind {
                NodeKind::Comment => {}
                _ if self.blank(child) => {}
                NodeKind::Element(_) => parts.push(child),
                _ => return None,
            }
        }
        Some(parts)
    }

    /// The element `node` is, when it is one that ended as its row allows.
    fn element_of(&self, node: usize) -> Option<&Opened> {
        match &self.tree.nodes[node].kind {
            NodeKind::Element(open) if open.closing != Closing::Unpaired => Some(open),
            _ => None,
        }
    }
}

/// The number that the attribute `name` of `open` says, from 1, as the HTML
/// rules for a non-negative integer read it: the digits at its start, after
/// white space and one `+`, so `2px` and `+2` are 2. A missing one, or one
/// with no digits, is 1. A 0 is `zero`: a `colspan` of 0 is 1, and a `rowspan`
/// of 0 spans to the end of its row group, which is more than 1 here.
fn span(open: &Opened, name: &str, zero: u32) -> u32 {
    let Some(value) = open.tag.get(name) else {
        return 1;
    };
    let value = value.trim_ascii_start();
    let value = value.strip_prefix('+').unwrap_or(value);
    let end = value.bytes().take_while(u8::is_ascii_digit).count();
    match value[..end].parse::<u32>() {
        Ok(0) => zero,
        Ok(number) => number,
        Err(_) if end > 0 => u32::MAX,
        Err(_) => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typeset::model::{DefinitionList, Inline, List, ListItem};

    fn definitions() -> Block {
        Block::DefinitionList(DefinitionList {
            tight: true,
            items: vec![ListItem {
                checked: None,
                blocks: vec![
                    Block::Term(vec![Inline::Text("t".into())]),
                    Block::Paragraph(vec![Inline::Text("d".into())]),
                ],
            }],
        })
    }

    #[test]
    fn a_cell_with_a_definition_list_is_not_shown_so_its_table_stays_source() {
        assert!(!shown(&[definitions()]));
        // Nor is one in a list of the cell, or in a centred block.
        let list = Block::List(List {
            start: None,
            tight: true,
            footnotes: false,
            items: vec![ListItem {
                checked: None,
                blocks: vec![definitions()],
            }],
        });
        assert!(!shown(&[list]));
        assert!(!shown(&[Block::Centered(vec![definitions()])]));
        assert!(shown(&[Block::Paragraph(vec![Inline::Text("p".into())])]));
    }
}

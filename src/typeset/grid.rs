//! Rows of cells, as a table or a front matter's map has them, built from the
//! document model for both layouts. A layout chooses what a cell's leaf holds.
//!
//! Its code uses neither layout engine; only its tests run both layouts' width
//! sharing, on one table of cases.
//!
//! The grid of a table or of a front matter's map is `Grid<T>` of `Cell<T>`,
//! with the layout's own leaf `T`. `table_grid` builds a table's grid from the
//! document model, and `front_matter_grid` builds the other with the `Leaves`
//! trait, through which each layout gives the leaves of front matter's grid.
//! The grid numbers the cells of a table and the leaves of front matter, a row
//! at a time and a key before its value, and hands each leaf its number. The
//! model's `pieces` have the same numbers, so a layout never counts them.
//!
//! A table's cell holds blocks, and the grid says how they show: a paragraph
//! is a leaf, and a cell of several is cells one below another. Every layout
//! and the text of the document read a table's cells through the grid, so
//! that what a cell holds is shown the same in each.
//!
//! Reading mode's cells are its `Grid<Leaf>`, where a `Leaf` is the inlines of
//! a cell and its number among the texts of its block. The text of front matter
//! in `text.rs` is made from the same grid, so that it holds what the table
//! shows.

use std::borrow::Cow;
use std::cell::Cell as Counter;
use std::ops::Range;

use crate::typeset::model::{Alignment, Block, Inline, Table, TableCell, Value};

/// What a cell holds: a leaf of the layout's own type, a grid of its own, or
/// cells one below another.
#[derive(Debug, Clone)]
pub enum Cell<T> {
    Leaf(T),
    /// A table of its own, as front matter shows a value that has keys.
    Table(Grid<T>),
    /// Cells one below another.
    Stack(Vec<Cell<T>>),
}

impl<T> Cell<T> {
    /// The cell with each leaf made into another by `f`.
    pub fn map<U>(self, f: &impl Fn(T) -> U) -> Cell<U> {
        match self {
            Self::Leaf(leaf) => Cell::Leaf(f(leaf)),
            Self::Table(grid) => Cell::Table(Grid {
                rows: (grid.rows.into_iter())
                    .map(|row| row.into_iter().map(|cell| cell.map(f)).collect())
                    .collect(),
                alignments: grid.alignments,
                header_row: grid.header_row,
                header_column: grid.header_column,
            }),
            Self::Stack(cells) => Cell::Stack(cells.into_iter().map(|cell| cell.map(f)).collect()),
        }
    }

    /// How many leaves the cell has, those of the grids and the cells below
    /// each other in it too.
    pub fn leaves(&self) -> usize {
        match self {
            Self::Leaf(_) => 1,
            Self::Table(grid) => grid.rows.iter().flatten().map(Cell::leaves).sum(),
            Self::Stack(cells) => cells.iter().map(Cell::leaves).sum(),
        }
    }
}

/// Rows of cells, as a table or a front matter's map has them.
#[derive(Debug, Clone)]
pub struct Grid<T> {
    pub rows: Vec<Vec<Cell<T>>>,
    pub alignments: Vec<Alignment>,
    /// Whether the first row is a header.
    pub header_row: bool,
    /// Whether the first column is a header.
    pub header_column: bool,
}

impl<T> Grid<T> {
    /// How many columns the longest row has. It counts the rows, not the
    /// alignments: front matter has none.
    pub fn columns(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0)
    }

    /// The rows below the header row, all of them when there is none.
    pub fn body(&self) -> &[Vec<Cell<T>>] {
        match self.header_row {
            true => self.rows.get(1..).unwrap_or_default(),
            false => &self.rows,
        }
    }
}

/// How a cell looks, apart from what is in it: the cell's own settings,
/// which a layout draws. None is set yet; a cell of alignment of its own or of
/// a colour of its own adds a field here, and reaches the layouts through the
/// leaf function with no new parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CellLook {}

/// The grid of `table`, its header, if it has one, as the first row. `cell`
/// makes a leaf from the number of the cell among the texts of the table,
/// which the grid counts a row at a time, from the leaf's inlines, whether
/// the cell is in the header, and the cell's look.
///
/// A table that makes its cells when asked, as one of a CSV's source does,
/// is asked for all its rows at once, and the cells live until the grid is
/// made. Made and dropped together they leave less of the heap behind than
/// made a stretch of rows at a time between the leaves that stay.
pub fn table_grid<'t, T>(
    table: &'t Table,
    cell: impl Fn(usize, Cow<'t, [Inline]>, bool, &CellLook) -> T,
) -> Grid<T> {
    table_part(table, 0..table.row_count(), table.first_text(0), cell)
}

/// The grid of `table`'s header row, if it has one, and its body rows `rows`,
/// as [`table_grid`] makes it of all of them: a stretch of a long table.
/// `first` is the number of the first cell of the first of `rows` among the
/// texts of the table.
///
/// A leaf's inlines are borrowed from the table when it holds its cells
/// parsed, so a leaf may keep them for as long as the table lives.
pub fn table_part<'t, T>(
    table: &'t Table,
    rows: Range<usize>,
    first: usize,
    cell: impl Fn(usize, Cow<'t, [Inline]>, bool, &CellLook) -> T,
) -> Grid<T> {
    let next = Counter::new(0);
    // A table with no header row has none in its grid: its rows are all body
    // rows, and `header_row` is off.
    let has_header = table.has_header();
    let (header, body) = match table.source() {
        // The rows of a table of a source are numbered by its own count,
        // which a capped view keeps from the whole table.
        Some(source) => {
            let leaf = |inlines: Vec<Inline>, header: bool| {
                let number = next.replace(next.get() + 1);
                Cell::Leaf(cell(
                    number,
                    Cow::Owned(inlines),
                    header,
                    &CellLook::default(),
                ))
            };
            let header = (table.header().into_owned().into_iter())
                .map(|inlines| leaf(inlines, true))
                .collect();
            let from = rows.start;
            let body = (table.rows(rows).into_owned().into_iter().enumerate())
                .map(|(at, cells)| {
                    next.set(source.first_text(from + at + 1));
                    cells
                        .into_iter()
                        .map(|inlines| leaf(inlines, false))
                        .collect()
                })
                .collect::<Vec<_>>();
            (Some(header), body)
        }
        None => {
            let row = |cells: &'t [TableCell], header: bool| -> Vec<Cell<T>> {
                (cells.iter())
                    .map(|cell_of| cell_blocks(cell_of, header, &next, &cell))
                    .collect()
            };
            let header = table.header_cells().map(|cells| row(cells, true));
            next.set(first);
            let body = table.body_cells(rows).unwrap_or_default();
            (header, body.iter().map(|cells| row(cells, false)).collect())
        }
    };
    Grid {
        rows: header.into_iter().chain(body).collect(),
        alignments: table.alignments.clone(),
        header_row: has_header,
        header_column: false,
    }
}

/// The bullets of a list in a cell, by its depth, outermost first, the last
/// kept deeper: a disc, a circle, a square, as the layouts' own.
const BULLETS: [&str; 3] = ["•", "◦", "▪"];

/// The indent of what is in a list `depth` lists deep in a cell: two spaces
/// for each, no-break ones, which a line keeps at its start.
fn indent(depth: usize) -> String {
    "\u{a0}".repeat(2 * depth)
}

/// What the blocks of a table's `cell` show as: a leaf for its paragraph, a
/// bold one for a heading, a leaf for each item of a list with its bullet or
/// number first, and cells one below another for more than one leaf; a cell
/// with none is a leaf with no inlines. How many leaves there are is
/// [`TableCell::texts`].
fn cell_blocks<'t, T>(
    cell: &'t TableCell,
    header: bool,
    next: &Counter<usize>,
    leaf: &impl Fn(usize, Cow<'t, [Inline]>, bool, &CellLook) -> T,
) -> Cell<T> {
    let look = CellLook::default();
    let leaf_of = |inlines: Cow<'t, [Inline]>| {
        let number = next.replace(next.get() + 1);
        Cell::Leaf(leaf(number, inlines, header, &look))
    };
    // The common cell, one paragraph or none, makes no list to count.
    match cell.blocks() {
        [] => return leaf_of(Cow::Borrowed(&[])),
        [Block::Paragraph(inlines)] => return leaf_of(Cow::Borrowed(inlines)),
        _ => {}
    }
    let mut leaves = Vec::new();
    for block in cell.blocks() {
        block_leaves(block, 0, &leaf_of, &mut leaves);
    }
    // The count of texts is written twice, here and in `TableCell::texts`:
    // the numbers of the leaves of a later cell rely on their agreeing.
    debug_assert_eq!(leaves.len().max(1), cell.texts());
    match leaves.len() {
        0 => leaf_of(Cow::Borrowed(&[])),
        1 => leaves.remove(0),
        _ => Cell::Stack(leaves),
    }
}

/// The leaves of `block`, in a list `depth` lists deep, onto `out`.
fn block_leaves<'t, T>(
    block: &'t Block,
    depth: usize,
    leaf: &impl Fn(Cow<'t, [Inline]>) -> Cell<T>,
    out: &mut Vec<Cell<T>>,
) {
    match block {
        Block::Paragraph(inlines) => out.push(leaf(lead(&indent(depth), inlines))),
        Block::Heading { content, .. } => out.push(leaf(bold(&indent(depth), content))),
        // Uncentred: the `align` of a cell's blocks is ignored.
        Block::Centered(blocks) => {
            for block in blocks {
                block_leaves(block, depth, leaf, out);
            }
        }
        Block::List(list) => {
            for (index, item) in list.items.iter().enumerate() {
                let marker = match (list.number(index), item.checked) {
                    (Some(number), None) => number,
                    (Some(number), Some(checked)) => format!("{number} {}", checkbox(checked)),
                    (None, Some(checked)) => checkbox(checked).to_owned(),
                    (None, None) => BULLETS[depth.min(BULLETS.len() - 1)].to_owned(),
                };
                let marker = format!("{}{marker}", indent(depth));
                let mut blocks = item.blocks.iter().peekable();
                // The marker is in front of the first line of the item: its
                // paragraph or heading, else it is a line of its own.
                match blocks.peek() {
                    Some(Block::Paragraph(inlines)) => {
                        out.push(leaf(lead(&format!("{marker} "), inlines)));
                        blocks.next();
                    }
                    Some(Block::Heading { content, .. }) => {
                        out.push(leaf(bold(&format!("{marker} "), content)));
                        blocks.next();
                    }
                    _ => out.push(leaf(Cow::Owned(vec![Inline::Text(marker)]))),
                }
                for block in blocks {
                    block_leaves(block, depth + 1, leaf, out);
                }
            }
        }
        _ => {}
    }
}

/// `inlines` with `text` in front: the inlines as they are when it is empty.
fn lead<'t>(text: &str, inlines: &'t [Inline]) -> Cow<'t, [Inline]> {
    if text.is_empty() {
        return Cow::Borrowed(inlines);
    }
    let marker = Inline::Text(text.to_owned());
    Cow::Owned(
        std::iter::once(marker)
            .chain(inlines.iter().cloned())
            .collect(),
    )
}

/// `inlines` in a strong run, with `text` in front when it is not empty.
fn bold<'t>(text: &str, inlines: &[Inline]) -> Cow<'t, [Inline]> {
    let strong = Inline::Strong(inlines.to_vec());
    let marker = (!text.is_empty()).then(|| Inline::Text(text.to_owned()));
    Cow::Owned(marker.into_iter().chain(std::iter::once(strong)).collect())
}

/// The box of a task item, ticked or not.
fn checkbox(checked: bool) -> &'static str {
    if checked { "☑" } else { "☐" }
}

/// What a layout's leaves are made of in front matter's grid. Each takes its
/// number among the texts of the front matter, which the grid counts: a key,
/// then its value, and what is in the value before the next key.
pub trait Leaves<T> {
    /// A key, in the header column.
    fn key(&self, number: usize, key: &str) -> T;
    /// A scalar, or a list of scalars joined with commas.
    fn text(&self, number: usize, text: &str) -> T;
    /// An empty map.
    fn empty(&self, number: usize) -> T;
    /// A value nested deeper than tables go, as YAML.
    fn yaml(&self, number: usize, yaml: &str) -> T;
}

/// Front matter's `entries` as a grid, its keys in a header column.
pub fn front_matter_grid<T>(entries: &[(String, Value)], leaves: &impl Leaves<T>) -> Grid<T> {
    map_grid(entries, 1, &Counter::new(0), leaves)
}

/// `entries` as a grid at `level`, its keys in a header column. `next` is the
/// number of the next leaf.
fn map_grid<T>(
    entries: &[(String, Value)],
    level: usize,
    next: &Counter<usize>,
    leaves: &impl Leaves<T>,
) -> Grid<T> {
    let number = || next.replace(next.get() + 1);
    Grid {
        rows: (entries.iter())
            .map(|(key, value)| {
                let key = Cell::Leaf(leaves.key(number(), key));
                vec![key, value_cell(value, level, next, leaves)]
            })
            .collect(),
        alignments: Vec::new(),
        header_row: false,
        header_column: true,
    }
}

/// `value` in a cell of a grid at `level`.
fn value_cell<T>(
    value: &Value,
    level: usize,
    next: &Counter<usize>,
    leaves: &impl Leaves<T>,
) -> Cell<T> {
    let number = || next.replace(next.get() + 1);
    match value {
        Value::Map(entries) if entries.is_empty() => Cell::Leaf(leaves.empty(number())),
        Value::List(items) if items.iter().all(Value::is_scalar) => {
            let items: Vec<&str> = items.iter().filter_map(Value::scalar).collect();
            Cell::Leaf(leaves.text(number(), &items.join(", ")))
        }
        Value::Map(entries) if level < Value::TABLE_LEVELS => {
            Cell::Table(map_grid(entries, level + 1, next, leaves))
        }
        Value::List(items) if level < Value::TABLE_LEVELS => Cell::Stack(
            (items.iter())
                .map(|item| match item {
                    Value::Map(entries) if !entries.is_empty() => {
                        Cell::Table(map_grid(entries, level + 1, next, leaves))
                    }
                    item => value_cell(item, level, next, leaves),
                })
                .collect(),
        ),
        Value::Map(_) | Value::List(_) => Cell::Leaf(leaves.yaml(number(), &value.yaml())),
        scalar => Cell::Leaf(leaves.text(number(), scalar.scalar().unwrap_or_default())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typeset::layout::table::shrink;
    use crate::typeset::model::{Block, List, ListItem};
    use crate::typeset::reading::page::table::share;

    fn text(text: &str) -> Vec<Inline> {
        vec![Inline::Text(text.to_owned())]
    }

    fn table() -> Table {
        Table::new(
            vec![Alignment::Left, Alignment::Right],
            vec![text("a"), text("b")],
            vec![vec![text("1"), text("2")], vec![text("3")]],
        )
    }

    #[test]
    fn a_table_has_its_header_as_the_first_row() {
        let grid = table_grid(&table(), |_, _, header, _| header);
        assert!(grid.header_row && !grid.header_column);
        assert_eq!(grid.rows.len(), 3);
        let flags: Vec<Vec<bool>> = (grid.rows.iter())
            .map(|row| {
                (row.iter())
                    .map(|cell| matches!(cell, Cell::Leaf(true)))
                    .collect()
            })
            .collect();
        assert_eq!(
            flags,
            vec![vec![true, true], vec![false, false], vec![false]]
        );
        assert_eq!(grid.alignments, [Alignment::Left, Alignment::Right]);
    }

    #[test]
    fn a_headerless_table_has_no_header_row_in_its_grid() {
        let rows = vec![vec![text("a"), text("b")], vec![text("c")]];
        let table = Table::headerless(vec![Alignment::Left; 2], rows);
        let grid = table_grid(&table, |number, _, header, _| (number, header));
        assert!(!grid.header_row && !grid.header_column);
        assert_eq!((grid.rows.len(), grid.body().len()), (2, 2));
        assert_eq!(grid.columns(), 2);
        let all: Vec<_> = grid.rows.iter().flatten().collect();
        let all: Vec<_> = (all.iter())
            .map(|cell| match cell {
                Cell::Leaf(leaf) => *leaf,
                _ => panic!("a leaf"),
            })
            .collect();
        // Numbered a row at a time from 0, and none is in a header.
        assert_eq!(all, [(0, false), (1, false), (2, false)]);
    }

    #[test]
    fn a_stretch_of_a_headerless_table_has_none_of_the_rows_before_it() {
        let rows = (0..5).map(|n| vec![text(&n.to_string())]).collect();
        let table = Table::headerless(vec![Alignment::Left], rows);
        let first = table.first_text(2);
        let grid = table_part(&table, 2..4, first, |number, _, _, _| number);
        assert!(!grid.header_row);
        let all: Vec<usize> = grid
            .rows
            .iter()
            .flatten()
            .map(|cell| match cell {
                Cell::Leaf(number) => *number,
                _ => panic!("a leaf"),
            })
            .collect();
        assert_eq!(all, [2, 3]);
    }

    /// A cell of `paragraphs`, each its text.
    fn cell_of(paragraphs: &[&str]) -> TableCell {
        TableCell::new(
            (paragraphs.iter())
                .map(|paragraph| Block::Paragraph(text(paragraph)))
                .collect(),
        )
    }

    #[test]
    fn a_cell_of_two_paragraphs_is_two_leaves_one_below_the_other_numbered_in_order() {
        let table = Table::of_cells(
            vec![Alignment::Left; 2],
            Some(vec![cell_of(&["h"]), cell_of(&["i"])]),
            vec![vec![cell_of(&["a", "b", "c"]), cell_of(&["d"])]],
        );
        let grid = table_grid(&table, |number, inlines, _, _| (number, inlines.len()));
        assert!(matches!(&grid.rows[1][0], Cell::Stack(parts) if parts.len() == 3));
        assert!(matches!(&grid.rows[1][1], Cell::Leaf(_)));
        let mut all = Vec::new();
        for cell in grid.rows.iter().flatten() {
            let mut numbers = Vec::new();
            leaf_numbers(cell, &mut numbers);
            all.extend(numbers);
        }
        assert_eq!(all, [0, 1, 2, 3, 4, 5]);
        // The table's own count of the texts before a row is the grid's.
        assert_eq!((table.first_text(0), table.first_text(1)), (2, 6));
    }

    /// The numbers of the leaves of `cell` of a grid of `(number, _)`.
    fn leaf_numbers(cell: &Cell<(usize, usize)>, out: &mut Vec<usize>) {
        match cell {
            Cell::Leaf((number, _)) => out.push(*number),
            Cell::Table(grid) => (grid.rows.iter().flatten()).for_each(|c| leaf_numbers(c, out)),
            Cell::Stack(cells) => cells.iter().for_each(|c| leaf_numbers(c, out)),
        }
    }

    /// `inlines` as text, a strong run between `*`.
    fn shown(inlines: &[Inline]) -> String {
        inlines
            .iter()
            .map(|inline| match inline {
                Inline::Text(text) => text.clone(),
                Inline::Strong(inner) => format!("*{}*", shown(inner)),
                other => format!("{other:?}"),
            })
            .collect()
    }

    fn list(start: Option<u64>, items: Vec<ListItem>) -> Block {
        Block::List(List {
            start,
            tight: true,
            footnotes: false,
            items,
        })
    }

    fn item(checked: Option<bool>, blocks: Vec<Block>) -> ListItem {
        ListItem { checked, blocks }
    }

    fn paragraph(words: &str) -> Block {
        Block::Paragraph(text(words))
    }

    /// The texts of the leaves of the one cell of a table of `blocks`, and
    /// whether it is a stack.
    fn leaf_texts(blocks: Vec<Block>) -> (Vec<String>, bool) {
        let cell = TableCell::new(blocks);
        let expected = cell.texts();
        let table = Table::of_cells(vec![Alignment::Left], None, vec![vec![cell]]);
        let grid = table_grid(&table, |number, inlines, _, _| (number, shown(&inlines)));
        let mut leaves = Vec::new();
        collect(&grid.rows[0][0], &mut leaves);
        let numbers: Vec<usize> = leaves.iter().map(|(number, _)| *number).collect();
        assert_eq!(
            numbers,
            (0..expected).collect::<Vec<_>>(),
            "numbers and texts()"
        );
        let stack = matches!(grid.rows[0][0], Cell::Stack(_));
        (leaves.into_iter().map(|(_, text)| text).collect(), stack)
    }

    fn collect(cell: &Cell<(usize, String)>, out: &mut Vec<(usize, String)>) {
        match cell {
            Cell::Leaf(leaf) => out.push(leaf.clone()),
            Cell::Table(grid) => grid.rows.iter().flatten().for_each(|c| collect(c, out)),
            Cell::Stack(cells) => cells.iter().for_each(|c| collect(c, out)),
        }
    }

    #[test]
    fn a_heading_in_a_cell_is_a_bold_leaf() {
        let heading = Block::Heading {
            level: 3,
            content: text("Head"),
            id: None,
        };
        let (leaves, stack) = leaf_texts(vec![heading, paragraph("and text")]);
        assert_eq!(leaves, ["*Head*", "and text"]);
        assert!(stack);
    }

    #[test]
    fn a_centred_block_in_a_cell_is_the_leaves_of_its_blocks_uncentred() {
        let inner = list(None, vec![item(None, vec![paragraph("b")])]);
        let centred = Block::Centered(vec![paragraph("a"), inner]);
        let (leaves, stack) = leaf_texts(vec![centred, paragraph("c")]);
        assert_eq!(leaves, ["a", "• b", "c"]);
        assert!(stack);
    }

    #[test]
    fn a_list_in_a_cell_is_a_leaf_for_each_item_with_its_marker_and_nested_lists_indented() {
        let nested = list(None, vec![item(None, vec![paragraph("b")])]);
        let bullets = list(
            None,
            vec![
                item(None, vec![paragraph("a"), nested]),
                item(None, vec![paragraph("c")]),
            ],
        );
        let numbers = list(
            Some(8),
            vec![
                item(None, vec![paragraph("d")]),
                item(None, vec![paragraph("e")]),
            ],
        );
        let (leaves, stack) = leaf_texts(vec![bullets, numbers]);
        assert_eq!(leaves, ["• a", "\u{a0}\u{a0}◦ b", "• c", "8. d", "9. e"]);
        assert!(stack);
        // One item is one leaf, and no stack.
        let (leaves, stack) = leaf_texts(vec![list(None, vec![item(None, vec![paragraph("x")])])]);
        assert_eq!((leaves, stack), (vec!["• x".to_owned()], false));
    }

    #[test]
    fn an_item_of_several_blocks_or_none_or_a_box_has_its_marker_and_a_leaf_for_each_block() {
        let heading = Block::Heading {
            level: 2,
            content: text("h"),
            id: None,
        };
        let items = vec![
            item(None, vec![paragraph("one"), paragraph("two")]),
            item(None, Vec::new()),
            item(Some(true), vec![paragraph("done")]),
            item(Some(false), vec![paragraph("todo")]),
            item(None, vec![heading]),
            item(
                None,
                vec![list(None, vec![item(None, vec![paragraph("deep")])])],
            ),
        ];
        let (leaves, _) = leaf_texts(vec![list(None, items)]);
        assert_eq!(
            leaves,
            [
                "• one",
                "\u{a0}\u{a0}two",
                "•",
                "☑ done",
                "☐ todo",
                "• *h*",
                "•",
                "\u{a0}\u{a0}◦ deep",
            ]
        );
    }

    #[test]
    fn the_texts_of_a_cell_are_the_leaves_the_grid_makes_of_it() {
        let cells = [
            TableCell::new(Vec::new()),
            cell_of(&[""]),
            cell_of(&["a"]),
            cell_of(&["a", "b"]),
            cell_of(&["a", "b", "c", "d"]),
        ];
        for cell in cells {
            let expected = cell.texts();
            let table = Table::of_cells(vec![Alignment::Left], None, vec![vec![cell]]);
            let grid = table_grid(&table, |number, _, _, _| number);
            assert_eq!(grid.rows[0][0].leaves(), expected);
        }
    }

    #[test]
    fn a_leaf_is_given_the_inlines_of_a_parsed_cell_where_they_are_and_the_default_look() {
        let table = Table::new(
            vec![Alignment::Left],
            text_row(&["h"]),
            vec![text_row(&["a"])],
        );
        let grid = table_grid(&table, |_, inlines, _, look| {
            (
                matches!(inlines, Cow::Borrowed(_)),
                *look == CellLook::default(),
            )
        });
        assert!((grid.rows.iter().flatten()).all(|cell| matches!(cell, Cell::Leaf((true, true)))));
    }

    fn text_row(cells: &[&str]) -> Vec<Vec<Inline>> {
        cells.iter().map(|cell| text(cell)).collect()
    }

    #[test]
    fn columns_come_from_the_longest_row_and_the_body_leaves_out_the_header() {
        let grid = table_grid(&table(), |_, inlines, _, _| inlines.len());
        assert_eq!(grid.columns(), 2);
        assert_eq!(grid.body().len(), 2);
        let empty = Grid::<()> {
            rows: Vec::new(),
            alignments: Vec::new(),
            header_row: true,
            header_column: false,
        };
        assert_eq!((empty.columns(), empty.body().len()), (0, 0));
    }

    /// Leaves that are their own numbers.
    struct Numbers;

    impl Leaves<usize> for Numbers {
        fn key(&self, number: usize, _: &str) -> usize {
            number
        }
        fn text(&self, number: usize, _: &str) -> usize {
            number
        }
        fn empty(&self, number: usize) -> usize {
            number
        }
        fn yaml(&self, number: usize, _: &str) -> usize {
            number
        }
    }

    /// The numbers of the leaves of `cell`, in the order it holds them.
    fn numbers(cell: &Cell<usize>, out: &mut Vec<usize>) {
        match cell {
            Cell::Leaf(number) => out.push(*number),
            Cell::Table(grid) => grid.rows.iter().flatten().for_each(|c| numbers(c, out)),
            Cell::Stack(cells) => cells.iter().for_each(|c| numbers(c, out)),
        }
    }

    #[test]
    fn the_cells_of_a_table_are_numbered_a_row_at_a_time_from_the_header() {
        let grid = table_grid(&table(), |number, _, _, _| number);
        let mut all = Vec::new();
        grid.rows
            .iter()
            .flatten()
            .for_each(|c| numbers(c, &mut all));
        assert_eq!(all, [0, 1, 2, 3, 4]);
    }

    #[test]
    fn the_leaves_of_front_matter_are_numbered_a_key_and_then_its_value_and_what_is_in_it() {
        let yaml = "title: A\nmeta:\n  year: 1\n  deep:\n    more: 2\nstops:\n  - name: B\n    km: 3\n  - plain\ntags: [a, b]\nnone: {}\n";
        let Block::FrontMatter(front_matter) =
            &crate::typeset::parse::parse(&format!("---\n{yaml}---\n")).blocks[0].clone()
        else {
            panic!("front matter")
        };
        let Some(Ok(Value::Map(entries))) = &front_matter.value else {
            panic!("a map")
        };
        let grid = front_matter_grid(entries, &Numbers);
        let mut all = Vec::new();
        grid.rows
            .iter()
            .flatten()
            .for_each(|c| numbers(c, &mut all));
        assert_eq!(all, (0..all.len()).collect::<Vec<_>>());
        assert_eq!(all.len(), 18);
    }

    // The least widths, the most, the room, and the widths both give.
    type Case = (
        &'static [usize],
        &'static [usize],
        usize,
        Option<&'static [usize]>,
    );

    /// Cases on which the cell layout's `shrink` and the pixel layout's
    /// `share` must agree, with one cell or one pixel to a unit: the least
    /// and most width of each column, and the room. The last value is the
    /// widths both give, or `None` where the least widths do not fit, when
    /// only whether they fit is compared.
    const SHARED_CASES: &[Case] = &[
        // The content fits, so every column takes its most.
        (&[10, 20], &[30, 40], 100, Some(&[30, 40])),
        // The spare room goes to the columns that can grow, in proportion.
        (&[10, 20], &[30, 60], 60, Some(&[20, 40])),
        (&[10, 10, 10], &[20, 30, 40], 60, Some(&[15, 20, 25])),
        // A column at its least takes none of the spare room.
        (&[10, 20], &[10, 60], 40, Some(&[10, 30])),
        // The least widths use up all the room.
        (&[30, 40], &[50, 60], 70, Some(&[30, 40])),
        // The least widths do not fit.
        (&[30, 40], &[50, 60], 60, None),
    ];

    #[test]
    fn the_cell_and_pixel_sharings_agree_on_the_shared_cases() {
        let pixels = |widths: &[usize]| widths.iter().map(|&w| w as f32).collect::<Vec<_>>();
        for &(least, most, room, expected) in SHARED_CASES {
            let mut cells = most.to_vec();
            let cells_fit = shrink(&mut cells, least, room);
            let (shared, breaks) = share(&pixels(least), &pixels(most), room as f32);
            assert_eq!(cells_fit, !breaks, "fit for {least:?} {most:?} {room}");
            if let Some(expected) = expected {
                assert_eq!(cells, expected, "cells for {least:?} {most:?} {room}");
                assert_eq!(shared, pixels(expected), "pixels for {least:?} {most:?}");
            }
        }
    }
}

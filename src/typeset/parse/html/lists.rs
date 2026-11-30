//! The `<ul>`, `<ol>` and `<dl>` of a container read as lists of the model, each `<li>` an item whose blocks are read as a `<details>` reads its own.
//!
//! The list reads its `<li>` children itself, and drops the white space and
//! comments between them. Every `<li>` it reads is an item, also an empty
//! one that something ended, as in `<li><li>b`. A list that holds anything
//! else has been dissolved before it gets here (`Holds::Only`), and an `<li>`
//! that no list reads is dissolved on its own, so a list with no item at all
//! is left to the caller, as source.
//!
//! - At `html_tags = "hide"` an item that held something as written and draws
//!   nothing now is dropped, and the list when no item is left, as in
//!   Markdown; `<li></li>` and an item with a task box stay.
//! - `<ol start>` numbers from a number of at most nine digits, the most
//!   that comrak takes, and from 1 for anything else; a `<ul>` has no start.
//! - The list is tight unless an item holds two blocks that are neither lists
//!   nor HTML (a dim tag, an `<hr>`), so an item with its nested lists is
//!   tight, as `- a` with `  - b` is, and `- <center>a</center>` is tight at
//!   every level, as comrak takes tightness from the source.
//! - The places are those of a Markdown list: the list's own, and for each
//!   item no place of its own, only the places of its blocks.
//! - An item that starts with an `<input type="checkbox">` is a task item,
//!   ticked when the box is `checked`, at the level that reads boxes; the
//!   tag is no text of the item. Elsewhere a box is a tag with no effect.
//! - A `<dl>` is a definition list: a `<dt>` starts an item with its inlines
//!   as the term, and a `<dd>` adds its blocks to the last item, or starts one
//!   with an empty term when no `<dt>` came before it. A `<div>` round some of
//!   them is looked through; anything else in the `<dl>`, or a block in a
//!   `<dt>`, leaves the list as source. It is tight unless a `<dd>` holds two
//!   blocks that are neither lists nor HTML, and hidden as the list of an
//!   `<ul>` is.

use super::blocks::Reader;
use super::elements::{self, Treatment};
use super::tree::{NodeKind, Opened};
use crate::typeset::model::{Block, DefinitionList, Inline, List, ListItem};
use crate::typeset::parse::{Position, draws_nothing, emptied};

/// The most digits of a number that `start` may have: comrak's limit.
const START_DIGITS: usize = 9;

impl Reader<'_> {
    /// The list that the `<ul>` or `<ol>` at `node`, `open`, is, with its
    /// place `position`, onto `out`; `false` when it holds no `<li>` and is
    /// not a list.
    pub(super) fn list(
        &mut self,
        node: usize,
        open: &Opened,
        position: Position,
        out: &mut Vec<(Block, Position)>,
    ) -> bool {
        let tree = self.tree;
        let items: Vec<usize> = (self.children[node].iter().copied())
            .filter(|&child| matches!(tree.nodes[child].kind, NodeKind::Element(_)))
            .collect();
        if items.is_empty() {
            return false;
        }
        let mut read = Vec::with_capacity(items.len());
        let mut places = Vec::with_capacity(items.len());
        for item in items {
            // What an item holds is placed in its HTML blocks, as what a
            // `<details>` holds is.
            let task = self.task_box(item);
            let blocks = self.inside(item, task.map(|(node, _)| node), None);
            let (blocks, children): (Vec<_>, Vec<_>) = blocks.into_iter().unzip();
            // Hiding the tags may leave an item with nothing, as in
            // Markdown; what is empty as written, or has a box, stays.
            let held = !self.holds_nothing(item);
            if emptied(held, blocks.is_empty() && task.is_none(), self.tags) {
                continue;
            }
            read.push(ListItem {
                checked: task.map(|(_, ticked)| ticked),
                blocks,
            });
            places.push(Position { at: None, children });
        }
        if read.is_empty() {
            return true;
        }
        let tight = read.iter().all(|item| {
            let flat = (item.blocks.iter())
                .filter(|block| !matches!(block, Block::List(_) | Block::Html(_)));
            flat.count() < 2
        });
        let list = Block::List(List {
            start: (open.row.name == "ol").then(|| start(open)),
            tight,
            footnotes: false,
            items: read,
        });
        out.push((
            list,
            Position {
                children: places,
                ..position
            },
        ));
        true
    }

    /// The definition list that the `<dl>` at `node` is, with its place
    /// `position`, onto `out`; `false` when it holds no `<dt>` or `<dd>`, or
    /// holds something that is not read as one, and is then source.
    pub(super) fn definitions(
        &mut self,
        node: usize,
        position: Position,
        out: &mut Vec<(Block, Position)>,
    ) -> bool {
        let tree = self.tree;
        let Some(parts) = self.terms_and_definitions(node) else {
            return false;
        };
        if parts.is_empty() {
            return false;
        }
        let mut built: Vec<Built> = Vec::new();
        let mut tight = true;
        for part in parts {
            let NodeKind::Element(open) = &tree.nodes[part].kind else {
                continue;
            };
            if open.row.treatment == Treatment::Term {
                if !self.holds_allowed(part, open) {
                    return false;
                }
                let ((first, from), (last, to)) = self.ends(part, open);
                let to = if first == last { to } else { from };
                built.push(Built {
                    term: self.inlines(part),
                    term_at: self.place(first, &(from..to), None),
                    held: !self.holds_nothing(part),
                    blocks: Vec::new(),
                });
                continue;
            }
            // A `<dd>` adds to the last item, or starts one with no term.
            if built.is_empty() {
                built.push(Built::untermed());
            }
            let blocks = self.inside(part, None, None);
            let flat = (blocks.iter())
                .filter(|(block, _)| !matches!(block, Block::List(_) | Block::Html(_)))
                .count();
            tight &= flat < 2;
            let item = built.last_mut().expect("an item was pushed");
            item.held |= !self.holds_nothing(part);
            item.blocks.extend(blocks);
        }
        let mut read = Vec::with_capacity(built.len());
        let mut places = Vec::with_capacity(built.len());
        for item in built {
            // Hiding the tags may leave an item with nothing: its term and
            // its definitions, as in Markdown; what is empty as written stays.
            let empty = draws_nothing(&item.term) && item.blocks.is_empty();
            if emptied(item.held, empty, self.tags) {
                continue;
            }
            let mut blocks = vec![Block::Term(item.term)];
            let mut children = vec![item.term_at];
            for (block, at) in item.blocks {
                blocks.push(block);
                children.push(at);
            }
            read.push(ListItem {
                checked: None,
                blocks,
            });
            places.push(Position { at: None, children });
        }
        if read.is_empty() {
            return true;
        }
        let list = Block::DefinitionList(DefinitionList { tight, items: read });
        out.push((
            list,
            Position {
                children: places,
                ..position
            },
        ));
        true
    }

    /// The `<dt>` and `<dd>` that the `<dl>` at `node` holds, in order, with
    /// those of a `<div>` round some of them in its place. `None` when the
    /// `<dl>` holds anything else, or the `<div>` does.
    fn terms_and_definitions(&self, node: usize) -> Option<Vec<usize>> {
        let tree = self.tree;
        let mut parts = Vec::new();
        for &child in &self.children[node] {
            let NodeKind::Element(open) = &tree.nodes[child].kind else {
                continue;
            };
            match open.row.treatment {
                Treatment::Term | Treatment::Definition => parts.push(child),
                _ if open.row.name == "div" => {
                    for &inner in &self.children[child] {
                        match &tree.nodes[inner].kind {
                            NodeKind::Element(inner_open)
                                if matches!(
                                    inner_open.row.treatment,
                                    Treatment::Term | Treatment::Definition
                                ) =>
                            {
                                parts.push(inner);
                            }
                            NodeKind::Comment => {}
                            _ if self.blank(inner) => {}
                            _ => return None,
                        }
                    }
                }
                _ => return None,
            }
        }
        Some(parts)
    }

    /// The task box that starts the item `item`: its first content that is
    /// neither white space nor a comment is an `<input>` of `type` checkbox,
    /// in any case, at a level that reads boxes. Its node, and whether its
    /// tag is `checked`.
    fn task_box(&self, item: usize) -> Option<(usize, bool)> {
        let row = elements::get("input")?;
        if row.treatment != Treatment::Input || !row.level.is_read_at(self.level) {
            return None;
        }
        let first = self.children[item].iter().copied().find(|&child| {
            !self.blank(child) && !matches!(self.tree.nodes[child].kind, NodeKind::Comment)
        })?;
        match &self.tree.nodes[first].kind {
            NodeKind::Tag { tag, end: false }
                if tag.name == "input"
                    && tag
                        .get("type")
                        .is_some_and(|kind| kind.eq_ignore_ascii_case("checkbox")) =>
            {
                Some((first, tag.get("checked").is_some()))
            }
            _ => None,
        }
    }
}

/// An item of a definition list while it is read: its term, and the blocks
/// of its definitions.
struct Built {
    term: Vec<Inline>,
    /// The place of the term, `None` when there is no term.
    term_at: Position,
    /// Whether the `<dt>` or a `<dd>` of the item holds anything as written.
    held: bool,
    blocks: Vec<(Block, Position)>,
}

impl Built {
    /// An item with no term, for a `<dd>` that no `<dt>` comes before.
    fn untermed() -> Self {
        Self {
            term: Vec::new(),
            term_at: Position {
                at: None,
                children: Vec::new(),
            },
            held: false,
            blocks: Vec::new(),
        }
    }
}

/// The number that the `<ol>` `open` starts from: its `start` when that is a
/// number of at most `START_DIGITS` digits, else 1.
fn start(open: &Opened) -> u64 {
    open.tag
        .get("start")
        .map(str::trim_ascii)
        .filter(|digits| {
            (1..=START_DIGITS).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
        })
        .and_then(|digits| digits.parse().ok())
        .unwrap_or(1)
}

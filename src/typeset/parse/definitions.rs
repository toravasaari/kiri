//! Definition lists in Markdown, as comrak's `description_lists` reads them:
//! `Term` over one or more `: definition` lines.
//!
//! comrak gives each definition its own item, the second and later ones of a
//! term with no term of their own. The model has one item for each term:
//! its first block is the term, then the blocks of every definition of it,
//! as `Block::DefinitionList` says. A term is a paragraph in comrak's
//! tree; Markdown has no syntax for several terms over one definition, so
//! two lines of term are one term.

use comrak::Node;
use comrak::nodes::NodeValue;

use super::unknown::Unknown;
use super::{Block, ListItem, Position, blocks, draws_nothing, emptied, inlines};
use crate::typeset::model::DefinitionList;

/// The definition list that the `DescriptionList` node `list` is, with the
/// places of its items. The items that hiding the tags has left with
/// nothing are not in it, and nor is the list when all of them are.
pub(super) fn read(
    list: Node<'_>,
    unknown: &mut Unknown,
) -> Option<(DefinitionList, Vec<Position>)> {
    let mut tight = true;
    let mut items: Vec<ListItem> = Vec::new();
    let mut positions: Vec<Position> = Vec::new();
    // The last item is a term that hiding the tags emptied, with no
    // definition yet; a term-less definition after it still joins it.
    let mut hollow = false;
    // The line the last item of comrak ends on.
    let mut ended: Option<usize> = None;
    for item in list.children() {
        if let NodeValue::DescriptionItem(read) = &item.data().value {
            tight &= read.tight;
        }
        let before = ended.replace(item.data().sourcepos.end.line);
        let term = item
            .children()
            .find(|node| matches!(node.data().value, NodeValue::DescriptionTerm));
        let details = (item.children())
            .find(|node| matches!(node.data().value, NodeValue::DescriptionDetails));
        let (defined, mut places): (Vec<_>, Vec<_>) = (details.into_iter())
            .flat_map(|details| blocks(details, unknown))
            .unzip();
        let mut own = Vec::new();
        let mut own_places = Vec::new();
        match term {
            // A definition of the term before it: its blocks join that
            // item, after those of the earlier definitions.
            None if !items.is_empty() => {
                let (item, position) = (items.last_mut(), positions.last_mut());
                if let (Some(item), Some(position)) = (item, position) {
                    hollow &= defined.is_empty();
                    item.blocks.extend(defined);
                    position.children.append(&mut places);
                }
                continue;
            }
            // A definition with no term to join, which Markdown cannot
            // write first: the term is empty.
            None => {
                own.push(Block::Term(Vec::new()));
                own_places.push(Position {
                    at: None,
                    children: Vec::new(),
                });
            }
            Some(term) => {
                // comrak calls an item tight whatever lies between entries;
                // a blank line before a term makes the list loose.
                let line = term.data().sourcepos.start.line;
                tight &= before.is_none_or(|ended| line <= ended + 1);
                if std::mem::take(&mut hollow) {
                    items.pop();
                    positions.pop();
                }
                unknown.hid = false;
                let content = (term.first_child())
                    .map(|paragraph| inlines(paragraph, unknown))
                    .unwrap_or_default();
                // A term that hiding the tags emptied has no text, and goes
                // when no definition is left to it.
                let hidden = draws_nothing(&content) && unknown.hid;
                hollow = hidden && defined.is_empty();
                own.push(Block::Term(if hidden { Vec::new() } else { content }));
                own_places.push(Position::exact(term.data().sourcepos));
            }
        }
        own.extend(defined);
        own_places.append(&mut places);
        items.push(ListItem {
            checked: None,
            blocks: own,
        });
        positions.push(Position {
            at: None,
            children: own_places,
        });
    }
    if hollow {
        items.pop();
        positions.pop();
    }
    if emptied(
        list.first_child().is_some(),
        items.is_empty(),
        unknown.html_tags,
    ) {
        return None;
    }
    Some((DefinitionList { tight, items }, positions))
}

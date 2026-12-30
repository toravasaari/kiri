//! How deep the blocks and the inlines of a document may nest, and what is read of the nesting past that.
//!
//! Every walk of a document goes into its blocks and inlines one level at a
//! time, on the stack, so a file must not choose how deep they go. Blocks
//! nest [`MAX_DEPTH`] deep, whether Markdown or HTML makes them, and the
//! inlines of a text [`NESTING`] deep. What is in a container past that is
//! read as if it was in the last one that fits: its text is shown, and only
//! the quote, the list or the emphasis round it is left out.

use comrak::Node;
use comrak::nodes::NodeValue;

/// How many blocks may be in one another: quotes, lists, alerts, the
/// elements of HTML that nest, and the others that hold blocks. The tags of
/// HTML past it stay as written, with no warning. YAML front matter whose
/// lists and maps are written deeper than this is refused; aliases in one
/// another may still make a value some 2,000 deep, which their own limit ends.
pub(super) const MAX_DEPTH: usize = 256;

/// How many inlines may be in one another: emphasis, links and the tags of
/// HTML that make them.
pub(super) const NESTING: usize = 100;

/// Whether `node` is a block that holds blocks.
pub(super) fn holds_blocks(node: Node<'_>) -> bool {
    use NodeValue::*;
    matches!(
        node.data().value,
        BlockQuote
            | MultilineBlockQuote(_)
            | Alert(_)
            | List(_)
            | Item(_)
            | TaskItem(_)
            | DescriptionList
            | DescriptionItem(_)
            | DescriptionTerm
            | DescriptionDetails
    )
}

/// Whether `node` is an inline that holds inlines.
pub(super) fn holds_inlines(node: Node<'_>) -> bool {
    use NodeValue::*;
    matches!(
        node.data().value,
        Emph(_) | Strong(_) | Strikethrough(_) | Link(_) | Image(_)
    )
}

/// The blocks in `node` and in the containers in it that hold no blocks
/// themselves, in order. It goes down without the stack: `node` may be nested
/// as deep as its file is long.
pub(super) fn leaves(node: Node<'_>) -> Vec<Node<'_>> {
    let mut found = Vec::new();
    // The nodes still to come, the next one last.
    let mut next = vec![node];
    while let Some(node) = next.pop() {
        match holds_blocks(node) {
            true => next.extend(node.reverse_children()),
            false => found.push(node),
        }
    }
    found
}

#[cfg(test)]
mod tests;

//! Definition lists in reading mode's page: a term in bold, and its
//! definitions indented as a list's items are.

use crate::typeset::model::{Block, DefinitionList, Inline};
use crate::typeset::reading::page::{Flow, Look, block_margins, marked_runs};
use crate::typeset::reading::text;

/// The margins above and below a term, from the look's spacing.
pub(super) fn term_margins(look: &Look) -> (f32, f32) {
    (
        look.spacing.term_above * look.size,
        look.spacing.term_gap * look.size,
    )
}

/// The margins above and below a definition list: none above, as the term
/// that starts it has the margin of the block above, and below its last
/// definition the list's own.
pub(super) fn list_margins(look: &Look) -> (f32, f32) {
    (0.0, look.spacing.definition_below * look.size)
}

impl Flow<'_> {
    /// Lays a definition list out at `x`, `width` pixels wide, `depth` lists
    /// deep. All its items are one flow, so that the margin below a
    /// definition meets the margin above the next term and the larger of the
    /// two is the gap; the margin below the last definition is dropped, and
    /// the list's own is the gap after it. A definition does not raise
    /// `depth`.
    pub(super) fn definition_list(
        &mut self,
        list: &DefinitionList,
        x: f32,
        width: f32,
        depth: usize,
    ) {
        let look = *self.look;
        let indent = look.spacing.list_indent * look.size;
        let mut inner = self.child(&look, self.y);
        for (number, item) in list.items.iter().enumerate() {
            for (index, block) in item.blocks.iter().enumerate() {
                inner.top(block_margins(block, &look).0);
                let (left, room) = match block {
                    Block::Term(_) => (x, width),
                    _ => (x + indent, width - indent),
                };
                inner.step(number, |flow| {
                    flow.step(index, |flow| flow.block(block, left, room, depth));
                });
            }
        }
        self.take(&mut inner);
        self.y = inner.y;
    }

    /// Lays a term out in bold, at the size of the text. An empty one has no
    /// line.
    pub(super) fn term(&mut self, content: &[Inline], x: f32, width: f32) {
        if content.is_empty() {
            return;
        }
        let look = *self.look;
        let style = text::Look {
            size: look.size,
            line_height: look.spacing.line_height,
            weight: look.spacing.bold,
            color: look.text,
            align: self.align(),
            ..text::Look::PLAIN
        };
        let runs = marked_runs(content, &look, self.ink(width), style.color);
        let paragraph = text::lay_out(self.fonts, &runs, &style, width);
        self.y += self.text(paragraph, x);
    }
}

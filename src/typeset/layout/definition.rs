//! Definition lists in text mode: a term in bold, and its definitions
//! indented as a list's items are.

use crate::typeset::layout::{Context, Layout};
use crate::typeset::model::{Block, DefinitionList, Inline};
use crate::typeset::style::{Line, Span, Style};
use crate::typeset::text::{self, Part};

/// The columns a definition is indented by: the width of a bullet and its
/// space, as a list indents its items.
const INDENT: usize = 2;

impl Layout<'_> {
    /// The term of each item in bold, and its definitions below it, indented.
    /// A loose list has a blank row between its entries.
    pub(super) fn definition_list(
        &self,
        list: &DefinitionList,
        width: usize,
        context: Context,
    ) -> Vec<Line> {
        // A definition does not raise the depth of the lists in it; its
        // blocks are separated as blocks outside a list item are.
        let inner = Context {
            nested: true,
            tight: false,
            ..context
        };
        let inside = width.saturating_sub(INDENT).max(1);
        let mut lines = Vec::new();
        for (index, item) in list.items.iter().enumerate() {
            if index > 0 && !list.tight {
                lines.push(Line::blank());
            }
            lines.extend(self.step(index, || {
                let mut item_lines = Vec::new();
                for (at, block) in item.blocks.iter().enumerate() {
                    let term = matches!(block, Block::Term(_));
                    let mut block_lines =
                        self.block_at(at, block, if term { width } else { inside }, inner);
                    if !term {
                        for line in block_lines.iter_mut().filter(|line| !line.is_blank()) {
                            line.indent(Span::new(&" ".repeat(INDENT), Style::default()));
                        }
                    }
                    // No blank row from a term to its first definition.
                    let blank = at > 1;
                    crate::typeset::layout::append_block(&mut item_lines, block_lines, blank);
                }
                item_lines
            }));
        }
        lines
    }

    /// A term: its inlines in bold. An empty term draws no line.
    pub(super) fn term(&self, block: &Block, content: &[Inline], width: usize) -> Vec<Line> {
        self.text_is(text::number(block, Part::Content));
        if content.is_empty() {
            return Vec::new();
        }
        let bold = self.style(Style {
            bold: true,
            ..Style::default()
        });
        self.inline_paragraph(content, &bold, width)
    }
}

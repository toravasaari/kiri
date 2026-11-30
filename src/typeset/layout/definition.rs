//! Definition lists.

use crate::typeset::layout::{Context, Layout};
use crate::typeset::model::{DefinitionList, Inline};
use crate::typeset::style::Line;

impl Layout<'_> {
    pub(super) fn definition_list(
        &self,
        _list: &DefinitionList,
        _width: usize,
        _context: Context,
    ) -> Vec<Line> {
        // STUB: drawn in the next step.
        Vec::new()
    }

    pub(super) fn term(&self, _content: &[Inline], _width: usize) -> Vec<Line> {
        Vec::new()
    }
}

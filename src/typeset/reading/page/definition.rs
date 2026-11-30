//! Definition lists in reading mode's page.

use crate::typeset::model::{DefinitionList, Inline};
use crate::typeset::reading::page::Flow;

impl Flow<'_> {
    pub(super) fn definition_list(
        &mut self,
        _list: &DefinitionList,
        _x: f32,
        _width: f32,
        _depth: usize,
    ) {
        // STUB: drawn in the next step.
    }

    pub(super) fn term(&mut self, _content: &[Inline], _x: f32, _width: f32) {}
}

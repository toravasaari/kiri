//! What the top row of a code block's box holds, decided once for both
//! layouts, each of which places it in one function of its own.

/// The pieces on the top row of a code block's box.
pub(crate) struct TopRow<'a> {
    /// The name of the block's language.
    pub(crate) name: Option<&'a str>,
    /// Whether it ends in the copy icon.
    pub(crate) icon: bool,
}

impl<'a> TopRow<'a> {
    /// What the top row of a block in `language` holds, in a look that
    /// shows names when `names`, and the copy icon when `icon`, which the
    /// block takes when it can be copied and a click copies it.
    pub(crate) fn of(language: Option<&'a str>, names: bool, icon: bool) -> Self {
        Self {
            name: language.filter(|language| names && !language.is_empty()),
            icon,
        }
    }
}

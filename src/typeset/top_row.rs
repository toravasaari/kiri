//! What the top row of a code block's box holds, decided once for both
//! layouts, each of which places it in one function of its own.

/// The pieces on the top row of a code block's box.
pub(crate) struct TopRow<'a> {
    /// The name of the block's language.
    pub(crate) name: Option<&'a str>,
}

impl<'a> TopRow<'a> {
    /// What the top row of a block in `language` holds, in a look that
    /// shows names when `names`.
    pub(crate) fn of(language: Option<&'a str>, names: bool) -> Self {
        Self {
            name: language.filter(|language| names && !language.is_empty()),
        }
    }
}

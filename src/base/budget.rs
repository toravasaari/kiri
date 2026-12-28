//! The rule that picks what to let go of when a budget of bytes is over: the least recently used first.
//!
//! Its four users are the terminal layer's ledger of what the terminal holds,
//! the state engine's choice of the decoded pictures the pager lets go of
//! (`src/session/eviction.rs`) and of the texts of a PDF's pages
//! (`src/session/page_texts.rs`), and the encoder's share of the stills
//! prepared off the loop (`src/present/encoder/stills.rs`). Each keeps its own
//! budget and its own filters (what is in view, what nothing holds), and passes
//! in the candidates that are left; the rule only sorts and counts.

/// An entry that may be let go of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate<K> {
    pub key: K,
    /// The bytes it holds, which go off the total when it is let go of.
    pub bytes: u64,
    /// When it was last used: a smaller number is longer ago.
    pub used: u64,
    /// Whether it is near what is shown; such an entry goes only after all
    /// that are not near.
    pub near: bool,
    /// Tells two entries apart when the rest is equal, so that the order
    /// does not depend on how the candidates came in.
    pub tie: u32,
}

/// The keys to let go of so that no more than `budget` bytes are held, out
/// of `candidates`. `total` is every byte held now, the candidates' own and
/// what is not a candidate included, and what is yet to come in too. The keys
/// come in the order they should go: not near before near, then the one used
/// longest ago, then by `tie`; the list stops when the total is within the
/// budget, or when there are no candidates left.
pub fn over<K>(total: u64, budget: u64, mut candidates: Vec<Candidate<K>>) -> Vec<K> {
    candidates.sort_by_key(|candidate| (candidate.near, candidate.used, candidate.tie));
    let mut total = total;
    let mut keys = Vec::new();
    for candidate in candidates {
        if total <= budget {
            break;
        }
        total = total.saturating_sub(candidate.bytes);
        keys.push(candidate.key);
    }
    keys
}

#[cfg(test)]
mod tests;

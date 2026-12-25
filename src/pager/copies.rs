//! The pager's handle on reading mode's scaled copies: their weights for the budget, and the copies it lets go of.

use std::cell::RefCell;
use std::rc::Rc;

use crate::session::eviction::Copies;
use crate::typeset::reading::engine::{PictureCache, PictureKey, Reading};

/// The cache of reading mode's copies, whichever of reading mode and the
/// mode `M` turns to is on: it is the same cache in both. Without reading
/// mode there is none.
#[derive(Default)]
pub(super) struct Copied {
    cache: Option<Rc<RefCell<PictureCache>>>,
    /// The documents of the views closed whose copies a layout still held
    /// then.
    closed: Vec<usize>,
    /// Whether reading mode was on when the round started: the copies are
    /// weighed for that mode for the whole round.
    reading: bool,
}

impl Copied {
    /// The handle on the cache of `reading`.
    pub(super) fn of(reading: Option<&Reading>) -> Self {
        Self {
            cache: reading.map(|reading| reading.pictures.clone()),
            closed: Vec::new(),
            reading: false,
        }
    }

    /// Notes whether reading mode is on at the start of a round.
    pub(super) fn begin_round(&mut self, reading: bool) {
        self.reading = reading;
    }

    /// The copies as the budget weighs them, in the mode of the round.
    pub(super) fn weigh(&self) -> Copies {
        let weights = (self.cache.as_ref()).map_or(Vec::new(), |cache| cache.borrow().weights());
        Copies::new(weights, self.reading)
    }

    /// Lets go of the spare copy `key`.
    pub(super) fn let_go(&self, key: &PictureKey) {
        if let Some(cache) = &self.cache {
            cache.borrow_mut().let_go(key);
        }
    }

    /// Lets go of the spare copies of the images of `document`, which is
    /// closed. The layouts that hold some of them go only after this, so the
    /// document is told again at the start of the next round
    /// ([`Copied::forget_closed`]), by which time those are spare.
    pub(super) fn close(&mut self, document: usize) {
        if let Some(cache) = &self.cache {
            self.closed.push(document);
            cache.borrow_mut().forget(document);
        }
    }

    /// Lets go of the copies of the closed documents that were held when
    /// they were closed, and are spare now. A document stays told until
    /// the cache holds no copy of it.
    pub(super) fn forget_closed(&mut self) {
        let Some(cache) = &self.cache else { return };
        if self.closed.is_empty() {
            return;
        }
        let mut cache = cache.borrow_mut();
        for document in &self.closed {
            cache.forget(*document);
        }
        let left = cache.weights();
        let held = |document: &usize| left.iter().any(|copy| copy.key.0.document() == *document);
        self.closed.retain(held);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_cache_a_closed_document_is_not_remembered() {
        let mut copied = Copied::default();
        copied.close(3);
        assert!(copied.closed.is_empty());
    }
}

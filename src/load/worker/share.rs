//! A share of the handle of a document's worker, which the jobs of its pages
//! hold: the last share dropped ends the handle on a thread of its own.
//!
//! Ending a handle kills its worker and waits for the handle's thread
//! (`handle.rs`), which a thread that draws the view must not wait for, and
//! the last share may be dropped there.

use std::ops::Deref;
use std::sync::{Arc, Weak};

use super::handle::Handle;
use super::limits::Limits;
use super::protocol::Source;
use crate::load::order::Order;

/// A share of a handle, one for each job of the pages of a document and one
/// for whoever opened it.
#[derive(Clone)]
pub(crate) struct Share(Option<Arc<Handle>>);

impl Share {
    /// A first share of the handle of the worker of the document in
    /// `source`, kiri itself started with `limits`, whose requests go in an
    /// order of their own until the loads that run them tell theirs
    /// ([`Handle::follow`]).
    pub(crate) fn start(source: Source, limits: Limits) -> std::io::Result<Self> {
        let handle = Handle::start(source, limits, Order::default())?;
        Ok(Share(Some(Arc::new(handle))))
    }

    /// A first share of `handle`.
    #[cfg(test)]
    pub(crate) fn new(handle: Handle) -> Self {
        Share(Some(Arc::new(handle)))
    }

    /// The handle, not held: for what must not keep it alive.
    pub(crate) fn downgrade(&self) -> Weak<Handle> {
        Arc::downgrade(
            self.0
                .as_ref()
                .expect("a share holds its handle until it is dropped"),
        )
    }
}

impl Deref for Share {
    type Target = Handle;

    fn deref(&self) -> &Handle {
        self.0
            .as_deref()
            .expect("a share holds its handle until it is dropped")
    }
}

impl std::fmt::Debug for Share {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Share")
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        // `Arc::into_inner` gives the handle to exactly one of the shares
        // that are dropped last, also when two go at the same time on two
        // threads, and that one ends it elsewhere: neither ends it on its own
        // thread, as `Arc::try_unwrap` would let one of them.
        if let Some(handle) = self.0.take().and_then(Arc::into_inner) {
            std::thread::spawn(move || drop(handle));
        }
    }
}

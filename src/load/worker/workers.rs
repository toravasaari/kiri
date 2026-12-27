//! The workers of a run's PDFs, found by the number of the document each
//! draws.

use std::collections::BTreeMap;

use super::share::Share;

/// A share of the handle of each PDF's worker, by the number of its
/// document. A clone holds its own shares.
#[derive(Clone, Debug, Default)]
pub struct PdfWorkers(BTreeMap<usize, Share>);

impl PdfWorkers {
    /// The worker of the one PDF, the document numbered `document`.
    pub(crate) fn one(document: usize, worker: Share) -> Self {
        [(document, worker)].into_iter().collect()
    }

    /// The document numbered `document` is a PDF whose pages `worker` draws.
    pub(crate) fn insert(&mut self, document: usize, worker: Share) {
        self.0.insert(document, worker);
    }

    /// The worker of the document numbered `document`, if it is a PDF.
    pub(crate) fn get(&self, document: usize) -> Option<&Share> {
        self.0.get(&document)
    }

    /// Each worker with the number of its document, in their order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (usize, &Share)> {
        self.0.iter().map(|(&document, worker)| (document, worker))
    }

    /// Whether no document is a PDF.
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl FromIterator<(usize, Share)> for PdfWorkers {
    fn from_iter<T: IntoIterator<Item = (usize, Share)>>(workers: T) -> Self {
        PdfWorkers(workers.into_iter().collect())
    }
}

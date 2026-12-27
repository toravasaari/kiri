//! The workers of a run's PDFs, found by the number of the document each
//! draws.

use std::collections::BTreeMap;

use super::share::Share;

/// A share of the handle of each PDF's worker, by the number of its
/// document. A clone holds its own shares.
#[derive(Clone, Debug, Default)]
pub struct PdfWorkers {
    workers: BTreeMap<usize, Share>,
    /// Whether the PDFs are shown among several files, which are not read
    /// again, so that a changed one cannot be reloaded.
    among_files: bool,
}

impl PdfWorkers {
    /// The worker of the one PDF, the document numbered `document`.
    pub(crate) fn one(document: usize, worker: Share) -> Self {
        [(document, worker)].into_iter().collect()
    }

    /// The document numbered `document` is a PDF whose pages `worker` draws.
    pub(crate) fn insert(&mut self, document: usize, worker: Share) {
        self.workers.insert(document, worker);
    }

    /// The worker of the document numbered `document`, if it is a PDF.
    pub(crate) fn get(&self, document: usize) -> Option<&Share> {
        self.workers.get(&document)
    }

    /// Each worker with the number of its document, in their order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (usize, &Share)> {
        self.workers
            .iter()
            .map(|(&document, worker)| (document, worker))
    }

    /// The same workers, of PDFs that are shown among several files when
    /// `among_files`.
    pub(crate) fn among_files(self, among_files: bool) -> Self {
        Self {
            among_files,
            ..self
        }
    }

    /// Whether the PDFs are shown among several files.
    pub(crate) fn are_among_files(&self) -> bool {
        self.among_files
    }

    /// Whether no document is a PDF.
    pub(crate) fn is_empty(&self) -> bool {
        self.workers.is_empty()
    }
}

impl FromIterator<(usize, Share)> for PdfWorkers {
    fn from_iter<T: IntoIterator<Item = (usize, Share)>>(workers: T) -> Self {
        PdfWorkers {
            workers: workers.into_iter().collect(),
            among_files: false,
        }
    }
}

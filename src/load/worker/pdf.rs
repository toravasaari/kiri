//! The worker's work on a PDF: the document opened from its file, mapped
//! into memory, or from the bytes of an open, and its pages drawn.
//!
//! The drawing is `typeset::images::pdf`'s, by hayro; this file opens and
//! maps the file. It is built with the feature `pdf`; a kiri built without
//! it refuses every open (`worker.rs`).

use std::fs::File;
use std::sync::Arc;

use image::RgbaImage;

use super::protocol::{LISTED, Size, Source};
use super::serve::{Opened, Work};
use crate::typeset::images::pdf::{A4, Pdf};

/// The work of a worker that draws PDF pages: the document open, if one is.
#[derive(Default)]
pub struct Drawing {
    pdf: Option<Pdf>,
}

impl Work for Drawing {
    fn open(&mut self, from: Source) -> Result<Opened, String> {
        // The document before is closed first, so that the two are never
        // held at once.
        self.pdf = None;
        let pdf = match from {
            Source::Path(path) => {
                let file =
                    open_file(&path).map_err(|error| format!("cannot open the file: {error}"))?;
                Pdf::open(Arc::new(map(&file)?))?
            }
            Source::Bytes(bytes) => Pdf::open(bytes)?,
        };
        let count = pdf.count();
        // A page whose box is empty or absurd is listed as hayro takes it,
        // and drawing it is an error.
        let size = |index| pdf.size(index).unwrap_or(A4);
        let sizes = (0..count.min(LISTED)).map(size);
        let sizes = sizes.map(|(width, height)| Size { width, height });
        let sizes = sizes.collect();
        self.pdf = Some(pdf);
        Ok(Opened { count, sizes })
    }

    fn page(&mut self, index: usize, width: u32) -> Result<RgbaImage, String> {
        let pdf = self.pdf.as_ref().ok_or("no document is open")?;
        pdf.draw(index, width)
    }
}

/// The file at `path`, opened to be read. A FIFO or a device is opened
/// without waiting for a writer, so that mapping it fails at once.
fn open_file(path: &std::path::Path) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;

    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
}

/// `file` mapped into memory, read-only.
fn map(file: &File) -> Result<memmap2::Mmap, String> {
    // SAFETY: the map is read-only and the worker never writes through it,
    // but another program may change or shorten the file while it is
    // mapped, and Rust takes the bytes of a slice not to change. A
    // shortened file makes a read past its new end raise SIGBUS, which ends
    // the worker; the worker has no handler for it, and the pager tells from
    // how the worker ended that the file changed. A file changed in place
    // changes the bytes under hayro, which then reads another PDF, or a
    // damaged one. Either way only the worker is harmed: it
    // is a process of its own so that what a file does cannot reach the
    // pager, and nothing drawn from the map outlives it.
    unsafe { memmap2::Mmap::map(file) }.map_err(|error| format!("cannot map the file: {error}"))
}

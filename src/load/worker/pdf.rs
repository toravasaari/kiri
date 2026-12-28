//! The worker's work on a PDF: the document opened, its pages drawn, with
//! their links, and their texts read.
//!
//! The document is opened from its file, mapped into memory, or from the bytes
//! of an open.
//!
//! The drawing is `typeset::images::pdf`'s, by hayro; this file opens and
//! maps the file. It is built with the feature `pdf`; a kiri built without
//! it refuses every open (`worker.rs`).

use std::any::Any;
use std::collections::BTreeSet;
use std::fs::File;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use image::RgbaImage;

use super::protocol::{
    CEILING, Drawn, FILE_CHANGED, FileIdentity, Size, Source, TEXT_SLICE, TEXTS_BYTES,
};
use super::serve::{Opened, Work};
use crate::typeset::fonts::{Fonts, Region};
use crate::typeset::images::bookmarks::Bookmarks;
use crate::typeset::images::page_links::PageLink;
use crate::typeset::images::page_text::PageText;
use crate::typeset::images::pdf::{A4, Pdf};

/// The work of a worker that draws PDF pages: the document open, if one is.
pub struct Drawing {
    /// The fonts for what a document does not carry, scanned only when a
    /// page asks for one.
    fonts: Arc<Fonts>,
    pdf: Option<Pdf>,
    /// The file it was opened from, and its identity then, if it was.
    file: Option<(File, FileIdentity)>,
}

impl Drawing {
    /// No document open yet, and `fonts` for those that are.
    pub(super) fn new(fonts: Arc<Fonts>) -> Self {
        Self {
            fonts,
            pdf: None,
            file: None,
        }
    }

    /// An error when the file is no longer as it was opened. A file written
    /// while it was read may have given hayro other bytes, and what they
    /// gave is not of the document opened.
    fn unchanged(&self) -> Result<(), String> {
        match &self.file {
            Some((file, opened)) if identity(file)? != *opened => Err(FILE_CHANGED.into()),
            _ => Ok(()),
        }
    }
}

impl Work for Drawing {
    fn open(&mut self, from: Source) -> Result<Opened, String> {
        // The document before is closed first, so that the two are never
        // held at once.
        self.pdf = None;
        self.file = None;
        let fonts = Arc::clone(&self.fonts);
        let (pdf, file) = match from {
            Source::Path(path) => {
                let file =
                    open_file(&path).map_err(|error| format!("cannot open the file: {error}"))?;
                // Of the descriptor it maps, so that no other file can come
                // between.
                let identity = identity(&file)?;
                let map = Arc::new(map(&file)?);
                (caught(|| Pdf::open(map, fonts))??, Some((file, identity)))
            }
            Source::Bytes(bytes) => (caught(|| Pdf::open(bytes, fonts))??, None),
        };
        let count = pdf.count();
        within(count)?;
        // A page whose box is empty or absurd is listed as hayro takes it,
        // and drawing it is an error.
        let size = |index| pdf.size(index).unwrap_or(A4);
        let sizes = (0..count).map(size);
        let sizes = sizes.map(|(width, height)| Size { width, height });
        let sizes = sizes.collect();
        self.pdf = Some(pdf);
        let identity = file.as_ref().map(|&(_, identity)| identity);
        self.file = file;
        Ok(Opened {
            sizes,
            file: identity,
        })
    }

    fn page(&mut self, index: usize, width: u32) -> Result<Drawn, String> {
        let pdf = self.pdf.as_ref().ok_or("no document is open")?;
        let page = drawn(
            || pdf.draw(index, width),
            || pdf.left_out(index),
            || pdf.links(index),
        );
        self.unchanged()?;
        page
    }

    fn outline(&mut self, from: usize, most: Duration) -> Result<Bookmarks, String> {
        let pdf = self.pdf.as_mut().ok_or("no document is open")?;
        let bookmarks = kept(|read| pdf.outline(from, most, read));
        self.unchanged()?;
        Ok(bookmarks)
    }

    fn text(&mut self, pages: Range<usize>) -> Result<Vec<Option<PageText>>, String> {
        let pdf = self.pdf.as_ref().ok_or("no document is open")?;
        let texts = texts(pages, Instant::now() + TEXT_SLICE, |index| pdf.text(index));
        self.unchanged()?;
        Ok(texts)
    }
}

/// The texts that `read` gives of `pages`, until `until` or the bytes of an
/// answer are passed, but at least that of the first. A panic of hayro loses
/// the text of its page alone.
fn texts(
    pages: Range<usize>,
    until: Instant,
    read: impl Fn(usize) -> PageText,
) -> Vec<Option<PageText>> {
    let mut texts = Vec::new();
    let mut bytes = 0;
    for index in pages {
        let text = caught(|| read(index)).ok();
        bytes += text.as_ref().map_or(0, PageText::bytes);
        texts.push(text);
        if bytes >= TEXTS_BYTES || Instant::now() >= until {
            break;
        }
    }
    texts
}

/// The entries that `read` gives. A panic of hayro ends the outline there:
/// the entries before it are kept.
fn kept(read: impl FnOnce(&mut Bookmarks)) -> Bookmarks {
    let mut bookmarks = Bookmarks::default();
    // The panic says nothing that is shown: the entries before it are.
    let _ = caught(|| read(&mut bookmarks));
    bookmarks
}

/// The page `draw` gives, with the regions `look` finds text left out of
/// and the links `links` finds. Each is caught apart: a panic of hayro in the
/// look, which reads the page again, or in the links loses no page that drew,
/// and notes nothing.
fn drawn(
    draw: impl FnOnce() -> Result<RgbaImage, String>,
    look: impl FnOnce() -> BTreeSet<Region>,
    links: impl FnOnce() -> Vec<PageLink>,
) -> Result<Drawn, String> {
    let image = caught(draw)??;
    let missing = caught(look).unwrap_or_default();
    let links = caught(links).unwrap_or_default();
    Ok(Drawn {
        image,
        missing,
        links,
    })
}

/// Whether a document of `count` pages is one kiri opens: the error says
/// why not.
fn within(count: usize) -> Result<(), String> {
    match count <= CEILING {
        true => Ok(()),
        false => Err(format!(
            "the PDF has {count} pages, more than the {CEILING} kiri opens"
        )),
    }
}

/// The identity of `file` now, from `fstat` of its descriptor.
fn identity(file: &File) -> Result<FileIdentity, String> {
    let stat = file
        .metadata()
        .map_err(|error| format!("cannot read what the file is: {error}"))?;
    Ok(FileIdentity::of(&stat))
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
    // damaged one, and the worker answers "the file changed" when it sees
    // the file's identity change after drawing. Either way only the worker
    // is harmed: it is a process of its own so that what a file does
    // cannot reach the pager, and nothing drawn from the map outlives it.
    unsafe { memmap2::Mmap::map(file) }.map_err(|error| format!("cannot map the file: {error}"))
}

/// What `work` gives, or the message of a panic in it as an error: hayro's
/// panics end a call, not the worker.
fn caught<T>(work: impl FnOnce() -> T) -> Result<T, String> {
    crate::panics::catch(work).map_err(|panic| format!("hayro failed: {}", message(&*panic)))
}

/// The message a panic was raised with.
fn message(panic: &(dyn Any + Send)) -> &str {
    match (panic.downcast_ref::<&str>(), panic.downcast_ref::<String>()) {
        (Some(text), _) => text,
        (_, Some(text)) => text,
        _ => "a panic",
    }
}

#[cfg(test)]
mod tests;

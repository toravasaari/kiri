//! The worker's loop: one request at a time read, done by the work and
//! answered, until the input ends or a request breaks the protocol.
//!
//! The work is what draws (`Work`); the loop knows only the protocol, which
//! document is open and how many pages it has. Before each request it arms
//! the limits again, through a closure the caller gives.

use std::io::{BufRead, Write};
use std::ops::Range;
use std::time::Duration;

use super::protocol::{
    Answer, Drawn, FileIdentity, Request, Size, Source, read_line, read_request, write_answer,
};
use crate::typeset::images::bookmarks::Bookmarks;
use crate::typeset::images::page_text::PageText;

/// What the worker does for its requests: opens a document, draws its pages
/// and reads its outline and the texts of its pages.
pub trait Work {
    /// Opens the document in `from`, in place of any open before, or says
    /// why it cannot be opened.
    fn open(&mut self, from: Source) -> Result<Opened, String>;

    /// Page `index` of the open document, the first being 0, drawn `width`
    /// pixels wide, or why it cannot be drawn. The loop asks only for pages
    /// the document has.
    fn page(&mut self, index: usize, width: u32) -> Result<Drawn, String>;

    /// The entries of the open document's outline from the one numbered
    /// `from`, the first being 0, as many as come in `most`, or why they
    /// cannot be read. The loop asks only when a document is open.
    fn outline(&mut self, from: usize, most: Duration) -> Result<Bookmarks, String>;

    /// The texts of the pages `pages` of the open document, the first being 0,
    /// from the first of them on, at least one and as many as come in the time
    /// and the bytes of an answer; `None` for a page whose text cannot be
    /// read. An error says why there are none. The loop asks only for pages the
    /// document has.
    fn text(&mut self, pages: Range<usize>) -> Result<Vec<Option<PageText>>, String>;
}

/// A document opened.
#[derive(Debug, PartialEq)]
pub struct Opened {
    /// The size of each of its pages, in order.
    pub sizes: Vec<Size>,
    /// The identity of its file, when it was opened from one.
    pub file: Option<FileIdentity>,
}

/// The worker's limits, as the loop arms them.
pub trait Limit {
    /// Arms the limits again, before a request is read.
    fn arm(&mut self) -> Result<(), String>;

    /// Makes room in the heap for the body of an open, `bytes` long, which
    /// the document it opens keeps in place of the one before; 0 for an
    /// open of a file.
    fn room(&mut self, bytes: usize);
}

/// Answers the requests read from `from` on `to`, one at a time, with
/// `work`, until `from` ends. Before each request `limit` arms the limits
/// again, and before the body of an open it makes room for it. A request
/// that breaks the protocol is answered with an error and ends the loop,
/// as does a limit that cannot be armed or an answer that cannot be
/// written: why, as the error.
pub fn serve(
    work: &mut dyn Work,
    from: &mut dyn BufRead,
    to: &mut dyn Write,
    limit: &mut dyn Limit,
) -> Result<(), String> {
    // The pages of the open document.
    let mut pages = None;
    loop {
        let request = match read_line(from) {
            Ok(None) => return Ok(()),
            Ok(Some(line)) => (limit.arm())
                .and_then(|()| read_request(&line, from, &mut |bytes| limit.room(bytes))),
            Err(why) => Err(why),
        };
        let request = match request {
            Ok(request) => request,
            Err(why) => {
                let _ = write_answer(to, &Answer::Error(why.clone()));
                return Err(why);
            }
        };
        let answer = match (request, pages) {
            (Request::Open(source), _) => match work.open(source) {
                Ok(Opened { sizes, file }) => {
                    pages = Some(sizes.len());
                    Answer::Pages { sizes, file }
                }
                Err(why) => {
                    pages = None;
                    Answer::Error(why)
                }
            },
            (_, None) => Answer::Error("no document is open".into()),
            (Request::Page { page, .. } | Request::Text { from: page, .. }, Some(count))
                if page > count =>
            {
                Answer::Error(format!(
                    "there is no page {page}: the document has {count} pages"
                ))
            }
            (Request::Page { page, width }, Some(_)) => work
                .page(page - 1, width)
                .map_or_else(Answer::Error, Answer::Page),
            (Request::Outline { from, most }, Some(_)) => {
                (work.outline(from, most)).map_or_else(Answer::Error, Answer::Outline)
            }
            (Request::Text { from, most }, Some(count)) => {
                let first = from - 1;
                let end = first.saturating_add(most).min(count);
                (work.text(first..end)).map_or_else(Answer::Error, Answer::Text)
            }
        };
        write_answer(to, &answer).map_err(|error| format!("cannot answer: {error}"))?;
    }
}

#[cfg(test)]
mod tests;

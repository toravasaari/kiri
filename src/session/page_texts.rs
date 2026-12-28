//! Reading on in the texts of the pages of PDFs while a search looks in them.
//! This has which pages are wanted next, what is kept of those that came, and
//! what they do to the search.
//!
//! The pager asks [`State::read_on`] at each poll of the loads and has the
//! pages it wants read, and gives what comes to [`State::texts_came`]. The
//! step then has [`State::follow_search`] make the move that waited, and show
//! how the reading ended. A PDF is a document kiri was started with, alone or
//! among files, so its texts are the base view's: with another document over
//! it the reading rests, and what comes meanwhile is kept.
//!
//! The rule this holds: the view moves only for a key the reader pressed and
//! has not scrolled away from since ([`State::stays`]), and once all is read the
//! matches are those of a search with every page read at its start.
//!
//! The texts are kept, so that the next term starts from them, up to
//! [`MOST_KEPT`]; past it the pages farthest from the view go, and are read
//! again for the next term. A term goes over the kept texts a slice at a time
//! ([`SLICE`]), so that keys are answered between.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::base::budget::{self, Candidate};
use crate::session::document::DocumentState;
use crate::session::edition::documents;
use crate::session::far_pages::page_on;
use crate::session::frame::Layout;
use crate::session::pages::{PageAt, page_of, page_start};
use crate::session::search::{InView, Move, Moved, PageRead, Search};
use crate::session::state::{State, Told, Waiting};
use crate::session::step::Effect;
use crate::typeset::driver::Content;
use crate::typeset::images::page_text::{Folded, PageText};
use crate::typeset::model::Document;

/// The most bytes of texts that are kept, all PDFs together.
const MOST_KEPT: usize = 64_000_000;

/// How much text a term goes over between two looks at the keys, in bytes of
/// the text kept, for a term of up to 64 bytes: a longer one takes as much
/// more time for each byte. It was measured to take some 30 ms.
const SLICE: usize = 1_000_000;

/// The most pages asked for at once from the page read next on. As many come as
/// the worker reads in its slice of time.
const MOST_ASKED: usize = 1000;

/// The most pages asked for at once when the pages are read backwards: the
/// worker reads forwards, so what it reads is that far from the page wanted
/// first at most.
const MOST_BACK: usize = 32;

/// How long the pager waits for keys when a term is still to go over texts that
/// are kept.
const BETWEEN_SLICES: Duration = Duration::from_millis(1);

/// How long the pager waits for keys while the worker reads texts. A slice
/// takes the worker some 50 ms: a wait of that length would miss most slices by
/// a little and find them a whole wait later, which halves the pages a second.
const UNDER_WAY: Duration = Duration::from_millis(20);

/// Shown when no page of a PDF has a text, as in one of scanned pages.
pub(super) const NO_TEXT: &str = "this PDF has no text to search";

/// Shown when the texts of pages could not be read.
pub(super) const UNREAD: &str = "some pages could not be read";

/// The text of a page as it is kept, folded once, when it was read.
#[derive(Debug)]
pub struct ReadText {
    text: PageText,
    folded: Folded,
}

impl ReadText {
    pub(crate) fn new(text: PageText) -> Self {
        let folded = text.folded();
        Self { text, folded }
    }

    fn bytes(&self) -> usize {
        self.text.bytes() + self.folded.bytes()
    }
}

/// The pages whose texts are wanted: `most` of them at most, from page `from`
/// of file `file` on, both counted from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Texts {
    pub(crate) file: usize,
    pub(crate) from: usize,
    pub(crate) most: usize,
}

/// Why no text came.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unread {
    /// The worker had a page to draw first: they can be asked for again.
    Stopped,
    /// None of the pages of the PDF can be read, for this reason.
    Lost(String),
}

/// What came of a request for [`Texts`]: the texts of the pages from `from`
/// on, `None` for one that cannot be read.
#[derive(Debug, Clone)]
pub struct TextsCame {
    pub(crate) from: usize,
    pub(crate) read: Result<Vec<Option<Arc<ReadText>>>, Unread>,
}

/// What is known of the text of a page.
#[derive(Debug, Clone, Default)]
enum Known {
    /// It is not read, or was let go of.
    #[default]
    Nothing,
    /// It cannot be read.
    Unreadable,
    /// It has no text.
    Blank,
    Kept(Arc<ReadText>),
}

/// The texts of the pages of the PDFs shown, and where the reading of them
/// stands.
#[derive(Debug, Default)]
pub(crate) struct PageTexts {
    /// The pages of each file that is an open PDF.
    files: BTreeMap<usize, Vec<Known>>,
    /// The bytes of the texts kept.
    bytes: usize,
    /// Whether the search is still to go over texts that are kept.
    left: bool,
    /// Whether the search got more pages since the step last looked.
    came: bool,
    /// Whether the end of the reading is still to be shown.
    ends: bool,
    /// Why the pages of each file that is lost could not be read, until that is
    /// shown.
    lost: BTreeMap<usize, String>,
    /// Whether the last search looked in a PDF alone that has no text at all.
    wordless: bool,
}

impl PageTexts {
    fn known(&self, at: PageAt) -> &Known {
        let page = self
            .files
            .get(&at.file)
            .and_then(|pages| pages.get(at.page));
        page.unwrap_or(&Known::Nothing)
    }

    /// Takes file `file` for one of `pages` pages, none of them read.
    fn expect(&mut self, file: usize, pages: usize) {
        self.files.insert(file, vec![Known::Nothing; pages]);
        self.bytes = (self.files.values().flatten().map(Known::bytes)).sum();
        self.wordless = false;
    }

    /// Keeps what is `known` of page `at`.
    fn keep(&mut self, at: PageAt, known: Known) {
        let pages = self.files.get_mut(&at.file);
        if let Some(page) = pages.and_then(|pages| pages.get_mut(at.page)) {
            self.bytes = self.bytes + known.bytes() - page.bytes();
            *page = known;
        }
    }

    /// Lets go of texts until at most `most` bytes are kept, those of the pages
    /// farthest from `view` first.
    fn trim(&mut self, view: PageAt, most: usize) {
        if self.bytes <= most {
            return;
        }
        // The pages are counted over the files, as the reader goes through them.
        let mut number = 0_usize;
        let mut at_view = 0;
        let mut kept = Vec::new();
        for (&file, pages) in &self.files {
            for (page, known) in pages.iter().enumerate() {
                let at = PageAt { file, page };
                if at <= view {
                    at_view = number;
                }
                if let Known::Kept(text) = known {
                    kept.push((at, number, text.bytes()));
                }
                number += 1;
            }
        }
        let candidates = kept.into_iter().map(|(key, number, bytes)| Candidate {
            key,
            bytes: bytes as u64,
            used: (usize::MAX - number.abs_diff(at_view)) as u64,
            near: false,
            tie: u32::try_from(number).unwrap_or(u32::MAX),
        });
        for at in budget::over(self.bytes as u64, most as u64, candidates.collect()) {
            self.keep(at, Known::Nothing);
        }
    }

    /// Whether a page of `file` could not be read.
    fn is_unreadable(&self) -> bool {
        (self.files.values().flatten()).any(|known| matches!(known, Known::Unreadable))
    }

    /// Whether there are pages and the text of none of them was read.
    fn is_unread(&self) -> bool {
        let mut pages = self.files.values().flatten().peekable();
        pages.peek().is_some()
            && pages.all(|known| matches!(known, Known::Nothing | Known::Unreadable))
    }

    /// Whether every page there is was read and has no text.
    fn is_blank(&self) -> bool {
        (self.files.values().flatten()).all(|known| matches!(known, Known::Blank))
    }
}

impl Known {
    /// What a page that came as `text` is.
    fn of(text: Option<Arc<ReadText>>) -> Self {
        match text {
            None => Self::Unreadable,
            Some(text) if text.text.text.trim().is_empty() => Self::Blank,
            Some(text) => Self::Kept(text),
        }
    }

    fn bytes(&self) -> usize {
        match self {
            Self::Kept(text) => text.bytes(),
            Self::Nothing | Self::Unreadable | Self::Blank => 0,
        }
    }
}

/// The pages of `document` when it is a PDF: `None` inside while it opens.
fn pages(document: &Document) -> Option<Option<usize>> {
    match document.opening {
        true => Some(None),
        false => document.is_pages().then_some(Some(document.blocks.len())),
    }
}

/// The lines of `layout` that the reader sees.
pub(super) fn in_view<'a>(layout: &Layout<'a>) -> InView<'a> {
    InView {
        map: layout.map,
        lines: layout.view.uncovered(),
    }
}

/// The lines of `layout` that a first jump starts from: the top line counts
/// also where the sticky row is over it.
pub(super) fn from_top<'a>(layout: &Layout<'a>) -> InView<'a> {
    InView {
        map: layout.map,
        lines: layout.view.visible(),
    }
}

/// The lines of `layout` that `search` reads on and goes on from: those that
/// the move that waits started from, as they are now.
fn goes_from<'a>(search: &Search, layout: &Layout<'a>) -> InView<'a> {
    match search.waits() {
        Some(Move::First) => from_top(layout),
        Some(Move::Next | Move::Previous) | None => in_view(layout),
    }
}

impl DocumentState {
    /// Gives `search`, a new one, the files of `content` that are PDFs.
    fn expect_pdfs(&self, search: &mut Search, content: Content) {
        for (file, document) in documents(content).into_iter().enumerate() {
            if let Some(pages) = pages(document) {
                search.expect(file, pages);
            }
        }
    }

    /// The files of `content` that are `changed` show other documents than
    /// they did: what was read of them is gone, and the search looks in them
    /// anew.
    pub(super) fn renew_pdfs(&mut self, content: Content, changed: &[bool]) {
        for (file, document) in documents(content).into_iter().enumerate() {
            if !changed.get(file).is_some_and(|&changed| changed) {
                continue;
            }
            self.texts.lost.remove(&file);
            let pages = pages(document);
            let known = pages.flatten().unwrap_or(0);
            if known > 0 || self.texts.files.contains_key(&file) {
                self.texts.expect(file, known);
            }
            if let Some(search) = &mut self.search {
                // A move may have waited for the file to open.
                self.texts.came |= pages.is_some() || search.has_pdf(file);
                match pages {
                    Some(pages) => search.expect(file, pages),
                    None if search.has_pdf(file) => search.expect(file, Some(0)),
                    None => {}
                }
            }
        }
    }

    /// Has the search look in pages that are kept, in the order they are best
    /// read in: as many as go in a slice.
    fn look_in_kept(&mut self, layout: &Layout) {
        let texts = &mut self.texts;
        texts.left = false;
        let Some(search) = &mut self.search else {
            return;
        };
        let content = layout.shown.content;
        let work = 1 + search.term().len() / 64;
        let mut room = SLICE;
        for at in search.to_read(&goes_from(search, layout)).0 {
            let kept = match texts.known(at) {
                Known::Nothing => continue,
                Known::Unreadable | Known::Blank => None,
                Known::Kept(text) => Some(text),
            };
            if room == 0 {
                texts.left = true;
                return;
            }
            let read = kept.and_then(|kept| {
                let bytes = kept.text.text.len().saturating_mul(work);
                room = room.saturating_sub(bytes);
                Some(PageRead {
                    text: &kept.text,
                    folded: &kept.folded,
                    points: page_of(content, &page_start(at))?.points(),
                })
            });
            search.page_read(at, read, (layout.map, layout.lines));
            texts.came = true;
        }
    }
}

/// The run of pages to ask for next, of those that are `to_read` in their
/// order, and `back` when that goes backwards: from the first of them on, as
/// far as the pages after it are to be read too.
fn next_texts(to_read: &[PageAt], back: bool) -> Option<Texts> {
    let &first = to_read.first()?;
    let most = if back { MOST_BACK } else { MOST_ASKED };
    let run = (to_read.iter().take(most).enumerate())
        .take_while(|&(into, at)| {
            let page = match back {
                true => first.page.checked_sub(into),
                false => Some(first.page + into),
            };
            at.file == first.file && Some(at.page) == page
        })
        .count();
    Some(Texts {
        file: first.file,
        from: if back {
            first.page + 1 - run
        } else {
            first.page
        },
        most: run,
    })
}

impl State {
    /// Makes `search`, a new one for the document on top, the search there: it
    /// looks in the pages of its PDFs, first in those that are kept.
    pub(super) fn search_pdfs(&mut self, mut search: Search, layout: &Layout) {
        let doc = self.document_mut();
        doc.expect_pdfs(&mut search, layout.shown.content);
        doc.texts.ends = search.has_pdfs();
        doc.search = Some(search);
        doc.texts.lost.clear();
        doc.look_in_kept(layout);
    }

    /// Whether the texts of pages are being read: a search looks in them, and
    /// neither another document on top nor a reread has the reading rest.
    fn reads_texts(&self) -> bool {
        self.deck.document().is_none()
            && self.rereading == Waiting::No
            && (self.base.search.as_ref()).is_some_and(Search::is_reading)
    }

    /// Has the search look in what is kept, and gives the pages it wants read
    /// next for the view of `layout`; `None` when it wants none.
    pub(crate) fn read_on(&mut self, layout: &Layout) -> Option<Texts> {
        if !self.reads_texts() {
            return None;
        }
        let doc = &mut self.base;
        doc.look_in_kept(layout);
        if doc.texts.left {
            return None;
        }
        // The search has looked in all that is kept.
        let top = page_on(layout.shown.content, layout.map, layout.view.top());
        let file = layout.status.files.at(layout.view.top()).unwrap_or(0);
        let top = top.unwrap_or(PageAt { file, page: 0 });
        doc.texts.trim(top, MOST_KEPT);
        let search = doc.search.as_ref()?;
        let (to_read, back) = search.to_read(&goes_from(search, layout));
        next_texts(&to_read, back)
    }

    /// Takes in `came`, which came of a request for texts of file `file`. The
    /// texts are kept whether or not a search still wants them.
    pub(crate) fn texts_came(&mut self, file: usize, came: TextsCame) {
        let doc = &mut self.base;
        match came.read {
            Ok(texts) => {
                for (into, text) in texts.into_iter().enumerate() {
                    let page = came.from + into;
                    doc.texts.keep(PageAt { file, page }, Known::of(text));
                }
            }
            Err(Unread::Stopped) => {}
            Err(Unread::Lost(why)) => {
                if let Some(search) = &mut doc.search {
                    search.give_up(file);
                    doc.texts.lost.insert(file, why);
                    doc.texts.came = true;
                }
            }
        }
    }

    /// How long the pager waits for keys at most while texts are read; `None`
    /// when none are, as when the search only waits for a PDF to open.
    pub(super) fn texts_wait(&self) -> Option<Duration> {
        let wants = (self.base.search.as_ref()).is_some_and(Search::wants_pages);
        let reads = wants && self.reads_texts();
        let wait = match self.base.texts.left {
            true => BETWEEN_SLICES,
            false => UNDER_WAY,
        };
        reads.then_some(wait)
    }

    /// Goes on from the pages that the search looked in since the last call:
    /// makes the move that waited for them, and shows how the reading ended.
    /// `None` when there are none, and else what is left for the loop to do.
    pub(super) fn follow_search(
        &mut self,
        now: Instant,
        layout: &mut Layout,
    ) -> Option<Vec<Effect>> {
        if self.deck.document().is_some() || !std::mem::take(&mut self.base.texts.came) {
            return None;
        }
        self.keep_nowhere();
        let search = self.base.search.as_mut()?;
        let effects = match search.go_on(&goes_from(search, layout)) {
            Some(Moved::To { around }) => self.jump(now, around, layout),
            Some(Moved::Nowhere) => {
                self.nowhere = true;
                Vec::new()
            }
            Some(Moved::Waits) | None => Vec::new(),
        };
        self.end_reading(now, layout);
        Some(effects)
    }

    /// Takes the message that the term is nowhere, or that the PDF has no text,
    /// off the status line when it may no longer be true. The rule: it shows
    /// only while no match is known and no page is still to be read. A PDF that
    /// was read again has pages to read, and once they are the message comes
    /// again if it is true of them. So this comes after every change of what the
    /// search has found or has still to read, but for a search of no PDF.
    pub(super) fn keep_nowhere(&mut self) {
        let search = self.document().search.as_ref();
        let open = |search: &Search| search.total() > 0 || search.is_reading();
        if search.is_some_and(|search| search.has_pdfs() && open(search)) {
            self.nowhere = false;
        }
    }

    /// Shows how the reading ended for the search of the document on top, once
    /// it has: that the term is nowhere, or that not all could be read. When
    /// it still goes on, that is shown later.
    pub(super) fn end_reading(&mut self, now: Instant, layout: &Layout) {
        let doc = self.document_mut();
        let Some(search) = &doc.search else {
            return;
        };
        if search.is_reading() {
            doc.texts.ends = true;
            return;
        }
        let ended = std::mem::take(&mut doc.texts.ends);
        let alone = matches!(layout.shown.content, Content::Document(_));
        doc.texts.wordless = alone && search.has_pdfs() && doc.texts.is_blank();
        let nowhere = ended && search.total() == 0;
        // One reason is enough: that of the first file.
        let told = match std::mem::take(&mut doc.texts.lost).into_values().next() {
            Some(why) => Some(format!("{UNREAD}: {why}")),
            None => (ended && doc.texts.is_unreadable()).then(|| UNREAD.to_owned()),
        };
        self.nowhere |= nowhere;
        if let Some(told) = told {
            self.told = Some(Told::fading(told, now));
        }
    }

    /// Whether no page of the PDFs could be read, so that a term that has no
    /// match is not known to be nowhere.
    pub(super) fn is_unread(&self) -> bool {
        self.document().texts.is_unread()
    }

    /// Whether the last search is nowhere because there is no text at all.
    pub(super) fn is_wordless(&self) -> bool {
        self.document().texts.wordless
    }

    /// The reader's own place in the document on top while a move of its search
    /// waits; `None` when none does. A key that changes it takes the reader
    /// elsewhere. The rule: the last key that took the reader to a place
    /// decides, so a jump, a way back and a move to a file count also when the
    /// view stays on its line, as at the end of the documents: they change the
    /// places to go back to or the file gone to. A move to the start or the
    /// end ends the wait in [`State::press`] itself, as it may change none of
    /// these.
    pub(super) fn place_of_wait(&self, layout: &Layout) -> Option<impl PartialEq + use<>> {
        let doc = self.document();
        doc.search.as_ref()?.waits()?;
        let need = layout.view.need().cloned();
        let there = (doc.view, layout.view.top(), need, doc.next.page.clone());
        let went = doc.went.map(|went| went.file);
        Some((there, went, self.history.clone()))
    }

    /// The reader took the marks of the search on `document` away: no more of
    /// its pages are read, and the move that waits is not made.
    pub(super) fn stop_search(&mut self) {
        let doc = self.document_mut();
        if let Some(search) = &mut doc.search {
            search.set_reading(false);
            search.stay();
        }
        doc.texts.ends = false;
    }

    /// The reader went elsewhere: the move that waits is not made any more.
    pub(super) fn stays(&mut self) {
        if let Some(search) = &mut self.document_mut().search {
            search.stay();
        }
    }
}

#[cfg(test)]
mod tests;

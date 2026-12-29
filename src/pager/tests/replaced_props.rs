//! The rule of files that get other documents, as a property: whatever the
//! reader did and whichever files are replaced, in any order and however far
//! the layout had come, what is at the top of the view stays there, but for a
//! place in what a replaced file showed, which becomes the file's first block.
//! The places to go back to, the match of the search and a jump that waits
//! keep the same rule. The file that the status line names, from which `:n` and
//! `:p` go on, is one that the screen shows. Between the replaced files the reader scrolls, jumps,
//! searches, zooms, changes the mode and the window's size, and opens a view
//! and comes back.
//!
//! The documents come as those of PDFs that open late do: they wait while keys
//! are pressed and while a view is open over the stream, and are taken in
//! together at the first read that gives no key.
//!
//! A replaced file changes no line of the others, so the top is held to its
//! row. What is kept over other widths is held to the line that shows the
//! place. [`Reader`] keeps the places as the rule has them.

use proptest::prelude::*;

use super::animations::FOCUS_IN;
use super::reading::reading;
use super::replaced::{WINDOW, named, note, pages, replaced, stream, text};
use super::*;
use crate::session::arrivals::GAP;
use crate::session::step::harness::Harness;
use crate::session::view::{Motion, Need};
use crate::testing::props_config;
use crate::typeset::model::Block;
use crate::typeset::parse::{csv, file as text_file, parse};
use crate::typeset::position::Pos;
use crate::typeset::source_rows::Separator;

/// What a file shows.
#[derive(Clone, Copy, Debug)]
pub(super) enum Kind {
    Note,
    Pages(usize),
    /// Why a file cannot be shown.
    Error,
    Text(usize),
    Code(usize),
    Table(usize),
    /// Blocks inside blocks, the first block among them.
    Nested,
    /// A link to a file that opens in a view of its own.
    Linked,
}

impl Kind {
    pub(super) fn document(self) -> Document {
        match self {
            Kind::Note => note(),
            Kind::Pages(count) => pages(count),
            Kind::Error => Document::new(vec![Block::Error("it cannot be opened".into())]),
            Kind::Text(count) => text("m", count),
            Kind::Code(lines) => {
                let code: String = (0..lines).map(|n| format!("let x{n} = {n};\n")).collect();
                text_file(&code, Some("rust"))
            }
            Kind::Table(rows) => {
                let rows: String = (0..rows).map(|n| format!("{n},name {n}\n")).collect();
                csv::parse(&format!("id,name\n{rows}"), Separator::Comma).expect("a CSV")
            }
            Kind::Linked => parse(&format!(
                "[other](other.md)\n\n{}",
                "Below the link.\n\n".repeat(20)
            )),
            Kind::Nested => {
                parse("> A quote\n>\n> - one\n> - two\n>\n> ends\n\n## A heading\n\nText.\n")
            }
        }
    }
}

pub(super) fn kind() -> impl Strategy<Value = Kind> {
    prop_oneof![
        3 => Just(Kind::Note),
        3 => (1..6usize).prop_map(Kind::Pages),
        1 => Just(Kind::Error),
        2 => (1..12usize).prop_map(Kind::Text),
        // Longer than what reading mode lays out at first.
        2 => (300..500usize).prop_map(Kind::Text),
        1 => Just(Kind::Linked),
        1 => (1..150usize).prop_map(Kind::Code),
        1 => (1..40usize).prop_map(Kind::Table),
        1 => Just(Kind::Nested),
    ]
}

/// What happens between two looks at the view.
#[derive(Clone, Debug)]
enum Event {
    /// So many times one of the keys of [`KEYS`].
    Keys(usize, usize),
    /// A search for the word of paragraph so many of a text.
    Search(usize),
    /// A jump to the page or line of this number.
    Page(usize),
    /// The window is of another size.
    Resize(u16, u16),
    /// The link of the file is followed, and the view it opens is scrolled and
    /// left again. Meanwhile documents come for files, each a share of the
    /// files there are.
    Visit(Vec<(prop::sample::Index, Kind)>),
    /// The reader waits until the view is where it goes.
    Wait,
    /// Backspace.
    Back,
    /// Documents come for files, each a share of the files there are, and wait
    /// for the reader to press nothing.
    Came(Vec<(prop::sample::Index, Kind)>),
    /// The same, and the reader presses nothing.
    Replaced(Vec<(prop::sample::Index, Kind)>),
    /// The last file becomes a note and the one above it a text of so many
    /// paragraphs, which the layout stops at the end of. The reader leaves the
    /// end for the start, and the window becomes of another size. So many idle
    /// turns later the last file gets another document, and others above, with
    /// the reader on the way back to the end or going there right after.
    FromEnd {
        above: usize,
        size: (u16, u16),
        idle: usize,
        back: bool,
        last: Kind,
        files: Vec<(prop::sample::Index, Kind)>,
    },
}

/// Keys that move the view, jump, go on in the search, zoom and turn reading
/// mode on and off.
const KEYS: [&[u8]; 14] = [
    b"j", b"k", b" ", b"b", b"G", b"g", b":n", b":p", b":1\r", b"n", b"N", b"z", b"Z", b"M",
];

fn event() -> impl Strategy<Value = Event> {
    event_of(|| kind().boxed())
}

/// What a file of a stream of long PDFs shows: most are so long that the pages
/// far from the view stand in as a few lines.
fn far_kind() -> impl Strategy<Value = Kind> {
    prop_oneof![
        5 => (20..60usize).prop_map(Kind::Pages),
        2 => Just(Kind::Note),
        1 => Just(Kind::Error),
        1 => (1..12usize).prop_map(Kind::Text),
        1 => (300..500usize).prop_map(Kind::Text),
    ]
}

/// [`event`] for long PDFs, with jumps to their pages.
fn far_event() -> impl Strategy<Value = Event> {
    prop_oneof![
        6 => event_of(|| far_kind().boxed()),
        2 => (1..60usize).prop_map(Event::Page),
    ]
}

/// What happens, with the documents that come being of `kind`.
fn event_of(kind: fn() -> BoxedStrategy<Kind>) -> impl Strategy<Value = Event> {
    let files = move || proptest::collection::vec((any::<prop::sample::Index>(), kind()), 1..3);
    let size = || (30..90u16, 6..20u16);
    let idle = prop_oneof![3 => Just(0), 1 => 1..3usize];
    prop_oneof![
        6 => (0..KEYS.len(), 1..4usize).prop_map(|(key, times)| Event::Keys(key, times)),
        1 => (1..500usize).prop_map(Event::Search),
        1 => size().prop_map(|(columns, rows)| Event::Resize(columns, rows)),
        1 => proptest::collection::vec((any::<prop::sample::Index>(), kind()), 0..3)
            .prop_map(Event::Visit),
        1 => Just(Event::Wait),
        2 => Just(Event::Back),
        3 => files().prop_map(Event::Came),
        5 => files().prop_map(Event::Replaced),
        3 => (150..400usize, size(), idle, any::<bool>(), kind(), files()).prop_map(
            |(above, size, idle, back, last, files)| Event::FromEnd {
                above,
                size,
                idle,
                back,
                last,
                files,
            }
        ),
    ]
}

/// Whether `pos` is on what one of `files` shows, and not on its header.
fn is_gone(pos: &Pos, files: &[usize]) -> bool {
    files.contains(&pos.file) && !pos.path.is_empty()
}

/// Where the reader was or goes to.
#[derive(Clone, Debug)]
enum Place {
    /// The place at the top, and how many lines below its first the top is,
    /// as within a tall row of a table, or above it, as on the blank line
    /// above a block, which in another mode may show the end of the block
    /// before. Those lines are of the layout it was kept in, and another mode
    /// or width may count them on to the next row.
    At(Pos, isize),
    /// The end of the stream, wherever it is.
    End,
}

/// A row of the lines: the place first shown on it or below it, the rows from
/// the line of that down to it, and whether the place is on the first line of
/// what its file shows.
#[derive(Debug)]
struct Row {
    place: Pos,
    rows: isize,
    first: bool,
}

/// A reader of a stream, and the places that the pager is to keep for them.
struct Reader {
    harness: Harness,
    /// The places to go back to, the last one last.
    kept: Vec<Place>,
    /// What the top of the last page shows in the last whole layout of the
    /// files as they are.
    end: Option<Place>,
    /// The files that came and are not taken in yet.
    came: Vec<(usize, Kind)>,
    /// Whether each file shows pages.
    pages: Vec<bool>,
    /// The place on a page that the reader came to, while the view's top
    /// does not move: a row of a page is kept also where the end of the
    /// stream holds the view back, as after a typed number or files that
    /// were replaced.
    stands: Option<Place>,
    /// Whether a search waits to go to its match, and the reader has asked for
    /// no other place since.
    seeks: bool,
    /// Whether the window or the layout changed since the last move to a
    /// file or the last files that were replaced: the file gone to may then
    /// be off the screen.
    resized: bool,
}

/// Whether `keys` zoom or only let the window take its size, which leave the
/// reader where they are.
fn keeps_the_place(keys: &[u8]) -> bool {
    [b"z".as_slice(), b"Z", FOCUS_IN, b""].contains(&keys)
}

/// The number that `keys` type, as `:12` does.
fn typed_number(keys: &[u8]) -> Option<usize> {
    let digits = keys.strip_prefix(b":")?.strip_suffix(b"\r")?;
    std::str::from_utf8(digits).ok()?.parse().ok()
}

impl Reader {
    fn new(kinds: &[Kind], read: bool) -> Self {
        let documents = kinds.iter().map(|kind| kind.document()).collect();
        let harness = Harness::new("", WINDOW)
            .caps(Capabilities::kitty_with_cells(WINDOW.0))
            .stream(named(documents))
            .with_file("other.md", &"Another file.\n\n".repeat(30));
        let mut harness = match read {
            true => harness.reading(reading()),
            false => harness.reading_on_m(reading()),
        };
        harness.seen();
        let mut reader = Self {
            harness,
            kept: Vec::new(),
            end: None,
            came: Vec::new(),
            pages: (kinds.iter())
                .map(|kind| matches!(kind, Kind::Pages(_)))
                .collect(),
            stands: None,
            seeks: false,
            resized: false,
        };
        reader.note_end();
        reader
    }

    fn in_stream(&mut self) -> bool {
        self.harness.state().deck.document().is_none()
    }

    /// The first place that line `line` or one below it shows, or else the
    /// last one above.
    fn place_at(&mut self, line: usize) -> Pos {
        let laid = self.harness.laid();
        let mut below = line..laid.len();
        let place = below
            .find_map(|line| laid.map().first_on(line))
            .or_else(|| (0..line).rev().find_map(|line| laid.map().first_on(line)));
        place.expect("a line that shows something").clone()
    }

    /// The place of a view whose top is line `top`.
    fn kept_at(&mut self, top: usize) -> Place {
        let pos = self.place_at(top);
        let line = self.harness.laid().map().line_of(&pos).expect("a line");
        Place::At(pos, top as isize - line as isize)
    }

    /// The top of the last page.
    fn last_top(&mut self) -> usize {
        let mut view = self.harness.view().clone();
        view.scroll(Motion::End);
        view.top()
    }

    fn note_end(&mut self) {
        if self.in_stream() && self.harness.laid().is_whole() {
            let top = self.last_top();
            // Lines that stand in for a far page are too coarse to say where
            // the end is, so what was noted before stays.
            let lines = &self.harness.laid().lines()[top.saturating_sub(1)..=top];
            if lines.iter().any(|line| line.stand_in > 0) && self.end.is_some() {
                return;
            }
            self.end = Some(self.kept_at(top));
        }
    }

    /// Where the reader is, or where the view goes while it waits.
    fn aim(&mut self) -> Place {
        let top = self.harness.view().top();
        match self.harness.view().need().cloned() {
            Some(Need::End | Need::KeptEnd) => Place::End,
            Some(Need::Place { pos, lines }) => Place::At(pos, lines),
            Some(Need::Reveal(range, _)) => Place::At(range.start, 0),
            Some(Need::Line(_)) | None if self.stands.is_some() => {
                self.stands.clone().expect("a place")
            }
            Some(Need::Line(_)) | None => {
                let whole = self.harness.laid().is_whole();
                match top > 0 && whole && top == self.last_top() {
                    true => Place::End,
                    false => self.kept_at(top),
                }
            }
        }
    }

    /// Whether `pos` is on a page, and not on its file's header.
    fn on_page(&self, pos: &Pos) -> bool {
        self.pages[pos.file] && !pos.path.is_empty()
    }

    /// Whether a move of the search waits.
    fn waits(&mut self) -> bool {
        let search = self.harness.state().document().search.as_ref();
        search.is_some_and(|search| search.waits().is_some())
    }

    /// Empty reads until a move of the search that waited is made, when all the
    /// pages it waited for are gone. Whether the reader is at its match now.
    fn sought(&mut self) -> Result<bool, TestCaseError> {
        if !self.waits() {
            return Ok(false);
        }
        let asked = std::mem::take(&mut self.seeks);
        for _ in 0..1000 {
            let search = self.harness.state().document().search.as_ref();
            if search.is_some_and(|search| search.is_reading()) {
                self.seeks = asked;
                return Ok(false);
            }
            if !self.waits() {
                break;
            }
            self.harness.idle();
        }
        prop_assert!(asked, "a search moved a reader who had gone elsewhere");
        if self.current().is_none() {
            return Ok(false);
        }
        self.harness.waited_out();
        let search = self.harness.state().document().search.as_ref();
        let line = search.and_then(|search| search.current()?.line);
        let shown = self.harness.view().visible();
        prop_assert!(
            line.is_some_and(|line| shown.contains(&line)),
            "the match on line {line:?} is not in {shown:?}"
        );
        self.stands = None;
        Ok(true)
    }

    /// Presses `keys`, and keeps the place they leave when they jump.
    fn press(&mut self, keys: &[u8]) {
        let (aim, before) = (self.aim(), self.harness.state().history.len());
        let top = self.harness.view().top();
        let file = self.harness.state().document().went.map(|went| went.file);
        self.harness.keys(keys);
        if self.harness.state().document().went.map(|went| went.file) != file {
            self.resized = false;
        }
        // Zooms and `M` make a new layout, as a window of another size does.
        self.resized |= [b"z".as_slice(), b"Z", b"M"].contains(&keys);
        let moved = self.harness.view().top() != top || self.harness.view().need().is_some();
        if moved && !keeps_the_place(keys) {
            self.stands = None;
        }
        let jumped = self.harness.state().history.len() != before;
        let went = self.harness.state().document().went.map(|went| went.file) != file;
        // With one file there is no next one, and `:n` is `n`.
        let next = keys == b":n" && self.pages.len() == 1;
        let seeks = keys.starts_with(b"/") || [b"n".as_slice(), b"N"].contains(&keys) || next;
        let turned = keeps_the_place(keys) || keys == b"M";
        self.seeks =
            (seeks || self.seeks && (turned || !(moved || jumped || went))) && self.waits();
        if let Some(number) = typed_number(keys) {
            self.went_to_page(number);
        }
        if self.harness.state().history.len() > before {
            self.kept.push(aim);
        }
        self.note_end();
    }

    /// Keeps page `number` as the reader's place when the jump to it stopped
    /// at the end, short of the page's top.
    fn went_to_page(&mut self, number: usize) {
        // A stream of one file notes no move to it.
        let went = self.harness.state().document().went;
        let file = went.map(|went| went.file);
        let file = file.or_else(|| (self.pages.len() == 1).then_some(0));
        let Some(file) = file.filter(|&file| self.pages[file]) else {
            return;
        };
        let page = Pos::block(file, &[number - 1]);
        let (top, last) = (self.harness.view().top(), self.last_top());
        if top == last && self.harness.laid().map().line_of(&page).is_some() {
            self.stands = Some(Place::At(page, 0));
        }
    }

    /// Holds the view, once it waits for nothing, against `place`: the line
    /// that shows it is at the top, or the view is on the last page above it.
    fn is_at(&mut self, place: &Place) -> Result<(), TestCaseError> {
        self.harness.waited_out();
        let (top, last) = (self.harness.view().top(), self.last_top());
        let whole = self.harness.laid().is_whole();
        let &Place::At(ref pos, below) = place else {
            prop_assert!(whole && top == last, "at {top}, not at the end, {last}");
            return Ok(());
        };
        let shown = self.place_at(top);
        let map = self.harness.laid().map();
        let (line, at) = (map.line_of(pos), map.line_of(&shown));
        let short = whole && top == last && line.is_none_or(|line| line >= top);
        let rows = |line: usize| {
            line.saturating_add_signed(below.min(0))..=line.saturating_add_signed(below.max(0))
        };
        prop_assert!(
            line == at || short || line.is_some_and(|line| rows(line).contains(&top)),
            "at {shown:?} on line {top}, not {pos:?}, line {line:?}"
        );
        Ok(())
    }

    /// The range of the current match.
    fn current(&mut self) -> Option<Range<Pos>> {
        let search = self.harness.state().document().search.as_ref()?;
        Some(search.current()?.range)
    }

    /// `files` with each file a share of the files there are.
    fn shares(&mut self, files: &[(prop::sample::Index, Kind)]) -> Vec<(usize, Kind)> {
        let count = self.files();
        let files = files.iter().map(|(file, kind)| (file.index(count), *kind));
        files.collect()
    }

    /// How many files the stream has.
    fn files(&mut self) -> usize {
        let edition = self.harness.state().document().edition.as_ref();
        edition.expect("an edition").versions().len()
    }

    /// Documents come for `files`.
    fn came(&mut self, files: &[(usize, Kind)]) {
        let documents = (files.iter()).map(|(file, kind)| replaced(*file, kind.document()));
        self.harness.came(documents.collect());
        self.came.extend(files);
    }

    /// Files get other documents: `files`, and those that came before.
    fn replace(&mut self, files: &[(usize, Kind)]) -> Result<(), TestCaseError> {
        self.came(files);
        self.take_in()
    }

    /// The reader presses nothing, long after the files before were taken in,
    /// and those that came since are: what stays is held against the rule.
    fn take_in(&mut self) -> Result<(), TestCaseError> {
        let files = std::mem::take(&mut self.came);
        if files.is_empty() {
            return Ok(());
        }
        self.resized = false;
        let numbers: Vec<_> = files.iter().map(|(file, _)| *file).collect();
        let after = |place: &Place| match place {
            Place::At(pos, _) if is_gone(pos, &numbers) => Place::At(Pos::block(pos.file, &[0]), 0),
            place => place.clone(),
        };
        let gone =
            |range: &Range<Pos>| is_gone(&range.start, &numbers) || is_gone(&range.end, &numbers);
        let old_end = self.end.take().map_or(Place::End, |end| after(&end));
        for place in &mut self.kept {
            *place = match place {
                Place::End => old_end.clone(),
                Place::At(..) => after(place),
            };
        }
        let (row, need) = (self.row(), self.harness.view().need().cloned());
        let waited = need.is_some();
        // The pager keeps a row of a page that was at the top and stays; a top
        // that the shorter stream only holds back onto a page is none.
        let on_page = self.on_page(&row.place) && !numbers.contains(&row.place.file);
        let current = self.current().filter(|range| !gone(range));
        // A search that found nothing is at the first match that comes.
        let search = self.harness.state().document().search.as_ref();
        let found = search.is_some_and(|search| !search.matches().is_empty());
        self.harness.pass(GAP).idle();
        prop_assert_eq!(self.harness.arrivals_left(), None, "all are taken in");
        if self.sought()? {
            for (file, kind) in files {
                self.pages[file] = matches!(kind, Kind::Pages(_));
            }
            self.note_end();
            return Ok(());
        }
        if found {
            prop_assert_eq!(self.current(), current);
        }
        match need {
            Some(Need::End) => self.is_at(&Place::End)?,
            Some(Need::KeptEnd) => self.is_at(&old_end)?,
            Some(Need::Place { pos, lines }) => {
                self.is_at(&after(&Place::At(pos, lines)))?;
            }
            Some(Need::Reveal(range, _)) if !gone(&range) => {
                self.harness.waited_out();
                let line = self.harness.laid().map().line_of(&range.start);
                let shown = self.harness.view().visible();
                prop_assert!(
                    line.is_some_and(|line| shown.contains(&line)),
                    "the match on line {line:?} is not in {shown:?}"
                );
            }
            _ if is_gone(&row.place, &numbers) => self.stays(&Row {
                place: Pos::block(row.place.file, &[0]),
                // The blank row above the first block is still there.
                rows: if row.first { row.rows.min(0) } else { 0 },
                ..row
            })?,
            _ => self.stays(&row)?,
        }
        for (file, kind) in files {
            self.pages[file] = matches!(kind, Kind::Pages(_));
        }
        // That row is the reader's place now, also at the end.
        self.stands = None;
        if !waited && on_page {
            let top = self.harness.view().top();
            let place = self.place_at(top);
            if self.on_page(&place) {
                self.stands = Some(self.kept_at(top));
            }
        }
        self.note_end();
        Ok(())
    }

    /// The row at the top of the view.
    fn row(&mut self) -> Row {
        let top = self.harness.view().top();
        let place = self.place_at(top);
        let map = self.harness.laid().map();
        let line = map.line_of(&place).expect("a line");
        let first = map.line_of(&Pos::block(place.file, &[0])) == Some(line);
        let view = self.harness.view();
        let rows = view.rows_in(0..top) as isize - view.rows_in(0..line) as isize;
        Row { place, rows, first }
    }

    /// Holds the top against `wanted`, which it is short of only when the
    /// lines below that row are too few.
    fn stays(&mut self, wanted: &Row) -> Result<(), TestCaseError> {
        let line = self.harness.laid().map().line_of(&wanted.place);
        let last = self.last_top();
        let whole = self.harness.laid().is_whole();
        let view = self.harness.view();
        let above = line.map(|line| view.rows_in(0..line) as isize + wanted.rows);
        let top = view.rows_in(0..view.top()) as isize;
        let short = whole && last == view.top() && above.is_none_or(|above| top < above);
        prop_assert!(
            above == Some(top) || short,
            "at {:?}, not {wanted:?}",
            self.row()
        );
        Ok(())
    }

    /// Holds the view that a Backspace brought back against the last place
    /// kept. The files that came meanwhile are taken in after that, or while
    /// the view still waits for the place, which then goes with its file.
    fn is_back(&mut self) -> Result<(), TestCaseError> {
        if self.harness.view().need().is_some() {
            self.take_in()?;
        }
        let place = self.kept.pop().expect("a place to go back to");
        self.is_at(&place)?;
        self.come_back_to(&place);
        self.take_in()?;
        self.note_end();
        Ok(())
    }

    /// The reader is at `place` again, by Backspace.
    fn come_back_to(&mut self, place: &Place) {
        self.stands = match place {
            Place::At(pos, _) if self.on_page(pos) => Some(place.clone()),
            _ => None,
        };
    }

    /// Holds the file that the status line names, once the view waits for
    /// nothing: it has a line on the screen, or the line at the top is in it.
    /// A window of another size and a zoom keep the file, on the screen or
    /// not.
    fn names_what_is_shown(&mut self) -> Result<(), TestCaseError> {
        let went = self.harness.state().document().went;
        let held = !self.resized && self.harness.view().need().is_none();
        let Some(went) = went.filter(|_| held) else {
            return Ok(());
        };
        let view = self.harness.view();
        let (top, shown) = (view.top(), view.visible());
        let map = self.harness.laid().map();
        let above = (0..=top).rev().find_map(|line| map.first_on(line));
        let mut files = shown.filter_map(|line| map.first_on(line)).chain(above);
        prop_assert!(
            files.any(|pos| pos.file == went.file),
            "the status line names file {}, which is not shown, at {top}",
            went.file
        );
        Ok(())
    }

    /// Holds that no line on the screen stands in for a far page, once the view
    /// waits for nothing.
    fn shows_no_stand_in(&mut self) -> Result<(), TestCaseError> {
        if self.harness.view().need().is_some() {
            return Ok(());
        }
        let shown = self.harness.view().visible();
        let laid = self.harness.laid();
        let stands_in = laid.lines()[shown.clone()]
            .iter()
            .any(|line| line.stand_in > 0);
        prop_assert!(!stands_in, "a stand-in on lines {shown:?}");
        Ok(())
    }

    fn does(&mut self, event: &Event) -> Result<(), TestCaseError> {
        match event {
            Event::Keys(key, times) => {
                for _ in 0..*times {
                    self.press(KEYS[*key]);
                }
            }
            Event::Search(word) => self.press(format!("/m{word}z\r").as_bytes()),
            Event::Page(number) => self.press(format!(":{number}\r").as_bytes()),
            Event::Resize(columns, rows) => {
                self.harness.resize(*columns, *rows);
                // An empty read may do idle work before it takes the size.
                self.press(FOCUS_IN);
                self.resized = true;
                prop_assert_eq!(self.harness.view().rows(), usize::from(*rows) - 1);
            }
            Event::Visit(files) => {
                self.press(b"\t");
                self.press(b"\r");
                if !self.in_stream() {
                    let files = self.shares(files);
                    self.came(&files);
                    self.harness.keys(b"jj").pass(GAP).idle().idle();
                    prop_assert_eq!(self.harness.arrivals_left(), None, "they wait");
                    self.seeks = false;
                    self.harness.keys(b"\x7f");
                    prop_assert!(self.in_stream(), "Backspace leaves the view");
                    let waits = self.harness.arrivals_left().is_some();
                    prop_assert_eq!(waits, !self.came.is_empty(), "none is lost");
                    self.is_back()?;
                }
            }
            Event::Wait => {
                self.take_in()?;
                self.harness.waited_out();
                self.note_end();
            }
            Event::Back => {
                if !self.kept.is_empty() {
                    self.seeks = false;
                    self.harness.keys(b"\x7f");
                    self.is_back()?;
                }
            }
            Event::Came(files) => {
                let files = self.shares(files);
                self.came(&files);
            }
            Event::Replaced(files) => {
                let files = self.shares(files);
                self.replace(&files)?;
            }
            Event::FromEnd {
                above,
                size: (columns, rows),
                idle,
                back,
                last,
                files,
            } => {
                let count = self.files();
                let mut short = vec![(count - 1, Kind::Note)];
                short.extend((count > 1).then(|| (count - 2, Kind::Text(*above))));
                self.replace(&short)?;
                self.press(b"G");
                self.does(&Event::Wait)?;
                self.press(b":1\r");
                self.does(&Event::Resize(*columns, *rows))?;
                for _ in 0..*idle {
                    self.press(b"");
                }
                if *back && let Some(place) = self.kept.pop() {
                    self.seeks = false;
                    self.harness.keys(b"\x7f");
                    self.come_back_to(&place);
                    self.note_end();
                }
                let mut files = self.shares(files);
                files.retain(|(file, _)| file + 2 < count);
                files.push((count - 1, *last));
                self.replace(&files)?;
                if !*back {
                    self.does(&Event::Back)?;
                }
            }
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    fn the_readers_places_stay_whichever_files_are_replaced(
        kinds in proptest::collection::vec(kind(), 1..5),
        events in proptest::collection::vec(event(), 1..14),
        read in prop::bool::weighted(0.75),
    ) {
        let mut reader = Reader::new(&kinds, read);
        for (at, event) in events.iter().enumerate() {
            let held = reader.does(event).and_then(|()| reader.names_what_is_shown());
            prop_assert!(held.is_ok(), "event {at}: {}", held.unwrap_err());
        }
        // Every place that is left to go back to.
        while !reader.kept.is_empty() {
            reader.does(&Event::Back)?;
        }
    }
}

/// What a file of a short stream shows: a few lines, or pages.
fn short_kind() -> impl Strategy<Value = Kind> {
    prop_oneof![
        3 => Just(Kind::Note),
        2 => (1..4usize).prop_map(Kind::Pages),
        1 => Just(Kind::Error),
        1 => (1..4usize).prop_map(Kind::Text),
    ]
}

/// Moves between the files of a short stream, with documents that come.
fn short_event() -> impl Strategy<Value = Event> {
    let files = || proptest::collection::vec((any::<prop::sample::Index>(), short_kind()), 1..3);
    let moves = KEYS.iter().position(|key| *key == b":n").expect("a key");
    prop_oneof![
        5 => (moves..moves + 2, 1..3usize).prop_map(|(key, times)| Event::Keys(key, times)),
        1 => (0..KEYS.len(), 1..2usize).prop_map(|(key, times)| Event::Keys(key, times)),
        1 => (30..90u16, 6..20u16).prop_map(|(columns, rows)| Event::Resize(columns, rows)),
        1 => Just(Event::Back),
        2 => files().prop_map(Event::Came),
        4 => files().prop_map(Event::Replaced),
    ]
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    fn a_short_stream_names_a_file_that_is_shown(
        kinds in proptest::collection::vec(short_kind(), 2..5),
        events in proptest::collection::vec(short_event(), 2..12),
        read in any::<bool>(),
    ) {
        let mut reader = Reader::new(&kinds, read);
        for (at, event) in events.iter().enumerate() {
            let held = reader.does(event).and_then(|()| reader.names_what_is_shown());
            prop_assert!(held.is_ok(), "event {at}: {}", held.unwrap_err());
        }
    }
}

#[test]
fn the_end_from_before_a_page_jump_stays_while_a_file_above_is_replaced() {
    // The jump leaves the end of the stream in pages that stand in, where no
    // line shows where the end is.
    let mut reader = Reader::new(&[Kind::Pages(20); 2], false);
    reader.replace(&[(1, Kind::Note)]).unwrap();
    reader.press(b"G");
    reader.press(b":1\r");
    reader.replace(&[(0, Kind::Pages(20))]).unwrap();
    while !reader.kept.is_empty() {
        reader.does(&Event::Back).unwrap();
    }
}

#[test]
fn a_waited_g_that_lands_on_a_far_page_draws_no_blank_screen() {
    // A case the property once failed on: the layout that reading mode had
    // ended with the view on a page that stood in, and that was drawn.
    let mut harness = stream(vec![text("m", 300), pages(20)], true);
    harness.keys(b"G").waited_out();
    for (at, frame) in harness.seen().iter().enumerate() {
        let shown = frame.text();
        let mut above = shown.lines().rev().skip(1);
        let drawn = above.any(|line| !line.trim().is_empty());
        assert!(drawn, "frame {at}: {shown:?}");
    }
}

#[test]
fn a_row_of_text_stays_through_m_after_files_are_replaced_around_it() {
    // A case the property once failed on.
    let mut reader = Reader::new(&[Kind::Pages(20); 3], true);
    reader.press(b"M");
    reader
        .replace(&[(2, Kind::Note), (1, Kind::Text(155))])
        .unwrap();
    reader.press(b"G");
    reader.does(&Event::Wait).unwrap();
    reader.press(b":1\r");
    reader.does(&Event::Resize(59, 12)).unwrap();
    reader
        .replace(&[(0, Kind::Pages(20)), (2, Kind::Pages(20))])
        .unwrap();
    reader.does(&Event::Back).unwrap();
    reader.does(&Event::Wait).unwrap();
    reader.press(b":1\r");
    reader.press(b"M");
    while !reader.kept.is_empty() {
        reader.does(&Event::Back).unwrap();
    }
}

#[test]
fn going_back_to_a_blank_line_stays_above_the_block_in_reading_mode() {
    // A case the property once failed on: the blank line was the top in text
    // mode, and on a reading page the row above the block shows the one
    // before.
    let mut reader = Reader::new(&[Kind::Pages(20); 3], true);
    reader.press(b"M");
    reader
        .replace(&[(2, Kind::Note), (1, Kind::Text(155))])
        .unwrap();
    reader.press(b"G");
    reader.does(&Event::Wait).unwrap();
    reader.press(b":1\r");
    reader.does(&Event::Resize(59, 12)).unwrap();
    reader
        .replace(&[(0, Kind::Pages(20)), (2, Kind::Pages(20))])
        .unwrap();
    reader.does(&Event::Back).unwrap();
    reader.does(&Event::Wait).unwrap();
    reader.press(b":1\r");
    reader.press(b"M");
    while !reader.kept.is_empty() {
        reader.does(&Event::Back).unwrap();
    }
}

proptest! {
    #![proptest_config(props_config())]

    /// The rule among far pages: a PDF that is so long that most of it stands
    /// in as a few lines, with files that come above it, below it and in its
    /// place.
    #[test]
    fn the_readers_places_stay_while_pdfs_come_among_far_pages(
        kinds in proptest::collection::vec(far_kind(), 2..5),
        events in proptest::collection::vec(far_event(), 1..14),
        read in prop::bool::weighted(0.75),
    ) {
        let mut reader = Reader::new(&kinds, read);
        for (at, event) in events.iter().enumerate() {
            let held = reader
                .does(event)
                .and_then(|()| reader.names_what_is_shown())
                .and_then(|()| reader.shows_no_stand_in());
            prop_assert!(held.is_ok(), "event {at}: {}", held.unwrap_err());
        }
        // Every place that is left to go back to.
        while !reader.kept.is_empty() {
            reader.does(&Event::Back)?;
        }
    }
}

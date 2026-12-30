//! A property of the reader's place in a stream of files with PDFs among
//! them: with no move in between, a zoom, a window of another size, a rest
//! and a picture that comes leave what is at the top of the view there, on a
//! page or in text, and across the border between two files, in cell mode and
//! in reading mode, also when some pages fail to draw.
//!
//! The model takes the lines of the stream from the layout, with every page
//! as its rows, and keeps the place as the rule has it, until the reader
//! moves:
//!
//! - on a page it is the page and the row in proportion, or the end;
//! - elsewhere it is the first place from the top line down, with the lines
//!   from it to the top, or the start or the end;
//! - after `G` and End it is the end, wherever that leaves the view.

use proptest::prelude::*;

use super::pdf_ahead::drive_content;
use super::pdf_place::{LANDSCAPE, PORTRAIT, SHORT, TINY};
use super::pdf_place_props::{Event, SETTLE, START, event, reads as place_reads, run_on_failing};
use super::pdf_stream::{pdf, words};
use super::pdf_zoom::text;
use super::*;
use crate::present::seen::Seen;
use crate::session::sidebar::Visibility;
use crate::testing::props_config;
use crate::typeset::driver::{Stream, content};
use crate::typeset::images::size::{PageRoom, page_rows, page_zoom_step};
use crate::typeset::images::{PlacedKey, ReadingKey};
use crate::typeset::locate::Map;
use crate::typeset::model::Block;
use crate::typeset::position::Pos;
use crate::typeset::reading::zoom_step;
use crate::typeset::style::Line;

/// What a line of the stream is.
#[derive(Debug)]
pub(super) enum Kind {
    /// Row `row` of page `page` of file `file`, with the words of the reason
    /// when the page failed.
    Page {
        file: usize,
        page: usize,
        row: usize,
        reason: Option<String>,
    },
    /// Anything else, with its words.
    Other(String),
}

/// The lines of the stream at a zoom and a window's size.
pub(super) struct Lines {
    pub(super) kinds: Vec<Kind>,
    pub(super) map: Map,
    pub(super) lines: Vec<Line>,
}

/// Where the reader is, as they came there.
#[derive(Clone, Debug)]
pub(super) enum Place {
    /// Row `into` of page `page` of file `file`, which had `of` rows then.
    Page {
        file: usize,
        page: usize,
        into: usize,
        of: usize,
    },
    /// The start, in text.
    Start,
    /// The place in text, and the lines from it down to the top.
    Text(Pos, isize),
    /// The end.
    End,
}

pub(super) struct Model<'a> {
    pub(super) files: &'a [File],
    pub(super) reading: bool,
    /// The pages that fail to draw, as their file and number from 0.
    pub(super) failed: &'a [(usize, usize)],
    pub(super) size: (u16, u16),
    pub(super) zoom: u16,
    pub(super) top: usize,
    /// The place, while the reader has not moved.
    pub(super) place: Option<Place>,
}

impl Model<'_> {
    fn inputs(&self) -> Inputs {
        let mut inputs = text(self.size.0);
        inputs.caps.height = Some(self.size.1);
        inputs.zoom = self.zoom;
        inputs.reading = self.reading.then(super::reading::reading);
        // A failed page is asked for again at each width, and fails at once.
        let room = inputs.page_room();
        for &(file, page) in self.failed {
            if let Some(Block::PdfPage(page)) = self.files[file].document.blocks.get(page) {
                let key = ImageKey::page(page, room).in_document(file);
                let why = ImageError::Page("broken".into());
                inputs.images.insert(key, Err(why));
            }
        }
        inputs
    }

    fn room(&self) -> PageRoom {
        self.inputs().page_room()
    }

    fn page(&self, file: usize, page: usize) -> Option<(f64, f64)> {
        match self.files[file].document.blocks.get(page) {
            Some(Block::PdfPage(page)) => Some(page.points()),
            _ => None,
        }
    }

    pub(super) fn lines(&self) -> Lines {
        let inputs = self.inputs();
        let Stream { lines, blocks } = content(Content::Files(self.files), &inputs);
        let map = Map::new(&lines, &blocks);
        let kinds = (lines.iter().enumerate())
            .map(|(at, line)| {
                // In reading mode the text is rows of the reading page's
                // pictures, named as a frame names them.
                let words = match &line.image {
                    Some(image) => match &image.placement.key {
                        PlacedKey::Reading(ReadingKey::Page { slice, .. }) => {
                            format!("page{slice} r{}", image.row)
                        }
                        _ => crate::typeset::style::text(&line.spans).trim().to_owned(),
                    },
                    None => crate::typeset::style::text(&line.spans).trim().to_owned(),
                };
                assert_eq!(
                    line.rows_on(&inputs.caps),
                    1,
                    "the model takes rows as lines"
                );
                let pos = map.first_on(at).cloned();
                if let Some(pos) = &pos
                    && let Some(page) = pos.top_block()
                    && self.page(pos.file, page).is_some()
                {
                    let start = map.line_of(&Pos::block(pos.file, &[page]));
                    let row = at - start.expect("the page's first line");
                    let failed = self.failed.contains(&(pos.file, page));
                    return Kind::Page {
                        file: pos.file,
                        page,
                        row,
                        reason: failed.then_some(words),
                    };
                }
                Kind::Other(words)
            })
            .collect();
        Lines { kinds, map, lines }
    }

    /// The rows above the status line.
    fn window(&self) -> usize {
        usize::from(self.size.1) - 1
    }

    /// The last line the top of the view can be, two empty rows after the end.
    pub(super) fn last_top(&self, lines: &Lines) -> usize {
        match lines.kinds.len() <= self.window() {
            true => 0,
            false => lines.kinds.len() - (self.window() - 2),
        }
    }

    fn go(&mut self, top: usize, lines: &Lines) {
        let top = top.min(self.last_top(lines));
        if top != self.top {
            self.top = top;
            self.place = None;
        }
    }

    /// The place of the view at the top, or the one kept.
    fn held(&self, lines: &Lines) -> Place {
        if let Some(place) = &self.place {
            return place.clone();
        }
        let Some(&Kind::Page {
            file, page, row, ..
        }) = lines.kinds.get(self.top)
        else {
            return self.in_text(lines);
        };
        if self.top == self.last_top(lines) && self.top > 0 && row > 0 {
            return Place::End;
        }
        let points = self.page(file, page).expect("a page");
        let of = page_rows(points, self.room());
        Place::Page {
            file,
            page,
            into: row,
            of,
        }
    }

    /// The place of a view that is on no page.
    fn in_text(&self, lines: &Lines) -> Place {
        if self.top == 0 {
            return Place::Start;
        }
        if self.top == self.last_top(lines) {
            return Place::End;
        }
        let pos = |at: usize| lines.map.first_on(at).cloned();
        let found = (self.top..lines.kinds.len())
            .find_map(pos)
            .or_else(|| (0..self.top).rev().find_map(pos));
        match found {
            Some(pos) => {
                let at = lines.map.line_of(&pos).unwrap_or(self.top);
                Place::Text(pos, self.top as isize - at as isize)
            }
            None => Place::Start,
        }
    }

    /// Lays the stream out again at the size and zoom that `change` sets, and
    /// puts the view where the place is.
    fn relaid(&mut self, change: impl FnOnce(&mut Self)) {
        let old = self.lines();
        let place = self.held(&old);
        change(self);
        let new = self.lines();
        let line = |pos: &Pos| new.map.line_of(pos).expect("a place that is laid");
        let top = match &place {
            Place::Page {
                file,
                page,
                into,
                of,
            } => {
                let rows = page_rows(self.page(*file, *page).expect("a page"), self.room());
                let into = match self.failed.contains(&(*file, *page)) {
                    // The reason is one line.
                    true => 0,
                    false => ((into * rows + of / 2) / of).min(rows - 1),
                };
                line(&Pos::block(*file, &[*page])) + into
            }
            Place::Start => 0,
            Place::Text(pos, into) => line(pos).saturating_add_signed(*into),
            Place::End => usize::MAX,
        };
        self.place = Some(place);
        self.top = top.min(self.last_top(&new));
    }

    fn resize(&mut self, size: (u16, u16)) {
        if size != self.size {
            self.relaid(|model| model.size = size);
        }
    }

    /// The first page that a line on the screen is of.
    fn top_page(&self, lines: &Lines) -> Option<(f64, f64)> {
        let end = (self.top + self.window()).min(lines.kinds.len());
        (self.top..end).find_map(|at| match lines.kinds[at] {
            Kind::Page { file, page, .. } => self.page(file, page),
            Kind::Other(_) => None,
        })
    }

    fn event(&mut self, event: Event) {
        let lines = self.lines();
        let (top, window) = (self.top, self.window());
        match event {
            Event::Down => self.go(top + 1, &lines),
            Event::Up => self.go(top.saturating_sub(1), &lines),
            Event::TurnDown | Event::PageDown => self.go(top + window, &lines),
            Event::TurnUp | Event::PageUp => self.go(top.saturating_sub(window), &lines),
            Event::HalfDown => self.go(top + window / 2, &lines),
            Event::HalfUp => self.go(top.saturating_sub(window / 2), &lines),
            // To the start, also when the view does not move.
            Event::First => (self.top, self.place) = (0, None),
            // To the end, also when the view does not move.
            Event::Last | Event::EndKey => {
                self.go(usize::MAX, &lines);
                self.place = Some(Place::End);
            }
            Event::Larger | Event::Smaller => {
                let larger = matches!(event, Event::Larger);
                let zoom = match self.top_page(&lines) {
                    Some(page) => page_zoom_step(page, self.room(), larger),
                    None => zoom_step(self.zoom, larger),
                };
                self.relaid(|model| model.zoom = zoom);
            }
            Event::Natural => self.relaid(|model| model.zoom = 100),
            // Nothing in a stream.
            Event::Fill => {}
            // A window of the size it has is no resize.
            Event::Resize(columns, rows) => self.resize((columns, rows)),
            Event::Home => self.resize(START),
            Event::Rest | Event::Arrive => {}
        }
    }

    /// Puts the top where the screen shows `seen`, the best match nearest to
    /// the model's own, after a move from the top `before` with its place;
    /// the model's own stays where no line shows it.
    fn follow(&mut self, seen: &[Option<String>; 2], (before, place): (usize, Option<Place>)) {
        let lines = self.lines();
        let own = self.top;
        // A rule's row may be a part of what the frame draws, as the bar of
        // a header is of its name: the rows that are the frame's to the word
        // come first.
        let found = (0..=self.last_top(&lines))
            .filter_map(|top| {
                let rule = Self::screen_at(&lines, top);
                let exact = (seen.iter().zip(&rule))
                    .filter(|(seen, rule)| seen.as_deref() == Some(rule.as_str()))
                    .count();
                shows(seen, &rule).then_some((2 - exact, top.abs_diff(own), top))
            })
            .min();
        self.top = found.map_or(own, |(_, _, top)| top);
        self.place = place.filter(|_| self.top == before);
    }

    /// The top two rows of the screen, as [`Model::seen`] reads them.
    fn screen(&self) -> [String; 2] {
        Self::screen_at(&self.lines(), self.top)
    }

    /// The top two rows of a screen of `lines` with the top `top`.
    pub(super) fn screen_at(lines: &Lines, top: usize) -> [String; 2] {
        [0, 1].map(|row| match lines.kinds.get(top + row) {
            Some(Kind::Page {
                reason: Some(words),
                ..
            }) => words.clone(),
            Some(&Kind::Page {
                file, page, row, ..
            }) => match file {
                0 => format!("p{} r{row}", page + 1),
                _ => format!("p{}@{file} r{row}", page + 1),
            },
            Some(Kind::Other(label)) => label.clone(),
            None => String::new(),
        })
    }

    /// The page and row, or the text, of each of the top two rows of `seen`;
    /// `None` for a row that the band of a page that waits is all there is
    /// on.
    pub(super) fn seen(seen: &Seen) -> [Option<String>; 2] {
        [0, 1].map(|at| {
            let row = seen.row(at + 1);
            let Some(from) = row.find("⟦p") else {
                return (!row.contains("⟦loading")).then(|| row.trim().to_owned());
            };
            let mut words = row[from + '⟦'.len_utf8()..].split([' ', '⟧']);
            let (page, row) = (words.next(), words.next());
            Some(format!("{} {}", page.unwrap_or(""), row.unwrap_or("")))
        })
    }
}

fn run(files: &[File], reading: bool, failed: &[(usize, usize)], events: &[Event]) -> Vec<Seen> {
    // A page fails again at each width it is drawn at, which is asked for
    // once the hold on new widths is over. Reading mode takes more reads to
    // take a window's size or a zoom before the next key.
    let failed = failed.to_vec();
    let fails_any = !failed.is_empty();
    let reads = move |event| match event {
        _ if fails_any => SETTLE,
        Event::Resize(..) | Event::Home | Event::Larger | Event::Smaller | Event::Natural
            if reading =>
        {
            SETTLE
        }
        event => place_reads(event),
    };
    let fails = move |key: &ImageKey| match key {
        ImageKey::Page {
            document, number, ..
        } => failed.contains(&(*document, number - 1)),
        _ => false,
    };
    run_on_failing(events, fails, reads, |typed, setup| {
        let session = Session::new(files.iter().map(|file| file.name.as_str()));
        let content = (Content::Files(files), Some(session), Visibility::Closed);
        let mut inputs = text(START.0);
        inputs.reading = reading.then(super::reading::reading);
        let window = (inputs, START);
        let (terminal, _) = drive_content(content, None, window, typed, None, setup, || {});
        terminal.seen().to_vec()
    })
}

/// Whether `seen` shows the rows of `rule`. A row of a header or of text is
/// matched by the words the model has of it; the frame draws more, such as the
/// bar of a header.
pub(super) fn shows(seen: &[Option<String>; 2], rule: &[String; 2]) -> bool {
    (seen.iter().zip(rule)).all(|(seen, rule)| {
        seen.as_ref().is_none_or(|seen| match rule.is_empty() {
            true => seen.is_empty(),
            false => seen.contains(rule.as_str()),
        })
    })
}

/// Whether `event` moves the view.
fn moves(event: Event) -> bool {
    matches!(
        event,
        Event::Down
            | Event::Up
            | Event::TurnDown
            | Event::TurnUp
            | Event::PageDown
            | Event::PageUp
            | Event::HalfDown
            | Event::HalfUp
            | Event::First
            | Event::Last
            | Event::EndKey
    )
}

/// The first event after which the screens of the run of `events` differ from
/// the model's, with both.
///
/// Where pages fail, a move is not checked against a top the model works out:
/// kiri learns that a page failed once it has asked for it, so a move can pass
/// through pages it still takes to be drawn. The model then goes on from the
/// top that the frame shows, which must be a top there is, and checks that
/// what follows without a move leaves it there.
fn differs(
    files: &[File],
    reading: bool,
    failed: &[(usize, usize)],
    events: &[Event],
) -> Option<(usize, String, [String; 2])> {
    let mut model = Model {
        files,
        reading,
        failed,
        size: START,
        zoom: 100,
        top: 0,
        place: None,
    };
    (run(files, reading, failed, events)
        .iter()
        .zip(events)
        .enumerate())
    .find_map(|(at, (frame, &event))| {
        let (top, place) = (model.top, model.place.clone());
        model.event(event);
        let seen = Model::seen(frame);
        if !failed.is_empty() && moves(event) {
            model.follow(&seen, (top, place));
        }
        let rule = model.screen();
        (!shows(&seen, &rule)).then(|| (at, format!("{seen:?}"), rule))
    })
}

/// A text file of a few lines or of more than a window, or a PDF of a few
/// pages or of so many that the far ones are stand-in lines.
#[derive(Clone, Debug)]
pub(super) enum Shape {
    Text(usize),
    Pdf(Vec<(f32, f32)>),
}

pub(super) fn shape() -> impl Strategy<Value = Shape> {
    let page = prop_oneof![Just(PORTRAIT), Just(LANDSCAPE), Just(SHORT), Just(TINY)];
    let few = prop::collection::vec(page, 1..=3);
    let many = Just([PORTRAIT, LANDSCAPE, SHORT].repeat(4));
    prop_oneof![
        1 => (1usize..=4).prop_map(Shape::Text),
        1 => (20usize..=40).prop_map(Shape::Text),
        3 => prop_oneof![3 => few, 1 => many].prop_map(Shape::Pdf),
    ]
}

/// Two to four files, one of them a PDF at least.
fn files() -> impl Strategy<Value = Vec<File>> {
    let shapes = prop::collection::vec(shape(), 2..=4).prop_filter("no PDF", |shapes| {
        shapes.iter().any(|shape| matches!(shape, Shape::Pdf(_)))
    });
    shapes.prop_map(|shapes| {
        (shapes.iter().zip(["a", "b", "c", "d"]))
            .map(|(shape, name)| match shape {
                Shape::Text(count) => words(name, *count),
                Shape::Pdf(pages) => pdf(name, pages),
            })
            .collect()
    })
}

/// Some pages to fail, as numbers that [`in_the_files`] brings to pages
/// that there are: none most of the time.
fn failed() -> impl Strategy<Value = Vec<(usize, usize)>> {
    let some = prop::collection::vec((0usize..4, 0usize..12), 1..=4);
    prop_oneof![2 => Just(Vec::new()), 1 => some]
}

fn in_the_files(files: &[File], failed: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let pdfs: Vec<usize> = (files.iter().enumerate())
        .filter(|(_, file)| file.name.ends_with(".pdf"))
        .map(|(at, _)| at)
        .collect();
    (failed.iter())
        .map(|&(file, page)| {
            let file = pdfs[file % pdfs.len()];
            (file, page % files[file].document.blocks.len())
        })
        .collect()
}

#[test]
fn the_end_that_g_reached_past_far_pages_stays_through_a_narrower_window() {
    // A case the property once failed on: `G` comes to the end through pages
    // that are only stand-ins, and the place was taken on those.
    let pages = [PORTRAIT, LANDSCAPE, SHORT].repeat(4);
    let files = [words("a", 2), pdf("b", &pages)];
    let events = [Event::Last, Event::Resize(72, 14)];
    assert_eq!(differs(&files, false, &[], &events), None);
}

#[test]
fn a_failed_page_of_a_second_file_stays_a_reason_through_a_narrower_window() {
    // A case the property once failed on: the page is asked for again at
    // the new width once the hold is over, and fails then.
    let files = [words("a", 1), pdf("b", &[PORTRAIT, LANDSCAPE])];
    let events = [Event::Arrive, Event::TurnDown, Event::Resize(30, 16)];
    assert_eq!(differs(&files, false, &[(1, 0)], &events), None);
}

#[test]
fn g_comes_to_the_end_when_the_layout_after_it_is_whole() {
    // A case the property once failed on: the layout that reading mode had
    // was not whole, `G` waited for the end, and the next layout, made for
    // the pages that stood in, was whole and let the wait go.
    let pages = [PORTRAIT, LANDSCAPE, SHORT].repeat(4);
    let ends = [PORTRAIT; 3];
    let files = [
        words("a", 200),
        pdf("b", &pages),
        pdf("c", &ends),
        pdf("d", &ends),
    ];
    assert_eq!(differs(&files, true, &[], &[Event::Last]), None);
}

#[test]
fn g_comes_to_the_very_end_of_a_stream_through_pages_that_stand_in() {
    // A case the property once failed on: the last stand-in is taller than
    // the room above the two empty rows, and `G` stopped two rows short.
    let files = [pdf("a", &[PORTRAIT; 2]), pdf("b", &[PORTRAIT; 3])];
    let events = [Event::Smaller, Event::Smaller, Event::Last];
    assert_eq!(differs(&files, false, &[], &events), None);
}

#[test]
fn page_up_moves_a_window_past_short_pages_above_the_view() {
    // A case the property once failed on: in a window taller than several
    // pages, the pages far above the view stood in within reach of the move.
    let pages = [PORTRAIT, LANDSCAPE, SHORT].repeat(4);
    let files = [words("a", 1), pdf("b", &pages)];
    let events = [
        Event::Resize(30, 34),
        Event::Last,
        Event::TurnUp,
        Event::PageUp,
    ];
    assert_eq!(differs(&files, false, &[], &events), None);
}

#[test]
fn text_above_failed_pages_stays_through_larger_text_after_a_turn() {
    // A case the property once failed on.
    let files = [
        words("a", 3),
        pdf("b", &[PORTRAIT]),
        pdf("c", &[PORTRAIT; 3]),
    ];
    let failed = [(2, 0), (2, 1), (1, 0)];
    let events = [Event::TurnDown, Event::Larger];
    assert_eq!(differs(&files, false, &failed, &events), None);
}

#[test]
fn the_end_that_g_reached_stays_through_larger_text_in_reading_mode() {
    // A case the property once failed on.
    let files = [
        pdf("a", &[PORTRAIT; 2]),
        pdf("b", &[PORTRAIT, PORTRAIT, SHORT]),
        words("c", 1),
    ];
    let events = [Event::Last, Event::Larger];
    assert_eq!(differs(&files, true, &[], &events), None);
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    #[ignore = "slow"]
    fn what_is_at_the_top_of_a_stream_stays_there_until_the_reader_moves(
        files in files(),
        reading in any::<bool>(),
        failed in failed(),
        events in prop::collection::vec(event(), 1..=14),
    ) {
        let failed = in_the_files(&files, &failed);
        // With failed pages, a text of more lines than any window here ends
        // the stream: while the pages of a new width are not yet known to
        // fail, they are laid out as drawn, and a view at the end of that
        // layout stays at the end also once everything would fit, which the
        // model cannot tell.
        let mut files = files;
        if !failed.is_empty() {
            files.push(words("z", 30));
        }
        let found = differs(&files, reading, &failed, &events);
        prop_assert!(found.is_none(), "(after event, screen, rule): {:?}", found);
    }
}

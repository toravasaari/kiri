//! A property of the reader's place in a PDF: the place, or the end of the
//! document, stays until the reader moves. A zoom, the fit, a window of
//! another size, a rest, a picture that comes and the end of the hold on new
//! page widths are not moves.
//!
//! The pager is run on the events, and after each one the top of the screen
//! is compared with that of [`Model`], which keeps the reader's place as the
//! rule has it. The model holds what the rule asks:
//!
//! - a reader who came to the end stays at the end through anything that is
//!   no move, `v` and `v` back among them;
//! - a place is a function of the zoom and the window's size, so that when
//!   they are what they were, with no move and no `v` in between, the reader
//!   is on the row they were on;
//! - Space and `b` stop at the tops of the pages, taking a window where the
//!   rest of the page is taller than it, and PgDn and PgUp move a window;
//! - the top of a last page that fits in the window is the last stop, and a
//!   reader at a page's top is on that page, also there;
//! - `v` lands on the top of a page;
//! - `v` takes the page with the most rows in the window, or the reader's own
//!   where the view does not show their place, and the same page again until
//!   the reader moves.

use std::cell::RefCell;
use std::rc::Rc;

use proptest::prelude::*;

use super::pdf_ahead::drive_window;
use super::pdf_place::pages_of;
use super::pdf_zoom::text;
use super::*;
use crate::images::Source;
use crate::load::testing::Arrival;
use crate::testing::props_config;
use crate::typeset::images::size::{PageRoom, RunZoom, page_rows, page_zoom_step};

/// The window at the start, in columns and rows.
const START: (u16, u16) = (120, 24);

/// The reads without a key that are a rest: longer than the pager's rest
/// time also when it waits a frame at a time, as while a word fades.
const REST_READS: usize = 8;

/// What the reader or the window does.
#[derive(Clone, Copy, Debug)]
enum Event {
    /// `j`, `k`, Space, `b`, PgDn, PgUp, `d` and `u`.
    Down,
    Up,
    TurnDown,
    TurnUp,
    PageDown,
    PageUp,
    HalfDown,
    HalfUp,
    /// `g`.
    First,
    /// `G` and `End`.
    Last,
    EndKey,
    /// `v`, `z` and `Z`.
    Fit,
    Larger,
    Smaller,
    /// The window takes another width and height.
    Resize(u16, u16),
    /// The window takes the size it started with.
    Home,
    /// No key for longer than the rest time, which the hold ends in.
    Rest,
    /// The pictures of the pages that were asked for come.
    Arrive,
}

impl Event {
    /// The keys of the event, none for one that is no key.
    fn keys(self) -> Option<&'static [u8]> {
        Some(match self {
            Self::Down => b"j",
            Self::Up => b"k",
            Self::TurnDown => b" ",
            Self::TurnUp => b"b",
            Self::PageDown => b"\x1b[6~",
            Self::PageUp => b"\x1b[5~",
            Self::HalfDown => b"d",
            Self::HalfUp => b"u",
            Self::First => b"g",
            Self::Last => b"G",
            Self::EndKey => b"\x1b[F",
            Self::Fit => b"v",
            Self::Larger => b"z",
            Self::Smaller => b"Z",
            Self::Resize(..) | Self::Home | Self::Rest | Self::Arrive => return None,
        })
    }
}

/// Where the reader is, as they came there.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    /// The start of the document.
    Start,
    /// The end of the document.
    End,
    /// Row `into` of page `page`, which had `of` rows then.
    At { page: usize, into: usize, of: usize },
    /// The blank line above page `page`.
    Above(usize),
}

/// The rule, in a window of rows of one line each.
struct Model {
    /// The points of each page.
    pages: Vec<(f64, f64)>,
    size: (u16, u16),
    zoom: RunZoom,
    place: Place,
    /// The top line of the view.
    top: usize,
    /// The page of the last `v`, until the reader moves.
    taken: Option<usize>,
}

impl Model {
    fn new(pages: &[(f32, f32)]) -> Self {
        let points = |&(wide, tall): &(f32, f32)| (f64::from(wide), f64::from(tall));
        Self {
            pages: pages.iter().map(points).collect(),
            size: START,
            zoom: RunZoom::at(100),
            place: Place::Start,
            top: 0,
            taken: None,
        }
    }

    /// The room the window and the zoom give a page.
    fn room(&self) -> PageRoom {
        let mut inputs = text(self.size.0);
        inputs.caps.height = Some(self.size.1);
        inputs.zoom = self.zoom;
        inputs.page_room()
    }

    /// The rows of each page.
    fn heights(&self) -> Vec<usize> {
        let room = self.room();
        self.pages
            .iter()
            .map(|&page| page_rows(page, room))
            .collect()
    }

    /// The first line of page `page`: a blank line lies between two pages.
    fn start(&self, page: usize) -> usize {
        self.heights()[..page].iter().map(|rows| rows + 1).sum()
    }

    /// The page and the row in it that line `line` shows; `None` for a blank
    /// line.
    fn shows(&self, line: usize) -> Option<(usize, usize)> {
        let mut from = 0;
        for (page, rows) in self.heights().into_iter().enumerate() {
            if line < from + rows {
                return (line >= from).then(|| (page, line - from));
            }
            from += rows + 1;
        }
        None
    }

    /// The page of line `line`, or of the one above a blank line.
    fn page_at_or_above(&self, line: usize) -> usize {
        (0..=line)
            .rev()
            .find_map(|line| self.shows(line))
            .map_or(0, |(page, _)| page)
    }

    /// The rows above the status line.
    fn window(&self) -> usize {
        usize::from(self.size.1) - 1
    }

    /// The last line the top of the view can be: the top of the last page
    /// when it fits in the window, and otherwise the one that leaves two
    /// empty rows after the end.
    fn last_top(&self) -> usize {
        let pages = self.pages.len();
        if self.heights()[pages - 1] <= self.window() {
            return self.start(pages - 1);
        }
        let total = self.start(pages) - 1;
        match total <= self.window() {
            true => 0,
            false => total - (self.window() - 2),
        }
    }

    /// The line that the place is at.
    fn line(&self) -> usize {
        match self.place {
            Place::Start => 0,
            Place::End => usize::MAX,
            Place::At { page, into, of } => {
                let rows = self.heights()[page];
                self.start(page) + ((into * rows + of / 2) / of).min(rows - 1)
            }
            Place::Above(page) => self.start(page) - 1,
        }
    }

    /// The top line that the place is shown at.
    fn placed(&self) -> usize {
        self.line().min(self.last_top())
    }

    /// The page that `v` takes: the reader's own where the end of the
    /// document holds the view above their place, or where they are at a
    /// page's top in the fit, and else the one with the most rows in the
    /// window, the upper one on a tie.
    fn choose(&self) -> usize {
        let top_of_a_page = match self.place {
            Place::Start => true,
            Place::At { page, .. } => self.line() == self.start(page),
            Place::End | Place::Above(_) => false,
        };
        if self.line() > self.top || (self.zoom.fit_page && top_of_a_page) {
            return self.page();
        }
        let mut rows = vec![0; self.pages.len()];
        for line in self.top..self.top + self.window() {
            if let Some((page, _)) = self.shows(line) {
                rows[page] += 1;
            }
        }
        // The last of the greatest, from the end: the upper one.
        (0..rows.len())
            .rev()
            .max_by_key(|&page| rows[page])
            .unwrap_or(0)
    }

    /// The place of a view that the reader moved to `top`.
    fn place_of(&self, top: usize) -> Place {
        if top == 0 {
            return Place::Start;
        }
        // At a page's top the place is that page, also at the last stop.
        let at_a_top = matches!(self.shows(top), Some((_, 0)));
        if top == self.last_top() && !at_a_top {
            return Place::End;
        }
        match self.shows(top) {
            Some((page, into)) => Place::At {
                page,
                into,
                of: self.heights()[page],
            },
            None => Place::Above(self.page_at_or_above(top) + 1),
        }
    }

    /// Takes a move to line `top`: one that does not move the view leaves the
    /// place as it is.
    fn go(&mut self, top: usize) {
        let top = top.min(self.last_top());
        if top != self.top {
            self.top = top;
            self.place = self.place_of(top);
            self.taken = None;
        }
    }

    /// The page of the place, which is the one at the top of the window
    /// unless the end of the document holds the view back from the place.
    fn page(&self) -> usize {
        match self.place {
            Place::At { page, .. } | Place::Above(page) => page,
            Place::Start => 0,
            Place::End => self.pages.len() - 1,
        }
    }

    /// Space: the next page's top when the rest of this one fits in the
    /// window, and a window otherwise.
    fn turn_down(&mut self) {
        let page = self.page_at_or_above(self.top);
        let end = self.start(page) + self.heights()[page];
        if end.saturating_sub(self.top) > self.window() {
            self.go(self.top + self.window());
        } else if page + 1 < self.pages.len() {
            self.go(self.start(page + 1));
        }
    }

    /// `b`: up from the last row above the top, to the top of its page when
    /// all of the page down to it fits in the window, and a window otherwise.
    fn turn_up(&mut self) {
        let Some(last) = (0..self.top).rev().find(|&line| self.shows(line).is_some()) else {
            return;
        };
        let start = self.start(self.page_at_or_above(last));
        match last + 1 - start <= self.window() {
            true => self.go(start),
            false => self.go(last + 1 - self.window()),
        }
    }

    fn event(&mut self, event: Event) {
        let fit = self.zoom.fit_page;
        match event {
            Event::Down => self.go(self.top + 1),
            Event::Up => self.go(self.top.saturating_sub(1)),
            Event::TurnDown => self.turn_down(),
            Event::TurnUp => self.turn_up(),
            Event::PageDown => self.go(self.top + self.window()),
            Event::PageUp => self.go(self.top.saturating_sub(self.window())),
            Event::HalfDown => self.go(self.top + self.window() / 2),
            Event::HalfUp => self.go(self.top.saturating_sub(self.window() / 2)),
            // To the start, also when the view does not move.
            Event::First => {
                self.place = Place::Start;
                self.top = 0;
                self.taken = None;
            }
            // To the end, also when the view does not move.
            Event::Last | Event::EndKey => {
                self.place = Place::End;
                self.top = self.last_top();
                self.taken = None;
            }
            // Into the fit at the top of the page taken, and at the end
            // still; out of it the place stays.
            Event::Fit => {
                let page = self.taken.unwrap_or_else(|| self.choose());
                self.taken = Some(page);
                self.zoom.fit_page = !fit;
                if !fit && self.place != Place::End {
                    let of = self.heights()[page];
                    self.place = Place::At { page, into: 0, of };
                }
            }
            Event::Larger | Event::Smaller => {
                let page = (self.top..)
                    .find_map(|line| self.shows(line))
                    .map_or(0, |(page, _)| page);
                let room = self.room().at_zoom(self.zoom.percent);
                let larger = matches!(event, Event::Larger);
                self.zoom = RunZoom::at(page_zoom_step(self.pages[page], room, larger));
            }
            Event::Resize(columns, rows) => self.size = (columns, rows),
            Event::Home => self.size = START,
            Event::Rest | Event::Arrive => {}
        }
        self.top = self.placed();
    }

    /// The top two rows of the screen, as [`Model::seen`] reads them.
    fn screen(&self) -> [String; 2] {
        [0, 1].map(|row| match self.shows(self.top + row) {
            Some((page, row)) => format!("p{} r{row}", page + 1),
            None => String::new(),
        })
    }

    /// The page and row on each of the top two rows of `seen`; `None` for a
    /// row that the band of a page that waits is all there is on.
    fn seen(seen: &Seen) -> [Option<String>; 2] {
        [1, 2].map(|at| {
            let row = seen.row(at);
            let Some(from) = row.find("⟦p") else {
                return (!row.contains("⟦loading")).then(String::new);
            };
            let mut words = row[from + '⟦'.len_utf8()..].split([' ', '⟧']);
            let (page, row) = (words.next(), words.next());
            Some(format!("{} {}", page.unwrap_or(""), row.unwrap_or("")))
        })
    }
}

/// Runs the pager on the pages of `pages` through `events`, and gives the
/// screen after each.
fn run(pages: &[(f32, f32)], events: &[Event]) -> Vec<Seen> {
    let mut size = START;
    let (mut typed, mut sizes) = (vec![b"".to_vec()], vec![window(size.0, size.1)]);
    // The read after the last one of each event, and the reads at which the
    // pictures come.
    let (mut ends, mut arrivals) = (Vec::new(), Vec::new());
    for &event in events {
        match event {
            Event::Resize(columns, rows) => size = (columns, rows),
            Event::Home => size = START,
            Event::Arrive => arrivals.push(typed.len()),
            _ => {}
        }
        let reads = match event {
            Event::Rest => REST_READS,
            _ => 3,
        };
        typed.push(event.keys().unwrap_or_default().to_vec());
        typed.resize(typed.len() + reads - 1, Vec::new());
        sizes.resize(typed.len(), window(size.0, size.1));
        ends.push(typed.len());
    }
    typed.push(b"q".to_vec());
    let typed: Vec<&[u8]> = typed.iter().map(Vec::as_slice).collect();
    let frames: Rc<RefCell<Vec<usize>>> = Rc::default();
    let noted = frames.clone();
    let (seen, _) = drive_window(
        &pages_of(pages),
        (text(START.0), START),
        &typed,
        None,
        |terminal, runner| {
            terminal.sizes = sizes.into();
            let asked = runner.clone();
            let mut waiting: Vec<Arrival> = Vec::new();
            terminal.hook = Some(Box::new(move |read| {
                waiting.extend(asked.0.borrow_mut().drain(..).map(|(_, arrival)| arrival));
                if arrivals.contains(&read) {
                    for arrival in waiting.drain(..).filter(|arrival| !arrival.stopped()) {
                        let picture = image::RgbaImage::new(8, 8);
                        arrival.come(Ok(Source::Raster(picture.into())));
                    }
                }
            }));
            terminal.reads = Some(noted);
        },
        || {},
    );
    let frames = frames.borrow();
    assert_eq!(frames.len(), seen.len(), "a note a frame");
    let after = |end: usize| {
        let last = frames.iter().rposition(|&reads| reads <= end);
        seen[last.expect("the first frame")].clone()
    };
    ends.into_iter().map(after).collect()
}

/// The screens of the run of `events` on `pages` against the model's: the
/// first event after which they differ, with both.
fn differs(pages: &[(f32, f32)], events: &[Event]) -> Option<(usize, String, [String; 2])> {
    let mut model = Model::new(pages);
    (run(pages, events).iter().zip(events).enumerate()).find_map(|(at, (seen, &event))| {
        model.event(event);
        let (seen, rule) = (Model::seen(seen), model.screen());
        let same = (seen.iter().zip(&rule))
            .all(|(seen, rule)| seen.as_ref().is_none_or(|seen| seen == rule));
        (!same).then(|| (at, format!("{seen:?}"), rule))
    })
}

/// A portrait page, a landscape one and two much wider than tall.
const PORTRAIT: (f32, f32) = (600.0, 849.0);
const LANDSCAPE: (f32, f32) = (849.0, 600.0);
const SHORT: (f32, f32) = (600.0, 200.0);
const TINY: (f32, f32) = (600.0, 60.0);

/// Up to four pages of any shape, which may all fit in the window; or more
/// than any window here holds, the last one tall or short: four, or so many
/// that the far ones are stand-in lines.
fn pages() -> impl Strategy<Value = Vec<(f32, f32)>> {
    let shape = prop_oneof![Just(PORTRAIT), Just(LANDSCAPE), Just(SHORT), Just(TINY)];
    let few = prop::collection::vec(shape, 1..=4);
    let last = prop_oneof![Just(PORTRAIT), Just(SHORT)];
    let times = prop_oneof![3 => Just(1usize), 1 => Just(5usize)];
    let many = (times, last).prop_map(|(times, last)| {
        let mut pages = [PORTRAIT, LANDSCAPE, PORTRAIT].repeat(times);
        pages.push(last);
        pages
    });
    prop_oneof![1 => few, 2 => many]
}

fn event() -> impl Strategy<Value = Event> {
    prop_oneof![
        2 => Just(Event::Down),
        2 => Just(Event::Up),
        2 => Just(Event::TurnDown),
        1 => Just(Event::TurnUp),
        1 => Just(Event::PageDown),
        1 => Just(Event::PageUp),
        1 => Just(Event::HalfDown),
        1 => Just(Event::HalfUp),
        2 => Just(Event::First),
        1 => Just(Event::Last),
        1 => Just(Event::EndKey),
        3 => Just(Event::Fit),
        2 => Just(Event::Larger),
        2 => Just(Event::Smaller),
        2 => (30u16..=130, 14u16..=40).prop_map(|(columns, rows)| Event::Resize(columns, rows)),
        2 => Just(Event::Home),
        2 => Just(Event::Rest),
        2 => Just(Event::Arrive),
    ]
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    fn the_readers_place_or_the_end_stays_until_the_reader_moves(
        pages in pages(),
        events in prop::collection::vec(event(), 1..=14),
    ) {
        let found = differs(&pages, &events);
        prop_assert!(found.is_none(), "(after event, screen, rule): {:?}", found);
    }
}

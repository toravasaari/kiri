//! A property of the picture budget in a PDF: every picture of a page that a
//! stand-in holds is one the store holds, so that the budget, which counts
//! the store, counts every page picture kiri holds. It is checked after
//! every round, over zooms, scrolls, windows of another width and pictures
//! that come late, in part or out of order.

use std::cell::RefCell;
use std::rc::Rc;

use proptest::prelude::*;

use super::pdf_ahead::{CELL, COLUMNS, ROWS, pages, planner, uncounted_stand_ins};
use super::*;
use crate::images::{Loads, Source};
use crate::load::testing::{Arrival, Expecting};
use crate::testing::props_config;

/// The most reads an event is followed by: more than the pager's rest time,
/// in which the hold on new page widths ends. An event followed by fewer
/// comes while the hold is still on.
const READS: usize = 8;

/// What the reader, the window or the loads do.
#[derive(Clone, Copy, Debug)]
enum Event {
    PageDown,
    PageUp,
    Larger,
    Smaller,
    First,
    Last,
    /// The window takes another width.
    Resize(u16),
    /// The pictures asked for so far come, the latest asked for last.
    Arrive,
    /// Every other one of them comes, the latest asked for first.
    ArriveSome,
    /// No event: a rest.
    Rest,
}

impl Event {
    fn keys(self) -> &'static [u8] {
        match self {
            Self::PageDown => PAGE_DOWN,
            Self::PageUp => PAGE_UP,
            Self::Larger => b"z",
            Self::Smaller => b"Z",
            Self::First => b"g",
            Self::Last => b"G",
            Self::Resize(_) | Self::Arrive | Self::ArriveSome | Self::Rest => b"",
        }
    }
}

/// The picture of the page `key` asks for, half as high as it is wide.
fn come((key, arrival): (ImageKey, Arrival)) {
    if let ImageKey::Page { width, .. } = key {
        let picture = image::RgbaImage::new(width, width / 2);
        arrival.come(Ok(Source::Raster(picture.into())));
    }
}

/// Runs the pager on 40 pages through `events` with `budget` bytes of
/// pictures, and gives the first round that leaves an uncounted stand-in:
/// the event it was in and the stand-ins.
fn uncounted_after(budget: usize, events: &[(Event, usize)]) -> Option<(usize, Vec<ImageKey>)> {
    let mut columns = COLUMNS;
    let (mut typed, mut sizes) = (vec![b"".to_vec()], vec![window(columns, ROWS)]);
    // The reads at which pictures come, and whether all of them.
    let mut arrivals = Vec::new();
    // The read after the last one of each event.
    let mut ends = Vec::new();
    for &(event, gap) in events {
        match event {
            Event::Resize(wide) => columns = wide,
            Event::Arrive => arrivals.push((typed.len(), true)),
            Event::ArriveSome => arrivals.push((typed.len(), false)),
            _ => {}
        }
        typed.push(event.keys().to_vec());
        typed.resize(typed.len() + gap - 1, Vec::new());
        sizes.resize(typed.len(), window(columns, ROWS));
        ends.push(typed.len());
    }
    typed.push(b"q".to_vec());
    let typed: Vec<&[u8]> = typed.iter().map(Vec::as_slice).collect();

    let runner = Expecting::default();
    let mut terminal = Fake::new(COLUMNS, ROWS, &typed);
    terminal.sizes = sizes.into();
    // The reads so far, which tell the event a round was in.
    let reads = Rc::new(RefCell::new(0));
    let (noted, asked) = (reads.clone(), runner.clone());
    let mut waiting = Vec::new();
    terminal.hook = Some(Box::new(move |read| {
        *noted.borrow_mut() = read;
        waiting.append(&mut asked.0.borrow_mut());
        for &(_, all) in arrivals.iter().filter(|(at, _)| *at == read) {
            if all {
                waiting.drain(..).for_each(come);
            } else {
                let mut kept = Vec::new();
                for (at, load) in waiting.drain(..).rev().enumerate() {
                    match at % 2 {
                        0 => come(load),
                        _ => kept.push(load),
                    }
                }
                waiting.extend(kept.into_iter().rev());
            }
        }
    }));
    let options = Options {
        planner: Some(planner()),
        image_budget: budget,
        ..Options::new(SearchCase::Smart)
    };
    let mut loads = Loads::with(Box::new(runner));
    let session = session_for(&options);
    let mut inputs = Inputs::new(Capabilities {
        cell_pixels: Some(CELL),
        ..Capabilities::kitty(COLUMNS)
    });
    let document = pages(40);
    let mut driver = Driver::new(
        Content::Document(&document),
        None,
        session,
        &mut inputs,
        options,
        &mut loads,
        &mut terminal,
    );
    let mut found = None;
    loop {
        let more = driver.round().unwrap();
        let uncounted = uncounted_stand_ins(&driver.tools.inputs.images);
        if found.is_none() && !uncounted.is_empty() {
            let at = ends
                .iter()
                .take_while(|&&end| end < *reads.borrow())
                .count();
            found = Some((at, uncounted));
        }
        if !more {
            break;
        }
    }
    drop(driver);
    loads.halt();
    found
}

fn event() -> impl Strategy<Value = Event> {
    prop_oneof![
        4 => Just(Event::PageDown),
        2 => Just(Event::PageUp),
        2 => Just(Event::Larger),
        2 => Just(Event::Smaller),
        1 => Just(Event::First),
        1 => Just(Event::Last),
        1 => (50u16..=110).prop_map(Event::Resize),
        3 => Just(Event::Arrive),
        3 => Just(Event::ArriveSome),
        2 => Just(Event::Rest),
    ]
}

#[test]
fn a_width_that_comes_late_leaves_no_stand_in_with_the_picture_it_replaced() {
    // A case the property found: `Z` twice, the second while the pages at the
    // first one's width are still being drawn; they come during the hold, and
    // take the place of the pictures that stand in for the second width.
    use Event::{Arrive, Resize, Smaller};
    let events = [
        (Arrive, 1),
        (Smaller, 1),
        (Resize(50), 7),
        (Smaller, 1),
        (Arrive, 1),
    ];
    assert_eq!(uncounted_after(2_000_000, &events), None);
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    #[ignore = "slow"]
    fn every_page_picture_a_stand_in_holds_is_one_the_store_holds(
        budget in 2_000_000usize..=14_000_000,
        events in prop::collection::vec((event(), 1..=READS), 1..=30),
    ) {
        let found = uncounted_after(budget, &events);
        prop_assert!(found.is_none(), "(event, stand-ins): {:?}", found);
    }
}

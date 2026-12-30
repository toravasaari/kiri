//! A property of the hold on the pages of a PDF whose window is resized:
//! whatever the order and the pauses of resizes, keys and wheel turns, a
//! page is asked for only [`REST`] after the last change of the window's
//! width, at that width, and not later than a poll after it. The reader's
//! keys neither lengthen nor shorten the hold.

use std::time::Duration;

use proptest::prelude::*;

use super::pdf::{SIZES, drawn_in, drawn_width_in, showing};
use super::pdf_resize::{REST, ROWS};
use crate::frontend::sim::Ran;
use crate::session::state::POLL;
use crate::testing::props_config;
use crate::typeset::images::ImageKey;

/// The widest and the narrowest window, in columns, of the property.
const COLUMNS: std::ops::RangeInclusive<u16> = 20..=40;

/// How long the pager takes to see a change of the window's size, at most:
/// its turns look at the window after the work of a poll or two.
const SEEN_WITHIN: Duration = Duration::from_millis(250);

/// What the reader or the window does, a pause after the one before.
#[derive(Clone, Debug)]
enum Event {
    Resize(u16),
    Key(&'static str),
}

/// A key, or the wheel, that moves the view a little or does nothing: one of
/// the first two pages stays in view.
fn key() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("j"),
        Just("k"),
        Just("x"),
        Just("\x1b[<65;10;10M"),
        Just("\x1b[<64;10;10M"),
    ]
}

/// Events with the pauses before them, in milliseconds: shorter and longer
/// than [`REST`].
fn events() -> impl Strategy<Value = Vec<(u64, Event)>> {
    let pause = prop_oneof![20u64..=120, 120u64..=600];
    let event = prop_oneof![
        (COLUMNS).prop_map(Event::Resize),
        key().prop_map(Event::Key),
        key().prop_map(Event::Key),
    ];
    prop::collection::vec((pause, event), 1..=7)
}

/// The resizes of `events` with the time of each, a resize to the width the
/// window has already left out, as it changes nothing.
fn resizes(events: &[(u64, Event)]) -> Vec<(Duration, u16)> {
    let (mut at, mut width, mut found) = (1000, 40, Vec::new());
    for (pause, event) in events {
        at += pause;
        if let Event::Resize(columns) = event
            && *columns != width
        {
            width = *columns;
            found.push((Duration::from_millis(at), width));
        }
    }
    found
}

/// The run of `events` on the PDF, which starts at 1000 ms.
fn run(events: &[(u64, Event)]) -> Ran {
    let mut sim = showing(Duration::ZERO);
    let mut widths: Vec<u16> = (resizes(events).into_iter().map(|(_, columns)| columns)).collect();
    widths.sort_unstable();
    widths.dedup();
    for columns in widths {
        sim = drawn_in(sim, columns, [Duration::ZERO; 3]);
    }
    let mut at = 1000;
    for (pause, event) in events {
        at += pause;
        sim = match event {
            Event::Resize(columns) => sim.resize(at, *columns, ROWS),
            Event::Key(keys) => sim.keys(at, keys),
        };
    }
    let end = at + 900;
    sim.keys(end, "q").kiri(&["three-pages.pdf"])
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    #[ignore = "slow"]
    fn a_page_is_asked_for_at_the_width_of_the_last_change_of_the_window_after_the_rest(
        events in events(),
    ) {
        let ran = run(&events);
        prop_assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
        let resizes = resizes(&events);
        // Pages 1 and 2 are the ones a change of the window's width changes
        // the key of; the third is capped by the rows.
        let asked = (ran.requested.iter()).filter_map(|(key, at)| match key {
            ImageKey::Page { number: number @ (1 | 2), width, .. } => Some((*number, *width, *at)),
            _ => None,
        });
        for (number, width, at) in asked.filter(|(_, _, at)| *at >= Duration::from_millis(1000)) {
            // The change of the window that was last before it was asked for,
            // as far as the pager had seen it: it looks at the window now
            // and then, after what a turn does, so a change shortly before
            // the hold ended is seen only after it.
            let seen = at.saturating_sub(SEEN_WITHIN);
            let last = resizes.iter().rev().find(|(when, _)| *when <= seen);
            let Some((when, columns)) = last else { continue };
            prop_assert_eq!(width, drawn_width_in(SIZES[number - 1], *columns), "page {} at {:?}", number, at);
            prop_assert!(at >= *when + REST, "page {number} asked for at {at:?}, the window changed at {when:?}");
        }
        // After the last change nothing waits longer than a poll: the first
        // of the two pages asked for at its width is asked for then.
        if let Some((when, columns)) = resizes.last() {
            let widths: Vec<u32> = SIZES[..2].iter().map(|size| drawn_width_in(*size, *columns)).collect();
            let first = ran.requested.iter().filter(|(key, _)| {
                matches!(key, ImageKey::Page { number: 1 | 2, width, .. } if widths.contains(width))
            });
            let first = first.map(|(_, at)| at).min();
            // A width the run had before may have its pictures already and
            // ask for nothing; any other is asked for, or the hold never ended.
            let had_before = *columns == 40 || resizes[..resizes.len() - 1].iter().any(|(_, c)| c == columns);
            prop_assert!(first.is_some() || had_before, "nothing asked for at {} columns after the change at {:?}", columns, when);
            if let Some(at) = first {
                prop_assert!(*at <= *when + REST + SEEN_WITHIN + POLL, "{:?}, the window changed at {:?}", at, when);
            }
        }
    }
}

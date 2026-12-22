//! A window resize on a PDF: the pages keep the picture they have while the
//! window moves, nothing is asked of the worker for the widths it passes, and
//! the pages are asked for once the resizing has rested.

use std::time::Duration;

use super::pdf::{SIZES, THREE_PAGES, drawn_in, drawn_width_at, drawn_width_in, opened, showing};
use crate::frontend::sim::Sim;
use crate::session::settings::{InitialLoad, Paging};
use crate::typeset::caps::Capabilities;
use crate::typeset::images::ImageKey;

/// The rows of the window in these tests.
pub(super) const ROWS: u16 = 40;

/// The time a resize must rest before the pager asks for the pages.
pub(super) const REST: Duration = crate::session::state::REST;

/// The three pages coming at once at the width of a window of `columns`.
fn drawn_at(sim: Sim, columns: u16) -> Sim {
    drawn_in(sim, columns, [Duration::ZERO; 3])
}

/// The window of 40 columns narrowing a column every 10 ms from `from`
/// milliseconds on, `count` times.
fn dragged(mut sim: Sim, from: u64, count: u16) -> Sim {
    for step in 0..count {
        sim = sim.resize(from + 10 * u64::from(step), 39 - step, ROWS);
    }
    sim
}

#[test]
fn a_drag_asks_for_no_page_until_the_window_has_rested() {
    // The pages of the first width come at once; the window then narrows 30
    // times, 10 ms apart, and a key that changes nothing comes in the middle.
    let sim = drawn_at(showing(Duration::ZERO), 10);
    let last = 1000 + 10 * 29;
    let ran = dragged(sim, 1000, 30)
        .keys(1100, "x")
        .keys(3000, "q")
        .kiri(&["three-pages.pdf"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let rested = Duration::from_millis(last) + REST;
    // Each page asked for is asked for at the last width, once the window
    // has rested.
    let after: Vec<_> = (ran.requested.iter())
        .filter(|(_, at)| *at >= Duration::from_millis(1000))
        .collect();
    assert!(!after.is_empty(), "{:?}", ran.requested);
    for (key, at) in &after {
        let ImageKey::Page { width, number, .. } = key else {
            unreachable!("{key:?}");
        };
        assert_eq!(
            *width,
            drawn_width_in(SIZES[number - 1], 10),
            "{key:?} at {at:?}"
        );
        assert!(
            *at >= rested,
            "{key:?} asked for at {at:?}, rest at {rested:?}"
        );
    }
    let mut pages: Vec<_> = after.iter().map(|(key, _)| key).collect();
    pages.sort_by_key(|key| format!("{key:?}"));
    pages.dedup();
    assert_eq!(pages.len(), after.len(), "a page twice: {after:?}");
}

#[test]
fn a_first_open_that_is_resized_before_a_page_has_come_asks_at_once() {
    // No page has a picture at 100 ms, so there is nothing to stand in and
    // nothing to wait for.
    let sim = drawn_at(showing(Duration::from_millis(500)), 30);
    let ran = sim
        .resize(100, 30, ROWS)
        .keys(2000, "q")
        .kiri(&["three-pages.pdf"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let width = drawn_width_in(SIZES[0], 30);
    let asked = (ran.requested.iter())
        .find(|(key, _)| matches!(key, ImageKey::Page { number: 1, width: w, .. } if *w == width));
    let (_, at) = asked.unwrap_or_else(|| panic!("{:?}", ran.requested));
    assert!(*at < Duration::from_millis(100) + REST, "{at:?}");
}

#[test]
fn a_page_under_way_at_the_old_width_is_not_stopped_by_a_resize() {
    // Page 1 is drawn at the old width and takes 300 ms; pages 2 and 3 are
    // there. The window narrows at 100 ms: the drawing goes on.
    let slow = [Duration::from_millis(300), Duration::ZERO, Duration::ZERO];
    let sim = drawn_in(opened(), 40, slow);
    let sim = drawn_at(sim, 30);
    let ran = sim
        .resize(100, 30, ROWS)
        .keys(2000, "q")
        .kiri(&["three-pages.pdf"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert_eq!(ran.stopped, [], "a load was stopped");
}

#[test]
fn a_resize_that_rests_and_then_another_hold_again() {
    let sim = drawn_at(drawn_at(showing(Duration::ZERO), 30), 20);
    let ran = sim
        .resize(1000, 30, ROWS)
        .resize(2000, 20, ROWS)
        .keys(3000, "q")
        .kiri(&["three-pages.pdf"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let at = |columns: u16| {
        let width = drawn_width_in(SIZES[0], columns);
        let key = (ran.requested.iter()).find(
            |(key, _)| matches!(key, ImageKey::Page { number: 1, width: w, .. } if *w == width),
        );
        key.map(|(_, at)| *at)
            .unwrap_or_else(|| panic!("{:?}", ran.requested))
    };
    assert!(at(30) >= Duration::from_millis(1000) + REST, "{:?}", at(30));
    assert!(at(20) >= Duration::from_millis(2000) + REST, "{:?}", at(20));
}

#[test]
fn a_zoom_asks_for_the_pages_once_it_has_rested_and_for_the_last_size_only() {
    for (keys, zoom) in [(vec![1000], 110), (vec![1000, 1100], 125)] {
        // A window wider than the pages at any of these zooms.
        let sim = Sim::new(160, ROWS)
            .caps(Capabilities::kitty(160))
            .settings(|settings| {
                settings.paging = Paging::Always;
                settings.initial_load = InitialLoad::Wait;
            })
            .file_of("three-pages.pdf", THREE_PAGES);
        let mut sim = drawn_at(sim, 160);
        for &at in &keys {
            sim = sim.keys(at, "z");
        }
        let ran = sim.keys(3000, "q").kiri(&["three-pages.pdf"]).quiet();
        assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
        let after: Vec<_> = (ran.requested.iter())
            .filter(|(_, at)| *at >= Duration::from_millis(1000))
            .collect();
        assert!(!after.is_empty(), "{zoom}: {:?}", ran.requested);
        for (key, at) in after {
            let ImageKey::Page { width, number, .. } = key else {
                unreachable!("{key:?}");
            };
            assert_eq!(
                *width,
                drawn_width_at(SIZES[number - 1], 160, zoom),
                "{key:?}"
            );
            assert!(*at >= Duration::from_millis(1000) + REST, "{key:?} {at:?}");
        }
    }
}

/// The wheel turned down one notch over the middle of the window.
const WHEEL: &str = "\x1b[<65;10;10M";

/// When each page was asked for at the width of a window of `columns`.
fn asked_at(ran: &crate::frontend::sim::Ran, columns: u16) -> Vec<Duration> {
    let widths: Vec<u32> = SIZES
        .into_iter()
        .map(|s| drawn_width_in(s, columns))
        .collect();
    (ran.requested.iter())
        .filter(|(key, _)| matches!(key, ImageKey::Page { width, .. } if widths.contains(width)))
        .map(|(_, at)| *at)
        .collect()
}

/// Every page asked for at the width of `columns` was asked for from `rest`
/// on, and before `rest` and a poll: the hold ended at its own time.
fn asked_when_the_hold_ended(ran: &crate::frontend::sim::Ran, columns: u16, rest: Duration) {
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let times = asked_at(ran, columns);
    assert!(!times.is_empty(), "{:?}", ran.requested);
    let late = rest + Duration::from_millis(100);
    for at in &times {
        assert!(*at >= rest && *at < late, "{times:?}, rest at {rest:?}");
    }
}

/// `sim` with `keys` typed every 100 ms from `from` to `to` milliseconds.
fn typed_every_100(mut sim: Sim, keys: &str, from: u64, to: u64) -> Sim {
    for at in (from..=to).step_by(100) {
        sim = sim.keys(at, keys);
    }
    sim
}

#[test]
fn keys_that_move_the_view_after_a_resize_do_not_put_the_pages_off() {
    // The window narrows at 1000 ms and the reader scrolls a line every
    // 100 ms for well over `REST`: the pages are asked for at 1000 ms and
    // `REST`, the hold's own end.
    let sim = drawn_at(showing(Duration::ZERO), 30).resize(1000, 30, ROWS);
    let ran = typed_every_100(sim, "j", 1050, 2550)
        .keys(3000, "q")
        .kiri(&["three-pages.pdf"])
        .quiet();
    asked_when_the_hold_ended(&ran, 30, Duration::from_millis(1000) + REST);
}

#[test]
fn the_wheel_after_a_resize_does_not_put_the_pages_off() {
    let sim = drawn_at(showing(Duration::ZERO), 30).resize(1000, 30, ROWS);
    let ran = typed_every_100(sim, WHEEL, 1050, 2550)
        .keys(3000, "q")
        .kiri(&["three-pages.pdf"])
        .quiet();
    asked_when_the_hold_ended(&ran, 30, Duration::from_millis(1000) + REST);
}

#[test]
fn a_page_never_drawn_that_is_scrolled_to_in_the_hold_is_asked_for_at_its_end() {
    // Page 3 has no picture at any width. The reader jumps to the end of the
    // document during the hold and then scrolls on.
    let sim = drawn_in(
        opened(),
        40,
        [Duration::ZERO, Duration::ZERO, Duration::from_secs(60)],
    );
    let sim = drawn_in(sim, 30, [Duration::ZERO; 3]).resize(1000, 30, ROWS);
    let ran = typed_every_100(sim.keys(1100, "G"), "k", 1200, 2500)
        .keys(3000, "q")
        .kiri(&["three-pages.pdf"])
        .quiet();
    // Page 3 is among the pages asked for at the new width.
    let width = drawn_width_in(SIZES[2], 30);
    let third = (ran.requested.iter()).filter(
        |(key, _)| matches!(key, ImageKey::Page { number: 3, width: w, .. } if *w == width),
    );
    assert!(third.count() > 0, "{:?}", ran.requested);
    asked_when_the_hold_ended(&ran, 30, Duration::from_millis(1000) + REST);
}

#[test]
fn a_second_resize_in_the_hold_moves_its_end_whatever_the_reader_does() {
    // Resizes at 1000 and 1250 ms, keys between and after: nothing is asked
    // for at the first width, and the pages are asked for at the second at
    // 1250 ms and `REST`.
    let sim = drawn_at(drawn_at(showing(Duration::ZERO), 30), 20);
    let sim = sim.resize(1000, 30, ROWS).resize(1250, 20, ROWS);
    let ran = typed_every_100(sim, "j", 1050, 2550)
        .keys(3000, "q")
        .kiri(&["three-pages.pdf"])
        .quiet();
    assert_eq!(
        asked_at(&ran, 30),
        Vec::<Duration>::new(),
        "{:?}",
        ran.requested
    );
    asked_when_the_hold_ended(&ran, 20, Duration::from_millis(1250) + REST);
}

#[test]
fn a_resize_while_the_wheel_scrolls_the_hold_moves_its_end_too() {
    let sim = drawn_at(drawn_at(showing(Duration::ZERO), 30), 20);
    let sim = sim.resize(1000, 30, ROWS).resize(1200, 20, ROWS);
    let ran = typed_every_100(sim, WHEEL, 1050, 2550)
        .keys(3000, "q")
        .kiri(&["three-pages.pdf"])
        .quiet();
    assert_eq!(
        asked_at(&ran, 30),
        Vec::<Duration>::new(),
        "{:?}",
        ran.requested
    );
    asked_when_the_hold_ended(&ran, 20, Duration::from_millis(1200) + REST);
}

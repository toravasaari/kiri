//! The place that the contents bar keeps as the focus comes to it, with
//! `toc_preview` on, when a narrower window hides the bar.
//!
//! The rule: a PDF alone puts the kept place back with the next key, whether
//! the view has moved or not, and the key then acts there. Every other view
//! drops the kept place when nothing has moved the view since the focus came,
//! and the key acts where the reader is. `v`, a jump, Backspace, a preview and
//! a scroll are moves; in a stream `v` does nothing and a place on a page is
//! laid out first, which takes the key.
//!
//! A property tries the events after `t` in any order, for a PDF alone and for
//! a stream with a PDF among its files.

use proptest::prelude::*;

use super::opening::BACKSPACE;
use super::pdf_contents::listing_on;
use super::pdf_place::{PORTRAIT, arriving, rested, top};
use super::pdf_stream::{above_status, drive_stream_tuned, narrowing, pdf, words};
use super::*;
use crate::present::seen::Seen;
use crate::testing::props_config;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    Nothing,
    Larger,
    Smaller,
    /// `v`.
    Fill,
    /// The bar's selection goes to the next entry, or `j` scrolls when the
    /// focus has left the bar.
    Preview,
    /// `:2`, which takes the focus out of the bar.
    Jump,
    Back,
    Scroll,
}

const EVENTS: [Event; 8] = [
    Event::Nothing,
    Event::Larger,
    Event::Smaller,
    Event::Fill,
    Event::Preview,
    Event::Jump,
    Event::Back,
    Event::Scroll,
];

impl Event {
    fn keys(self) -> &'static [u8] {
        match self {
            Self::Nothing => b"",
            Self::Larger => b"z",
            Self::Smaller => b"Z",
            Self::Fill => b"v",
            Self::Preview => b"j",
            // Not to the last page, which `v` can make the last stop.
            Self::Jump => b":2\r",
            Self::Back => BACKSPACE,
            Self::Scroll => b"d",
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum View {
    Pdf,
    Stream,
}

impl View {
    /// The keys to five rows into page 1 of the PDF, with two jumps in the
    /// history for Backspace.
    fn start(self) -> Vec<&'static [u8]> {
        let mut keys: Vec<&[u8]> = match self {
            Self::Pdf => vec![],
            Self::Stream => vec![b":n"],
        };
        keys.extend([b":2\r".as_slice(), b":1\r", b"jjjjj"]);
        keys
    }

    /// The last frame of a run of `keys` from the start, the window wide, and
    /// then of `then` in a window too narrow for the contents bar.
    fn run(self, keys: &[&'static [u8]], then: &[&'static [u8]]) -> Seen {
        let mut wide = self.start();
        wide.extend_from_slice(keys);
        let mut all = wide.clone();
        all.extend_from_slice(then);
        let sizes = narrowing(rested(&wide).len() + 1, rested(&all).len());
        let pictures = |terminal: &mut Fake, asked: &crate::load::testing::Expecting| {
            arriving(terminal, asked);
            terminal.sizes = sizes.into();
        };
        let seen = match self {
            Self::Pdf => {
                let entries = [("One", Some(0)), ("Two", Some(1)), ("Three", Some(2))];
                listing_on(&entries, true, &all, None, pictures)
            }
            Self::Stream => {
                let files = [words("a", 3), pdf("p", &[PORTRAIT; 6]), words("c", 40)];
                let preview = |pager: &mut PagerSettings| pager.toc_preview = true;
                drive_stream_tuned(&files, 120, &rested(&all), pictures, preview)
            }
        };
        seen.last().expect("a frame").clone()
    }
}

/// Runs `t`, `events`, the narrowing and `j`, and gives how the last screen
/// differs from the rule's, if it does.
fn differs(view: View, events: &[Event]) -> Option<String> {
    let mut keys: Vec<&[u8]> = vec![b"t"];
    keys.extend(events.iter().map(|event| event.keys()));
    let before = view.run(&keys, &[b""]);
    let after = view.run(&keys, &[b"", b"j"]);
    let kept = !events.contains(&Event::Jump);
    let moved = events.iter().any(|event| match event {
        Event::Preview | Event::Back | Event::Scroll => true,
        Event::Fill => matches!(view, View::Pdf),
        _ => false,
    });
    // The key acted on the view that was there.
    let passed_on = || {
        let (before, after) = (above_status(&before), above_status(&after));
        before[1..] == after[..after.len() - 1]
    };
    let holds = match view {
        // Back on row 5, and a line down.
        View::Pdf if kept => top(&after).as_deref() == Some("p1 r6"),
        View::Stream if kept && moved => {
            // Where a reader who never went to the bar is, at the same zoom.
            let zooms = (events.iter())
                .filter(|event| matches!(event, Event::Larger | Event::Smaller))
                .map(|event| event.keys());
            let stayed = view.run(&zooms.collect::<Vec<_>>(), &[b""]);
            above_status(&after) == above_status(&stayed)
        }
        _ => passed_on(),
    };
    (!holds).then(|| format!("before\n{}\nafter\n{}", before.text(), after.text()))
}

fn holds(view: View, events: &[Event]) {
    if let Some(found) = differs(view, events) {
        panic!("{view:?} {events:?}: {found}");
    }
}

#[test]
fn a_pdf_alone_puts_the_kept_row_back_when_only_the_window_changed() {
    holds(View::Pdf, &[]);
}

#[test]
fn a_pdf_alone_puts_the_kept_row_back_after_a_zoom() {
    holds(View::Pdf, &[Event::Larger]);
}

#[test]
fn a_pdf_alone_puts_the_kept_row_back_after_v() {
    holds(View::Pdf, &[Event::Fill]);
}

#[test]
fn a_stream_passes_the_key_on_when_nothing_moved() {
    holds(View::Stream, &[Event::Larger]);
}

#[test]
fn a_stream_puts_the_kept_place_back_after_a_scroll() {
    holds(View::Stream, &[Event::Scroll]);
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    #[ignore = "slow"]
    fn the_kept_place_follows_the_rule_in_any_order_of_events(
        view in prop_oneof![Just(View::Pdf), Just(View::Stream)],
        events in prop::collection::vec(prop::sample::select(EVENTS.to_vec()), 0..=3),
    ) {
        let found = differs(view, &events);
        prop_assert!(found.is_none(), "{:?}", found);
    }
}

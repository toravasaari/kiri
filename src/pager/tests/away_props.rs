//! The rule of asking kitty behind tmux, tried with many orders of events:
//! [`check`].

use proptest::prelude::*;

use super::away::{Asked, Event, Setup, run_with};
use super::screen::Shown;
use crate::present::encoder::AGAIN;
use crate::testing::props_config;

/// How many reads the events come in.
const EVENTS: usize = 60;

/// How many reads are enough after the events for an answer that was lost
/// before them, which is waited for 5 s, and for the rest after that.
const SETTLES: usize = 65;

/// How many are enough for the questions that nobody answers, each of which
/// waits for 5 s, also about the last image of a GIF that plays until then.
const GIVES_UP: usize = 300;

/// Kiri runs as `setup` says through `events`, and the reader is then back at
/// its pane, which shows with `swallowed` still on or not, and types a key.
///
/// The rule: kitty is asked only while its answer reaches kiri, and never
/// about an image that kiri deleted. And at the end kitty holds every image
/// in view, or it was asked about it [`AGAIN`] times since the key; the same
/// holds of the size of the cells.
///
/// One order is left out ([`unseen`]), which tmux tells nothing of.
fn check(setup: Setup, mut events: Vec<(usize, Event)>, swallowed: bool) {
    // kiri reads an answer before it is taken to be lost, which is after 5 s.
    for (at, _) in events.clone() {
        if events.contains(&(at, Event::Delays(true))) {
            events.push((at + 20, Event::Delays(false)));
        }
    }
    events.sort_by_key(|(at, _)| *at);
    if !setup.focus_events {
        unseen(&mut events);
    }
    events.retain(|(at, _)| *at < EVENTS);
    events.extend(
        [
            Event::Swallows(swallowed),
            Event::Hangs(false),
            Event::Delays(false),
            Event::Popup(false),
            Event::Copy(false),
            Event::Elsewhere(false),
            Event::Back,
        ]
        .map(|event| (EVENTS, event)),
    );
    events.push((EVENTS + 1, Event::Key(b"x")));
    let reads = EVENTS + if swallowed { GIVES_UP } else { SETTLES };
    let (tmux, terminal) = run_with(setup, reads, &events);
    let case = || format!("{setup:?}, {swallowed}, {events:?}, {:?}", tmux.asked);
    assert!(tmux.asked.iter().all(|asked| asked.reaches), "{}", case());
    assert!(tmux.asked.iter().all(|asked| !asked.deleted), "{}", case());
    assert!(
        tmux.asked_cells.iter().all(|reaches| *reaches),
        "{}",
        case()
    );
    assert_eq!(tmux.beside, 0, "{}", case());

    let typed = (terminal.marks[EVENTS + 1].1 - terminal.marks[0].1).as_millis();
    let gave_up = |asks: usize| swallowed && asks >= usize::from(AGAIN);
    let shown = Shown::of(&terminal, (10, 20));
    let ids = shown.ids(shown.updates() - 1);
    assert!(!ids.is_empty(), "a picture is in view: {}", case());
    for id in ids {
        let asks = |asked: &&Asked| asked.image == id && asked.at >= typed;
        assert!(
            tmux.holds.contains(&id) || gave_up(tmux.asked.iter().filter(asks).count()),
            "{id}: {}",
            case()
        );
    }
    let asks = (tmux.asked_cells_at.iter()).filter(|at| **at >= typed);
    assert!(
        tmux.used == Some(tmux.font) || !setup.knows_cells && gave_up(asks.count()),
        "{:?} for {:?}: {}",
        tmux.used,
        tmux.font,
        case()
    );
}

/// Takes out of `events` what makes kiri's pane the active one under a popup.
/// Without `focus-events` tmux reports only the focus that a popup takes from
/// the active pane, and calls the pane under it the active one: kiri cannot
/// know of a popup that opened over another pane.
fn unseen(events: &mut Vec<(usize, Event)>) {
    let mut popup = false;
    events.retain(|(_, event)| {
        if let Event::Popup(on) = event {
            popup = *on;
        }
        !(popup && matches!(event, Event::Back | Event::Elsewhere(false)))
    });
}

fn an_event() -> impl Strategy<Value = Event> {
    let on = any::<bool>();
    prop_oneof![
        3 => prop::sample::select(vec![b"x".as_slice(), b"j", b"k", b"W", b"\x0c", b"\tp"]).prop_map(Event::Key),
        1 => Just(Event::KeyFirst(b"W")),
        1 => Just(Event::Wheel),
        2 => Just(Event::Beside),
        2 => Just(Event::Back),
        1 => (20..60_u16).prop_map(Event::Columns),
        1 => prop::sample::select(vec![(10, 20), (12, 24), (8, 18)]).prop_map(Event::Font),
        2 => on.prop_map(Event::Elsewhere),
        2 => on.prop_map(Event::Copy),
        2 => on.prop_map(Event::Popup),
        2 => on.prop_map(Event::Swallows),
        1 => on.prop_map(Event::Hangs),
        1 => Just(Event::Delays(true)),
        1 => Just(Event::Strays),
        3 => Just(Event::Save),
    ]
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    fn kitty_is_asked_only_when_its_answer_arrives_and_until_it_does(
        focus_events in any::<bool>(),
        gif in any::<bool>(),
        knows_cells in any::<bool>(),
        events in prop::collection::vec((0..EVENTS, an_event()), 0..14),
        swallowed in prop::bool::weighted(0.2),
    ) {
        let setup = Setup { focus_events, gif, pane: true, knows_cells };
        check(setup, events, swallowed);
    }
}

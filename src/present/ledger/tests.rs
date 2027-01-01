use std::collections::VecDeque;
use std::time::Duration;

use proptest::prelude::*;

use super::*;
use crate::present::keys::LOST;
use crate::testing::props_config;
use crate::typeset::images::size::{Shows, Size};

fn placement(name: &str) -> Placement {
    Placement::block(
        ImageKey::from(name),
        Size {
            width: 10,
            height: 20,
            columns: 1,
            rows: 1,
        },
        Shows::Image,
    )
}

fn cells() -> Cells {
    Cells {
        columns: 1,
        rows: 1,
    }
}

fn id(n: u8) -> Identity {
    Identity::of(&[n], 1, 1, cells(), None)
}

fn held(n: u8) -> Held {
    Held {
        id: id(n),
        cell: (10, 20),
        checked: true,
        sent: true,
        states: 0,
    }
}

fn keep(ledger: &mut Ledger, placed: &[&Placement], cell: (u16, u16)) {
    let placed: HashSet<&Placement> = placed.iter().copied().collect();
    ledger.keep(&Moves::new(&placed), &HashSet::new(), cell);
}

#[test]
fn an_id_two_placements_share_goes_only_when_neither_keeps_it() {
    let (a, b) = (placement("a"), placement("b"));
    let mut ledger = Ledger::default();
    ledger.put_still(a.clone(), held(1));
    ledger.put_still(b.clone(), held(1));
    keep(&mut ledger, &[&b], (10, 20));
    assert!(ledger.take_unused().is_empty());
    keep(&mut ledger, &[], (10, 20));
    assert_eq!(ledger.take_unused(), vec![id(1)]);
}

#[test]
fn ids_put_back_are_unused_again_unless_held_or_already_there() {
    let a = placement("a");
    let mut ledger = Ledger::default();
    ledger.put_still(a, held(1));
    ledger.unuse(&[id(1), id(2), id(2), id(3)]);
    assert_eq!(ledger.take_unused(), vec![id(2), id(3)]);
}

#[test]
fn a_new_cell_size_lets_every_image_go() {
    let a = placement("a");
    let mut ledger = Ledger::default();
    ledger.put_still(a.clone(), held(1));
    keep(&mut ledger, &[&a], (12, 24));
    assert_eq!(ledger.take_unused(), vec![id(1)]);
}

#[test]
fn lost_some_resets_the_tries_of_those_images_alone() {
    let mut ledger = Ledger::default();
    for _ in 0..AGAIN {
        assert!(ledger.try_again(id(1)));
        assert!(ledger.try_again(id(2)));
    }
    assert!(!ledger.try_again(id(1)));
    assert!(!ledger.try_again(id(2)));
    ledger.lost_some(&[id(1)]);
    assert!(ledger.try_again(id(1)));
    assert!(!ledger.try_again(id(2)));
    ledger.lost();
    assert!(ledger.try_again(id(1)));
    assert!(ledger.try_again(id(2)));
}

#[test]
fn pixels_held_and_sent_under_another_slot_are_not_sent_again() {
    let mut ledger = Ledger::default();
    ledger.put_still(placement("a"), held(5));
    assert!(ledger.holds_sent(id(5)));
    ledger.lost_some(&[id(5)]);
    assert!(!ledger.holds_sent(id(5)));
    assert!(ledger.holds(id(5)));
}

#[test]
fn sending_an_image_marks_the_stills_and_frames_that_share_its_id_sent() {
    let mut ledger = Ledger::default();
    let lost = |n| Held {
        sent: false,
        ..held(n)
    };
    ledger.put_still(placement("a"), lost(1));
    let frame = (placement("b"), ImageKey::from("b"), 1);
    ledger.put_frame(frame.clone(), lost(1));
    let driven = (placement("c"), ImageKey::from("c"), DRIVEN);
    ledger.put_frame(driven.clone(), lost(1));
    ledger.put_still(placement("d"), lost(2));
    ledger.mark_sent(id(1));
    assert!(ledger.still(&placement("a")).unwrap().sent);
    assert!(ledger.frame(&frame).unwrap().sent);
    assert!(!ledger.frame(&driven).unwrap().sent);
    assert!(!ledger.still(&placement("d")).unwrap().sent);
}

#[test]
fn ids_sent_through_tmux_wait_for_one_check_each() {
    let mut ledger = Ledger::default();
    ledger.sending(id(1), cells(), true);
    ledger.sending(id(1), cells(), true);
    ledger.sending(id(2), cells(), false);
    assert_eq!(ledger.take_sent(), vec![(id(1), cells())]);
    assert!(ledger.take_sent().is_empty());
}

#[test]
fn an_id_several_placements_share_counts_its_bytes_once() {
    let mut ledger = Ledger::default();
    ledger.put_still(placement("a"), held(1));
    ledger.weigh(id(1), 400);
    ledger.put_still(placement("b"), held(1));
    ledger.weigh(id(1), 400);
    ledger.put_still(placement("c"), held(2));
    ledger.weigh(id(2), 100);
    assert_eq!(ledger.bytes(), 500);
    keep(&mut ledger, &[&placement("c")], (10, 20));
    // Let go but not yet deleted: the terminal still holds it.
    assert_eq!(ledger.bytes(), 500);
    for id in ledger.take_unused() {
        ledger.forget(id);
    }
    assert_eq!(ledger.bytes(), 100);
}

#[test]
fn an_entry_marked_unsent_still_counts() {
    let mut ledger = Ledger::default();
    ledger.put_still(placement("a"), held(1));
    ledger.weigh(id(1), 400);
    ledger.lost();
    assert!(!ledger.holds_sent(id(1)));
    assert_eq!(ledger.bytes(), 400);
    let (a, b) = (placement("a"), placement("b"));
    ledger.put_still(
        b,
        Held {
            sent: false,
            ..held(2)
        },
    );
    ledger.weigh(id(2), 50);
    assert_eq!(ledger.bytes(), 450);
    // What nothing holds any more is not counted, nor are the bands.
    ledger.put_band(4, (10, 20), id(3));
    keep(&mut ledger, &[&a], (10, 20));
    for id in ledger.take_unused() {
        ledger.forget(id);
    }
    assert_eq!(ledger.bytes(), 400);
}

#[test]
fn an_id_let_go_counts_until_its_delete_went_out_and_again_when_it_failed() {
    let mut ledger = Ledger::default();
    ledger.put_still(placement("a"), held(1));
    ledger.weigh(id(1), 400);
    keep(&mut ledger, &[], (10, 20));
    assert_eq!(ledger.bytes(), 400);
    // Taken to be deleted: it counts until the delete is done.
    let ids = ledger.take_unused();
    assert_eq!(ids, vec![id(1)]);
    assert_eq!(ledger.bytes(), 400);
    // The delete failed and the id was put back.
    ledger.unuse(&ids);
    assert_eq!(ledger.bytes(), 400);
    ledger.take_unused();
    ledger.forget(id(1));
    assert_eq!(ledger.bytes(), 0);
}

#[test]
fn an_id_replaced_through_tmux_counts_until_it_is_deleted() {
    let mut ledger = Ledger::default();
    let a = placement("a");
    ledger.put_still(a.clone(), held(1));
    ledger.weigh(id(1), 400);
    ledger.put_still(a, held(2));
    ledger.weigh(id(2), 100);
    ledger.replace(id(1));
    assert_eq!(ledger.bytes(), 500);
    // An answer to an earlier question says nothing of its cells.
    assert_eq!(ledger.cells_taken(), vec![]);
    assert!(ledger.ask_about_cells());
    assert!(!ledger.ask_about_cells(), "once");
    assert_eq!(ledger.cells_taken(), vec![id(1)]);
    assert_eq!(ledger.bytes(), 500);
    ledger.forget(id(1));
    assert_eq!(ledger.bytes(), 100);
}

#[test]
fn an_id_something_holds_or_waits_to_delete_is_not_forgotten() {
    let mut ledger = Ledger::default();
    ledger.put_still(placement("a"), held(1));
    ledger.weigh(id(1), 400);
    ledger.forget(id(1));
    assert_eq!(ledger.bytes(), 400);
    keep(&mut ledger, &[], (10, 20));
    ledger.forget(id(1));
    assert_eq!(ledger.bytes(), 400);
}

#[test]
fn draining_the_ledger_forgets_every_size() {
    let mut ledger = Ledger::default();
    ledger.put_still(placement("a"), held(1));
    ledger.weigh(id(1), 400);
    ledger.put_band(4, (10, 20), id(2));
    ledger.drain();
    assert_eq!(ledger.bytes(), 0);
    assert_eq!(ledger.used(id(1)), None);
}

#[test]
fn the_age_of_an_id_is_the_use_counter_when_it_was_last_asked_for() {
    let mut ledger = Ledger::default();
    ledger.put_still(placement("a"), held(1));
    ledger.weigh(id(1), 4);
    ledger.put_still(placement("b"), held(2));
    ledger.weigh(id(2), 4);
    let first = ledger.used(id(1)).expect("an age");
    assert_eq!(ledger.used(id(2)), Some(first));
    ledger.tick();
    ledger.touch(id(2));
    assert!(ledger.used(id(2)) > ledger.used(id(1)));
    assert_eq!(ledger.used(id(1)), Some(first));
    assert_eq!(ledger.used(id(3)), None);
}

#[test]
fn delete_all_gives_every_id_held_once_bands_included() {
    let mut ledger = Ledger::default();
    ledger.put_still(placement("a"), held(1));
    ledger.put_still(placement("b"), held(1));
    let at = (placement("c"), ImageKey::from("c"), 1);
    ledger.put_frame(at, held(2));
    ledger.put_band(4, (10, 20), id(3));
    let mut ids = ledger.drain();
    ids.sort_by_key(|id| id.value());
    let mut want = vec![id(1), id(2), id(3)];
    want.sort_by_key(|id| id.value());
    assert_eq!(ids, want);
}

/// Five images of 100 bytes each, asked for in turn, and a frame since
/// the last: the fifth is the one the last frame asked for.
fn five() -> Ledger {
    let mut ledger = Ledger::default();
    for n in 1..=5 {
        ledger.put_still(placement(&n.to_string()), held(n));
        ledger.weigh(id(n), 100);
        ledger.tick();
    }
    ledger.touch(id(5));
    ledger
}

fn kept(view: &[u8], near: &[u8]) -> Kept {
    Kept {
        view: view.iter().map(|&n| id(n)).collect(),
        near: near.iter().map(|&n| id(n)).collect(),
    }
}

#[test]
fn past_the_budget_what_is_not_near_goes_before_older_near_images_the_oldest_first() {
    let ledger = five();
    // Image 4 is in view and 5 was asked for by the last frame; 1 is
    // near and the oldest of all.
    let marks = kept(&[4], &[1]);
    assert_eq!(ledger.over(450, 0, &marks), vec![id(2)]);
    assert_eq!(ledger.over(250, 0, &marks), vec![id(2), id(3), id(1)]);
    // Never one in view or one the last frame asked for.
    assert_eq!(ledger.over(0, 0, &marks), vec![id(2), id(3), id(1)]);
    // What is about to be added counts.
    assert_eq!(ledger.over(500, 100, &marks), vec![id(2)]);
    assert!(ledger.over(500, 0, &marks).is_empty());
}

#[test]
fn what_waits_to_be_deleted_is_not_counted_and_not_named_again() {
    let mut ledger = five();
    let marks = kept(&[], &[]);
    ledger.let_go(&[id(1), id(2)]);
    assert_eq!(ledger.over(250, 0, &marks), vec![id(3)]);
}

#[test]
fn letting_go_of_a_shared_id_drops_every_placement_that_holds_it() {
    let mut ledger = Ledger::default();
    ledger.put_still(placement("a"), held(1));
    ledger.put_still(placement("b"), held(1));
    ledger.weigh(id(1), 400);
    ledger.tick();
    ledger.tick();
    let ids = ledger.over(0, 0, &Kept::default());
    assert_eq!(ids, vec![id(1)]);
    ledger.let_go(&ids);
    assert!(ledger.still(&placement("a")).is_none());
    assert!(ledger.still(&placement("b")).is_none());
    assert_eq!(ledger.take_unused(), vec![id(1)]);
}

/// The images `images` go through tmux, and kitty is asked about them.
fn sent(ledger: &mut Ledger, images: &[u8]) {
    for &image in images {
        ledger.sending(id(image), cells(), true);
        ledger.asked(id(image), Instant::now());
    }
}

#[test]
fn the_pane_coming_back_twice_loses_what_waited_once() {
    // The pane goes and comes back: what waits is lost, once.
    let mut ledger = Ledger::default();
    ledger.put_still(placement("a"), held(1));
    ledger.put_still(placement("b"), held(2));
    sent(&mut ledger, &[1, 2]);
    ledger.answered(id(2));
    assert!(ledger.lose_away());
    assert!(!ledger.holds_sent(id(1)));
    assert!(ledger.holds_sent(id(2)));
    // Nothing waits any more: the next time the pane goes, nothing is lost.
    assert!(!ledger.lose_away());
}

#[test]
fn the_pane_coming_back_loses_what_was_unconfirmed_when_it_went_and_what_was_checked_since() {
    let mut ledger = Ledger::default();
    for n in 1..=4 {
        ledger.put_still(placement(&n.to_string()), held(n));
    }
    assert!(!ledger.lose_away());
    sent(&mut ledger, &[1, 2]);
    ledger.answered(id(2));
    sent(&mut ledger, &[3]);
    assert!(ledger.lose_away());
    let sent: Vec<bool> = (1..=4).map(|n| ledger.holds_sent(id(n))).collect();
    assert_eq!(sent, [false, true, false, true]);
}

#[test]
fn a_late_answer_does_not_confirm_an_image_sent_again_since_it_was_asked_about() {
    let mut ledger = Ledger::default();
    ledger.put_still(placement("a"), held(1));
    sent(&mut ledger, &[1]);
    ledger.sending(id(1), cells(), true);
    ledger.answered(id(1));
    assert!(ledger.lose_away(), "tmux may have cut the second send");
}

#[test]
fn a_late_answer_does_not_confirm_an_image_sent_and_asked_about_again() {
    let mut ledger = Ledger::default();
    ledger.put_still(placement("a"), held(1));
    sent(&mut ledger, &[1]);
    sent(&mut ledger, &[1]);
    // The answer to the first question: the second may never have arrived.
    ledger.answered(id(1));
    assert_eq!(ledger.unconfirmed(), [id(1)]);
    // And now the one to the second.
    ledger.answered(id(1));
    assert!(!ledger.lose_away());
}

#[test]
fn an_answer_that_was_lost_does_not_hold_back_the_next_ones() {
    let mut ledger = Ledger::default();
    ledger.put_still(placement("a"), held(1));
    // tmux swallowed the first question after the send.
    sent(&mut ledger, &[1]);
    ledger.asked(id(1), Instant::now());
    ledger.answered(id(1));
    assert_eq!(ledger.unconfirmed(), []);
}

/// What happens to an image sent through tmux and the questions about it, for
/// the property below.
#[derive(Debug, Clone, Copy)]
enum Doubted {
    Send,
    /// The reader moves and rests: what is in view is asked about anew.
    Moves,
    /// The reader rests on: what waits is asked about.
    Rests,
    /// The reader is at the pane, and asking starts over.
    Key,
    /// The answer to the oldest question on its way comes, or tmux drops it.
    Answer,
    Drop,
    Later(Duration),
}

fn doubted() -> impl Strategy<Value = Doubted> {
    prop_oneof![
        1 => Just(Doubted::Send),
        3 => Just(Doubted::Moves),
        2 => Just(Doubted::Rests),
        1 => Just(Doubted::Key),
        4 => Just(Doubted::Answer),
        1 => Just(Doubted::Drop),
        2 => (0u64..3000).prop_map(|millis| Doubted::Later(Duration::from_millis(millis))),
    ]
}

#[test]
fn a_question_that_has_lapsed_is_no_longer_waited_out() {
    let mut ledger = Ledger::default();
    ledger.put_still(placement("a"), held(1));
    let first = Instant::now();
    ledger.sending(id(1), cells(), true);
    ledger.asked(id(1), first);
    // Sent again while the answer was still to come, and asked about once
    // it no longer can.
    ledger.sending(id(1), cells(), true);
    ledger.asked(id(1), first + LOST + Duration::from_millis(1));
    ledger.answered(id(1));
    assert!(ledger.unconfirmed().is_empty());
}

proptest! {
    #![proptest_config(props_config())]

    /// The rule: the first answer to a question asked after the last send
    /// confirms the image, and an answer to one asked before it never does.
    /// As answers do not tell their question, one that is lost may cost one
    /// more question after a send.
    #[test]
    fn props_an_answer_confirms_what_was_sent_before_its_question(
        events in proptest::collection::vec(doubted(), 1..60),
    ) {
        let mut ledger = Ledger::default();
        ledger.put_still(placement("a"), held(1));
        let mut now = Instant::now();
        // The questions on their way, each with the send it came after.
        let mut coming: VecDeque<(usize, Instant)> = VecDeque::new();
        let (mut sends, mut missed, mut lost) = (0, 0, 0);
        for event in events {
            match event {
                Doubted::Send => {
                    ledger.sending(id(1), cells(), true);
                    (sends, missed) = (sends + 1, 0);
                }
                Doubted::Moves | Doubted::Rests | Doubted::Key => {
                    match event {
                        Doubted::Moves => ledger.ask_about_view(&[(id(1), cells())]),
                        Doubted::Key => ledger.ask_anew(),
                        _ => {}
                    }
                    for (image, _) in ledger.to_ask(now) {
                        ledger.asked(image, now);
                        coming.push_back((sends, now));
                    }
                }
                Doubted::Answer => {
                    let Some((after, _)) = coming.pop_front() else { continue };
                    let doubted = !ledger.unconfirmed().is_empty();
                    ledger.answered(id(1));
                    let confirmed = doubted && ledger.unconfirmed().is_empty();
                    if after < sends {
                        prop_assert!(!confirmed, "by an answer to an earlier send");
                    } else if doubted && !confirmed {
                        missed += 1;
                        prop_assert!(missed <= lost, "{missed} answers missed, {lost} lost");
                    }
                }
                Doubted::Drop => lost += usize::from(coming.pop_front().is_some()),
                Doubted::Later(time) => {
                    now += time;
                    // One that takes longer than `LOST` never comes.
                    let before = coming.len();
                    coming.retain(|&(_, asked)| now - asked <= LOST);
                    lost += before - coming.len();
                }
            }
        }
    }
}

#[test]
fn two_checks_of_an_image_owe_two_answers_also_after_the_pane_was_away() {
    let now = Instant::now();
    let losses: [fn(&mut Ledger); 3] = [
        |_| {},
        |ledger| ledger.lost(),
        // The pane can come back before the answers do.
        |ledger| assert!(ledger.lose_away()),
    ];
    for (at, lose) in losses.into_iter().enumerate() {
        let mut ledger = Ledger::default();
        ledger.put_still(placement("a"), held(1));
        assert!(!ledger.owes_answers(now));
        ledger.sending(id(1), cells(), true);
        ledger.asked(id(1), now);
        ledger.asked(id(1), now);
        lose(&mut ledger);
        ledger.answered(id(1));
        assert!(ledger.owes_answers(now), "loss {at}");
        ledger.answered(id(1));
        assert!(!ledger.owes_answers(now), "loss {at}");
    }
}

#[test]
fn an_image_checked_again_is_not_taken_for_lost() {
    // It was held before the check.
    let mut ledger = Ledger::default();
    ledger.put_still(placement("a"), held(1));
    ledger.asked(id(1), Instant::now());
    assert!(!ledger.lose_away());
    assert!(ledger.holds_sent(id(1)));
}

/// What happens between kiri and the terminal, for the property below.
#[derive(Debug, Clone, Copy)]
enum Event {
    /// The image is checked, after it was sent or with the reader at rest.
    Check {
        image: u8,
        sent: bool,
    },
    /// The answer to the oldest check on its way comes, or tmux drops it.
    Answer,
    Drop,
    Lost,
    PaneBack,
    Later(Duration),
}

fn event() -> impl Strategy<Value = Event> {
    prop_oneof![
        4 => (1u8..4, any::<bool>()).prop_map(|(image, sent)| Event::Check { image, sent }),
        3 => Just(Event::Answer),
        1 => Just(Event::Drop),
        1 => Just(Event::Lost),
        1 => Just(Event::PaneBack),
        2 => (0u64..4000).prop_map(|ms| Event::Later(Duration::from_millis(ms))),
    ]
}

proptest! {
    #![proptest_config(props_config())]

    /// While an answer may still arrive, it is owed, whatever was lost; and
    /// when none was dropped, nothing else is.
    #[test]
    fn props_an_answer_that_may_still_arrive_is_owed(
        events in proptest::collection::vec(event(), 1..40)
    ) {
        let mut ledger = Ledger::default();
        for n in 1..4 {
            ledger.put_still(placement(&n.to_string()), held(n));
        }
        let mut now = Instant::now();
        // The checks whose answers are on their way, in the order asked.
        let mut coming: VecDeque<(u8, Instant)> = VecDeque::new();
        let mut dropped = false;
        for event in events {
            match event {
                Event::Check { image, sent } => {
                    if sent {
                        ledger.sending(id(image), cells(), true);
                    }
                    ledger.asked(id(image), now);
                    coming.push_back((image, now));
                }
                Event::Answer => {
                    if let Some((image, _)) = coming.pop_front() {
                        ledger.answered(id(image));
                    }
                }
                Event::Drop => dropped |= coming.pop_front().is_some(),
                Event::Lost => ledger.lost(),
                Event::PaneBack => {
                    ledger.lose_away();
                }
                Event::Later(time) => {
                    now += time;
                    // One that takes longer than `LOST` never comes.
                    let before = coming.len();
                    coming.retain(|&(_, asked)| now - asked <= LOST);
                    dropped |= coming.len() < before;
                }
            }
            if !coming.is_empty() {
                prop_assert!(ledger.owes_answers(now), "{event:?}: {coming:?}");
            } else if !dropped {
                prop_assert!(!ledger.owes_answers(now), "{event:?}");
            }
        }
        // One that was dropped is not waited for in every later quit.
        prop_assert!(!ledger.owes_answers(now + LOST + Duration::from_millis(1)));
    }
}

#[test]
fn the_pane_coming_back_after_nothing_was_sent_changes_nothing() {
    let mut ledger = Ledger::default();
    ledger.put_still(placement("a"), held(1));
    ledger.replace(id(9));
    for _ in 0..AGAIN {
        ledger.try_again(id(1));
    }
    assert!(!ledger.lose_away());
    // One checked and confirmed before the pane went.
    sent(&mut ledger, &[2]);
    ledger.answered(id(2));
    assert!(!ledger.lose_away());
    // Sent, its tries spent, and the image it replaced still waiting.
    assert!(ledger.holds_sent(id(1)));
    assert!(!ledger.may_try_again(id(1)));
    assert!(ledger.take_unused().is_empty());
}

#[test]
fn an_id_let_go_of_is_taken_back_only_as_sent_and_with_its_states() {
    let (a, b) = (placement("a"), placement("b"));
    let mut ledger = Ledger::default();
    ledger.put_still(a, held(1));
    keep(&mut ledger, &[], (10, 20));
    // Other states are other pixels: not the image the terminal holds.
    assert!(!ledger.take_back(id(1), 7));
    assert!(ledger.take_back(id(1), 0));
    ledger.put_still(b, held(1));
    assert!(ledger.take_unused().is_empty());
}

#[test]
fn an_id_let_go_of_and_lost_since_is_not_taken_back() {
    let lose: [fn(&mut Ledger); 3] = [
        Ledger::lost,
        |ledger| ledger.unsent(id(1)),
        |ledger| {
            sent(ledger, &[1]);
            ledger.lose_away();
        },
    ];
    for lose in lose {
        let mut ledger = Ledger::default();
        ledger.put_still(placement("a"), held(1));
        keep(&mut ledger, &[], (10, 20));
        lose(&mut ledger);
        assert!(!ledger.take_back(id(1), 0));
    }
    // Nor one that was never sent.
    let mut ledger = Ledger::default();
    let unsent = Held {
        sent: false,
        ..held(1)
    };
    ledger.put_still(placement("a"), unsent);
    keep(&mut ledger, &[], (10, 20));
    assert!(!ledger.take_back(id(1), 0));
}

#[test]
fn an_id_a_still_holds_again_is_not_deleted() {
    let mut ledger = Ledger::default();
    ledger.put_still(placement("a"), held(1));
    keep(&mut ledger, &[], (10, 20));
    // Sent again by the frame, under another placement.
    ledger.put_still(placement("b"), held(1));
    assert!(ledger.take_unused().is_empty());
}

/// Part `slice` of page `page`, whose pixels are named by `part`.
fn part_of_page(page: u64, slice: u32, part: u64) -> Placement {
    let key = crate::typeset::images::ReadingKey::Page {
        document: 0,
        page,
        slice,
        part,
        overlay: 0,
    };
    Placement::block(
        key,
        Size {
            width: 10,
            height: 20,
            columns: 1,
            rows: 1,
        },
        Shows::Image,
    )
}

#[test]
fn a_part_of_a_page_laid_out_again_keeps_its_still_under_its_new_placement() {
    let (old, new) = (part_of_page(1, 0, 9), part_of_page(2, 0, 9));
    let mut ledger = Ledger::default();
    ledger.put_still(old.clone(), held(1));
    keep(&mut ledger, &[&new], (10, 20));
    assert_eq!(ledger.still(&new).map(|held| held.id), Some(id(1)));
    assert!(ledger.still(&old).is_none());
    assert!(ledger.take_unused().is_empty());
}

#[test]
fn a_part_whose_pixels_changed_on_the_page_laid_out_again_lets_its_still_go() {
    // Another hash of the part, or another part of the page.
    for new in [part_of_page(2, 0, 8), part_of_page(2, 1, 9)] {
        let mut ledger = Ledger::default();
        ledger.put_still(part_of_page(1, 0, 9), held(1));
        keep(&mut ledger, &[&new], (10, 20));
        assert!(ledger.still(&new).is_none());
        assert_eq!(ledger.take_unused(), vec![id(1)]);
    }
}

#[test]
fn of_two_pages_with_the_same_part_one_still_moves_and_the_other_goes() {
    let new = part_of_page(3, 0, 9);
    let mut ledger = Ledger::default();
    ledger.put_still(part_of_page(1, 0, 9), held(1));
    ledger.put_still(part_of_page(2, 0, 9), held(2));
    keep(&mut ledger, &[&new], (10, 20));
    let kept = ledger.still(&new).expect("one moved").id;
    let gone = if kept == id(1) { id(2) } else { id(1) };
    assert_eq!(ledger.take_unused(), vec![gone]);
}

/// Slice `slice` of band 0 of page `page`, whose pixels are named by `part`.
fn band_of_page(page: u64, slice: u32, part: u64) -> Placement {
    let key = crate::typeset::images::ReadingKey::Band {
        document: 0,
        page,
        band: 0,
        slice,
        part,
        offset: 0,
        selected: false,
        overlay: 0,
    };
    Placement::block(
        key,
        Size {
            width: 10,
            height: 20,
            columns: 1,
            rows: 1,
        },
        Shows::Image,
    )
}

#[test]
fn a_band_of_a_page_laid_out_again_keeps_its_still_and_one_that_changed_lets_it_go() {
    let (old, new) = (band_of_page(1, 0, 9), band_of_page(2, 0, 9));
    let mut ledger = Ledger::default();
    ledger.put_still(old.clone(), held(1));
    keep(&mut ledger, &[&new], (10, 20));
    assert_eq!(ledger.still(&new).map(|held| held.id), Some(id(1)));
    assert!(ledger.still(&old).is_none());
    assert!(ledger.take_unused().is_empty());
    let changed = band_of_page(3, 0, 8);
    keep(&mut ledger, &[&changed], (10, 20));
    assert!(ledger.still(&changed).is_none());
    assert_eq!(ledger.take_unused(), vec![id(1)]);
}

#[test]
fn the_frames_of_an_animation_in_a_part_of_a_page_laid_out_again_move_with_it() {
    let (old, new) = (part_of_page(1, 0, 9), part_of_page(2, 0, 9));
    let picture = ImageKey::from("a.gif");
    let mut ledger = Ledger::default();
    for frame in 0..2 {
        let at = (old.clone(), picture.clone(), frame);
        ledger.put_frame(at, held(frame as u8 + 1));
    }
    keep(&mut ledger, &[&new], (10, 20));
    for frame in 0..2 {
        let at = (new.clone(), picture.clone(), frame);
        assert_eq!(
            ledger.frame(&at).map(|held| held.id),
            Some(id(frame as u8 + 1))
        );
        assert!(
            ledger
                .frame(&(old.clone(), picture.clone(), frame))
                .is_none()
        );
    }
    assert!(ledger.take_unused().is_empty());
}

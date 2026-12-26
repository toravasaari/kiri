//! The rule of the pool, tried with random orders of what happens to the
//! handles of a run.

use proptest::prelude::*;

use super::*;
use crate::testing::props_config;

/// What happens to the handles of a run, one after the other. A handle that
/// has ended does nothing more, and one does one request at a time.
#[derive(Clone, Copy, Debug)]
enum Event {
    /// The handle `.0` asks for the page `.1` in the order of the loads.
    Page(usize, usize),
    /// It opens its document.
    Open(usize),
    /// It asks for a slice of its outline.
    Outline(usize),
    /// Its request that waits is stopped.
    Stop(usize),
    /// Its request at work is done, and its worker put back.
    Done(usize),
    /// Its worker ends at work.
    Fails(usize),
    /// Its idle worker is ended, as a reload does.
    Reload(usize),
    /// The page that its request waits for has another place in the order.
    Prefer(usize, usize),
    /// It ends.
    Drop(usize),
}

fn event() -> impl Strategy<Value = Event> {
    let handle = || 0..HANDLES;
    prop_oneof![
        8 => (handle(), 0usize..6).prop_map(|(of, page)| Event::Page(of, page)),
        4 => handle().prop_map(Event::Open),
        2 => handle().prop_map(Event::Outline),
        3 => handle().prop_map(Event::Stop),
        8 => handle().prop_map(Event::Done),
        3 => handle().prop_map(Event::Fails),
        2 => handle().prop_map(Event::Reload),
        2 => (handle(), 0usize..6).prop_map(|(of, page)| Event::Prefer(of, page)),
        1 => handle().prop_map(Event::Drop),
    ]
}

/// What a handle is at.
enum At {
    Nothing,
    /// Its request waits, by this rank since the turn `.1`.
    Waits(Rank, usize),
    Works(Running),
    Ended,
}

/// Lets those that wait look, in the order of `turns`, until none gets any
/// more, and checks who got what.
fn settle(pool: &WorkerPool, seats: &[Seat], at: &mut [At], turns: &[usize]) {
    let woken = Arc::default();
    loop {
        let mut got = false;
        for &of in turns {
            let At::Waits(rank, came) = at[of] else {
                continue;
            };
            let idle: Vec<u64> = lock(&pool.0).idle.iter().map(|(seat, _)| *seat).collect();
            let held = lock(&pool.0).held;
            let look = lock(&pool.0).look(seats[of].number, rank, true, &woken);
            if matches!(look, Look::Wait) {
                continue;
            }
            got = true;
            let own = idle.contains(&seats[of].number);
            at[of] = At::Works(match look {
                Look::Own(running) => {
                    assert!(own);
                    running
                }
                Look::Free => {
                    assert!(!own && held < MOST_ALIVE);
                    Running::without_process(Place(Arc::downgrade(&pool.0)))
                }
                Look::Other(running) => {
                    assert!(!own && held == MOST_ALIVE);
                    // The one idle the longest is gone.
                    let left: Vec<u64> = lock(&pool.0).idle.iter().map(|(seat, _)| *seat).collect();
                    assert_eq!(left, idle[1..]);
                    Running::without_process(running.into_place())
                }
                Look::Refused | Look::Wait => panic!("a request that may start is refused"),
            });
            // Nobody who has asked before it goes before it.
            for other in at.iter() {
                if let At::Waits(other, since) = other {
                    assert!((rank, came) < (*other, *since), "{rank:?} before {other:?}");
                }
            }
        }
        if !got {
            break;
        }
    }
}

/// Checks that the places are as `at` says, and that none waits in vain.
fn check(pool: &WorkerPool, at: &[At]) {
    let places = lock(&pool.0);
    let works = at.iter().filter(|at| matches!(at, At::Works(_))).count();
    let waits = at.iter().filter(|at| matches!(at, At::Waits(..))).count();
    assert!(places.held <= MOST_ALIVE);
    assert_eq!(places.held, works + places.idle.len());
    assert_eq!(places.waiting.len(), waits);
    assert!(waits == 0 || works == MOST_ALIVE, "one waits in vain");
}

proptest! {
    #![proptest_config(props_config())]

    /// The rule of the pool, with the looks of those that wait in any order.
    #[test]
    fn a_place_goes_to_the_first_in_rank_and_none_waits_in_vain(
        events in prop::collection::vec(event(), 1..=80),
        turns in Just((0..HANDLES).collect::<Vec<_>>()).prop_shuffle(),
    ) {
        let pool = WorkerPool::default();
        let seats: Vec<Seat> = (0..HANDLES).map(|file| pool.seat(file)).collect();
        let mut at: Vec<At> = seats.iter().map(|_| At::Nothing).collect();
        for (turn, event) in events.into_iter().enumerate() {
            let asks = |at: &mut At, rank| {
                if matches!(at, At::Nothing) {
                    *at = At::Waits(rank, turn);
                }
            };
            match event {
                Event::Page(of, page) => asks(&mut at[of], Rank::Page(page)),
                Event::Open(of) => asks(&mut at[of], seats[of].open()),
                Event::Outline(of) => asks(&mut at[of], Rank::Outline),
                Event::Stop(of) => {
                    if matches!(at[of], At::Waits(..)) {
                        lock(&pool.0).leave(seats[of].number);
                        at[of] = At::Nothing;
                    }
                }
                Event::Done(of) | Event::Fails(of) => {
                    match std::mem::replace(&mut at[of], At::Nothing) {
                        At::Works(running) if matches!(event, Event::Done(_)) => {
                            seats[of].put_back(running);
                        }
                        At::Works(running) => running.kill(),
                        other => at[of] = other,
                    }
                }
                Event::Reload(of) => seats[of].end_idle(|_| false),
                Event::Prefer(of, page) => {
                    if let At::Waits(rank @ Rank::Page(_), _) = &mut at[of] {
                        *rank = Rank::Page(page);
                        // As its next look tells, whoever goes first then.
                        let woken = Arc::default();
                        let look = lock(&pool.0).look(seats[of].number, Rank::Page(page), true, &woken);
                        prop_assert!(matches!(look, Look::Wait));
                    }
                }
                Event::Drop(of) => {
                    lock(&pool.0).leave(seats[of].number);
                    at[of] = At::Ended;
                    seats[of].end_idle(|_| false);
                }
            }
            settle(&pool, &seats, &mut at, &turns);
            check(&pool, &at);
        }
        drop(at);
        for seat in &seats {
            seat.end_idle(|_| false);
        }
        prop_assert_eq!(lock(&pool.0).held, 0);
    }
}

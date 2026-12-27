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
    /// The request at work of a handle is done, and before anyone has looked,
    /// one that waits gives up: which, counted among those at work and those
    /// that wait.
    DoneAsGivenUp(usize, usize),
    /// The same, and the one that waits is refused.
    DoneAsRefused(usize, usize),
    /// A page with the place `.1` in the order comes to the queue of a handle
    /// whose request waits or is at work: which, counted among those.
    Queue(usize, usize),
    /// The pages in its queue are stopped.
    Unqueue(usize),
    /// Its request at work is done, and its worker put back.
    Done(usize),
    /// The same, and the pages in its queue are stopped before it takes one.
    DoneLast(usize),
    /// Its worker ends at work.
    Fails(usize),
    /// The first so many of the workers at work are at pages that were stopped
    /// and have run over a while, and each is asked whether it gives way before
    /// any has ended. Those that do then end.
    GiveWay(usize),
    /// Its idle worker is ended, as a reload does.
    Reload(usize),
    /// The page that its request waits for has another place in the order.
    Prefer(usize, usize),
    /// It ends.
    Drop(usize),
    /// It asks for the texts of pages.
    Text(usize),
}

fn event() -> impl Strategy<Value = Event> {
    let handle = || 0..HANDLES;
    prop_oneof![
        8 => (handle(), 0usize..6).prop_map(|(of, page)| Event::Page(of, page)),
        4 => handle().prop_map(Event::Open),
        2 => handle().prop_map(Event::Outline),
        3 => handle().prop_map(Event::Stop),
        6 => (handle(), handle()).prop_map(|(of, other)| Event::DoneAsGivenUp(of, other)),
        6 => (handle(), handle()).prop_map(|(of, other)| Event::DoneAsRefused(of, other)),
        8 => (handle(), 0usize..6).prop_map(|(of, page)| Event::Queue(of, page)),
        1 => handle().prop_map(Event::Unqueue),
        8 => handle().prop_map(Event::Done),
        1 => handle().prop_map(Event::DoneLast),
        3 => handle().prop_map(Event::Fails),
        4 => (1..=MOST_ALIVE).prop_map(Event::GiveWay),
        2 => handle().prop_map(Event::Reload),
        2 => (handle(), 0usize..6).prop_map(|(of, page)| Event::Prefer(of, page)),
        1 => handle().prop_map(Event::Drop),
        2 => handle().prop_map(Event::Text),
    ]
}

/// What a handle is at.
enum At {
    Nothing,
    /// Its request waits, of this rank, since the turn `.1`.
    Waits(Rank, usize),
    Works(Running),
    /// Its request was over at the turn `.0`, and its thread has not looked at
    /// its queue since.
    Between(usize),
    Ended,
}

/// The pages in the queue of a handle, by their place in the order.
type Queued = Arc<Mutex<Vec<usize>>>;

/// The first page of `queue`, by its place in the order.
fn first(queue: &Queued) -> Option<usize> {
    lock(queue).iter().min().copied()
}

/// The rank of the first page of `queue`.
fn queued(queue: &Queued) -> Option<Rank> {
    first(queue).map(Rank::Page)
}

/// The rank that a handle at `at` with `queue` waits by, and since when: its
/// request or the page behind it, whichever is before the other.
fn waits(at: &At, queue: &Queued) -> Option<(Rank, usize)> {
    match at {
        At::Waits(own, since) => Some((queued(queue).map_or(*own, |page| page.min(*own)), *since)),
        At::Between(since) => queued(queue).map(|page| (page, *since)),
        At::Nothing | At::Works(_) | At::Ended => None,
    }
}

/// Lets the handles whose request is over take the next, and those that wait
/// look, in the order of `turns`, until none gets any more, and checks who got
/// what.
fn settle(pool: &WorkerPool, seats: &[(Seat, Queued)], at: &mut [At], turns: &[usize]) {
    let woken = Arc::default();
    loop {
        let mut got = false;
        for &of in turns {
            let (seat, queue) = &seats[of];
            if let At::Between(since) = at[of] {
                got = true;
                at[of] = match first(queue) {
                    Some(page) => {
                        let mut queue = lock(queue);
                        let taken = queue.iter().position(|&other| other == page);
                        queue.remove(taken.unwrap());
                        At::Waits(Rank::Page(page), since)
                    }
                    None => {
                        seat.rest();
                        At::Nothing
                    }
                };
            }
            let At::Waits(asked, _) = at[of] else {
                continue;
            };
            let rank = waits(&at[of], queue);
            let idle: Vec<u64> = lock(&pool.0).idle.iter().map(|(seat, _)| *seat).collect();
            let held = lock(&pool.0).held;
            let look = lock(&pool.0).look(seat.owner.number, (asked, queued(queue)), true, &woken);
            if matches!(look, Look::Wait) {
                continue;
            }
            got = true;
            let own = idle.contains(&seat.owner.number);
            at[of] = At::Works(match look {
                Look::Own(running) => {
                    assert!(own);
                    running
                }
                Look::Free => {
                    assert!(!own && held < MOST_ALIVE);
                    Running::without_process(seat.place())
                }
                Look::Other(running) => {
                    assert!(!own && held == MOST_ALIVE);
                    // The one idle the longest is gone.
                    let left: Vec<u64> = lock(&pool.0).idle.iter().map(|(seat, _)| *seat).collect();
                    assert_eq!(left, idle[1..]);
                    let mut place = running.into_place();
                    place.owner = Arc::clone(&seat.owner);
                    Running::without_process(place)
                }
                Look::Refused | Look::Wait => panic!("a request that may start is refused"),
            });
            // It goes before all that wait, here or in the queue of a handle
            // that has not taken its next request yet.
            for (other, (_, queue)) in at.iter().zip(seats) {
                if let Some(other) = waits(other, queue) {
                    assert!(rank < Some(other), "{rank:?} before {other:?}");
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
        mut turns in Just((0..HANDLES).collect::<Vec<_>>()).prop_shuffle(),
    ) {
        let pool = WorkerPool::default();
        let seats: Vec<(Seat, Queued)> = (0..HANDLES)
            .map(|file| {
                let (seat, queue) = (pool.seat(file), Queued::default());
                let asked = Arc::clone(&queue);
                seat.ask_queue(move || first(&asked));
                (seat, queue)
            })
            .collect();
        let mut at: Vec<At> = seats.iter().map(|_| At::Nothing).collect();
        // Several turns for an event, since several handles may begin to wait
        // in one.
        for (turn, event) in (0..).step_by(MOST_ALIVE).zip(events) {
            let asks = |at: &mut At, rank| {
                if matches!(at, At::Nothing) {
                    *at = At::Waits(rank, turn);
                }
            };
            // The handle that is the `nth` of those that are at `is`.
            let nth = |nth: usize, is: fn(&At) -> bool| {
                let those: Vec<usize> = (0..HANDLES).filter(|&of| is(&at[of])).collect();
                those.get(nth % those.len().max(1)).copied()
            };
            match event {
                Event::Page(of, page) => asks(&mut at[of], Rank::Page(page)),
                Event::Open(of) => asks(&mut at[of], seats[of].0.open()),
                Event::Outline(of) => asks(&mut at[of], Rank::Outline),
                Event::Text(of) => asks(&mut at[of], Rank::Text),
                Event::Stop(of) => {
                    if matches!(at[of], At::Waits(..)) {
                        seats[of].0.give_up();
                        at[of] = At::Between(turn);
                    }
                }
                Event::DoneAsGivenUp(of, other) | Event::DoneAsRefused(of, other) => {
                    let done = nth(of, |at| matches!(at, At::Works(_)));
                    let ends = nth(other, |at| matches!(at, At::Waits(..)));
                    if let (Some(of), Some(other)) = (done, ends)
                        && let At::Waits(asked, _) = at[other]
                    {
                        if let At::Works(running) = std::mem::replace(&mut at[of], At::Between(turn)) {
                            seats[of].0.put_back(running);
                        }
                        let (seat, queue) = &seats[other];
                        if matches!(event, Event::DoneAsGivenUp(..)) {
                            seat.give_up();
                        } else {
                            let (ranks, woken) = ((asked, queued(queue)), Arc::default());
                            let look = lock(&pool.0).look(seat.owner.number, ranks, false, &woken);
                            prop_assert!(matches!(look, Look::Refused));
                        }
                        at[other] = At::Between(turn + 1);
                    }
                }
                Event::Queue(of, page) => {
                    if let Some(of) = nth(of, |at| matches!(at, At::Works(_) | At::Waits(..))) {
                        lock(&seats[of].1).push(page);
                    }
                }
                Event::Unqueue(of) => lock(&seats[of].1).clear(),
                Event::Done(of) | Event::DoneLast(of) | Event::Fails(of) => {
                    match std::mem::replace(&mut at[of], At::Between(turn)) {
                        At::Works(running) if matches!(event, Event::Fails(_)) => running.kill(),
                        At::Works(running) => seats[of].0.put_back(running),
                        other => at[of] = other,
                    }
                    if matches!(event, Event::DoneLast(_)) {
                        lock(&seats[of].1).clear();
                    }
                }
                Event::GiveWay(stopped) => {
                    let wanted = (at.iter().zip(&seats))
                        .filter_map(|(at, (_, queue))| waits(at, queue))
                        .filter(|(rank, _)| !matches!(rank, Rank::Outline | Rank::Text))
                        .count();
                    let works: Vec<usize> = (0..HANDLES)
                        .filter(|&of| matches!(at[of], At::Works(_)))
                        .take(stopped)
                        .collect();
                    let ends: Vec<usize> =
                        works.iter().copied().filter(|&of| seats[of].0.gives_way()).collect();
                    prop_assert_eq!(ends.len(), wanted.min(works.len()), "{} wait", wanted);
                    for (nth, of) in ends.into_iter().enumerate() {
                        if let At::Works(running) =
                            std::mem::replace(&mut at[of], At::Between(turn + nth))
                        {
                            running.kill();
                        }
                    }
                }
                Event::Reload(of) => seats[of].0.end_idle(|_| false),
                Event::Prefer(of, page) => {
                    if let At::Waits(rank @ Rank::Page(_), _) = &mut at[of] {
                        *rank = Rank::Page(page);
                        // As its next look tells, whoever goes first then.
                        let woken = Arc::default();
                        let look = lock(&pool.0).look(seats[of].0.owner.number, (Rank::Page(page), queued(&seats[of].1)), true, &woken);
                        prop_assert!(matches!(look, Look::Wait));
                    }
                }
                Event::Drop(of) => {
                    at[of] = At::Ended;
                    seats[of].0.end();
                }
            }
            turns.rotate_left(turn / MOST_ALIVE % HANDLES);
            settle(&pool, &seats, &mut at, &turns);
            check(&pool, &at);
        }
        drop(at);
        for (seat, _) in &seats {
            seat.end();
        }
        prop_assert_eq!(lock(&pool.0).held, 0);
    }
}

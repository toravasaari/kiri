use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

const HANDLES: usize = 10;

#[test]
fn a_request_that_waits_is_woken_and_does_not_have_to_look_again() {
    // Those that wait look again only after an hour: a wake that is lost
    // leaves this test to hang.
    let pool = WorkerPool::default();
    let (alive, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
    std::thread::scope(|scope| {
        for file in 0..HANDLES {
            let seat = pool.seat(file);
            let (alive, most) = (&alive, &most);
            scope.spawn(move || {
                for turn in 0..300 {
                    let rank = || match (file + turn) % 3 {
                        0 => Rank::Page(turn % 5),
                        1 => seat.open(),
                        _ => Rank::Outline,
                    };
                    let hour = Duration::from_secs(3600);
                    let running = match seat.take_looking(true, rank, || false, hour) {
                        Took::Own(running) => *running,
                        Took::Place(place) => Running::without_process(place),
                        Took::Nothing => panic!("nothing taken"),
                    };
                    let now = alive.fetch_add(1, Ordering::SeqCst) + 1;
                    most.fetch_max(now, Ordering::SeqCst);
                    std::thread::yield_now();
                    alive.fetch_sub(1, Ordering::SeqCst);
                    match turn % 4 {
                        0 => running.kill(),
                        _ => seat.put_back(running),
                    }
                }
                seat.end();
            });
        }
    });
    assert!(most.into_inner() <= MOST_ALIVE);
    assert_eq!(lock(&pool.0).held, 0);
}

#[test]
fn a_request_that_may_start_no_worker_does_not_wait_for_a_place() {
    let pool = WorkerPool::default();
    let seat = pool.seat(0);
    let took = seat.take(false, || Rank::Page(0), || false);
    assert!(matches!(took, Took::Nothing));
    let Took::Place(place) = seat.take(true, || Rank::Page(0), || false) else {
        panic!("no place in an empty pool");
    };
    seat.put_back(Running::without_process(place));
    let took = seat.take(false, || Rank::Page(0), || false);
    assert!(matches!(took, Took::Own(_)));
}

/// Whether an open that waits in a full pool, and looks again only after an
/// hour, gets a place once `freed` has happened to one of the workers.
fn woken_once(freed: impl Fn(&Seat, Running)) -> bool {
    let (pool, busy) = full(&[]);
    let hour = Duration::from_secs(3600);
    let (sender, receiver) = std::sync::mpsc::channel();
    let last = pool.seat(9);
    // Not joined: one that is not woken stays for the hour.
    std::thread::spawn(move || {
        let took = last.take_looking(true, || last.open(), || false, hour);
        let _ = sender.send(matches!(took, Took::Place(_)));
    });
    while pool.waiting() == 0 {
        std::thread::yield_now();
    }
    let mut busy = busy.into_iter();
    let (seat, running) = busy.next().unwrap();
    freed(&seat, running);
    receiver.recv_timeout(Duration::from_secs(10)) == Ok(true)
}

#[test]
fn a_worker_put_back_wakes_the_request_that_waits() {
    assert!(woken_once(|seat, running| seat.put_back(running)));
}

#[test]
fn a_worker_that_ends_wakes_the_request_that_waits() {
    assert!(woken_once(|_, running| running.kill()));
}

#[test]
fn a_place_that_the_first_in_rank_leaves_wakes_the_next() {
    // The first in rank has been told of the place, and gives up instead.
    assert!(woken_once(|seat, running| {
        let mut places = lock(&seat.places);
        let look = places.look(u64::MAX, (Rank::Page(0), None), true, &Arc::default());
        assert!(matches!(look, Look::Wait));
        drop(places);
        running.kill();
        lock(&seat.places).pass_on(u64::MAX, None);
    }));
}

/// A full pool, the seats of whose workers are at work, and requests of other
/// handles, of the ranks `waiting`, that wait for a place.
fn full(waiting: &[Rank]) -> (WorkerPool, Vec<(Seat, Running)>) {
    let pool = WorkerPool::default();
    let busy = (0..MOST_ALIVE)
        .map(|file| {
            let seat = pool.seat(file);
            let took = seat.take(true, || Rank::Page(0), || false);
            let Took::Place(place) = took else {
                panic!("no place for the worker {file}");
            };
            (seat, Running::without_process(place))
        })
        .collect();
    for (file, &rank) in waiting.iter().enumerate() {
        let number = pool.seat(file).owner.number;
        let look = lock(&pool.0).look(number, (rank, None), true, &Arc::default());
        assert!(matches!(look, Look::Wait));
    }
    (pool, busy)
}

/// How many of the workers of a full pool end when each is at work on a page
/// that was stopped and requests of the ranks `waiting` wait.
fn end_for(waiting: &[Rank]) -> usize {
    let (_pool, busy) = full(waiting);
    // None of them has ended yet when the next is asked.
    busy.iter().filter(|(seat, _)| seat.gives_way()).count()
}

#[test]
fn as_many_stopped_workers_end_as_pages_wait() {
    for pages in 0..=MOST_ALIVE + 1 {
        let waiting: Vec<Rank> = (0..pages).map(Rank::Page).collect();
        let ends = end_for(&waiting);
        assert_eq!(ends, pages.min(MOST_ALIVE), "{pages} pages wait");
    }
}

#[test]
fn as_many_stopped_workers_end_as_pages_and_opens_wait() {
    for opens in 0..=MOST_ALIVE + 1 {
        let mut waiting: Vec<Rank> = (0..opens).map(Rank::Open).collect();
        let ends = end_for(&waiting);
        assert_eq!(ends, opens.min(MOST_ALIVE), "{opens} opens wait");
        waiting.push(Rank::Page(0));
        let ends = end_for(&waiting);
        assert_eq!(ends, (opens + 1).min(MOST_ALIVE), "{opens} and a page wait");
    }
}

#[test]
fn no_stopped_worker_ends_for_an_outline() {
    assert_eq!(end_for(&[Rank::Outline; 2]), 0);
}

#[test]
fn texts_wait_behind_all_else_and_no_worker_ends_for_them() {
    let ranks = [
        Rank::Page(usize::MAX),
        Rank::Open(usize::MAX),
        Rank::Outline,
    ];
    assert!(ranks.iter().all(|&rank| rank < Rank::Text));
    assert_eq!(end_for(&[Rank::Text; 2]), 0);
}

#[test]
fn once_a_worker_that_gave_way_has_ended_another_may_give_way() {
    let (pool, mut busy) = full(&[Rank::Page(0)]);
    let (seat, running) = busy.remove(0);
    assert!(seat.gives_way());
    running.kill();
    assert!(!busy[0].0.gives_way(), "a place is free");
    // Another request takes it, and the page waits on.
    lock(&pool.0).held += 1;
    assert!(busy[0].0.gives_way());
}

mod props;

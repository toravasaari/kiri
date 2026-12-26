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
                seat.end_idle(|_| false);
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
    let pool = WorkerPool::default();
    let hour = Duration::from_secs(3600);
    let full: Vec<(Seat, Running)> = (0..MOST_ALIVE)
        .map(|file| {
            let seat = pool.seat(file);
            let took = seat.take(true, || Rank::Page(0), || false);
            let Took::Place(place) = took else {
                panic!("no place for the worker {file}");
            };
            (seat, Running::without_process(place))
        })
        .collect();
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
    let mut full = full.into_iter();
    let (seat, running) = full.next().unwrap();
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
        let look = places.look(u64::MAX, Rank::Page(0), true, &Arc::default());
        assert!(matches!(look, Look::Wait));
        drop(places);
        running.kill();
        lock(&seat.places).leave(u64::MAX);
    }));
}

mod props;
